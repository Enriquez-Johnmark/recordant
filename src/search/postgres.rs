//! Search by PostgreSQL's own full-text search (W4.4, D-121, D-204).

use std::collections::HashSet;

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use serde_json::json;

use super::{Count, Engine, Hit, Results, SUGGESTED, Suggested, Term, Text, Wanted};
use crate::access::Level;
use crate::details;

/// The database holds the words (`database/sql/0060_search.sql`), so there is
/// nothing to keep in step.
#[derive(Clone, Copy, Debug, Default)]
pub struct Postgres;

#[derive(db::FromRow)]
struct Row {
    #[db(json)]
    hits: Vec<Hit>,
    total: i64,
    #[db(json)]
    types: Vec<Count>,
    #[db(json)]
    folders: Vec<Count>,
}

/// A Document or a Version in Trash.
#[derive(db::FromRow)]
struct Item {
    id: Ulid,
}

/// A word of a Document's details.
#[derive(db::FromRow)]
struct Known {
    word: String,
}

/// The most rows a search counts on, before it takes a word to be a common
/// one, for which PostgreSQL plans another way.
const FEW: i32 = 2000;

/// What the words come to, which the search itself is planned for: with
/// words that are rare it goes from one row to the next, and with common
/// ones through all of them once.
#[derive(db::FromRow)]
struct Read {
    /// As the database compares them; text that holds no word is not here.
    #[db(json)]
    words: serde_json::Value,
    /// A bit for each word.
    mask: i32,
    /// The Document types with one of them in their name, and which.
    #[db(json)]
    types: serde_json::Value,
    /// Whether one of those has them all.
    in_a_type: bool,
    /// How many rows have one, counted until there are [`FEW`].
    about: i32,
}

impl Read {
    /// More than there are, though someone adds some at this moment; none
    /// for a common word.
    fn at_most(&self) -> Option<i64> {
        (self.about < FEW).then_some(i64::from(self.about) * 2 + 100)
    }
}

/// See [`super::naming`].
pub(super) async fn naming(tx: &mut Transaction<'_>, texts: &[String]) -> laravel::Result<String> {
    let lines: serde_json::Value = texts
        .iter()
        .map(|text| typed(&super::terms(text)))
        .collect();
    let found: Option<String> = db::query!(
        tx,
        "SELECT coalesce(jsonb_agg(each.words) FILTER (WHERE each.words IS NOT NULL), '[]')::text
         FROM jsonb_array_elements({lines}::jsonb) AS line (terms)
         CROSS JOIN LATERAL (
             SELECT string_agg('(' || search_for_any(t.value)::text || ')', ' & ') AS words
             FROM jsonb_array_elements(line.terms) AS t (value)) each"
    )
    .scalar()
    .await?;
    Ok(found.unwrap_or_else(|| "[]".to_owned()))
}

/// The words as the database reads them, each with those that will do for it.
pub(super) fn typed(terms: &[Term]) -> serde_json::Value {
    terms
        .iter()
        .map(|term| {
            let any = term.any();
            any.map(|(text, exact)| json!({ "text": text, "exact": exact }))
                .collect::<serde_json::Value>()
        })
        .collect()
}

impl Engine for Postgres {
    async fn find(
        &self,
        tx: &mut Transaction<'_>,
        user: i64,
        wanted: &Wanted,
    ) -> laravel::Result<Results> {
        let terms = typed(&wanted.terms);
        let folders = wanted.folders.as_ref().map(|folders| json!(folders));
        let today = details::today()?;
        let drafts_from = Level::Contribute.rank();
        let history = wanted.history;
        let status = wanted.status.map(super::Status::name);
        let sort = wanted.sort.name();
        let (least, most) = (&wanted.amount_from, &wanted.amount_to);
        let skip = (wanted.page - 1) * wanted.per_page;
        let read = db::query!(
            tx,
            "WITH typed AS MATERIALIZED (
                 SELECT word, row_number() OVER (ORDER BY place)::integer - 1 AS bit
                 FROM (SELECT search_for_any(t.value) AS word, t.place
                       FROM jsonb_array_elements({terms}::jsonb) WITH ORDINALITY AS t (value, place)) t
                 WHERE word IS NOT NULL
             ),
             words AS MATERIALIZED (
                 SELECT coalesce(array_agg(word ORDER BY bit), ARRAY[]::tsquery[]) AS every, (1 << count(*)::integer) - 1 AS mask FROM typed
             ),
             in_type AS MATERIALIZED (
                 SELECT o.id, bit_or(1 << t.bit) AS mask
                 FROM document_types o
                 JOIN typed t ON words_of(o.name) @@ t.word
                 GROUP BY o.id
             )
             SELECT to_jsonb(every::text[]) AS words, mask,
                    coalesce((SELECT jsonb_agg(jsonb_build_object('id', id, 'mask', mask)) FROM in_type), '[]') AS types,
                    EXISTS (SELECT 1 FROM in_type WHERE in_type.mask = words.mask) AS in_a_type,
                    words_are_in(every, {FEW}) AS about
             FROM words"
        )
        .select_one_as::<Read>()
        .await?;
        let Some(read) = read else {
            return Ok(Results::default());
        };
        let (words, types, mask) = (&read.words, &read.types, read.mask);
        let (in_a_type, at_most) = (read.in_a_type, read.at_most());
        let all = mask == 0 || at_most.is_none();
        let row = db::query!(
            tx,
            "WITH a AS MATERIALIZED (SELECT folder_id, level_rank FROM folder_access({user})),
             words AS MATERIALIZED (
                 SELECT ARRAY(SELECT word::tsquery FROM jsonb_array_elements_text({words}::jsonb) WITH ORDINALITY AS w (word, place)
                              ORDER BY place) AS every
             ),
             in_type AS MATERIALIZED (
                 SELECT o.value ->> 'id' AS id, (o.value ->> 'mask')::integer AS mask FROM jsonb_array_elements({types}::jsonb) AS o
             ),
             in_details AS MATERIALIZED (SELECT * FROM documents_with((SELECT every FROM words)) LIMIT {at_most}),
             in_text AS MATERIALIZED (
                 SELECT s.document_id, w.version_id, s.state = 'official' AS official, s.state = 'draft' AS draft, w.mask
                 FROM (SELECT * FROM versions_with((SELECT every FROM words)) LIMIT {at_most}) w
                 JOIN version_states s ON s.version_id = w.version_id
                 WHERE ({history} OR s.state IN ('official', 'draft')) AND s.trashed_at IS NULL
             ),
             -- Drafts, and with `history` what is Superseded or Withdrawn.
             in_others AS MATERIALIZED (
                 SELECT document_id, array_agg(version_id) AS versions, array_agg(mask) AS masks, array_agg(draft) AS drafts
                 FROM in_text WHERE NOT official GROUP BY document_id
             ),
             -- What has one of the words, or is of a type that has them all.
             touched AS MATERIALIZED (
                 SELECT document_id AS id FROM in_details
                 UNION SELECT document_id FROM in_text
                 UNION SELECT d.id FROM documents d
                       JOIN in_type o ON o.id = d.document_type_id
                       WHERE {in_a_type} AND o.mask = {mask}
             ),
             -- What of it the person can open. For common words, and for none,
             -- every Document is looked at once.
             open AS MATERIALIZED (
                 SELECT d.id, d.document_type_id, d.folder_id, a.level_rank, lower(d.title) AS title,
                        coalesce(o.mask, 0) | coalesce(w.mask, 0) AS mask,
                        coalesce(o.mask, 0) | coalesce(w.in_title, 0) AS in_title,
                        coalesce(d.document_date, (coalesce(d.filed_at, d.created_at) AT TIME ZONE 'Asia/Manila')::date) AS day,
                        coalesce(d.expiry_date < {today}, false) AS expired
                 FROM documents d
                 JOIN a ON a.folder_id = d.folder_id
                 LEFT JOIN in_type o ON o.id = d.document_type_id
                 LEFT JOIN in_details w ON w.document_id = d.id
                 WHERE d.trashed_at IS NULL
                   AND ({all} OR d.id = ANY (ARRAY(SELECT id FROM touched)))
                   AND ({wanted.dated_from}::date IS NULL OR d.document_date >= {wanted.dated_from})
                   AND ({wanted.dated_to}::date IS NULL OR d.document_date <= {wanted.dated_to})
                   AND ({wanted.currency}::text IS NULL OR d.currency = {wanted.currency})
                   AND ({least}::numeric IS NULL OR d.amount >= {least})
                   AND ({most}::numeric IS NULL OR d.amount <= {most})
                   AND ({wanted.contact}::text IS NULL
                        OR EXISTS (SELECT 1 FROM document_links l WHERE l.document_id = d.id AND l.contact_id = ANY (string_to_array({wanted.contact}, ','))))
                   AND ({wanted.project}::text IS NULL
                        OR EXISTS (SELECT 1 FROM document_links l WHERE l.document_id = d.id AND l.project_id = ANY (string_to_array({wanted.project}, ','))))
             ),
             -- Whatever the details lack of the words, one Version has: the
             -- Official one, or else the newest Draft, or else the newest of
             -- the older ones, by its id, which begins with the time it was
             -- made. All but the Official one only for Contribute (D-053,
             -- D-065).
             matching AS MATERIALIZED (
                 SELECT open.*, coalesce(v.official, v.other) AS version_id,
                        (open.in_title = {mask})::integer * 2 + (open.mask = {mask})::integer AS place
                 FROM open
                 LEFT JOIN in_text t ON t.official AND t.document_id = open.id
                 LEFT JOIN in_others r ON r.document_id = open.id
                 CROSS JOIN LATERAL (
                     SELECT CASE WHEN open.mask | t.mask = {mask} THEN t.version_id END AS official,
                            CASE WHEN r.versions IS NOT NULL AND open.level_rank >= {drafts_from}
                                 THEN (SELECT o.id FROM unnest(r.versions, r.masks, r.drafts) AS o (id, mask, draft)
                                       WHERE open.mask | o.mask = {mask}
                                       ORDER BY o.draft DESC, o.id DESC LIMIT 1) END AS other
                 ) v
                 WHERE open.mask = {mask} OR v.official IS NOT NULL OR v.other IS NOT NULL
             ),
             found AS MATERIALIZED (
                 SELECT m.*,
                        {wanted.document_type}::text IS NULL OR m.document_type_id = {wanted.document_type} AS of_type,
                        {folders}::jsonb IS NULL OR jsonb_exists({folders}::jsonb, m.folder_id) AS in_folder
                 FROM matching m
                 WHERE CASE {status}::text
                           WHEN 'official' THEN EXISTS (SELECT 1 FROM version_states s
                               WHERE s.document_id = m.id AND s.state = 'official' AND s.trashed_at IS NULL)
                           WHEN 'no_official' THEN NOT EXISTS (SELECT 1 FROM version_states s
                               WHERE s.document_id = m.id AND s.state = 'official' AND s.trashed_at IS NULL)
                           -- Only Contribute is told of a Draft (D-053, D-158).
                           WHEN 'waiting_draft' THEN m.level_rank >= {drafts_from}
                                AND EXISTS (SELECT 1 FROM version_states s
                                    WHERE s.document_id = m.id AND s.state = 'draft' AND s.trashed_at IS NULL)
                                AND (SELECT s.waiting_draft FROM where_it_stands(m.id) s) IS NOT NULL
                           WHEN 'expired' THEN m.expired
                           ELSE true
                       END
             ),
             page AS (
                 SELECT f.*, row_number() OVER () AS place
                 FROM (SELECT f.id, f.document_type_id, f.folder_id, f.level_rank, f.expired, f.version_id
                       FROM found f
                       WHERE f.of_type AND f.in_folder
                       ORDER BY CASE WHEN {sort}::text = 'best' THEN f.place END DESC,
                                CASE WHEN {sort}::text = 'title' THEN f.title END,
                                CASE WHEN {sort}::text = 'oldest' THEN f.day END,
                                f.day DESC, f.title, f.id
                       LIMIT {wanted.per_page} OFFSET {skip}) f
             )
             SELECT coalesce((SELECT jsonb_agg(jsonb_build_object(
                                 'id', p.id, 'title', d.title, 'type_name', t.name, 'folder_id', p.folder_id,
                                 'reference', d.reference, 'document_date', d.document_date,
                                 'amount', round(d.amount, 2)::text, 'currency', d.currency, 'expired', p.expired,
                                 'official', s.official IS NOT NULL,
                                 'waiting_draft', CASE WHEN p.level_rank >= {drafts_from} THEN s.waiting_draft END,
                                 'version', CASE WHEN p.version_id IS NOT NULL THEN jsonb_build_object(
                                     'id', p.version_id, 'number', v.number, 'state', q.state) END)
                                 ORDER BY p.place)
                              FROM page p
                              JOIN documents d ON d.id = p.id
                              JOIN document_types t ON t.id = p.document_type_id
                              LEFT JOIN versions v ON v.id = p.version_id
                              LEFT JOIN version_states q ON q.version_id = p.version_id
                              CROSS JOIN LATERAL where_it_stands(p.id) s), '[]') AS hits,
                    (SELECT count(*) FROM found f WHERE f.of_type AND f.in_folder) AS total,
                    coalesce((SELECT jsonb_agg(jsonb_build_object('id', c.document_type_id, 'documents', c.documents))
                              FROM (SELECT document_type_id, count(*) AS documents FROM found
                                    WHERE in_folder GROUP BY document_type_id) c), '[]') AS types,
                    coalesce((SELECT jsonb_agg(jsonb_build_object('id', c.folder_id, 'documents', c.documents))
                              FROM (SELECT folder_id, count(*) AS documents FROM found
                                    WHERE of_type GROUP BY folder_id) c), '[]') AS folders"
        )
        .select_one_as::<Row>()
        .await?;
        Ok(row.map_or_else(Results::default, |row| Results {
            hits: row.hits,
            total: row.total,
            types: row.types,
            folders: row.folders,
        }))
    }

    async fn words(
        &self,
        tx: &mut Transaction<'_>,
        user: i64,
        (shortest, longest): (i32, i32),
    ) -> laravel::Result<Vec<String>> {
        let known = db::query!(
            tx,
            "SELECT DISTINCT w.word
             FROM folder_access({user}) a
             JOIN documents d ON d.folder_id = a.folder_id
             CROSS JOIN LATERAL unnest(tsvector_to_array(d.words)) AS w (word)
             WHERE d.trashed_at IS NULL AND length(w.word) BETWEEN {shortest} AND {longest}
               AND w.word ~ '^[[:alpha:]]+$'"
        )
        .select_as::<Known>()
        .await?;
        Ok(known.into_iter().map(|one| one.word).collect())
    }

    async fn titled(
        &self,
        tx: &mut Transaction<'_>,
        user: i64,
        text: &str,
        terms: &[Term],
    ) -> laravel::Result<Vec<Suggested>> {
        let terms = typed(terms);
        db::query!(
            tx,
            "WITH typed AS MATERIALIZED (
                 SELECT word FROM (SELECT search_for_any(t.value) AS word, t.place
                                   FROM jsonb_array_elements({terms}::jsonb) WITH ORDINALITY AS t (value, place)) t
                 WHERE word IS NOT NULL
             ),
             words AS MATERIALIZED (
                 SELECT coalesce(array_agg(word), ARRAY[]::tsquery[]) AS every, (1 << count(*)::integer) - 1 AS mask FROM typed
             ),
             titled AS MATERIALIZED (
                 SELECT w.document_id FROM documents_with((SELECT every FROM words)) w WHERE w.in_title = (SELECT mask FROM words)
             )
             SELECT d.id, d.title, t.name AS type_name, d.folder_id
             FROM documents d
             JOIN document_types t ON t.id = d.document_type_id
             WHERE d.id = ANY (ARRAY(SELECT document_id FROM titled)) AND d.trashed_at IS NULL
               -- Asked so, PostgreSQL looks each Folder up in a hash. As a
               -- join it compares every title with every Folder, since it
               -- expects ten titles and there may be thousands.
               AND (d.folder_id IN (SELECT folder_id FROM folder_access({user}))) IS TRUE
             ORDER BY starts_with(plain_words(d.title), plain_words({text})) DESC,
                      coalesce(d.document_date, (coalesce(d.filed_at, d.created_at) AT TIME ZONE 'Asia/Manila')::date) DESC,
                      lower(d.title), d.id
             LIMIT {SUGGESTED}"
        )
        .select_as::<Suggested>()
        .await
    }

    async fn find_in_trash(
        &self,
        tx: &mut Transaction<'_>,
        user: i64,
        terms: &[Term],
    ) -> laravel::Result<HashSet<Ulid>> {
        let (terms, manages) = (typed(terms), Level::Manage.rank());
        let found = db::query!(
            tx,
            "WITH a AS MATERIALIZED (SELECT folder_id FROM folder_access({user}) WHERE level_rank >= {manages}),
             typed AS MATERIALIZED (
                 SELECT word, row_number() OVER (ORDER BY place)::integer - 1 AS bit
                 FROM (SELECT search_for_any(t.value) AS word, t.place
                       FROM jsonb_array_elements({terms}::jsonb) WITH ORDINALITY AS t (value, place)) t
                 WHERE word IS NOT NULL
             ),
             words AS MATERIALIZED (
                 SELECT coalesce(array_agg(word ORDER BY bit), ARRAY[]::tsquery[]) AS every, (1 << count(*)::integer) - 1 AS mask FROM typed
             ),
             in_type AS MATERIALIZED (
                 SELECT o.id, bit_or(1 << t.bit) AS mask
                 FROM document_types o
                 JOIN typed t ON words_of(o.name) @@ t.word
                 GROUP BY o.id
             ),
             -- What is there first: it is little, and what has a common word
             -- is much.
             binned AS MATERIALIZED (
                 SELECT d.id AS document_id, NULL::text AS version_id, d.folder_id, d.document_type_id
                 FROM documents d WHERE d.trashed_at IS NOT NULL
                 UNION ALL
                 SELECT d.id, s.version_id, d.folder_id, d.document_type_id
                 FROM version_states s
                 JOIN documents d ON d.id = s.document_id
                 WHERE s.trashed_at IS NOT NULL AND d.trashed_at IS NULL
             ),
             in_details AS MATERIALIZED (SELECT * FROM documents_with((SELECT every FROM words))),
             seen AS MATERIALIZED (
                 SELECT b.document_id, b.version_id, coalesce(o.mask, 0) | coalesce(w.mask, 0) AS mask
                 FROM binned b
                 JOIN a ON a.folder_id = b.folder_id
                 LEFT JOIN in_type o ON o.id = b.document_type_id
                 LEFT JOIN in_details w ON w.document_id = b.document_id
             ),
             -- The files of a Document in Trash are all its Versions'.
             files AS MATERIALIZED (
                 SELECT b.*, s.version_id AS file
                 FROM seen b
                 -- With OFFSET, PostgreSQL looks each one up instead of
                 -- reading the state of every Version of the company.
                 CROSS JOIN LATERAL (
                     SELECT v.version_id FROM version_states v
                     WHERE v.document_id = b.document_id AND (b.version_id IS NULL OR v.version_id = b.version_id)
                     OFFSET 0
                 ) s
             ),
             in_text AS MATERIALIZED (
                 SELECT * FROM versions_among(ARRAY(SELECT file FROM files), (SELECT every FROM words))
             )
             SELECT coalesce(b.version_id, b.document_id) AS id
             FROM seen b
             CROSS JOIN words
             WHERE b.mask = words.mask
             UNION
             SELECT coalesce(f.version_id, f.document_id)
             FROM files f
             JOIN in_text t ON t.version_id = f.file
             CROSS JOIN words
             WHERE f.mask | t.mask = words.mask"
        )
        .select_as::<Item>()
        .await?;
        Ok(found.into_iter().map(|item| item.id).collect())
    }

    async fn texts(
        &self,
        tx: &mut Transaction<'_>,
        versions: &[Ulid],
        terms: &[Term],
    ) -> laravel::Result<Vec<Text>> {
        let (versions, terms) = (json!(versions), typed(terms));
        db::query!(
            tx,
            "SELECT p.version_id, p.page, p.body
             FROM page_with_most(
                 ARRAY(SELECT jsonb_array_elements_text({versions}::jsonb)),
                 ARRAY(SELECT word FROM (
                           SELECT search_for_any(t.value) AS word
                           FROM jsonb_array_elements({terms}::jsonb) AS t (value)) t
                       WHERE word IS NOT NULL)) p"
        )
        .select_as::<Text>()
        .await
    }
}
