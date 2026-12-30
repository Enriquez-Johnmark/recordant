//! Folder access (W2.7, F2.15, F2.16, D-151, ADR 0006): Folders alone decide
//! who may open a Document.
//!
//! - A person holds View, Contribute or Manage on a Folder, each level
//!   including the one before it: the highest of their own grant and their
//!   role's on the Folder's list. A role with `admin` manages every Folder
//!   except a Confidential one, where it holds only what a grant gives
//!   (W2.8, D-152).
//! - The database works it out (`folder_access()`, database/sql/0022), so a
//!   list or count joins it and is filtered inside the query, never trimmed
//!   afterwards (D-056).
//! - Why someone can open a Folder ([`why`]), and everyone who can
//!   ([`everyone`]), are read from the very rows that level is worked out
//!   from (`folder_access_paths()`, database/sql/0029; W2.9, D-154), so
//!   neither can disagree with the check.
//! - A Folder or Document the person cannot View is a 404, the same as one
//!   that does not exist; one they can View but not act on is a 403 that
//!   names the level missing. Refusals go to the Security log once the
//!   transaction has rolled back ([`within`]), like the ability check's.
//!
//! Semgrep keeps reads of `documents` to this module, `folders`, the
//! Activity log's reader, the Inbox (D-092 decides who sees an item there)
//! and the jobs (`recordant.documents-only-through-folder-access`).

use std::collections::{BTreeSet, HashMap, HashSet};

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use laravel::time::ToSpan;
use laravel::time::civil::Date;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::activity;
use crate::activity_words::Who;
use crate::details::{self, PaperOriginal};
use crate::document_list::{Filter, Listed, Order, Recorded, Wanted};
use crate::links::To;
use crate::notifications::{self, Notification, Which};
use crate::quarantine::Held;
use crate::relations::Relation;
use crate::reminders::Due;
use crate::security::{self, Event, Reason};
use crate::sensitivity::Sensitivity;
use crate::{
    comments, disposals, fact_search, merges, put_aside, reports, retention, sharing, tenancy,
};

/// What a person may do in a Folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// The Official version, details and preview.
    View,
    /// Also Drafts and history, filing, and new Versions as Drafts.
    Contribute,
    /// Also marking Official, withdrawing, restoring, Trash and grants.
    Manage,
}

impl Level {
    /// Every level, lowest first.
    pub const ALL: [Self; 3] = [Self::View, Self::Contribute, Self::Manage];

    /// The stored name (`folder_grants.level`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::View => "view",
            Self::Contribute => "contribute",
            Self::Manage => "manage",
        }
    }

    /// As people read it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::View => "View",
            Self::Contribute => "Contribute",
            Self::Manage => "Manage",
        }
    }

    /// The level with this stored name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.name() == name)
    }

    /// The rank `folder_access()` gives: 1 View, 2 Contribute, 3 Manage.
    #[must_use]
    pub const fn rank(self) -> i16 {
        match self {
            Self::View => 1,
            Self::Contribute => 2,
            Self::Manage => 3,
        }
    }

    pub(crate) fn from_rank(rank: i16) -> laravel::Result<Self> {
        Self::ALL
            .into_iter()
            .find(|level| level.rank() == rank)
            .ok_or_else(|| laravel::Error::msg(format!("unknown access rank {rank}")))
    }

    /// What someone with View but not this level is told.
    #[must_use]
    pub const fn refusal(self) -> &'static str {
        match self {
            Self::View => "You cannot open this Folder.",
            Self::Contribute => "You can view this Folder but not add to it.",
            Self::Manage => "Only people who manage this Folder can do this.",
        }
    }
}

/// The check, inside one company's transaction. It remembers a refusal so
/// that [`within`] can log it once the transaction has rolled back.
#[derive(Debug)]
pub struct Gate {
    user: i64,
    refused: Option<Level>,
}

impl Gate {
    /// The person's level on `folder`, if they can View it.
    ///
    /// # Errors
    ///
    /// Returns the database's error.
    pub async fn level(
        &self,
        tx: &mut Transaction<'_>,
        folder: Ulid,
    ) -> laravel::Result<Option<Level>> {
        level(tx, self.user, folder).await
    }

    /// Refuse unless the person holds `needs` on `folder`: 404 when they
    /// cannot View it (or it does not exist), 403 when they can but hold
    /// less. Gives the level they hold.
    ///
    /// # Errors
    ///
    /// Returns 404, 403 or the database's error.
    pub async fn folder(
        &mut self,
        tx: &mut Transaction<'_>,
        folder: Ulid,
        needs: Level,
    ) -> laravel::Result<Level> {
        let Some(held) = level(tx, self.user, folder).await? else {
            laravel::abort!(404)
        };
        if held < needs {
            self.refused = Some(needs);
            laravel::abort!(403, needs.refusal());
        }
        Ok(held)
    }

    /// Refuse with a 403 unless the person holds `needs` on some Folder.
    ///
    /// # Errors
    ///
    /// Returns 403 or the database's error.
    pub async fn some_folder(
        &mut self,
        tx: &mut Transaction<'_>,
        needs: Level,
    ) -> laravel::Result<()> {
        if !holds_somewhere(tx, self.user, needs).await? {
            self.refused = Some(needs);
            laravel::abort!(403, needs.refusal());
        }
        Ok(())
    }

    /// Refuse unless the person holds `needs` on the Folder of the filed
    /// Document `document`, as [`Gate::folder`] does; an Inbox item has no
    /// Folder yet and is a 404 here, and so is a Document in Trash (W2.10,
    /// D-155). Gives the Document's Folder.
    ///
    /// # Errors
    ///
    /// Returns 404, 403 or the database's error.
    pub async fn document(
        &mut self,
        tx: &mut Transaction<'_>,
        document: Ulid,
        needs: Level,
    ) -> laravel::Result<Ulid> {
        self.document_where(tx, document, false, needs).await
    }

    /// The person's level on the Folder of the filed Document `document`, if
    /// they can open it: none for one in Trash, as for one that does not
    /// exist.
    ///
    /// # Errors
    ///
    /// Returns the database's error.
    pub(crate) async fn document_level(
        &self,
        tx: &mut Transaction<'_>,
        document: Ulid,
    ) -> laravel::Result<Option<Level>> {
        let folder: Option<Ulid> = db::query!(
            tx,
            "SELECT folder_id FROM documents
             WHERE id = {document} AND folder_id IS NOT NULL AND trashed_at IS NULL"
        )
        .scalar()
        .await?;
        match folder {
            Some(folder) => self.level(tx, folder).await,
            None => Ok(None),
        }
    }

    /// The Document type of the filed Document `document`. Check that they can
    /// open it first.
    ///
    /// # Errors
    ///
    /// Returns the database's error.
    pub(crate) async fn type_of(
        &self,
        tx: &mut Transaction<'_>,
        document: Ulid,
    ) -> laravel::Result<Option<Ulid>> {
        type_of(tx, document).await
    }

    /// The Documents related to `document` that the person can open, by what
    /// joins them (W9.2, D-166). Check that they can open `document` first.
    /// One they cannot open is left out inside the query, and nothing says
    /// so (D-056).
    pub(crate) async fn related(
        &self,
        tx: &mut Transaction<'_>,
        document: Ulid,
    ) -> laravel::Result<Vec<RelatedRow>> {
        let user = self.user;
        db::query!(
            tx,
            "SELECT r.id AS relation_id, r.kind, r.from_id = {document} AS from_here, a.level_rank,
                    o.id, o.title, t.name AS type_name, o.reference, o.document_date
             FROM document_relations r
             JOIN documents o
               ON o.company_id = r.company_id
              AND o.id = CASE WHEN r.from_id = {document} THEN r.to_id ELSE r.from_id END
             JOIN folder_access({user}) a ON a.folder_id = o.folder_id
             JOIN document_types t ON t.company_id = o.company_id AND t.id = o.document_type_id
             WHERE {document} IN (r.from_id, r.to_id) AND o.trashed_at IS NULL
             ORDER BY r.kind, r.from_id = {document} DESC, o.document_date DESC NULLS LAST,
                      lower(o.title), o.id"
        )
        .select_as::<RelatedRow>()
        .await
    }

    /// Those of `versions` that are the Official Version of a Document the
    /// person can open, of files of `media_type` that passed the checks, by
    /// title (W14.10, D-217).
    pub(crate) async fn templates(
        &self,
        tx: &mut Transaction<'_>,
        versions: &[Ulid],
        media_type: &str,
    ) -> laravel::Result<Vec<TemplateRow>> {
        let (user, versions) = (self.user, serde_json::json!(versions));
        db::query!(
            tx,
            "SELECT d.id, d.title, d.folder_id, v.number, v.id AS version_id
             FROM versions v
             JOIN version_states s ON s.company_id = v.company_id AND s.version_id = v.id
             JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
             JOIN documents d ON d.company_id = v.company_id AND d.id = v.document_id
             JOIN folder_access({user}) a ON a.folder_id = d.folder_id
             WHERE v.id = ANY (ARRAY(SELECT jsonb_array_elements_text({versions}::jsonb)))
               AND s.state = 'official' AND s.trashed_at IS NULL AND d.trashed_at IS NULL
               AND o.media_type = {media_type} AND o.unchecked IS NULL AND file_is_sound(v.company_id, v.id)
               AND virus_in_file(v.company_id, v.id) IS NULL
             ORDER BY lower(d.title), d.id"
        )
        .select_as::<TemplateRow>()
        .await
    }

    /// The Documents linked to a Contact or a Project that the person can
    /// open, by type, with how many each type has (W6.4, D-180). One they
    /// cannot open is left out inside the query, so no number tells of it.
    ///
    /// For the types of `checklist` it says how each stands too (W10.3,
    /// D-231): in the same query, because one more reads every Document of a
    /// Contact with a few thousand once more (Q5).
    pub(crate) async fn linked_types(
        &self,
        tx: &mut Transaction<'_>,
        (to, record): (To, Ulid),
        checklist: &[Ulid],
    ) -> laravel::Result<Vec<LinkedType>> {
        let (user, today) = (self.user, details::today()?);
        let checklist = activity::listed(checklist);
        let (contact, project) = to.either(merges::one_subject(tx, (to, record)).await?);
        db::query!(
            tx,
            "WITH a AS MATERIALIZED (SELECT folder_id FROM folder_access({user})),
             -- Put together before the person's Folders are joined, or each
             -- Document goes through all of those (Q5).
             d AS MATERIALIZED (
                 SELECT d.* FROM (
                     SELECT DISTINCT l.document_id FROM document_links l
                     WHERE l.contact_id = ANY (string_to_array({contact}, ',')) OR l.project_id = ANY (string_to_array({project}, ','))) l
                 -- One at a time by its key: a join reads every Document of the
                 -- company for a Contact with a few thousand (Q5, D-174).
                 CROSS JOIN LATERAL (
                     SELECT d.company_id, d.id, d.folder_id, d.document_type_id, d.expiry_date FROM documents d
                     WHERE d.id = l.document_id AND d.trashed_at IS NULL
                     LIMIT 1
                 ) d
             )
             SELECT t.id, t.name, k.documents, k.standing
             FROM (
                 SELECT d.document_type_id, count(*) AS documents,
                        bool_or(d.expiry_date IS NULL OR d.expiry_date >= {today}) FILTER (
                            WHERE d.document_type_id = ANY (string_to_array({checklist}, ','))
                              AND EXISTS (SELECT 1 FROM version_states s
                                          WHERE s.company_id = d.company_id AND s.document_id = d.id
                                            AND s.state = 'official')) AS standing
                 FROM d JOIN a ON a.folder_id = d.folder_id
                 GROUP BY d.document_type_id
             ) k
             JOIN document_types t ON t.id = k.document_type_id
             ORDER BY lower(t.name), t.id"
        )
        .select_as::<LinkedType>()
        .await
    }

    /// Page `page` (from 1) of those Documents, of one type or of every one,
    /// newest first: by the document date, or by the day it was filed in
    /// Manila when it has none (W6.4, D-180).
    pub(crate) async fn linked(
        &self,
        tx: &mut Transaction<'_>,
        (to, record): (To, Ulid),
        document_type: Option<Ulid>,
        (page, per_page): (i64, i64),
    ) -> laravel::Result<Vec<LinkedRow>> {
        let user = self.user;
        let (contact, project) = to.either(merges::one_subject(tx, (to, record)).await?);
        let today = details::today()?;
        let skip = (page - 1) * per_page;
        let drafts_from = Level::Contribute.rank();
        db::query!(
            tx,
            "WITH a AS MATERIALIZED (SELECT folder_id, level_rank FROM folder_access({user})),
             -- By its key, and before the Folders, as when counting.
             its AS MATERIALIZED (
                 SELECT d.* FROM (
                     SELECT DISTINCT l.document_id FROM document_links l
                     WHERE l.contact_id = ANY (string_to_array({contact}, ',')) OR l.project_id = ANY (string_to_array({project}, ','))) l
                 CROSS JOIN LATERAL (
                     SELECT d.company_id, d.id, d.title, d.reference, d.folder_id, d.document_type_id, d.document_date,
                            d.expiry_date, d.filed_at, d.created_at
                     FROM documents d WHERE d.id = l.document_id AND d.trashed_at IS NULL LIMIT 1
                 ) d
             ), p AS MATERIALIZED (
                 SELECT d.*, k.day, a.level_rank
                 FROM its d
                 JOIN a ON a.folder_id = d.folder_id
                 CROSS JOIN LATERAL (
                     SELECT coalesce(d.document_date, (coalesce(d.filed_at, d.created_at) AT TIME ZONE 'Asia/Manila')::date) AS day
                 ) k
                 WHERE {document_type}::text IS NULL OR d.document_type_id = {document_type}
                 ORDER BY k.day DESC, lower(d.title), d.id
                 LIMIT {per_page} OFFSET {skip}
             )
             SELECT p.id, p.title, t.name AS type_name,
                    (SELECT string_agg(o.name, ', ' ORDER BY lower(o.name))
                     FROM link_types o
                     WHERE o.company_id = p.company_id AND o.id IN (
                         SELECT l.type_id FROM document_links l
                         WHERE l.document_id = p.id
                           AND (l.contact_id = ANY (string_to_array({contact}, ','))
                                OR l.project_id = ANY (string_to_array({project}, ','))))) AS link_types,
                    p.folder_id, p.reference, p.document_date, p.day,
                    coalesce(p.expiry_date < {today}, false) AS expired, v.official IS NOT NULL AS official,
                    -- Only Contribute is told of a Draft (D-053, D-158).
                    CASE WHEN p.level_rank >= {drafts_from} AND v.draft > coalesce(v.official, 0)
                         THEN v.draft END AS waiting_draft
             FROM p
             JOIN document_types t ON t.company_id = p.company_id AND t.id = p.document_type_id
             CROSS JOIN LATERAL (
                 SELECT max(n.number) FILTER (WHERE s.state = 'official') AS official,
                        max(n.number) FILTER (WHERE s.state = 'draft') AS draft
                 FROM version_states s
                 JOIN versions n ON n.company_id = s.company_id AND n.id = s.version_id
                 WHERE s.company_id = p.company_id AND s.document_id = p.id AND s.trashed_at IS NULL
             ) v
             ORDER BY p.day DESC, lower(p.title), p.id"
        )
        .select_as::<LinkedRow>()
        .await
    }

    /// The Facts of `whose` that the person can read, by name and then by
    /// day (W14.19, D-222): those with a source they can open, each with
    /// those sources alone. A source is a page of a Version, so one of a
    /// Version that is no longer Official is for Contribute (D-053). With
    /// `known`, what was held at the end of that day; with `closed`, also
    /// what is no longer held.
    pub(crate) async fn facts(
        &self,
        tx: &mut Transaction<'_>,
        whose: Whose<'_>,
        known: Option<Date>,
        closed: bool,
        most: i64,
    ) -> laravel::Result<Vec<FactRow>> {
        let user = self.user;
        let contributes = Level::Contribute.rank();
        let (mut contact, mut project, mut document, mut these) = (None, None, None, None);
        let (mut naming, mut contacts) = ("[]", "");
        match whose {
            Whose::Record(to, record) => {
                (contact, project) = to.either(merges::one_subject(tx, (to, record)).await?);
            }
            Whose::Document(id) => document = Some(id),
            Whose::Naming(words, about) => (naming, contacts) = (words, about),
            Whose::These(ids) => these = Some(ids),
        }
        db::query!(
            tx,
            "WITH a AS MATERIALIZED (SELECT folder_id, level_rank FROM folder_access({user})),
             at AS (SELECT (({known}::date + 1)::timestamp AT TIME ZONE 'Asia/Manila') AS end_of_day),
             asked AS MATERIALIZED (
                 SELECT word::tsquery AS word FROM jsonb_array_elements_text({naming}::jsonb) AS a (word)
             ),
             w AS (
                 SELECT f.id FROM facts f WHERE f.id = ANY (string_to_array({these}, ','))
                 -- Reads every Fact, so only when somebody is named.
                 UNION SELECT f.id FROM facts f
                       WHERE {naming}::text <> '[]' AND EXISTS (SELECT 1 FROM asked k WHERE f.words @@ k.word)
                 UNION SELECT f.id FROM facts f WHERE f.contact_id = ANY (string_to_array({contacts}, ','))
                 UNION SELECT f.id FROM facts f WHERE f.contact_id = ANY (string_to_array({contact}, ','))
                 UNION SELECT f.id FROM facts f WHERE f.project_id = ANY (string_to_array({project}, ','))
                 UNION SELECT s.fact_id FROM fact_sources s
                       JOIN versions v ON v.company_id = s.company_id AND v.id = s.version_id
                       WHERE v.document_id = {document}
             )
             SELECT f.id, CASE WHEN f.contact_id IS NULL THEN 'project' ELSE 'contact' END AS to,
                    coalesce(f.contact_id, f.project_id) AS own_id, coalesce(c.id, p.id) AS record_id,
                    coalesce(c.name, p.name) AS record,
                    coalesce(c.deleted_at, p.deleted_at) IS NOT NULL AS record_deleted,
                    f.name, f.kind,
                    CASE f.kind WHEN 'text' THEN f.text_value WHEN 'date' THEN f.date_value::text
                                WHEN 'amount' THEN round(f.amount_value, 2)::text
                                ELSE trim_scale(f.number_value)::text END AS value,
                    f.currency, f.unit, f.valid_from, f.valid_to - 1 AS valid_until, f.beside_others,
                    r.name AS recorded_by,
                    to_char(f.recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS recorded_at,
                    CASE WHEN {known}::date IS NULL THEN
                        to_char(f.held_until AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') END AS held_until,
                    CASE WHEN {known}::date IS NULL THEN f.closed_as END AS closed_as,
                    s.sources::text AS sources, s.level_rank, s.stands
             FROM w
             CROSS JOIN at
             JOIN facts f ON f.id = w.id
             -- One merged into another is shown as that one (D-225).
             LEFT JOIN contacts fc ON fc.company_id = f.company_id AND fc.id = f.contact_id
             LEFT JOIN contacts c ON c.company_id = fc.company_id AND c.id = coalesce(fc.merged_into, fc.id)
             LEFT JOIN projects fp ON fp.company_id = f.company_id AND fp.id = f.project_id
             LEFT JOIN projects p ON p.company_id = fp.company_id AND p.id = coalesce(fp.merged_into, fp.id)
             JOIN users r ON r.id = f.recorded_by
             CROSS JOIN LATERAL (
                 SELECT jsonb_agg(jsonb_build_object(
                            'document', d.id, 'title', d.title, 'number', v.number, 'page', s.page,
                            'official', st.state = 'official', 'version', v.id, 'changes', a.level_rank >= {contributes})
                            ORDER BY st.state = 'official' DESC, lower(d.title), d.id, v.number DESC, s.page) AS sources,
                        max(a.level_rank) AS level_rank, bool_or(st.state = 'official') AS stands,
                        bool_or(d.id = {document}) AS here
                 FROM fact_sources s
                 JOIN versions v ON v.company_id = s.company_id AND v.id = s.version_id
                 JOIN version_states st ON st.company_id = v.company_id AND st.version_id = v.id
                 JOIN documents d ON d.company_id = v.company_id AND d.id = v.document_id
                 JOIN a ON a.folder_id = d.folder_id
                 WHERE s.company_id = f.company_id AND s.fact_id = f.id
                   AND d.trashed_at IS NULL AND st.trashed_at IS NULL
                   AND (st.state = 'official' OR a.level_rank >= {contributes})
                   AND (at.end_of_day IS NULL OR s.added_at < at.end_of_day)
             ) s
             WHERE s.sources IS NOT NULL AND f.emptied_at IS NULL AND ({document}::text IS NULL OR s.here)
               AND CASE WHEN at.end_of_day IS NULL THEN f.held_until IS NULL OR {closed}
                        ELSE f.recorded_at < at.end_of_day AND (f.held_until IS NULL OR f.held_until >= at.end_of_day) END
             ORDER BY lower(f.name), f.valid_from NULLS FIRST, f.recorded_at, f.id
             LIMIT {most}"
        )
        .select_as::<FactRow>()
        .await
    }

    /// Every Fact that was true on a day and that the person can read, for a
    /// search (W14.18, D-246): which of `words` it has, in what it says or in
    /// the name of what it is about, and what it means to `model`. The rule of
    /// who reads one is that of [`Self::facts`]; change both.
    pub(crate) async fn facts_to_search(
        &self,
        tx: &mut Transaction<'_>,
        words: &serde_json::Value,
        model: Option<&str>,
        within: fact_search::Within,
    ) -> laravel::Result<Vec<Sought>> {
        let user = self.user;
        let contributes = Level::Contribute.rank();
        let on = within.on;
        let (mut contact, mut project) = (None, None);
        if let Some((to, record)) = within.about {
            (contact, project) = to.either(merges::one_subject(tx, (to, record)).await?);
        }
        db::query!(
            tx,
            "WITH a AS MATERIALIZED (SELECT folder_id, level_rank FROM folder_access({user})),
             asked AS MATERIALIZED (
                 SELECT search_for_any(t.value) AS word, t.place::integer - 1 AS bit
                 FROM jsonb_array_elements({words}::jsonb) WITH ORDINALITY AS t (value, place)
             ),
             -- Those of the day first: most days have few of them all.
             held AS MATERIALIZED (
                 SELECT f.id
                 FROM facts f
                 WHERE f.held_until IS NULL AND f.emptied_at IS NULL
                   AND (f.valid_from IS NULL OR f.valid_from <= {on}) AND (f.valid_to IS NULL OR f.valid_to > {on})
                   AND ({contact}::text IS NULL OR f.contact_id = ANY (string_to_array({contact}, ',')))
                   AND ({project}::text IS NULL OR f.project_id = ANY (string_to_array({project}, ',')))
             ),
             -- Each by its own sources: OFFSET keeps PostgreSQL from reading
             -- every Document there is for it.
             seen AS MATERIALIZED (
                 SELECT f.id FROM held f
                 WHERE EXISTS (
                     SELECT FROM fact_sources s
                     JOIN versions v ON v.company_id = s.company_id AND v.id = s.version_id
                     JOIN version_states st ON st.company_id = v.company_id AND st.version_id = v.id
                     JOIN documents d ON d.company_id = v.company_id AND d.id = v.document_id
                     WHERE s.fact_id = f.id AND d.trashed_at IS NULL AND st.trashed_at IS NULL
                       AND (d.folder_id IN (SELECT folder_id FROM a WHERE level_rank >= {contributes})
                            OR st.state = 'official' AND d.folder_id IN (SELECT folder_id FROM a))
                     OFFSET 0)
             )
             SELECT f.id,
                    coalesce((SELECT bit_or(1 << k.bit) FROM asked k
                              WHERE f.words @@ k.word OR m.record_words @@ k.word), 0) AS has,
                    CASE WHEN m.model = {model} THEN m.numbers END AS numbers
             FROM seen
             JOIN facts f ON f.id = seen.id
             JOIN fact_meanings m ON m.company_id = f.company_id AND m.fact_id = f.id
             LEFT JOIN contacts c ON c.company_id = f.company_id AND c.id = f.contact_id
             LEFT JOIN projects p ON p.company_id = f.company_id AND p.id = f.project_id
             -- One merged into another goes on as that one (D-225).
             LEFT JOIN contacts ck ON ck.company_id = c.company_id AND ck.id = coalesce(c.merged_into, c.id)
             LEFT JOIN projects pk ON pk.company_id = p.company_id AND pk.id = coalesce(p.merged_into, p.id)
             -- A deleted Contact or Project is found nowhere either.
             WHERE coalesce(ck.deleted_at, pk.deleted_at) IS NULL"
        )
        .select_as::<Sought>()
        .await
    }

    /// At most 20 Documents the person can open, other than `document`,
    /// whose title or reference holds `text`: those that start with it first
    /// (W9.2, D-166).
    pub(crate) async fn to_relate(
        &self,
        tx: &mut Transaction<'_>,
        document: Ulid,
        text: &str,
    ) -> laravel::Result<Vec<FoundRow>> {
        let user = self.user;
        db::query!(
            tx,
            "SELECT d.id, d.title, t.name AS type_name, d.reference, d.document_date
             FROM documents d
             JOIN folder_access({user}) a ON a.folder_id = d.folder_id
             JOIN document_types t ON t.company_id = d.company_id AND t.id = d.document_type_id
             WHERE d.id <> {document} AND d.trashed_at IS NULL AND {text}::text <> ''
               AND (position(lower({text}::text) IN lower(d.title)) > 0
                    OR position(lower({text}::text) IN lower(coalesce(d.reference, ''))) > 0)
             ORDER BY NOT (starts_with(lower(d.title), lower({text}::text))
                           OR starts_with(lower(coalesce(d.reference, '')), lower({text}::text))),
                      lower(d.title), d.document_date DESC NULLS LAST, d.id
             LIMIT 20"
        )
        .select_as::<FoundRow>()
        .await
    }

    /// The same for a Document in Trash, for `src/trash.rs` alone: anywhere
    /// else it is a 404 (W2.10, D-155). One that is not in Trash is a 404
    /// here.
    ///
    /// # Errors
    ///
    /// Returns 404, 403 or the database's error.
    pub async fn trashed_document(
        &mut self,
        tx: &mut Transaction<'_>,
        document: Ulid,
        needs: Level,
    ) -> laravel::Result<Ulid> {
        self.document_where(tx, document, true, needs).await
    }

    async fn document_where(
        &mut self,
        tx: &mut Transaction<'_>,
        document: Ulid,
        in_trash: bool,
        needs: Level,
    ) -> laravel::Result<Ulid> {
        // Someone about to change it waits for a change under way, then sees
        // the Document as that one left it (D-176).
        if needs > Level::View {
            lock_document(tx, document).await?;
        }
        let folder: Option<Ulid> = db::query!(
            tx,
            "SELECT folder_id FROM documents
             WHERE id = {document} AND folder_id IS NOT NULL
               AND (trashed_at IS NOT NULL) = {in_trash}"
        )
        .scalar()
        .await?;
        let Some(folder) = folder else {
            laravel::abort!(404)
        };
        self.folder(tx, folder, needs).await?;
        Ok(folder)
    }

    /// Page `page` (from 1) of the Documents filed directly in `folder` that
    /// match, for someone who can View it (404 otherwise), each row with the
    /// total (W2.5, D-156). `document_list::page` prepares the filter, and
    /// `document_list::count` asks for one row, for its total alone.
    pub(crate) async fn documents(
        &mut self,
        tx: &mut Transaction<'_>,
        folder: Ulid,
        filter: &Filter,
        wanted: &Wanted,
        order: Order,
        (page, per_page): (i64, i64),
    ) -> laravel::Result<Vec<Listed>> {
        self.folder(tx, folder, Level::View).await?;
        let user = self.user;
        let (sort, descending) = (order.by.name(), order.descending);
        let (dated, expiring, happening) =
            (filter.document_date, filter.expiry_date, filter.event_date);
        let in_currency = filter.amount.as_ref().map(|range| range.currency.as_str());
        let least = filter.amount.as_ref().and_then(|range| range.from.as_ref());
        let most = filter.amount.as_ref().and_then(|range| range.to.as_ref());
        let (any_label, any_paper) = (
            filter.sensitivity.is_none(),
            filter.paper_original.is_none(),
        );
        let label = filter.sensitivity.and_then(Recorded::answer);
        let paper = filter.paper_original.and_then(Recorded::answer);
        let today = details::today()?;
        // The last day counted, for "expires in the next N days" (D-160).
        let soon = filter
            .expires_within
            .map(|days| today.checked_add(days.days()))
            .transpose()?;
        let skip = (page - 1) * per_page;
        let drafts_from = Level::Contribute.rank();
        db::query!(
            tx,
            // The person's level once, not once a Document (Q5, D-174).
            "WITH a AS MATERIALIZED (
                 SELECT folder_id, level_rank FROM folder_access({user}) WHERE folder_id = {folder}
             )
             SELECT d.id, d.title, t.id AS type_id, t.name AS type_name, d.reference, d.document_date,
                    round(d.amount, 2)::text AS amount, d.currency, d.expiry_date, d.event_date,
                    d.sensitivity, d.paper_original, coalesce(d.expiry_date < {today}, false) AS expired,
                    v.official IS NOT NULL AS official,
                    -- Only Contribute is told of a Draft (D-053, D-158).
                    CASE WHEN a.level_rank >= {drafts_from} AND v.draft > coalesce(v.official, 0)
                         THEN v.draft END AS waiting_draft,
                    count(*) OVER () AS total
             FROM documents d
             JOIN a ON a.folder_id = d.folder_id
             JOIN document_types t ON t.company_id = d.company_id AND t.id = d.document_type_id
             CROSS JOIN LATERAL (
                 SELECT CASE {sort}::text
                            WHEN 'title' THEN lower(d.title)
                            WHEN 'reference' THEN lower(d.reference)
                        END AS by_text,
                        CASE {sort}::text
                            WHEN 'document_date' THEN d.document_date
                            WHEN 'expiry_date' THEN d.expiry_date
                            WHEN 'event_date' THEN d.event_date
                        END AS by_date,
                        CASE WHEN {sort}::text = 'amount' THEN d.currency END AS by_currency,
                        CASE WHEN {sort}::text = 'amount' THEN d.amount END AS by_amount
             ) k
             CROSS JOIN LATERAL (
                 SELECT max(n.number) FILTER (WHERE s.state = 'official') AS official,
                        max(n.number) FILTER (WHERE s.state = 'draft') AS draft
                 FROM version_states s
                 JOIN versions n ON n.company_id = s.company_id AND n.id = s.version_id
                 WHERE s.company_id = d.company_id AND s.document_id = d.id AND s.trashed_at IS NULL
             ) v
             WHERE d.folder_id = {folder} AND d.trashed_at IS NULL
               AND ({filter.document_type}::text IS NULL OR d.document_type_id = {filter.document_type})
               AND ({dated.from}::date IS NULL OR d.document_date >= {dated.from})
               AND ({dated.to}::date IS NULL OR d.document_date <= {dated.to})
               AND ({expiring.from}::date IS NULL OR d.expiry_date >= {expiring.from})
               AND ({expiring.to}::date IS NULL OR d.expiry_date <= {expiring.to})
               AND ({happening.from}::date IS NULL OR d.event_date >= {happening.from})
               AND ({happening.to}::date IS NULL OR d.event_date <= {happening.to})
               AND ({in_currency}::text IS NULL OR d.currency = {in_currency})
               AND ({least}::numeric IS NULL OR d.amount >= {least})
               AND ({most}::numeric IS NULL OR d.amount <= {most})
               AND ({any_label}::boolean OR d.sensitivity IS NOT DISTINCT FROM {label}::text)
               AND ({any_paper}::boolean OR d.paper_original IS NOT DISTINCT FROM {paper}::text)
               AND ({filter.expired}::boolean IS NULL
                    OR coalesce(d.expiry_date < {today}, false) = {filter.expired})
               AND ({soon}::date IS NULL OR d.expiry_date BETWEEN {today} AND {soon})
               -- Whether there is an Official Version, whatever the reason,
               -- as the row says it: nothing here tells of a Draft (D-158).
               AND ({filter.official}::boolean IS NULL
                    OR (v.official IS NOT NULL) = {filter.official})
               AND ({filter.reference}::text IS NULL
                    OR position(lower({filter.reference}::text) IN lower(d.reference)) > 0)
               AND ({wanted.text}::text IS NULL
                    OR lower(d.type_details ->> {wanted.field}::text) = lower({wanted.text}::text))
               AND ({wanted.currency}::text IS NULL
                    OR d.type_details -> {wanted.field}::text ->> 'currency' = {wanted.currency})
               AND (coalesce({wanted.least}::numeric, {wanted.most}::numeric) IS NULL
                    OR CASE jsonb_typeof(d.type_details -> {wanted.field}::text)
                           WHEN 'object' THEN d.type_details -> {wanted.field}::text ->> 'amount'
                           ELSE d.type_details ->> {wanted.field}::text
                       END::numeric BETWEEN coalesce({wanted.least}::numeric, '-Infinity')
                                        AND coalesce({wanted.most}::numeric, 'Infinity'))
               AND (coalesce({wanted.from}::date, {wanted.to}::date) IS NULL
                    OR (d.type_details ->> {wanted.field}::text)::date
                       BETWEEN coalesce({wanted.from}::date, '-infinity')
                           AND coalesce({wanted.to}::date, 'infinity'))
             ORDER BY k.by_currency <> 'PHP', k.by_currency,
                      CASE WHEN NOT {descending} THEN k.by_amount END,
                      CASE WHEN {descending} THEN k.by_amount END DESC NULLS LAST,
                      CASE WHEN NOT {descending} THEN k.by_date END,
                      CASE WHEN {descending} THEN k.by_date END DESC NULLS LAST,
                      CASE WHEN NOT {descending} THEN k.by_text END,
                      CASE WHEN {descending} THEN k.by_text END DESC NULLS LAST,
                      lower(d.title), d.id
             LIMIT {per_page} OFFSET {skip}"
        )
        .select_as::<Listed>()
        .await
    }
}

/// Whose Facts are asked for.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Whose<'a> {
    Record(To, Ulid),
    /// Those a Version of this Document says.
    Document(Ulid),
    /// Those with these words, or about one of these Contacts (W11.4).
    Naming(&'a str, &'a str),
    /// Those with these keys, with commas between.
    These(&'a str),
}

/// A Fact that a search of Facts looks at ([`Gate::facts_to_search`]).
#[derive(Clone, Debug, db::FromRow)]
pub(crate) struct Sought {
    pub id: Ulid,
    /// A bit for each word of the question it has.
    pub has: i32,
    /// What it means to the model that was asked, once it was read by that.
    pub numbers: Option<Vec<u8>>,
}

impl Sought {
    /// Whether it has the word of the question at this place.
    pub(crate) const fn has(&self, word: usize) -> bool {
        self.has >> word & 1 == 1
    }
}

/// A Fact as the database gives it ([`Gate::facts`]).
#[derive(Debug, db::FromRow)]
pub(crate) struct FactRow {
    pub id: Ulid,
    pub to: String,
    /// The one it was recorded of, which may be merged into the other.
    pub own_id: Ulid,
    pub record_id: Ulid,
    pub record: String,
    pub record_deleted: bool,
    pub name: String,
    pub kind: String,
    pub value: String,
    pub currency: Option<String>,
    pub unit: Option<String>,
    pub valid_from: Option<Date>,
    pub valid_until: Option<Date>,
    pub beside_others: bool,
    pub recorded_by: String,
    pub recorded_at: String,
    pub held_until: Option<String>,
    pub closed_as: Option<String>,
    pub sources: String,
    pub level_rank: i16,
    pub stands: bool,
}

/// How many Documents of a type are linked to a Contact or Project, for one
/// person, as [`Gate::linked_types`] gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct LinkedType {
    pub id: Ulid,
    pub name: String,
    pub documents: i64,
    /// Of a type on its checklist (W10.3): whether an Official one has not
    /// expired. None when there is no Official one, or it is not asked.
    #[serde(skip)]
    pub standing: Option<bool>,
}

/// A Document linked to a Contact or Project, as [`Gate::linked`] gives it.
#[derive(db::FromRow)]
pub(crate) struct LinkedRow {
    pub id: Ulid,
    pub title: String,
    pub type_name: String,
    /// How it belongs: each of its Links' types, in one line.
    pub link_types: String,
    pub folder_id: Ulid,
    pub reference: Option<String>,
    pub document_date: Option<Date>,
    /// Where it stands in time: the document date or the day it was filed.
    pub day: Date,
    pub expired: bool,
    pub official: bool,
    pub waiting_draft: Option<i32>,
}

/// A template, as [`Gate::templates`] gives it.
#[derive(db::FromRow)]
pub(crate) struct TemplateRow {
    pub id: Ulid,
    pub title: String,
    pub folder_id: Ulid,
    pub number: i32,
    pub version_id: Ulid,
}

/// A Document related to another, and how, as [`Gate::related`] gives it.
#[derive(db::FromRow)]
pub(crate) struct RelatedRow {
    pub relation_id: Ulid,
    pub kind: String,
    /// The relation reads from the Document asked about.
    pub from_here: bool,
    /// The person's level on this Document's Folder.
    pub level_rank: i16,
    pub id: Ulid,
    pub title: String,
    pub type_name: String,
    pub reference: Option<String>,
    pub document_date: Option<Date>,
}

impl RelatedRow {
    /// The Document asked about amends this one.
    pub(crate) fn is_amended(&self) -> bool {
        self.from_here && self.kind == Relation::Amends.name()
    }
}

/// A Document to choose, as [`Gate::to_relate`] gives it.
#[derive(db::FromRow)]
pub(crate) struct FoundRow {
    pub id: Ulid,
    pub title: String,
    pub type_name: String,
    pub reference: Option<String>,
    pub document_date: Option<Date>,
}

/// A filed Document's details as stored (W2.5). Check the person's level on
/// its Folder with [`Gate::document`] first.
#[derive(db::FromRow)]
pub(crate) struct DetailsRow {
    pub title: String,
    pub document_type_id: Ulid,
    pub reference: Option<String>,
    pub document_date: Option<Date>,
    /// An exact decimal with two places, as text.
    pub amount: Option<String>,
    pub currency: Option<String>,
    pub expiry_date: Option<Date>,
    pub event_date: Option<Date>,
    pub review_date: Option<Date>,
    pub paper_original: Option<PaperOriginal>,
    pub paper_location: Option<String>,
    pub paper_keeper: Option<String>,
    pub sensitivity: Option<Sensitivity>,
    #[db(json)]
    pub type_details: Map<String, Value>,
    pub details_revision: i32,
}

pub(crate) async fn details(
    tx: &mut Transaction<'_>,
    document: Ulid,
) -> laravel::Result<Option<DetailsRow>> {
    Ok(db::query!(
        tx,
        "SELECT title, document_type_id, reference, document_date, round(amount, 2)::text AS amount,
                currency, expiry_date, event_date, review_date, paper_original, paper_location, paper_keeper,
                sensitivity, type_details, details_revision
         FROM documents
         WHERE id = {document} AND folder_id IS NOT NULL AND trashed_at IS NULL"
    )
    .select_as::<DetailsRow>()
    .await?
    .pop())
}

/// For each legal hold that lasts, how many of the Documents on it `user` can
/// open (W11.2, D-235). What is on it besides is said by no number.
pub(crate) async fn on_holds(
    tx: &mut Transaction<'_>,
    user: i64,
) -> laravel::Result<HashMap<Ulid, i64>> {
    Ok(db::query!(
        tx,
        "WITH a AS MATERIALIZED (SELECT folder_id FROM folder_access({user})),
              d AS MATERIALIZED (
             SELECT h.hold_id, d.folder_id FROM held_documents h
             JOIN documents d ON d.company_id = h.company_id AND d.id = h.document_id
             WHERE d.trashed_at IS NULL
         )
         SELECT d.hold_id, count(*) FROM d JOIN a ON a.folder_id = d.folder_id GROUP BY d.hold_id"
    )
    .select_as::<(Ulid, i64)>()
    .await?
    .into_iter()
    .collect())
}

/// The titles of the Documents that were put on a legal hold themselves, for
/// `user`: only those they can open.
pub(crate) async fn titles_on_holds(
    tx: &mut Transaction<'_>,
    user: i64,
) -> laravel::Result<HashMap<Ulid, String>> {
    Ok(db::query!(
        tx,
        "SELECT d.id, d.title FROM documents d
         WHERE d.id IN (SELECT i.document_id FROM hold_items i WHERE i.document_id IS NOT NULL)
           AND d.trashed_at IS NULL AND d.folder_id IN (SELECT a.folder_id FROM folder_access({user}) a)"
    )
    .select_as::<(Ulid, String)>()
    .await?
    .into_iter()
    .collect())
}

/// Lock all of `documents`, always in the same order.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn lock_documents(
    tx: &mut Transaction<'_>,
    documents: &[Ulid],
) -> laravel::Result<()> {
    let ids = activity::listed(documents);
    db::query!(
        tx,
        "SELECT id FROM documents WHERE id = ANY (string_to_array({ids}, ','))
         ORDER BY id FOR UPDATE"
    )
    .select()
    .await?;
    Ok(())
}

/// Hold `document` until the transaction ends, so changes to it take turns.
pub(crate) async fn lock_document(tx: &mut Transaction<'_>, document: Ulid) -> laravel::Result<()> {
    db::query!(
        tx,
        "SELECT id FROM documents WHERE id = {document} FOR UPDATE"
    )
    .select()
    .await?;
    Ok(())
}

/// Keep `folder` from being deleted until the transaction ends, for something
/// about to be put in it (D-176). Check it afterwards: it may be gone already.
pub(crate) async fn keep_folder(tx: &mut Transaction<'_>, folder: Ulid) -> laravel::Result<()> {
    db::query!(
        tx,
        "SELECT id FROM folders WHERE id = {folder} FOR KEY SHARE"
    )
    .select()
    .await?;
    Ok(())
}

/// The files that wait for an admin's decision, for the admin `user`. One
/// meant for a Folder they cannot open is left out: its name would tell them
/// of something they may not know (D-152). Its sender knows, and any admin
/// who can open the Folder decides.
///
/// # Errors
///
/// Returns the query's error.
pub async fn held_uploads(tx: &mut Transaction<'_>, user: i64) -> laravel::Result<Vec<Held>> {
    db::query!(
        tx,
        "SELECT u.id, u.filename, u.size_bytes, usr.name AS uploader, u.held_for, u.sha256,
                to_char(u.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at
         FROM uploads u
         JOIN users usr ON usr.id = u.user_id
         LEFT JOIN documents d ON d.company_id = u.company_id AND d.id = u.for_document_id
         LEFT JOIN upload_attachments a ON a.company_id = u.company_id AND a.upload_id = u.id
         WHERE u.document_id IS NULL AND u.status = 'held'
           AND (u.user_id = {user}
                OR coalesce(d.folder_id, a.folder_id) IS NULL
                OR EXISTS (SELECT 1 FROM folder_access({user}) f
                           WHERE f.folder_id = coalesce(d.folder_id, a.folder_id)))
         ORDER BY u.created_at, u.id"
    )
    .select_as::<Held>()
    .await
}

/// A Document that holds the same file as another one (W3.8, D-194).
#[derive(Clone, Debug, db::FromRow)]
pub(crate) struct SameFile {
    sha256: String,
    pub id: Ulid,
    pub title: String,
    /// None in the Inbox.
    pub folder_id: Option<Ulid>,
    /// None in the Inbox.
    pub level_rank: Option<i16>,
    /// It, or the only Version of it with this file, is in Trash.
    pub in_trash: bool,
}

/// The Documents that hold the files of some others.
pub(crate) struct SameFiles {
    /// The file of each Document asked about.
    files: Vec<(Ulid, String)>,
    by_file: HashMap<String, Vec<SameFile>>,
}

impl SameFiles {
    /// Each Document asked about, with every one that holds its file, itself
    /// among them.
    pub fn each(&self) -> impl Iterator<Item = (Ulid, &[SameFile])> {
        self.files
            .iter()
            .filter_map(|(item, file)| Some((*item, self.by_file.get(file)?.as_slice())))
    }
}

#[derive(db::FromRow)]
struct FileOf {
    id: Ulid,
    sha256: String,
}

/// The Documents that hold the file of one of the Inbox's `items`, as far as
/// `user` may know of them: filed ones whose Version they can open, what is
/// in Trash in a Folder they manage, and their own Inbox. Any other is left
/// out inside the query, and nothing says so (D-056). A file that waits many
/// times is looked for once.
pub(crate) async fn same_file(
    tx: &mut Transaction<'_>,
    user: i64,
    items: &[Ulid],
) -> laravel::Result<SameFiles> {
    let items = items
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let files: Vec<(Ulid, String)> = db::query!(
        tx,
        "SELECT v.document_id AS id, o.sha256
         FROM versions v
         JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
         WHERE v.document_id = ANY (string_to_array({items}, ','))"
    )
    .select_as::<FileOf>()
    .await?
    .into_iter()
    .map(|row| (row.id, row.sha256))
    .collect();
    let looked_for = files
        .iter()
        .map(|(_, file)| file.as_str())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>()
        .join(",");
    let rows = db::query!(
        tx,
        "WITH a AS MATERIALIZED (
             SELECT folder_id, level_rank FROM folder_access({user})
         )
         SELECT DISTINCT ON (o.sha256, d.id) o.sha256, d.id, d.title, d.folder_id, a.level_rank,
                d.trashed_at IS NOT NULL OR s.trashed_at IS NOT NULL AS in_trash
         FROM original_files o
         JOIN versions v ON v.company_id = o.company_id AND v.id = o.version_id
         JOIN version_states s ON s.company_id = v.company_id AND s.version_id = v.id
         JOIN documents d ON d.company_id = v.company_id AND d.id = v.document_id
         LEFT JOIN a ON a.folder_id = d.folder_id
         WHERE o.sha256 = ANY (string_to_array({looked_for}, ','))
           AND CASE
               WHEN d.status = 'inbox' THEN d.created_by = {user} AND d.put_aside_at IS NULL
               WHEN d.trashed_at IS NOT NULL OR s.trashed_at IS NOT NULL THEN a.level_rank = 3
               ELSE a.level_rank >= 2 OR (a.level_rank = 1 AND s.state = 'official')
           END
         ORDER BY o.sha256, d.id, in_trash"
    )
    .select_as::<SameFile>()
    .await?;
    let mut by_file: HashMap<String, Vec<SameFile>> = HashMap::new();
    for row in rows {
        by_file.entry(row.sha256.clone()).or_default().push(row);
    }
    Ok(SameFiles { files, by_file })
}

/// Whether a filed Document that `user` can open holds the file of the Inbox
/// item `document` (W3.8). The scan worker asks, so it reads no title.
pub(crate) async fn knows_same_file(
    tx: &mut Transaction<'_>,
    user: i64,
    document: Ulid,
) -> laravel::Result<bool> {
    let knows: Option<bool> = db::query!(
        tx,
        "SELECT EXISTS (
             SELECT 1 FROM versions n
             JOIN original_files own ON own.company_id = n.company_id AND own.version_id = n.id
             JOIN original_files o ON o.sha256 = own.sha256
             JOIN versions v ON v.company_id = o.company_id AND v.id = o.version_id
             JOIN version_states s ON s.company_id = v.company_id AND s.version_id = v.id
             JOIN documents d ON d.company_id = v.company_id AND d.id = v.document_id
             JOIN folder_access({user}) a ON a.folder_id = d.folder_id
             WHERE n.document_id = {document} AND d.id <> {document}
               AND d.trashed_at IS NULL AND s.trashed_at IS NULL
               AND (a.level_rank >= 2 OR s.state = 'official'))"
    )
    .scalar()
    .await?;
    Ok(knows == Some(true))
}

/// Whether `document` waits in the Inbox of `user`: their own, or anyone's
/// for a `reviewer` (D-092).
pub(crate) async fn waits_in_inbox(
    tx: &mut Transaction<'_>,
    document: Ulid,
    user: i64,
    reviewer: bool,
) -> laravel::Result<bool> {
    let waits: Option<bool> = db::query!(
        tx,
        "SELECT EXISTS (SELECT 1 FROM documents
                        WHERE id = {document} AND status = 'inbox' AND put_aside_at IS NULL
                          AND (created_by = {user} OR {reviewer}))"
    )
    .scalar()
    .await?;
    Ok(waits == Some(true))
}

/// Whether `version` is a scan in the Inbox that may hold several papers: not
/// one that was split off already, whose pages someone chose.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn may_hold_several(
    tx: &mut Transaction<'_>,
    version: Ulid,
) -> laravel::Result<bool> {
    let may: Option<bool> = db::query!(
        tx,
        "SELECT EXISTS (
             SELECT FROM versions v
             JOIN documents d ON d.company_id = v.company_id AND d.id = v.document_id
             JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
             WHERE v.id = {version} AND d.status = 'inbox'
               AND o.media_type = 'application/pdf' AND o.digitally_signed = false AND o.unchecked IS NULL
               AND NOT EXISTS (SELECT FROM uploads u
                               JOIN scan_parts p ON p.company_id = u.company_id AND p.upload_id = u.id
                               WHERE u.company_id = d.company_id AND u.document_id = d.id))"
    )
    .scalar()
    .await?;
    Ok(may == Some(true))
}

/// A scan in the Inbox that someone splits (W14.4, D-249).
#[derive(db::FromRow)]
pub(crate) struct ScanToSplit {
    pub title: String,
    pub created_by: i64,
    pub sha256: String,
    pub channel: Option<String>,
    pub sent_from: Option<String>,
    /// How many pages it has, once they are counted.
    pub pages: Option<i32>,
    /// It is a PDF that can be split: a signed one would lose its signature,
    /// and one nobody could check has not shown its pages (D-159, D-193).
    pub fits: bool,
}

/// `document`, to split it; none when it does not wait in the Inbox of
/// `user`, as [`waits_in_inbox`] has it.
pub(crate) async fn scan_to_split(
    tx: &mut Transaction<'_>,
    document: Ulid,
    (user, reviewer): (i64, bool),
) -> laravel::Result<Option<ScanToSplit>> {
    if !waits_in_inbox(tx, document, user, reviewer).await? {
        return Ok(None);
    }
    db::query!(
        tx,
        "SELECT d.title, d.created_by, o.sha256, v.channel, v.sent_from, p.pages,
                o.media_type = 'application/pdf' AND o.digitally_signed IS FALSE AND o.unchecked IS NULL
                    AND file_is_sound(v.company_id, v.id) AND virus_in_file(v.company_id, v.id) IS NULL AS fits
         FROM documents d
         JOIN versions v ON v.company_id = d.company_id AND v.document_id = d.id AND v.number = 1
         JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
         LEFT JOIN previews p ON p.company_id = v.company_id AND p.version_id = v.id
         WHERE d.id = {document}"
    )
    .select_one_as::<ScanToSplit>()
    .await
}

/// The filed Documents that hold the file of `document`'s newest Version
/// too, the oldest of each Folder: those whose managers are told (D-056).
/// Nobody else may be: whoever filed it may not know of them.
pub(crate) async fn same_file_for_managers(
    tx: &mut Transaction<'_>,
    document: Ulid,
) -> laravel::Result<Vec<Ulid>> {
    db::query!(
        tx,
        "SELECT DISTINCT ON (d.folder_id) d.id
         FROM original_files o
         JOIN versions v ON v.company_id = o.company_id AND v.id = o.version_id
         JOIN version_states s ON s.company_id = v.company_id AND s.version_id = v.id
         JOIN documents d ON d.company_id = v.company_id AND d.id = v.document_id
         WHERE o.sha256 = (SELECT n.sha256 FROM versions nv
                           JOIN original_files n ON n.company_id = nv.company_id AND n.version_id = nv.id
                           WHERE nv.document_id = {document} ORDER BY nv.number DESC LIMIT 1)
           AND d.id <> {document} AND d.folder_id IS NOT NULL
           AND d.trashed_at IS NULL AND s.trashed_at IS NULL
         ORDER BY d.folder_id, d.id"
    )
    .select()
    .await?
    .iter()
    .map(|row| row.try_get("id"))
    .collect()
}

/// Why `user` can no longer add a Version to `document`, whose file has just
/// been checked (W2.13, D-158); none when they can. They could when the upload
/// started, so it says what changed since, but to someone who has lost the
/// Folder never that the Document is in Trash. Holds the Document until the
/// transaction ends.
pub(crate) async fn cannot_add_version(
    tx: &mut Transaction<'_>,
    user: i64,
    document: Ulid,
) -> laravel::Result<Option<&'static str>> {
    lock_document(tx, document).await?;
    let place: Option<Place> = db::query!(
        tx,
        "SELECT folder_id, trashed_at IS NOT NULL AS trashed
         FROM documents WHERE id = {document} AND folder_id IS NOT NULL"
    )
    .select_as::<Place>()
    .await?
    .pop();
    let Some(place) = place else {
        return Ok(Some(NO_LONGER_YOURS));
    };
    Ok(
        if level(tx, user, place.folder_id).await? < Some(Level::Contribute) {
            Some(NO_LONGER_YOURS)
        } else if place.trashed {
            Some("The Document is in Trash, so this Version was not added.")
        } else {
            None
        },
    )
}

const NO_LONGER_YOURS: &str = "You can no longer add Versions to this Document.";

/// Where a filed Document is.
#[derive(db::FromRow)]
struct Place {
    folder_id: Ulid,
    trashed: bool,
}

/// Run `callback` in `company`'s transaction with a [`Gate`] for `user`. A
/// refusal by the gate goes to the Security log after the rollback, so its
/// row is kept (W1.10, D-148).
///
/// # Errors
///
/// Returns the callback's error after rolling its writes back.
pub async fn within<T>(
    company: Ulid,
    user: i64,
    callback: impl AsyncFnOnce(&mut Transaction<'_>, &mut Gate) -> laravel::Result<T>,
) -> laravel::Result<T> {
    let mut gate = Gate {
        user,
        refused: None,
    };
    let result = tenancy::within(company, async |tx| callback(tx, &mut gate).await).await;
    if let Some(level) = gate.refused {
        security::record_or_report(Event::AccessRefused {
            user,
            company: Some(company),
            reason: Reason::FolderLevel(level),
        })
        .await;
    }
    result
}

/// `user`'s level on `folder` in the company of the open transaction, if
/// they can View it.
///
/// # Errors
///
/// Returns the database's error.
pub async fn level(
    tx: &mut Transaction<'_>,
    user: i64,
    folder: Ulid,
) -> laravel::Result<Option<Level>> {
    let rank: Option<i16> = db::query!(
        tx,
        "SELECT level_rank FROM folder_access({user}) WHERE folder_id = {folder}"
    )
    .scalar()
    .await?;
    rank.map(Level::from_rank).transpose()
}

/// Everyone who can file a Document in at least one Folder of the company of
/// the open transaction, by name: who can be asked for one (W10.3, D-231).
///
/// It is on the page of every Contact and Project, so it looks at each role
/// and each grant once, and does not work out every Folder of every person as
/// `folder_access()` would (Q5). `who_can_be_asked_is_whoever_can_file` in
/// `tests/requests.rs` holds the two together.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn people_who_file(
    tx: &mut Transaction<'_>,
) -> laravel::Result<Vec<comments::Person>> {
    let needs = Level::Contribute.rank();
    db::query!(
        tx,
        "WITH roles_that_file AS MATERIALIZED (
             SELECT DISTINCT p.role_id FROM folder_role_paths() p WHERE p.level_rank >= {needs}
         ), people_who_file AS MATERIALIZED (
             SELECT g.user_id FROM folder_grants g WHERE g.user_id IS NOT NULL AND g.level <> 'view'
         )
         SELECT u.id, u.name, CASE WHEN count(*) OVER (PARTITION BY lower(u.name)) > 1 THEN u.email END AS email
         FROM memberships m JOIN users u ON u.id = m.user_id
         WHERE m.deactivated_at IS NULL
           AND (m.role_id IN (SELECT role_id FROM roles_that_file) OR m.user_id IN (SELECT user_id FROM people_who_file))
         ORDER BY lower(u.name), u.id"
    )
    .select_as::<comments::Person>()
    .await
}

/// A Document that filled a request, for someone who can open it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Answered {
    pub id: Ulid,
    pub title: String,
}

/// Those of `documents` that `user` can open now.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn answers(
    tx: &mut Transaction<'_>,
    user: i64,
    documents: &[Ulid],
) -> laravel::Result<Vec<Answered>> {
    let documents = activity::listed(documents);
    db::query!(
        tx,
        "SELECT d.id, d.title FROM documents d
         JOIN folder_access({user}) a ON a.folder_id = d.folder_id
         WHERE d.id = ANY (string_to_array({documents}, ',')) AND d.trashed_at IS NULL"
    )
    .select_as::<Answered>()
    .await
}

/// The filed Documents `user` can open, counted by type (W10.7, D-232).
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn documents_by_type(
    tx: &mut Transaction<'_>,
    user: i64,
    today: Date,
) -> laravel::Result<Vec<reports::OfType>> {
    db::query!(
        tx,
        "WITH a AS MATERIALIZED (SELECT folder_id FROM folder_access({user}))
         SELECT t.id, t.name, t.retired_at IS NOT NULL AS retired, count(*) AS documents,
                count(*) FILTER (WHERE s.version_id IS NULL) AS no_official,
                count(*) FILTER (WHERE d.expiry_date < {today}) AS expired
         FROM documents d
         JOIN a ON a.folder_id = d.folder_id
         JOIN document_types t ON t.company_id = d.company_id AND t.id = d.document_type_id
         LEFT JOIN version_states s ON s.company_id = d.company_id AND s.document_id = d.id AND s.state = 'official'
         WHERE d.trashed_at IS NULL
         GROUP BY t.id, t.name, t.retired_at
         ORDER BY lower(t.name), t.id"
    )
    .select_as::<reports::OfType>()
    .await
}

/// Those that expire from the first to the last of these days, the nearest
/// to `today` first: `most` of them after the first `skip`.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn expiring(
    tx: &mut Transaction<'_>,
    user: i64,
    today: Date,
    (from, to): (Option<Date>, Option<Date>),
    (skip, most): (i64, i64),
) -> laravel::Result<Vec<reports::ExpiringRow>> {
    db::query!(
        tx,
        "WITH a AS MATERIALIZED (SELECT folder_id FROM folder_access({user}))
         SELECT d.id, d.title, t.name AS type_name, d.folder_id, d.reference, d.expiry_date,
                d.expiry_date - {today}::date AS days,
                EXISTS (SELECT 1 FROM version_states s
                        WHERE s.company_id = d.company_id AND s.document_id = d.id AND s.state = 'official') AS official,
                count(*) OVER () AS total
         FROM documents d
         JOIN a ON a.folder_id = d.folder_id
         JOIN document_types t ON t.company_id = d.company_id AND t.id = d.document_type_id
         WHERE d.trashed_at IS NULL
           AND d.expiry_date BETWEEN coalesce({from}::date, '-infinity') AND coalesce({to}::date, 'infinity')
         ORDER BY abs(d.expiry_date - {today}::date), lower(d.title), d.id
         LIMIT {most} OFFSET {skip}"
    )
    .select_as::<reports::ExpiringRow>()
    .await
}

/// The Documents that the admin `user` may dispose of on `today` (W11.3,
/// D-237): past their retention, in a Folder they manage, not in Trash and
/// not on legal hold, those over the longest first. All of `only`, or else
/// the first 100.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn may_be_disposed_of(
    tx: &mut Transaction<'_>,
    user: i64,
    today: Date,
    only: Option<&[Ulid]>,
) -> laravel::Result<Vec<disposals::Due>> {
    let (all, ids) = (only.is_none(), only.map(activity::listed));
    let (needs, most) = (Level::Manage.rank(), disposals::MOST);
    db::query!(
        tx,
        "WITH a AS MATERIALIZED (SELECT folder_id FROM folder_access({user}) WHERE level_rank >= {needs}),
              r AS MATERIALIZED (
             -- In two branches: one plan for both reads every Document.
             SELECT * FROM retention WHERE {all} AND kept_until < {today} AND NOT trashed
             UNION ALL
             SELECT * FROM retention
             WHERE NOT {all} AND document_id = ANY (string_to_array({ids}, ',')) AND kept_until < {today} AND NOT trashed
         ), due AS MATERIALIZED (
             SELECT r.* FROM r
             WHERE coalesce(r.folder_id IN (SELECT folder_id FROM a), false)
               AND NOT EXISTS (SELECT 1 FROM held_documents h WHERE h.document_id = r.document_id)
             ORDER BY r.kept_until, r.document_id
             LIMIT {most}
         )
         SELECT d.id, d.folder_id, d.title, t.name AS type_name, s.keep_years, s.keep_from, s.keep_source,
                s.counted_from, s.kept_until
         FROM due s
         JOIN documents d ON d.company_id = s.company_id AND d.id = s.document_id
         JOIN document_types t ON t.company_id = d.company_id AND t.id = d.document_type_id
         ORDER BY s.kept_until, s.document_id"
    )
    .select_as::<disposals::Due>()
    .await
}

/// The names of the admins other than `prepared_by` who manage every Folder
/// with something of `disposal` in it, so who can approve it (W11.3).
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn who_can_approve(
    tx: &mut Transaction<'_>,
    disposal: Ulid,
    prepared_by: i64,
) -> laravel::Result<Vec<String>> {
    let needs = Level::Manage.rank();
    let names = db::query!(
        tx,
        "WITH within AS MATERIALIZED (
             SELECT DISTINCT d.folder_id FROM disposal_items i
             JOIN documents d ON d.company_id = i.company_id AND d.id = i.document_id
             WHERE i.disposal_id = {disposal}
         )
         SELECT u.name FROM memberships m
         JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
         JOIN users u ON u.id = m.user_id
         WHERE m.deactivated_at IS NULL AND 'admin' = ANY (r.abilities) AND m.user_id <> {prepared_by}
           AND NOT EXISTS (
               SELECT folder_id FROM within
               EXCEPT SELECT a.folder_id FROM folder_access(m.user_id) a WHERE a.level_rank >= {needs})
         ORDER BY lower(u.name), u.id"
    )
    .select_as::<(String,)>()
    .await?;
    Ok(names.into_iter().map(|(name,)| name).collect())
}

/// The titles of those of `documents` that are there. Callers have asked who
/// may know of them.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn titles_of(
    tx: &mut Transaction<'_>,
    documents: &[Ulid],
) -> laravel::Result<Vec<(Ulid, String)>> {
    let ids = activity::listed(documents);
    db::query!(
        tx,
        "SELECT id, title FROM documents WHERE id = ANY (string_to_array({ids}, ',')) ORDER BY id"
    )
    .select_as::<(Ulid, String)>()
    .await
}

/// The filed Documents whose retention is over on `today`, or with `no_day`
/// those that lack the day it counts from, of the Folders `user` manages:
/// `most` of them after the first `skip`, those over the longest first
/// (W11.1, D-236). One of a Project that is still open lacks nothing.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn past_retention(
    tx: &mut Transaction<'_>,
    user: i64,
    (today, no_day): (Date, bool),
    skip: i64,
    most: i64,
) -> laravel::Result<Vec<retention::Row>> {
    let needs = Level::Manage.rank();
    db::query!(
        tx,
        "WITH a AS MATERIALIZED (SELECT folder_id FROM folder_access({user}) WHERE level_rank >= {needs}),
              r AS MATERIALIZED (
             SELECT * FROM retention
             WHERE CASE WHEN {no_day} THEN counted_from IS NULL AND NOT still_open ELSE kept_until < {today} END
         ), shown AS MATERIALIZED (
             -- coalesce() has the Folders looked up in a hash, however many
             -- there are of both; what is shown is read for one page alone.
             SELECT r.*, count(*) OVER () AS total FROM r
             WHERE NOT r.trashed AND coalesce(r.folder_id IN (SELECT folder_id FROM a), false)
             ORDER BY r.kept_until, r.document_id
             LIMIT {most} OFFSET {skip}
         )
         SELECT d.id, d.title, t.name AS type_name, d.folder_id, s.keep_years, s.keep_from, s.keep_source,
                s.counted_from, s.kept_until,
                CASE WHEN s.keep_until = s.kept_until THEN s.kept_longer_because END AS kept_longer_because,
                s.total
         FROM shown s
         JOIN documents d ON d.company_id = s.company_id AND d.id = s.document_id
         JOIN document_types t ON t.company_id = d.company_id AND t.id = d.document_type_id
         ORDER BY s.kept_until, s.document_id"
    )
    .select_as::<retention::Row>()
    .await
}

/// The Documents `user` can open that are kept longer for a reason with a
/// name by `naming` in it, `most` of them (W11.1, W11.4).
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn kept_longer_naming(
    tx: &mut Transaction<'_>,
    user: i64,
    naming: &str,
    most: i64,
) -> laravel::Result<Vec<retention::Naming>> {
    db::query!(
        tx,
        "-- The words once for each reason, and not for each name looked for.
         WITH w AS MATERIALIZED (
             SELECT company_id, document_id, reason, words_of(reason) AS words FROM kept_longer
         ), k AS MATERIALIZED (
             SELECT w.company_id, w.document_id, w.reason FROM w
             WHERE EXISTS (SELECT 1 FROM jsonb_array_elements_text({naming}::jsonb) AS n (word)
                           WHERE w.words @@ n.word::tsquery)
         )
         SELECT d.id AS document, d.title, k.reason FROM k
         JOIN documents d ON d.company_id = k.company_id AND d.id = k.document_id
         WHERE d.trashed_at IS NULL AND d.folder_id IN (SELECT a.folder_id FROM folder_access({user}) a)
         ORDER BY lower(d.title), d.id
         LIMIT {most}"
    )
    .select_as::<retention::Naming>()
    .await
}

/// The Version someone is to share (W12.1, D-248).
#[derive(db::FromRow)]
pub(crate) struct ToShare {
    pub version: Ulid,
    /// Nobody could check it for viruses.
    pub unchecked: bool,
}

/// Version `number` of `document` when it is the Official one, which alone
/// can be shared. Check first that the person may share the Document.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn to_share(
    tx: &mut Transaction<'_>,
    document: Ulid,
    number: i32,
) -> laravel::Result<Option<ToShare>> {
    db::query!(
        tx,
        "SELECT v.id AS version, o.unchecked IS NOT NULL AS unchecked
         FROM versions v
         JOIN version_states s ON s.company_id = v.company_id AND s.version_id = v.id
         JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
         WHERE v.document_id = {document} AND v.number = {number} AND s.state = 'official' AND s.trashed_at IS NULL"
    )
    .select_one_as::<ToShare>()
    .await
}

/// What whoever opens a share link is told of what it gives.
#[derive(db::FromRow)]
pub(crate) struct Shared {
    pub company: String,
    pub by: String,
    pub title: String,
    pub filename: String,
    pub size_bytes: i64,
    pub media_type: String,
    pub until: String,
}

/// What share link `link` gives, while it works.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn shared(
    tx: &mut Transaction<'_>,
    link: Ulid,
) -> laravel::Result<Option<Shared>> {
    db::query!(
        tx,
        "SELECT c.name AS company, u.name AS by, d.title, o.filename, o.size_bytes, o.media_type,
                to_char(k.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS until
         FROM share_links k
         JOIN companies c ON c.id = k.company_id
         JOIN users u ON u.id = k.user_id
         JOIN versions v ON v.company_id = k.company_id AND v.id = k.version_id
         JOIN documents d ON d.company_id = v.company_id AND d.id = v.document_id
         JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
         WHERE k.id = {link} AND share_link_state(k.id) = 'works'"
    )
    .select_one_as::<Shared>()
    .await
}

/// The share links for someone with a name by `naming`, of Documents `user`
/// manages (W12.1, W11.4): anyone else may not know of them.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn share_links_naming(
    tx: &mut Transaction<'_>,
    user: i64,
    naming: &str,
    most: i64,
) -> laravel::Result<Vec<sharing::Naming>> {
    let manage = Level::Manage.rank();
    db::query!(
        tx,
        "WITH w AS MATERIALIZED (
             SELECT k.company_id, k.version_id, k.for_whom FROM share_links k
             WHERE k.for_whom IS NOT NULL
               AND k.words @@ (SELECT string_agg('(' || n.word || ')', ' | ')::tsquery
                               FROM jsonb_array_elements_text({naming}::jsonb) AS n (word))
         )
         SELECT d.id AS document, d.title, w.for_whom FROM w
         JOIN versions v ON v.company_id = w.company_id AND v.id = w.version_id
         JOIN documents d ON d.company_id = v.company_id AND d.id = v.document_id
         WHERE d.folder_id IN (SELECT a.folder_id FROM folder_access({user}) a WHERE a.level_rank >= {manage})
         ORDER BY lower(d.title), d.id, w.for_whom
         LIMIT {most}"
    )
    .select_as::<sharing::Naming>()
    .await
}

/// How many files wait in the Inbox for `user` to file, or for anyone when
/// they review everyone's, by how long they have waited (W10.7, D-232).
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn inbox_ages(
    tx: &mut Transaction<'_>,
    (user, everyone): (i64, bool),
    today: Date,
) -> laravel::Result<reports::Ages> {
    db::query!(
        tx,
        "SELECT count(*) FILTER (WHERE w.days <= 0) AS today,
                count(*) FILTER (WHERE w.days BETWEEN 1 AND 7) AS week,
                count(*) FILTER (WHERE w.days BETWEEN 8 AND 30) AS month,
                count(*) FILTER (WHERE w.days > 30) AS longer
         FROM (SELECT {today}::date - (u.created_at AT TIME ZONE 'Asia/Manila')::date AS days
               FROM documents d
               JOIN uploads u ON u.company_id = d.company_id AND u.document_id = d.id
               WHERE d.status = 'inbox' AND d.put_aside_at IS NULL AND u.for_document_id IS NULL
                 AND (u.user_id = {user} OR {everyone})) w"
    )
    .select_as::<reports::Ages>()
    .await?
    .pop()
    .ok_or_else(|| laravel::Error::msg("counting gives one row"))
}

/// Those files, the oldest first: `most` of them after the first `skip`.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn waiting_in_inbox(
    tx: &mut Transaction<'_>,
    (user, everyone): (i64, bool),
    today: Date,
    (skip, most): (i64, i64),
) -> laravel::Result<Vec<reports::Waiting>> {
    db::query!(
        tx,
        "SELECT u.id, u.filename, s.name AS sender,
                to_char(u.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS sent_at,
                greatest({today}::date - (u.created_at AT TIME ZONE 'Asia/Manila')::date, 0) AS days,
                count(*) OVER () AS total
         FROM documents d
         JOIN uploads u ON u.company_id = d.company_id AND u.document_id = d.id
         JOIN users s ON s.id = u.user_id
         WHERE d.status = 'inbox' AND d.put_aside_at IS NULL AND u.for_document_id IS NULL
           AND (u.user_id = {user} OR {everyone})
         ORDER BY u.created_at, u.id
         LIMIT {most} OFFSET {skip}"
    )
    .select_as::<reports::Waiting>()
    .await
}

/// How many files wait in the Inbox to be filed, for `user` or, when they
/// review `everyone`'s, for anyone, up to 100: the number in the menu (D-111).
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn to_file(
    tx: &mut Transaction<'_>,
    (user, everyone): (i64, bool),
) -> laravel::Result<i64> {
    let waiting: Option<i64> = db::query!(
        tx,
        "SELECT count(*) FROM (
             SELECT FROM documents
             WHERE status = 'inbox' AND put_aside_at IS NULL AND (created_by = {user} OR {everyone})
             LIMIT 100) w"
    )
    .scalar()
    .await?;
    Ok(waiting.unwrap_or(0))
}

/// What was taken out of that Inbox and can still be put back, the latest
/// first: 100 of what is deleted in time, and 100 of the scans that are kept.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn put_aside(
    tx: &mut Transaction<'_>,
    (user, everyone): (i64, bool),
) -> laravel::Result<Vec<put_aside::Aside>> {
    db::query!(
        tx,
        "SELECT d.id, d.title AS filename, d.put_aside_for AS why, u.name AS by,
                CASE WHEN d.put_aside_for <> 'split'
                     THEN to_char((d.put_aside_at + interval '30 days') AT TIME ZONE 'Asia/Manila', 'YYYY-MM-DD')
                END AS until
         FROM (SELECT *, row_number() OVER (PARTITION BY put_aside_for = 'split' ORDER BY put_aside_at DESC, id) AS nth
               FROM documents
               WHERE status = 'inbox' AND put_aside_at IS NOT NULL AND (created_by = {user} OR {everyone})) d
         JOIN users u ON u.id = d.put_aside_by
         WHERE d.nth <= 100
         ORDER BY d.put_aside_at DESC, d.id"
    )
    .select_as::<put_aside::Aside>()
    .await
}

/// The Contacts and Projects whose checklist is not complete with what
/// `user` can open, by name, as each one's own page counts it
/// ([`Gate::linked_types`]): `most` of them after the first `skip`
/// (W10.7, D-232).
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn incomplete(
    tx: &mut Transaction<'_>,
    user: i64,
    today: Date,
    (skip, most): (i64, i64),
) -> laravel::Result<Vec<reports::MissingRow>> {
    db::query!(
        tx,
        "WITH a AS MATERIALIZED (SELECT folder_id FROM folder_access({user})),
         -- Each with the duplicates merged into it, whose Links and, when it
         -- has none of its own, whose checklist are its own (D-225).
         one AS MATERIALIZED (
             SELECT coalesce(merged_into, id) AS record, id FROM contacts WHERE deleted_at IS NULL OR merged_into IS NOT NULL
             UNION ALL
             SELECT coalesce(merged_into, id), id FROM projects WHERE deleted_at IS NULL OR merged_into IS NOT NULL
         ), had AS MATERIALIZED (
             SELECT DISTINCT ON (one.record) one.record, r.checklist_id
             FROM (SELECT contact_id AS id, checklist_id FROM record_checklists WHERE contact_id IS NOT NULL
                   UNION ALL
                   SELECT project_id, checklist_id FROM record_checklists WHERE project_id IS NOT NULL) r
             JOIN one ON one.id = r.id
             ORDER BY one.record, one.id <> one.record, one.id
         ), named AS MATERIALIZED (
             SELECT h.record, h.checklist_id, false AS project, c.name
             FROM had h JOIN contacts c ON c.id = h.record AND c.deleted_at IS NULL
             UNION ALL
             SELECT h.record, h.checklist_id, true, p.name
             FROM had h JOIN projects p ON p.id = h.record AND p.deleted_at IS NULL
         ), wanted AS MATERIALIZED (
             SELECT one.record, one.id FROM one WHERE one.record IN (SELECT record FROM named)
         -- Joined whole: one at a time costs more for half the Documents (Q5).
         ), official AS MATERIALIZED (
             SELECT document_id FROM version_states WHERE state = 'official'
         ), there AS MATERIALIZED (
             SELECT l.record, d.document_type_id, bool_or(d.expiry_date IS NULL OR d.expiry_date >= {today}) AS current
             -- A Contact's and a Project's apart: PostgreSQL cannot tell how
             -- many there are of coalesce(contact_id, project_id) (Q5).
             FROM (SELECT o.record, k.document_id FROM wanted o JOIN document_links k ON k.contact_id = o.id
                   UNION ALL
                   SELECT o.record, k.document_id FROM wanted o JOIN document_links k ON k.project_id = o.id) l
             JOIN documents d ON d.id = l.document_id AND d.trashed_at IS NULL
             JOIN a ON a.folder_id = d.folder_id
             JOIN official s ON s.document_id = d.id
             GROUP BY l.record, d.document_type_id
         )
         SELECT n.record, n.project, n.name, c.name AS checklist, count(*) AS types,
                coalesce(jsonb_agg(t.name ORDER BY lower(t.name)) FILTER (WHERE e.current IS NULL), '[]') AS missing,
                coalesce(jsonb_agg(t.name ORDER BY lower(t.name)) FILTER (WHERE NOT e.current), '[]') AS expired,
                count(*) OVER () AS total
         FROM named n
         JOIN checklists c ON c.id = n.checklist_id
         JOIN checklist_types i ON i.company_id = c.company_id AND i.checklist_id = c.id
         JOIN document_types t ON t.company_id = i.company_id AND t.id = i.document_type_id
         LEFT JOIN there e ON e.record = n.record AND e.document_type_id = t.id
         GROUP BY n.record, n.project, n.name, c.name
         HAVING count(*) FILTER (WHERE e.current IS NOT TRUE) > 0
         ORDER BY lower(n.name), n.record
         LIMIT {most} OFFSET {skip}"
    )
    .select_as::<reports::MissingRow>()
    .await
}

/// Whether `user` can file a Document in at least one Folder of the company
/// of the open transaction: who may add and change Contacts (W6.1, D-163).
///
/// # Errors
///
/// Returns the database's error.
pub async fn can_file_somewhere(tx: &mut Transaction<'_>, user: i64) -> laravel::Result<bool> {
    holds_somewhere(tx, user, Level::Contribute).await
}

/// Whether `user` holds `needs` on at least one Folder of the company of the
/// open transaction.
///
/// # Errors
///
/// Returns the database's error.
pub async fn holds_somewhere(
    tx: &mut Transaction<'_>,
    user: i64,
    needs: Level,
) -> laravel::Result<bool> {
    let needs = needs.rank();
    let can: Option<bool> = db::query!(
        tx,
        "SELECT EXISTS (SELECT 1 FROM folder_access({user}) WHERE level_rank >= {needs})"
    )
    .scalar()
    .await?;
    Ok(can.unwrap_or_default())
}

/// A Folder as one person sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Seen {
    pub id: Ulid,
    /// The Folder above, when the person can open it too; otherwise the
    /// Folder is shown at the top, and nothing hints at what is above it.
    pub parent_id: Option<Ulid>,
    pub name: String,
    /// The names from the top, as far up as the person can see, joined by
    /// " › ".
    pub path: String,
    pub restricted: bool,
    /// Whether the Folder has its own list of who may see it (a top-level
    /// or Restricted folder).
    pub own_list: bool,
    /// Whether it is Confidential, marked or inside a marked Folder (W2.8).
    pub confidential: bool,
    /// Whether it carries the Confidential mark itself.
    pub marked_confidential: bool,
    pub level: Level,
    /// Filed Documents in it.
    pub documents: i64,
}

#[derive(db::FromRow)]
struct SeenRow {
    id: Ulid,
    parent_id: Option<Ulid>,
    name: String,
    restricted: bool,
    own_list: bool,
    confidential: bool,
    marked_confidential: bool,
    level_rank: i16,
    documents: i64,
}

/// Where the file of a template is kept.
#[derive(db::FromRow)]
pub(crate) struct TemplateFile {
    pub storage_key: String,
    pub sha256: String,
    pub size_bytes: i64,
}

/// The file of Version `number` of `document`, for the worker to fill for
/// `user` (W14.10): none when they can no longer open it, or when it is in
/// Trash or not to be used.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn template(
    tx: &mut Transaction<'_>,
    user: i64,
    document: Ulid,
    number: i32,
) -> laravel::Result<Option<TemplateFile>> {
    db::query!(
        tx,
        "SELECT o.storage_key, o.sha256, o.size_bytes
         FROM versions v
         JOIN version_states s ON s.company_id = v.company_id AND s.version_id = v.id
         JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
         JOIN documents d ON d.company_id = v.company_id AND d.id = v.document_id
         JOIN folder_access({user}) a ON a.folder_id = d.folder_id
         WHERE v.document_id = {document} AND v.number = {number}
           AND d.trashed_at IS NULL AND s.trashed_at IS NULL
           AND o.unchecked IS NULL AND file_is_sound(v.company_id, v.id)
           AND virus_in_file(v.company_id, v.id) IS NULL"
    )
    .select_one_as::<TemplateFile>()
    .await
}

/// Who took part in a Document, given by itself or by a Version of it: whoever
/// sent it or a Version of it, or filed it, and still works in the company
/// (W10.5). Each with the Document; `but` is left out. It says nothing of
/// what they may open now.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn took_part(
    tx: &mut Transaction<'_>,
    document: Option<Ulid>,
    version: Option<Ulid>,
    but: Option<i64>,
) -> laravel::Result<Vec<(Ulid, i64)>> {
    let rows = db::query!(
        tx,
        "WITH d AS (
             SELECT id, created_by, filed_by FROM documents
             WHERE id = coalesce({document}, (SELECT document_id FROM versions WHERE id = {version}))
         ), who AS (
             SELECT id, created_by AS person FROM d
             UNION SELECT id, filed_by FROM d
             UNION SELECT d.id, v.created_by FROM d JOIN versions v ON v.document_id = d.id
         )
         SELECT who.id, who.person FROM who
         JOIN memberships m ON m.user_id = who.person AND m.deactivated_at IS NULL
         WHERE who.person IS DISTINCT FROM {but}
         ORDER BY who.person"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| Ok((row.try_get("id")?, row.try_get("person")?)))
        .collect()
}

/// The Documents the company of the open transaction is to be reminded of on
/// `today` (W10.2, D-229), whoever may open them: of an expiry date the
/// nearest of the days its type says, once it came, and of a review date the
/// day itself. What was reminded of already is left out, and so is a day more
/// than a week past. At most `most` of them.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn reminders_due(
    tx: &mut Transaction<'_>,
    today: Date,
    most: usize,
) -> laravel::Result<Vec<Due>> {
    let most = i64::try_from(most).unwrap_or(i64::MAX);
    db::query!(
        tx,
        "SELECT c.document, c.kind, c.day, c.days_before
         FROM (
             SELECT d.id AS document, 'expiry' AS kind, d.expiry_date AS day,
                    (SELECT min(before) FROM unnest(t.remind_days) before WHERE d.expiry_date - before <= {today}) AS days_before
             FROM documents d
             JOIN document_types t ON t.company_id = d.company_id AND t.id = d.document_type_id
             WHERE d.status = 'filed' AND d.trashed_at IS NULL AND d.expiry_date IS NOT NULL
             UNION ALL
             SELECT d.id, 'review', d.review_date, 0 FROM documents d
             WHERE d.status = 'filed' AND d.trashed_at IS NULL AND d.review_date <= {today}
         ) c
         LEFT JOIN reminders r ON r.document_id = c.document AND r.kind = c.kind
         WHERE c.days_before IS NOT NULL AND c.day >= {today}::date - 7
           AND (r.day IS DISTINCT FROM c.day OR r.days_before > c.days_before)
         ORDER BY c.document, c.kind LIMIT {most}"
    )
    .select_as::<Due>()
    .await
}

/// Who is reminded of `document`: whoever took part in it and can open it
/// now, or, when none of them can, whoever manages its Folder (D-229).
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn to_remind(
    tx: &mut Transaction<'_>,
    document: Ulid,
) -> laravel::Result<Vec<i64>> {
    let took_part: Vec<i64> = took_part(tx, Some(document), None, None)
        .await?
        .into_iter()
        .map(|(_, person)| person)
        .collect();
    let theirs = holding(tx, document, Some(&took_part), Level::View).await?;
    if !theirs.is_empty() {
        return Ok(theirs);
    }
    holding(tx, document, None, Level::Manage).await
}

/// Who holds `needs` on the Folder of `document`: of `among`, or of everyone
/// who works in the company.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn holding(
    tx: &mut Transaction<'_>,
    document: Ulid,
    among: Option<&[i64]>,
    needs: Level,
) -> laravel::Result<Vec<i64>> {
    let (among, needs) = (among.map(|people| json!(people)), needs.rank());
    let rows = db::query!(
        tx,
        "SELECT m.user_id FROM documents d
         CROSS JOIN memberships m
         JOIN LATERAL folder_access(m.user_id) a ON a.folder_id = d.folder_id
         WHERE d.id = {document} AND m.deactivated_at IS NULL AND a.level_rank >= {needs}
           AND ({among}::jsonb IS NULL OR m.user_id IN (SELECT p::bigint FROM jsonb_array_elements_text({among}::jsonb) p))
         ORDER BY m.user_id"
    )
    .select()
    .await?;
    rows.iter().map(|row| row.try_get("user_id")).collect()
}

/// The comments with a name by `naming` in them, or by someone who has it, of
/// the Documents `user` contributes to: up to `most`, the newest first
/// (W10.6, D-230).
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn comments_naming(
    tx: &mut Transaction<'_>,
    user: i64,
    naming: &str,
    most: usize,
) -> laravel::Result<Vec<comments::Naming>> {
    let (most, needs) = (i64::try_from(most)?, Level::Contribute.rank());
    db::query!(
        tx,
        "-- Once for each author, and not for each comment or name looked for.
         WITH authors AS MATERIALIZED (
             SELECT u.id, words_of(u.name) AS words FROM users u
             WHERE u.id IN (SELECT author_id FROM comments)
         ), named AS MATERIALIZED (
             SELECT u.id FROM authors u
             WHERE EXISTS (SELECT 1 FROM jsonb_array_elements_text({naming}::jsonb) AS n (word)
                           WHERE u.words @@ n.word::tsquery)
         ), looked_for AS MATERIALIZED (
             -- All of them as one, for a company has far more comments than names are looked for.
             SELECT string_agg('(' || n.word || ')', ' | ')::tsquery AS words
             FROM jsonb_array_elements_text({naming}::jsonb) AS n (word)
         ), found AS MATERIALIZED (
             -- Before the Documents, which there are far more of than are looked for.
             SELECT c.id, c.document_id, c.author_id, c.body, c.created_at FROM comments c
             WHERE c.deleted_at IS NULL
               AND (c.author_id IN (SELECT id FROM named)
                    OR c.words @@ (SELECT words FROM looked_for))
         )
         SELECT c.id, d.id AS document, d.title, u.name AS by, c.body AS says,
                to_char(c.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at
         FROM found c
         JOIN users u ON u.id = c.author_id
         CROSS JOIN LATERAL (
             SELECT d.id, d.title, d.folder_id FROM documents d
             WHERE d.id = c.document_id AND d.trashed_at IS NULL
             LIMIT 1
         ) d
         JOIN folder_access({user}) a ON a.folder_id = d.folder_id AND a.level_rank >= {needs}
         ORDER BY c.created_at DESC, c.id DESC
         LIMIT {most}"
    )
    .select_as::<comments::Naming>()
    .await
}

/// Who is told of the comment `comment` on `document`, and whether it
/// mentions them: those, and whoever took part in the Document or commented
/// on it before, of whoever can read it now; `but` is left out (W10.6, D-230).
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn to_tell_of_comment(
    tx: &mut Transaction<'_>,
    document: Ulid,
    comment: Ulid,
    but: Option<i64>,
) -> laravel::Result<Vec<(i64, bool)>> {
    let ids = |rows: Vec<(i64,)>| rows.into_iter().map(|(id,)| id).collect::<HashSet<i64>>();
    let mentioned = ids(db::query!(
        tx,
        "SELECT user_id FROM comment_mentions WHERE comment_id = {comment}"
    )
    .select_as::<(i64,)>()
    .await?);
    let mut people = ids(db::query!(
        tx,
        "SELECT DISTINCT author_id FROM comments
         WHERE document_id = {document} AND deleted_at IS NULL"
    )
    .select_as::<(i64,)>()
    .await?);
    people.extend(&mentioned);
    for (_, person) in took_part(tx, Some(document), None, None).await? {
        people.insert(person);
    }
    let people: Vec<i64> = people
        .into_iter()
        .filter(|person| Some(*person) != but)
        .collect();
    let can = holding(tx, document, Some(&people), Level::Contribute).await?;
    Ok(can
        .into_iter()
        .map(|person| (person, mentioned.contains(&person)))
        .collect())
}

#[derive(db::FromRow)]
struct NotificationRow {
    id: Ulid,
    kind: notifications::Kind,
    actor_id: Option<i64>,
    actor: Option<String>,
    document: Option<Ulid>,
    title: String,
    about: Option<String>,
    number: Option<i32>,
    day: Option<Date>,
    at: String,
    new: bool,
}

/// The newest `limit` notifications of `user` of what they can open now
/// (W10.5, D-228). Someone with View is told what their pages show: that a
/// Document was filed, of its dates, and of the Version that is Official now
/// (D-053). A reminder is of a day the Document still has (D-229).
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn notifications(
    tx: &mut Transaction<'_>,
    user: i64,
    which: Which,
    limit: i64,
) -> laravel::Result<Vec<Notification>> {
    let (unread, to_send) = (which != Which::All, which == Which::ToSend);
    let all_from = Level::Contribute.rank();
    let rows = db::query!(
        tx,
        "WITH a AS MATERIALIZED (SELECT folder_id, level_rank FROM folder_access({user})),
              turns AS MATERIALIZED (SELECT version_id FROM approvals_for({user}))
         SELECT n.id, n.kind, n.actor_id, u.name AS actor, d.id AS document,
                CASE WHEN n.request_id IS NULL THEN d.title ELSE coalesce(q.needed, t.name, '') END AS title,
                r.name AS about, v.number, n.day,
                to_char(n.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at,
                n.read_at IS NULL AS new
         FROM notifications n
         LEFT JOIN document_requests q ON q.company_id = n.company_id AND q.id = n.request_id
         LEFT JOIN document_types t ON t.company_id = q.company_id AND t.id = q.document_type_id
         LEFT JOIN LATERAL (
             SELECT c.name FROM contacts c WHERE c.company_id = q.company_id AND c.id = q.contact_id
             UNION ALL
             SELECT p.name FROM projects p WHERE p.company_id = q.company_id AND p.id = q.project_id
         ) r ON true
         LEFT JOIN (documents d JOIN a ON a.folder_id = d.folder_id)
                -- Never coalesce(): row-level security takes it for one that
                -- could leak, so no index finds the Document by it (Q5).
                ON d.company_id = n.company_id AND d.trashed_at IS NULL
               AND d.id = CASE WHEN n.document_id IS NULL THEN q.document_id ELSE n.document_id END
         LEFT JOIN versions v ON v.company_id = n.company_id AND v.id = n.version_id
         LEFT JOIN version_states s ON s.company_id = n.company_id AND s.version_id = n.version_id
         LEFT JOIN users u ON u.id = n.actor_id
         WHERE n.user_id = {user}
           AND (NOT {unread} OR n.read_at IS NULL)
           AND (NOT {to_send} OR n.emailed_at IS NULL)
           AND CASE
               -- That it was filled is told to whoever asked, and which
               -- Document it is only while they can open it (D-231).
               WHEN n.kind = 'request_filled' THEN q.state = 'filled'
               WHEN n.request_id IS NOT NULL THEN q.state = 'open' AND (n.day IS NULL OR n.day = q.due_on)
               ELSE d.id IS NOT NULL AND s.trashed_at IS NULL
                   AND (n.day IS NULL OR n.day = CASE n.kind WHEN 'expiry' THEN d.expiry_date ELSE d.review_date END)
                   -- Only while it is their turn (W10.1, D-233).
                   AND (n.kind <> 'approval_asked' OR n.version_id IN (SELECT version_id FROM turns))
                   AND (a.level_rank >= {all_from} OR n.kind IN ('filed', 'expiry', 'review')
                        OR (n.kind = 'version_official' AND s.state = 'official'))
               END
         ORDER BY n.created_at DESC, n.id DESC
         LIMIT {limit}"
    )
    .select_as::<NotificationRow>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| Notification {
            id: row.id,
            kind: row.kind,
            by: Who::new(row.actor_id, row.actor),
            document: row.document,
            title: row.title,
            about: row.about,
            number: row.number,
            day: row.day,
            at: row.at,
            new: row.new,
        })
        .collect())
}

/// What waits for a connection's software (W15.2, D-241).
#[derive(Clone, Debug, PartialEq, Eq, db::FromRow)]
pub(crate) struct Told {
    pub id: Ulid,
    pub kind: String,
    /// The Document, Contact or Project.
    pub subject: Ulid,
    pub number: Option<i32>,
    pub at: String,
    /// How often it was tried.
    pub tries: i32,
    /// Whether the connection's maker may know of it now.
    pub may: bool,
}

/// The oldest `limit` events that wait for `connection`, each with whether
/// whoever made it may know of it now; none while the connection does not
/// work. Someone with View is told what their pages show, which is neither a
/// Draft, nor that one was withdrawn, nor that something is in Trash (D-053,
/// D-158). That one was deleted for good is for whoever saw it in Trash.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn to_tell_software(
    tx: &mut Transaction<'_>,
    connection: Ulid,
    limit: i64,
) -> laravel::Result<Vec<Told>> {
    let maker: Option<i64> = db::query!(
        tx,
        "SELECT k.user_id FROM connections k
         JOIN companies c ON c.id = k.company_id
         JOIN memberships m ON m.company_id = k.company_id AND m.user_id = k.user_id
         JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
         WHERE k.id = {connection} AND k.ended_at IS NULL AND k.expires_at > now() AND 'read' = ANY (k.scopes)
           AND c.status = 'active' AND m.deactivated_at IS NULL AND 'connect' = ANY (r.abilities)"
    )
    .scalar()
    .await?;
    let Some(maker) = maker else {
        return Ok(Vec::new());
    };
    let (all_from, gone_from) = (Level::Contribute.rank(), Level::Manage.rank());
    db::query!(
        tx,
        "WITH a AS MATERIALIZED (SELECT folder_id, level_rank FROM folder_access({maker})),
              e AS MATERIALIZED (
             SELECT id, kind, subject_id, number, folder_id, created_at, tries FROM webhook_events
             WHERE connection_id = {connection} AND sent_at IS NULL AND gave_up_at IS NULL AND next_at <= now()
             ORDER BY id LIMIT {limit})
         SELECT e.id, e.kind, e.subject_id AS subject, e.number, e.tries,
                to_char(e.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at,
                CASE
                    WHEN e.kind LIKE 'contact.%' OR e.kind LIKE 'project.%' THEN true
                    WHEN e.kind = 'document.deleted' THEN
                        EXISTS (SELECT 1 FROM a WHERE a.folder_id = e.folder_id AND a.level_rank >= {gone_from})
                    ELSE EXISTS (
                        SELECT 1 FROM documents d JOIN a ON a.folder_id = d.folder_id
                        LEFT JOIN versions v ON v.company_id = d.company_id AND v.document_id = d.id AND v.number = e.number
                        LEFT JOIN version_states s ON s.company_id = v.company_id AND s.version_id = v.id
                        WHERE d.id = e.subject_id AND d.status = 'filed'
                          AND (d.trashed_at IS NOT NULL) = (e.kind = 'document.trashed')
                          AND (e.number IS NULL OR s.trashed_at IS NULL)
                          AND (a.level_rank >= {all_from}
                               OR e.kind IN ('document.filed', 'document.changed', 'document.moved')
                               OR (e.kind = 'version.official' AND s.state = 'official')))
                END AS may
         FROM e ORDER BY e.id"
    )
    .select_as::<Told>()
    .await
}

/// A Version that waits for someone to approve it (W10.1, D-233).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ToApprove {
    pub document: Ulid,
    pub title: String,
    pub number: i32,
    pub type_name: String,
    pub asked_by: Who,
    /// In UTC.
    pub asked_at: String,
    /// Which step it is, of so many.
    pub step: i32,
    pub steps: i32,
}

#[derive(db::FromRow)]
struct ToApproveRow {
    document: Ulid,
    title: String,
    number: i32,
    type_name: String,
    asked_by: i64,
    asker: Option<String>,
    asked_at: String,
    step: i32,
    steps: i32,
}

/// The Versions it is `user`'s turn to approve and that they can see, up to
/// `most`, the ones that wait longest first. A step gives nobody access, so
/// one they cannot see is left out here.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn to_approve(
    tx: &mut Transaction<'_>,
    user: i64,
    most: i64,
) -> laravel::Result<Vec<ToApprove>> {
    let needs = Level::Contribute.rank();
    let rows = db::query!(
        tx,
        "WITH t AS MATERIALIZED (SELECT approval_id, version_id, step FROM approvals_for({user})),
              a AS MATERIALIZED (SELECT folder_id FROM folder_access({user}) WHERE level_rank >= {needs})
         SELECT d.id AS document, d.title, v.number, y.name AS type_name, p.asked_by, u.name AS asker,
                to_char(p.asked_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS asked_at, t.step,
                (SELECT count(*)::integer FROM approval_steps s
                 WHERE s.company_id = p.company_id AND s.approval_id = p.id) AS steps
         FROM t
         JOIN approvals p ON p.id = t.approval_id
         JOIN document_types y ON y.company_id = p.company_id AND y.id = p.document_type_id
         JOIN versions v ON v.company_id = p.company_id AND v.id = p.version_id
         JOIN version_states s ON s.company_id = v.company_id AND s.version_id = v.id AND s.trashed_at IS NULL
         JOIN documents d ON d.company_id = v.company_id AND d.id = v.document_id AND d.trashed_at IS NULL
         JOIN a ON a.folder_id = d.folder_id
         LEFT JOIN users u ON u.id = p.asked_by
         ORDER BY p.asked_at, p.id
         LIMIT {most}"
    )
    .select_as::<ToApproveRow>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| ToApprove {
            document: row.document,
            title: row.title,
            number: row.number,
            type_name: row.type_name,
            asked_by: Who::new(Some(row.asked_by), row.asker),
            asked_at: row.asked_at,
            step: row.step,
            steps: row.steps,
        })
        .collect())
}

/// A Document with Facts that AI proposed, for someone who can record them
/// (W14.15, D-263).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct ToCheck {
    pub document: Ulid,
    pub title: String,
    pub type_name: String,
    /// How many.
    pub facts: i64,
}

/// The Documents `user` can record Facts on where some are proposed, up to
/// `most`, the ones that wait longest first.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn facts_to_check(
    tx: &mut Transaction<'_>,
    user: i64,
    most: i64,
) -> laravel::Result<Vec<ToCheck>> {
    let needs = Level::Contribute.rank();
    // Each Version and its Document are looked up once, by their keys: joined
    // plainly, PostgreSQL reads every Document of the company (Q5). A Document
    // has one Official Version at most.
    db::query!(
        tx,
        "WITH a AS MATERIALIZED (SELECT folder_id FROM folder_access({user}) WHERE level_rank >= {needs})
         SELECT d.id AS document, d.title, t.name AS type_name, p.facts
         FROM (SELECT company_id, version_id, count(*) AS facts, min(proposed_at) AS since
               FROM proposals_waiting GROUP BY company_id, version_id) p
         CROSS JOIN LATERAL (
             SELECT document_id FROM version_states
             WHERE company_id = p.company_id AND version_id = p.version_id
               AND state = 'official' AND trashed_at IS NULL LIMIT 1) s
         CROSS JOIN LATERAL (
             SELECT company_id, id, title, folder_id, document_type_id FROM documents
             WHERE company_id = p.company_id AND id = s.document_id AND trashed_at IS NULL LIMIT 1) d
         JOIN document_types t ON t.company_id = d.company_id AND t.id = d.document_type_id
         WHERE (d.folder_id IN (SELECT folder_id FROM a)) IS TRUE
         ORDER BY p.since, d.id
         LIMIT {most}"
    )
    .select_as::<ToCheck>()
    .await
}

/// The Document type of the filed Document `document`, for what is done in
/// nobody's sight: what a person is told of it goes through [`Gate::type_of`].
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn type_of(
    tx: &mut Transaction<'_>,
    document: Ulid,
) -> laravel::Result<Option<Ulid>> {
    db::query!(
        tx,
        "SELECT document_type_id FROM documents
         WHERE id = {document} AND folder_id IS NOT NULL AND trashed_at IS NULL"
    )
    .scalar()
    .await
}

/// The path of `folder` as the person of `seen` sees it; empty when they
/// cannot open it.
pub(crate) fn path_of(seen: &[Seen], folder: Ulid) -> String {
    seen.iter()
        .find(|one| one.id == folder)
        .map(|one| one.path.clone())
        .unwrap_or_default()
}

/// Every Folder `user` holds at least `at_least` on, in the company of the
/// open transaction, sorted by path.
///
/// # Errors
///
/// Returns the database's error.
pub async fn folders(
    tx: &mut Transaction<'_>,
    user: i64,
    at_least: Level,
) -> laravel::Result<Vec<Seen>> {
    let rows = db::query!(
        tx,
        "SELECT f.id, f.parent_id, f.name, f.restricted, f.acl_folder_id = f.id AS own_list,
                f.confidential, f.marked_confidential, a.level_rank,
                (SELECT count(*) FROM documents d
                 WHERE d.company_id = f.company_id AND d.folder_id = f.id
                   AND d.trashed_at IS NULL) AS documents
         FROM folders f
         JOIN folder_access({user}) a ON a.folder_id = f.id"
    )
    .select_as::<SeenRow>()
    .await?;

    let names: HashMap<Ulid, (Option<Ulid>, String)> = rows
        .iter()
        .map(|row| (row.id, (row.parent_id, row.name.clone())))
        .collect();
    let mut seen = Vec::new();
    for row in rows {
        let level = Level::from_rank(row.level_rank)?;
        if level < at_least {
            continue;
        }
        let parent_id = row.parent_id.filter(|parent| names.contains_key(parent));
        seen.push(Seen {
            id: row.id,
            parent_id,
            path: path(&names, row.id),
            name: row.name,
            restricted: row.restricted,
            own_list: row.own_list,
            confidential: row.confidential,
            marked_confidential: row.marked_confidential,
            level,
            documents: row.documents,
        });
    }
    seen.sort_by(|a, b| {
        a.path
            .to_lowercase()
            .cmp(&b.path.to_lowercase())
            .then(a.id.cmp(&b.id))
    });
    Ok(seen)
}

/// A Document in the client portal (W12.2, D-250): its Official Version, and
/// of the Document its title, type and date alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Outside {
    pub id: Ulid,
    pub title: String,
    pub type_name: Option<String>,
    pub document_date: Option<Date>,
}

/// The Documents of `folder` that have an Official Version, `most` from the
/// `from`th on, for someone outside who can open the Folder: none of another,
/// and how many there are. One without is not spoken of.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn outside_documents(
    tx: &mut Transaction<'_>,
    user: i64,
    folder: Ulid,
    (from, most): (i64, i64),
) -> laravel::Result<(Vec<Outside>, i64)> {
    // Looked for one Document at a time: PostgreSQL would otherwise go through
    // every Official Version of the company.
    let total: Option<i64> = db::query!(
        tx,
        "SELECT count(*) FROM documents d
         JOIN folder_access({user}) a ON a.folder_id = d.folder_id
         CROSS JOIN LATERAL (SELECT 1 FROM version_states s
                             WHERE s.company_id = d.company_id AND s.document_id = d.id
                               AND s.state = 'official' AND s.trashed_at IS NULL LIMIT 1) official
         WHERE d.folder_id = {folder} AND d.trashed_at IS NULL"
    )
    .scalar()
    .await?;
    let documents = db::query!(
        tx,
        "SELECT d.id, d.title, t.name AS type_name, d.document_date FROM documents d
         JOIN folder_access({user}) a ON a.folder_id = d.folder_id
         LEFT JOIN document_types t ON t.company_id = d.company_id AND t.id = d.document_type_id
         CROSS JOIN LATERAL (SELECT 1 FROM version_states s
                             WHERE s.company_id = d.company_id AND s.document_id = d.id
                               AND s.state = 'official' AND s.trashed_at IS NULL LIMIT 1) official
         WHERE d.folder_id = {folder} AND d.trashed_at IS NULL
         ORDER BY d.document_date DESC NULLS LAST, lower(d.title), d.id
         LIMIT {most} OFFSET {from}"
    )
    .select_as::<Outside>()
    .await?;
    Ok((documents, total.unwrap_or_default()))
}

/// One of them, with its file.
#[derive(Clone, Debug, db::FromRow)]
pub(crate) struct OutsideFile {
    pub title: String,
    pub type_name: Option<String>,
    pub document_date: Option<Date>,
    pub folder_id: Ulid,
    pub version_id: Ulid,
    pub number: i32,
    pub filename: String,
    pub media_type: String,
    pub size_bytes: i64,
    pub unchecked: Option<String>,
    /// They may download from the Folder.
    pub downloads: bool,
}

/// `document` for someone outside who can open its Folder; none without an
/// Official Version, as for one that is not there.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn outside_document(
    tx: &mut Transaction<'_>,
    user: i64,
    document: Ulid,
) -> laravel::Result<Option<OutsideFile>> {
    db::query!(
        tx,
        "SELECT d.title, t.name AS type_name, d.document_date, d.folder_id, v.id AS version_id, v.number,
                o.filename, o.media_type, o.size_bytes, o.unchecked,
                -- Nobody is given a file with a virus (D-257).
                w.downloads AND virus_in_file(v.company_id, v.id) IS NULL AS downloads
         FROM documents d
         JOIN folder_access({user}) a ON a.folder_id = d.folder_id
         JOIN folders f ON f.company_id = d.company_id AND f.id = d.folder_id
         JOIN outside_now({user}) n ON n.company_id = d.company_id
         JOIN outside_folders w ON w.company_id = d.company_id AND w.folder_id = f.acl_folder_id AND w.person_id = n.person_id
         JOIN version_states s ON s.company_id = d.company_id AND s.document_id = d.id AND s.state = 'official' AND s.trashed_at IS NULL
         JOIN versions v ON v.company_id = s.company_id AND v.id = s.version_id
         JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
         LEFT JOIN document_types t ON t.company_id = d.company_id AND t.id = d.document_type_id
         WHERE d.id = {document} AND d.trashed_at IS NULL"
    )
    .select_one_as::<OutsideFile>()
    .await
}

/// How someone gets into a Folder (W2.9, D-154).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Via {
    /// A grant of their own on the Folder's list.
    Person,
    /// Their role's grant on the Folder's list.
    Role,
    /// Their role has `admin`, which manages every Folder that is not
    /// Confidential.
    Admin,
    /// Someone of our staff, let in by an admin for some hours (W9.1).
    Support,
    /// Someone outside the company, whom it was opened to (W12.2).
    Outside,
}

impl Via {
    /// The name `folder_access_paths()` gives.
    fn from_name(name: &str) -> laravel::Result<Self> {
        match name {
            "person" => Ok(Self::Person),
            "role" => Ok(Self::Role),
            "admin" => Ok(Self::Admin),
            "support" => Ok(Self::Support),
            "outside" => Ok(Self::Outside),
            _ => Err(laravel::Error::msg(format!("unknown way in {name:?}"))),
        }
    }
}

/// One way into a Folder, and the level it gives.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Way {
    pub via: Via,
    /// The role it comes from; none for a grant of their own.
    pub role: Option<String>,
    pub level: Level,
}

/// A way into a Folder, naming the Folder whose list gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WayIn {
    #[serde(flatten)]
    pub way: Way,
    /// The path of the Folder whose list has the grant, as the person sees
    /// it; none for the admin role, which no list gives.
    pub list: Option<String>,
}

/// A role that gets into a Folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RoleIn {
    pub id: Ulid,
    pub name: String,
    pub level: Level,
    pub members: i64,
}

/// A person who can open a Folder, with every way they get in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PersonIn {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub level: Level,
    pub ways: Vec<Way>,
}

/// Everyone who can open a Folder: the roles that get in, then each person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Everyone {
    pub roles: Vec<RoleIn>,
    pub people: Vec<PersonIn>,
}

#[derive(db::FromRow)]
struct WayRow {
    via: String,
    role: Option<String>,
    list_id: Option<Ulid>,
    level_rank: i16,
}

#[derive(db::FromRow)]
struct NameRow {
    id: Ulid,
    parent_id: Option<Ulid>,
    name: String,
}

/// "Why can I open this?" (W2.9, D-154): every way `user` gets into
/// `folder`, highest level first, including those that give less than the
/// level they hold. Empty when they cannot open it. For a Document, ask about
/// the Folder [`Gate::document`] gives.
///
/// # Errors
///
/// Returns the database's error.
pub async fn why(tx: &mut Transaction<'_>, user: i64, folder: Ulid) -> laravel::Result<Vec<WayIn>> {
    let rows = db::query!(
        tx,
        "SELECT p.via, r.name AS role, p.list_id, p.level_rank
         FROM folder_access_paths({user}) p
         LEFT JOIN roles r ON r.id = p.role_id
         WHERE p.folder_id = {folder}"
    )
    .select_as::<WayRow>()
    .await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    // Only the Folders they can open, so a path never names one they cannot.
    let names: HashMap<Ulid, (Option<Ulid>, String)> = db::query!(
        tx,
        "SELECT f.id, f.parent_id, f.name FROM folders f
         JOIN folder_access({user}) a ON a.folder_id = f.id"
    )
    .select_as::<NameRow>()
    .await?
    .into_iter()
    .map(|row| (row.id, (row.parent_id, row.name)))
    .collect();
    let mut reasons = rows
        .into_iter()
        .map(|row| {
            Ok(WayIn {
                way: Way {
                    via: Via::from_name(&row.via)?,
                    role: row.role,
                    level: Level::from_rank(row.level_rank)?,
                },
                // No list of people gives our staff anything.
                list: row
                    .list_id
                    .filter(|_| row.via != "support")
                    .map(|list| path(&names, list)),
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;
    reasons.sort_by(|a, b| highest_first(&a.way, &b.way));
    Ok(reasons)
}

/// Ways in, highest level first; at one level, their own grant first.
fn highest_first(a: &Way, b: &Way) -> std::cmp::Ordering {
    b.level.cmp(&a.level).then(a.via.cmp(&b.via))
}

#[derive(db::FromRow)]
struct RoleInRow {
    id: Ulid,
    name: String,
    level_rank: i16,
    members: i64,
}

#[derive(db::FromRow)]
struct PersonWayRow {
    id: i64,
    name: String,
    email: String,
    via: String,
    role: Option<String>,
    level_rank: i16,
}

/// "Everyone who can open it" (W2.9, D-154): the roles that get into
/// `folder` and every person who can open it, by level and then name. Only
/// for someone who manages the Folder; the caller checks that first.
///
/// # Errors
///
/// Returns the database's error.
pub async fn everyone(tx: &mut Transaction<'_>, folder: Ulid) -> laravel::Result<Everyone> {
    let roles = db::query!(
        tx,
        "SELECT r.id, r.name, max(p.level_rank)::smallint AS level_rank,
                (SELECT count(*) FROM memberships m
                 WHERE m.company_id = r.company_id AND m.role_id = r.id
                   AND m.deactivated_at IS NULL) AS members
         FROM folder_role_paths() p
         JOIN roles r ON r.company_id = p.company_id AND r.id = p.role_id
         WHERE p.folder_id = {folder}
         GROUP BY r.company_id, r.id, r.name
         ORDER BY max(p.level_rank) DESC, lower(r.name), r.id"
    )
    .select_as::<RoleInRow>()
    .await?
    .into_iter()
    .map(|row| {
        Ok(RoleIn {
            id: row.id,
            name: row.name,
            level: Level::from_rank(row.level_rank)?,
            members: row.members,
        })
    })
    .collect::<laravel::Result<Vec<_>>>()?;

    let rows = db::query!(
        tx,
        "SELECT u.id, u.name, u.email, p.via, r.name AS role, p.level_rank
         FROM memberships m
         JOIN users u ON u.id = m.user_id
         CROSS JOIN LATERAL folder_access_paths(m.user_id) p
         LEFT JOIN roles r ON r.company_id = m.company_id AND r.id = p.role_id
         WHERE p.folder_id = {folder} AND m.deactivated_at IS NULL
         ORDER BY lower(u.name), u.id"
    )
    .select_as::<PersonWayRow>()
    .await?;
    let mut people: Vec<PersonIn> = Vec::new();
    for row in rows {
        let way = Way {
            via: Via::from_name(&row.via)?,
            role: row.role,
            level: Level::from_rank(row.level_rank)?,
        };
        match people.last_mut() {
            Some(person) if person.id == row.id => {
                person.level = person.level.max(way.level);
                person.ways.push(way);
            }
            _ => people.push(PersonIn {
                id: row.id,
                name: row.name,
                email: row.email,
                level: way.level,
                ways: vec![way],
            }),
        }
    }
    for person in &mut people {
        person.ways.sort_by(highest_first);
    }
    // A stable sort, so people at one level stay in order of their names.
    people.sort_by_key(|person| std::cmp::Reverse(person.level));
    Ok(Everyone { roles, people })
}

/// The names from the top down to `folder`, as far up as `names` (the
/// Folders the person can see) goes.
fn path(names: &HashMap<Ulid, (Option<Ulid>, String)>, folder: Ulid) -> String {
    // The database never lets a Folder be inside itself; `take` ends the
    // walk in any case.
    let mut parts: Vec<&str> = std::iter::successors(names.get(&folder), |(parent, _)| {
        parent.and_then(|id| names.get(&id))
    })
    .take(names.len())
    .map(|(_, name)| name.as_str())
    .collect();
    parts.reverse();
    parts.join(" › ")
}

/// Which of these Document types a Document, an open request or a checklist
/// uses: those stay when a pack is switched off (W13.1). Say how many at
/// most, and only once it is done: more would tell of Documents the reader
/// cannot open.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn types_in_use(
    tx: &mut Transaction<'_>,
    types: &[Ulid],
) -> laravel::Result<BTreeSet<Ulid>> {
    let types = crate::activity::listed(types);
    let used = db::query!(
        tx,
        "SELECT t.id FROM document_types t
         WHERE t.id = ANY (string_to_array({types}, ','))
           AND (EXISTS (SELECT 1 FROM documents d WHERE d.company_id = t.company_id AND d.document_type_id = t.id)
                OR EXISTS (SELECT 1 FROM document_requests q
                           WHERE q.company_id = t.company_id AND q.document_type_id = t.id AND q.state = 'open')
                OR EXISTS (SELECT 1 FROM checklist_types c
                           WHERE c.company_id = t.company_id AND c.document_type_id = t.id))"
    )
    .select()
    .await?
    .iter()
    .map(|one| one.try_get("id"))
    .collect::<Result<_, _>>()?;
    Ok(used)
}
