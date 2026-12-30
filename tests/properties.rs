//! Q4 (D-167): the rules the product depends on, each held against many
//! made-up cases and a simple model of it, not only the examples someone
//! thought of. `support::cases` says how to run more, or the same again.

mod support;

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use app::access::{self, Level};
use app::activity::{self, Event};
use app::facts::{self, Earlier};
use app::folders::{self, GranteeId};
use app::formats;
use app::links::To;
use app::search::Postgres;
use app::signatures::Finder;
use app::testing::{fixtures, look_alike, reentered};
use app::{abilities, chain, contact_import, contacts, imports, tenancy, tin, versions};
use futures_util::future::join_all;
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use proptest::collection::vec;
use proptest::prelude::{Just, Strategy, any, prop_oneof};
use proptest::sample::{Index, select};
use serde_json::json;
use support::cases::{ensure, hold, refused, undone};

// The access check (D-151, D-152).

/// Someone who tries to change who can open what, and what they try.
#[derive(Clone, Debug)]
struct Step {
    who: usize,
    folder: Index,
    change: Change,
}

#[derive(Clone, Debug)]
enum Change {
    Add { restricted: bool },
    Move { into: Option<Index> },
    Restrict(bool),
    Confidential(bool),
    Grant { to: Index, level: Level },
    Revoke { which: Index },
}

fn level() -> impl Strategy<Value = Level> {
    select(Level::ALL.to_vec())
}

fn step() -> impl Strategy<Value = Step> {
    let change = prop_oneof![
        3 => any::<bool>().prop_map(|restricted| Change::Add { restricted }),
        2 => proptest::option::of(any::<Index>()).prop_map(|into| Change::Move { into }),
        2 => any::<bool>().prop_map(Change::Restrict),
        4 => proptest::bool::weighted(0.8).prop_map(Change::Confidential),
        5 => (any::<Index>(), level()).prop_map(|(to, level)| Change::Grant { to, level }),
        1 => any::<Index>().prop_map(|which| Change::Revoke { which }),
    ];
    // Mostly the admin, whom fewer changes are refused.
    let who = select(vec![0, 0, 0, 0, 1, 2, 3]);
    (who, any::<Index>(), change).prop_map(|(who, folder, change)| Step {
        who,
        folder,
        change,
    })
}

/// What the tables say of one Folder, without anything the database works
/// out from it.
#[derive(db::FromRow)]
struct Plain {
    id: Ulid,
    parent_id: Option<Ulid>,
    restricted: bool,
    marked_confidential: bool,
}

#[derive(db::FromRow)]
struct PlainGrant {
    id: Ulid,
    folder_id: Ulid,
    role_id: Option<Ulid>,
    user_id: Option<i64>,
    level: String,
}

struct Member {
    id: i64,
    role: Ulid,
    admin: bool,
}

/// The rule in plain words: a Folder follows the list of the nearest one at
/// or above it that is at the top or Restricted; a person holds the highest
/// level that list gives them or their role; an admin manages all but what
/// is, or is inside, a Confidential one.
fn model(
    folders: &BTreeMap<Ulid, Plain>,
    grants: &[PlainGrant],
    member: &Member,
) -> BTreeMap<Ulid, Level> {
    let mut held = BTreeMap::new();
    for folder in folders.values() {
        let mut above = Vec::new();
        let mut at = Some(folder);
        while let Some(one) = at {
            above.push(one);
            at = one.parent_id.and_then(|parent| folders.get(&parent));
        }
        let list = above
            .iter()
            .find(|one| one.parent_id.is_none() || one.restricted)
            .expect("the top");
        let given = grants
            .iter()
            .filter(|grant| grant.folder_id == list.id)
            .filter(|grant| grant.user_id == Some(member.id) || grant.role_id == Some(member.role))
            .filter_map(|grant| Level::from_name(&grant.level));
        let as_admin = (member.admin && above.iter().all(|one| !one.marked_confidential))
            .then_some(Level::Manage);
        if let Some(level) = given.chain(as_admin).max() {
            held.insert(folder.id, level);
        }
    }
    held
}

async fn plain(company: Ulid) -> laravel::Result<(BTreeMap<Ulid, Plain>, Vec<PlainGrant>)> {
    let folders = db::query!(
        "SELECT id, parent_id, restricted, marked_confidential FROM folders
         WHERE company_id = {company}"
    )
    .select_as::<Plain>()
    .await?;
    let grants = db::query!(
        "SELECT id, folder_id, role_id, user_id, level FROM folder_grants
         WHERE company_id = {company} ORDER BY id"
    )
    .select_as::<PlainGrant>()
    .await?;
    Ok((folders.into_iter().map(|f| (f.id, f)).collect(), grants))
}

async fn take(company: Ulid, members: &[Member], step: &Step) -> laravel::Result<()> {
    let proof = reentered();
    let (tree, grants) = plain(company).await?;
    let ids: Vec<Ulid> = tree.keys().copied().collect();
    let member = &members[step.who];
    let (who, folder) = (member.id, ids[step.folder.index(ids.len())]);
    let held = abilities::of(company, who).await?;
    let done = match &step.change {
        Change::Add { restricted } => {
            // As many as fit a case; the app itself has no such limit.
            if ids.len() < 12 {
                let name = format!("Folder {}", ids.len());
                fixtures::folder(company, Some(folder), &name, *restricted).await?;
            }
            Ok(())
        }
        Change::Move { into } => {
            let into = into.map(|into| ids[into.index(ids.len())]);
            folders::move_folder(&proof, company, who, held, folder, into).await
        }
        Change::Restrict(on) => folders::set_restricted(&proof, company, who, folder, *on).await,
        Change::Confidential(on) => folders::set_confidential(&proof, company, who, folder, *on)
            .await
            .map(drop),
        Change::Grant { to, level } => {
            let to = to.index(members.len() * 2);
            let grantee = members.get(to).map_or_else(
                || GranteeId::Role(members[to - members.len()].role),
                |member| GranteeId::Person(member.id),
            );
            folders::set_grant(&proof, company, who, folder, grantee, *level).await
        }
        Change::Revoke { which } => {
            if grants.is_empty() {
                return Ok(());
            }
            let grant = &grants[which.index(grants.len())];
            folders::remove_grant(&proof, company, who, grant.folder_id, grant.id).await
        }
    };
    // Refused or done, the rule holds afterwards.
    refused(done).map(drop)
}

#[laravel::test]
async fn the_access_check_is_the_simple_rule(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    let mut members = Vec::new();
    for (name, role) in [
        ("Ana", "Admin"),
        ("Ben", "Staff"),
        ("Cora", "Staff"),
        ("Dan", "Viewer"),
    ] {
        let email = format!("{}@delacruz.test", name.to_lowercase());
        let user = fixtures::user(name, &email).await?;
        fixtures::member(a, user.id, role).await?;
        // Each works for B too, whose Folders are none of A's business.
        fixtures::member(pair.b.company, user.id, "Admin").await?;
        members.push((user.id, role));
    }
    let mut people = Vec::new();
    for (id, role) in members {
        let role_id: Option<Ulid> =
            db::query!("SELECT id FROM roles WHERE company_id = {a} AND name = {role}")
                .scalar()
                .await?;
        people.push(Member {
            id,
            role: role_id.expect("the role"),
            admin: role == "Admin",
        });
    }

    hold(100, vec(step(), 1..24), async |steps| {
        undone(async || {
            for step in steps {
                take(a, &people, step).await?;
            }
            let (tree, grants) = plain(a).await?;
            for member in &people {
                let expected = model(&tree, &grants, member);
                let (listed, ways) = tenancy::within(a, async |tx| {
                    let listed = access::folders(tx, member.id, Level::View).await?;
                    let mut ways = BTreeMap::new();
                    for id in tree.keys() {
                        let why = access::why(tx, member.id, *id).await?;
                        if let Some(first) = why.first() {
                            ways.insert(*id, first.way.level);
                        }
                    }
                    Ok((listed, ways))
                })
                .await?;
                let listed: BTreeMap<Ulid, Level> =
                    listed.into_iter().map(|f| (f.id, f.level)).collect();
                ensure(listed == expected, || {
                    format!("{} holds {listed:?}, not {expected:?}", member.id)
                })?;
                ensure(ways == expected, || {
                    format!("{} is told {ways:?}, not {expected:?}", member.id)
                })?;
            }
            for id in tree.keys() {
                let everyone =
                    tenancy::within(a, async |tx| access::everyone(tx, *id).await).await?;
                let told: BTreeMap<i64, Level> = everyone
                    .people
                    .into_iter()
                    .map(|p| (p.id, p.level))
                    .collect();
                for member in &people {
                    let expected = model(&tree, &grants, member).get(id).copied();
                    ensure(told.get(&member.id).copied() == expected, || {
                        format!(
                            "everyone on {id} has {told:?}; {} holds {expected:?}",
                            member.id
                        )
                    })?;
                }
            }
            Ok(())
        })
        .await
    })
    .await;
    Ok(())
}

// Version states (D-036, D-150, D-155).

#[derive(Clone, Copy, Debug)]
enum Move {
    Add,
    Official(Index),
    Withdraw(Index),
    Trash(Index),
    Restore(Index),
}

fn moves() -> impl Strategy<Value = Move> {
    prop_oneof![
        2 => Just(Move::Add),
        4 => any::<Index>().prop_map(Move::Official),
        2 => any::<Index>().prop_map(Move::Withdraw),
        2 => any::<Index>().prop_map(Move::Trash),
        1 => any::<Index>().prop_map(Move::Restore),
    ]
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Kept {
    state: &'static str,
    based_on: Option<i32>,
    trashed: bool,
}

/// Do `step` to the model, or say that it is refused.
fn predicted(kept: &mut Vec<Kept>, step: Move) -> bool {
    let len = kept.len();
    let outside = kept.iter().filter(|one| !one.trashed).count();
    let official = kept.iter().position(|one| one.state == "official");
    match step {
        Move::Add => {
            kept.push(Kept {
                state: "draft",
                based_on: official.map(|at| i32::try_from(at + 1).expect("a number")),
                trashed: false,
            });
        }
        Move::Official(at) => {
            let at = at.index(len);
            if kept[at].trashed || official == Some(at) {
                return false;
            }
            if let Some(before) = official {
                kept[before].state = "superseded";
            }
            kept[at].state = "official";
        }
        Move::Withdraw(at) => {
            let at = at.index(len);
            if official != Some(at) {
                return false;
            }
            kept[at].state = "withdrawn";
        }
        Move::Trash(at) => {
            let at = at.index(len);
            if kept[at].trashed || official == Some(at) || outside < 2 {
                return false;
            }
            kept[at].trashed = true;
        }
        Move::Restore(at) => {
            let at = at.index(len);
            if !kept[at].trashed {
                return false;
            }
            kept[at].trashed = false;
        }
    }
    true
}

#[derive(db::FromRow)]
struct VersionRow {
    id: Ulid,
    state: String,
    based_on: Option<i32>,
    trashed: bool,
}

async fn versions_of(document: Ulid) -> laravel::Result<Vec<VersionRow>> {
    db::query!(
        "SELECT v.id, s.state, v.based_on, s.trashed_at IS NOT NULL AS trashed
         FROM versions v JOIN version_states s ON s.version_id = v.id
         WHERE v.document_id = {document} ORDER BY v.number"
    )
    .select_as::<VersionRow>()
    .await
}

#[laravel::test]
async fn a_document_never_has_two_official_versions(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, maria) = (pair.a.company, pair.both.id);
    let deed = fixtures::document(a, "Deed", maria).await?;
    fixtures::file(a, deed, pair.a.folders[1]).await?;
    fixtures::version(a, deed, maria).await?;
    hold(80, vec(moves(), 1..16), async |steps| {
        undone(async || {
            let mut kept = Vec::new();
            predicted(&mut kept, Move::Add);
            for step in steps {
                let ids: Vec<Ulid> = versions_of(deed).await?.iter().map(|v| v.id).collect();
                let at = |index: &Index| ids[index.index(ids.len())];
                let done = match step {
                    Move::Add => fixtures::version(a, deed, maria).await,
                    Move::Official(i) => versions::mark_official(a, maria, at(i), None).await,
                    Move::Withdraw(i) => versions::withdraw(a, maria, at(i), "Wrong", None).await,
                    Move::Trash(i) => versions::trash(a, maria, at(i)).await,
                    Move::Restore(i) => versions::restore(a, maria, at(i)).await,
                };
                let was_refused = refused(done)?;
                let allowed = predicted(&mut kept, *step);
                ensure(was_refused != allowed, || {
                    format!("{step:?} was refused: {was_refused}, allowed: {allowed}")
                })?;
                let now = versions_of(deed).await?;
                let same = now.len() == kept.len()
                    && now.iter().zip(&kept).all(|(row, kept)| {
                        (row.state.as_str(), row.based_on, row.trashed)
                            == (kept.state, kept.based_on, kept.trashed)
                    });
                ensure(same, || format!("after {step:?}, not {kept:?}"))?;
                let official = now.iter().filter(|row| row.state == "official").count();
                ensure(official < 2, || format!("{official} are Official"))?;
            }
            Ok(())
        })
        .await
    })
    .await;
    Ok(())
}

// One value at a time (D-040, D-222).

/// The days a value is true, from and until, one day of each month:
/// few enough that they meet often.
type Days = (Option<i32>, Option<i32>);

/// What someone does to the Facts of one name about one Contact.
#[derive(Clone, Debug)]
enum Deed {
    Record(i32, Days, Option<Earlier>),
    Correct(Index, i32, Days),
    End(Index, i32),
    Retract(Index),
}

fn deed() -> impl Strategy<Value = Deed> {
    let days = || {
        let day = || proptest::option::weighted(0.7, 0..8_i32);
        (day(), day())
    };
    let earlier = proptest::option::weighted(
        0.7,
        select(vec![
            Earlier::Changed,
            Earlier::Changed,
            Earlier::Wrong,
            Earlier::Beside,
        ]),
    );
    prop_oneof![
        5 => (1..5_i32, days(), earlier).prop_map(|(value, days, earlier)| Deed::Record(value, days, earlier)),
        2 => (any::<Index>(), 1..5_i32, days()).prop_map(|(which, value, days)| Deed::Correct(which, value, days)),
        2 => (any::<Index>(), 0..8_i32).prop_map(|(which, day)| Deed::End(which, day)),
        1 => any::<Index>().prop_map(Deed::Retract),
    ]
}

fn on_day(day: i32) -> String {
    format!("2026-{:02}-05", day + 1)
}

fn rent(contact: Ulid, value: i32, (from, until): Days, earlier: Option<Earlier>) -> facts::Typed {
    facts::Typed {
        to: To::Contact,
        id: Some(contact.to_string()),
        name: Some("Monthly rent".to_owned()),
        kind: facts::Kind::Amount,
        value: Some(value.to_string()),
        currency: Some("PHP".to_owned()),
        unit: None,
        from: from.map(on_day),
        until: until.map(on_day),
        page: Some("1".to_owned()),
        earlier,
        proposal: None,
    }
}

#[derive(Clone, Debug, PartialEq, db::FromRow)]
struct FactKept {
    id: Ulid,
    /// Its words, its days and who recorded it.
    said: String,
    /// How it was closed; nothing while it is held.
    closed: Option<String>,
    beside: bool,
}

/// After anything anyone does, two values of one name are never both held for
/// a day unless someone said that both are true, and nothing recorded before
/// says anything else than it did (W14.12, W14.16).
#[laravel::test]
async fn one_value_is_held_for_a_day(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, maria) = (pair.a.company, pair.both.id);
    let lease = fixtures::document(a, "Lease", maria).await?;
    fixtures::file(a, lease, pair.a.folders[1]).await?;
    let version = fixtures::version(a, lease, maria).await?;
    fixtures::state(a, version, "official").await?;
    let ang = fixtures::contact(a, "Ang Realty", None, maria).await?;
    hold(80, vec(deed(), 1..14), async |deeds| {
        undone(async || {
            let mut before: Vec<FactKept> = Vec::new();
            for deed in deeds {
                let at = |index: &Index| {
                    (!before.is_empty()).then(|| before[index.index(before.len())].id)
                };
                let done = match deed {
                    Deed::Record(value, days, earlier) => {
                        facts::record(a, maria, lease, &rent(ang, *value, *days, *earlier))
                            .await
                            .map(|_| ())
                    }
                    Deed::Correct(which, value, days) => match at(which) {
                        Some(id) => {
                            facts::correct(a, maria, lease, id, &rent(ang, *value, *days, None))
                                .await
                        }
                        None => continue,
                    },
                    Deed::End(which, day) => match at(which) {
                        Some(id) => facts::end(a, maria, lease, id, Some(&on_day(*day))).await,
                        None => continue,
                    },
                    Deed::Retract(which) => match at(which) {
                        Some(id) => facts::retract(a, maria, lease, id).await,
                        None => continue,
                    },
                };
                let was_refused = refused(done)?;
                let now = db::query!(
                    "SELECT id, concat_ws(' ', name, amount_value, currency, valid_from, '>', valid_to, recorded_by) AS said,
                            closed_as || ' ' || closed_by || ' ' || coalesce(replaced_by, '') AS closed,
                            beside_others AS beside
                     FROM facts WHERE company_id = {a} ORDER BY id"
                )
                .select_as::<FactKept>()
                .await?;
                ensure(!was_refused || now == before, || {
                    format!("{deed:?} was refused and changed something: {now:?}")
                })?;
                let kept = before.iter().all(|was| {
                    now.iter().any(|is| {
                        is.id == was.id
                            && is.said == was.said
                            && (was.closed.is_none() || is.closed == was.closed)
                    })
                });
                ensure(kept, || format!("after {deed:?}, {before:?} became {now:?}"))?;
                let both: Option<i64> = db::query!(
                    "SELECT count(*) FROM facts f JOIN facts o ON o.company_id = f.company_id AND o.id > f.id
                     WHERE f.company_id = {a} AND NOT f.beside_others AND NOT o.beside_others
                       AND f.held_until IS NULL AND o.held_until IS NULL
                       AND coalesce(f.valid_from, '-infinity') < coalesce(o.valid_to, 'infinity')
                       AND coalesce(o.valid_from, '-infinity') < coalesce(f.valid_to, 'infinity')"
                )
                .scalar()
                .await?;
                ensure(both == Some(0), || {
                    format!("after {deed:?}, two are held for a day: {now:?}")
                })?;
                before = now;
            }
            // What the database looks at only at the end.
            db::query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
            db::query!("SET CONSTRAINTS ALL DEFERRED").statement().await?;
            Ok(())
        })
        .await
    })
    .await;
    Ok(())
}

// The Activity log's hash chain (D-161).

/// What someone with full access to the database does to a log, to its
/// entries at these places.
#[derive(Clone, Debug)]
enum Tamper {
    Change(Index, &'static str),
    Payload(Index),
    RemoveEntry(Index),
    RemoveBoth(Index),
    /// Remove one and close the gap in the numbers.
    CloseUp(Index),
    Swap(Index, Index),
}

fn tamper() -> impl Strategy<Value = Tamper> {
    let columns = vec![
        "actor_id = NULL",
        "action = 'folder.moved'",
        "subject_id = NULL",
        "occurred_at = occurred_at - interval '1 microsecond'",
    ];
    prop_oneof![
        (any::<Index>(), select(columns)).prop_map(|(at, column)| Tamper::Change(at, column)),
        any::<Index>().prop_map(Tamper::Payload),
        any::<Index>().prop_map(Tamper::RemoveEntry),
        any::<Index>().prop_map(Tamper::RemoveBoth),
        any::<Index>().prop_map(Tamper::CloseUp),
        (any::<Index>(), any::<Index>()).prop_map(|(a, b)| Tamper::Swap(a, b)),
    ]
}

/// The SQL that does it to a log of `count` entries, and the place where the
/// check must stop.
fn tampering(tamper: &Tamper, company: Ulid, count: usize) -> (String, usize) {
    let place = |index: &Index| index.index(count) + 1;
    // The newest entries cut off are what only the digest will show (W5.2).
    let inside = |index: &Index| index.index(count - 1) + 1;
    let of = format!("company_id = '{company}'");
    let entry =
        |at: usize| format!("(SELECT entry_id FROM activity_chain WHERE {of} AND position = {at})");
    match tamper {
        Tamper::Change(at, column) => {
            let at = place(at);
            let id = entry(at);
            (
                format!("UPDATE activity_log SET {column} WHERE {of} AND id = {id}"),
                at,
            )
        }
        Tamper::Payload(at) => {
            let at = place(at);
            let id = entry(at);
            let payload = "payload || '{\"new\": \"Forged\"}'::jsonb";
            (
                format!(
                    "UPDATE activity_payloads SET payload = {payload} WHERE {of} AND entry_id = {id}"
                ),
                at,
            )
        }
        Tamper::RemoveEntry(at) => {
            let at = place(at);
            (
                format!("DELETE FROM activity_log WHERE {of} AND id = {}", entry(at)),
                at,
            )
        }
        Tamper::RemoveBoth(at) | Tamper::CloseUp(at) => {
            let at = inside(at);
            let id = entry(at);
            let mut sql = format!(
                "DELETE FROM activity_log WHERE {of} AND id = {id};
                 DELETE FROM activity_chain WHERE {of} AND position = {at}"
            );
            if matches!(tamper, Tamper::CloseUp(_)) {
                sql.push_str(&format!(
                    "; UPDATE activity_chain SET position = position + 1000 WHERE {of} AND position > {at};
                     UPDATE activity_chain SET position = position - 1001 WHERE {of} AND position > 1000"
                ));
            }
            (sql, at)
        }
        Tamper::Swap(a, b) => {
            let a = place(a);
            let b = if a == place(b) {
                a % count + 1
            } else {
                place(b)
            };
            (
                format!(
                    "UPDATE activity_chain SET position = position + 1000 WHERE {of} AND position IN ({a}, {b});
                     UPDATE activity_chain SET position = {a} + {b} + 1000 - position WHERE {of} AND position > 1000"
                ),
                a.min(b),
            )
        }
    }
}

#[laravel::test]
async fn any_one_change_to_the_log_is_found(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, maria) = (pair.a.company, pair.both.id);
    let document = *pair.a.documents.last().expect("the Lease");
    let lists = [pair.a.folders[0], pair.a.folders[1]];
    // Someone with full access can take this away too.
    db::query!(
        "ALTER TABLE activity_chain DROP CONSTRAINT activity_chain_only_the_first_follows_nothing"
    )
    .statement()
    .await?;
    let written = vec((0_usize..4, "\\PC{1,12}"), 2..9);
    hold(120, (written, tamper()), async |(written, tamper)| {
        undone(async || {
            for (kind, new) in written {
                tenancy::within(a, async |tx| {
                    let event = match kind {
                        0 => Event::DocumentMoved {
                            document,
                            from: lists[0],
                            to: lists[1],
                        },
                        at => Event::FolderRenamed {
                            folder: lists[at % 2],
                            old: "Old",
                            new,
                        },
                    };
                    activity::record(tx, a, Some(maria), &event).await
                })
                .await?;
            }
            let count = written.len();
            let whole = chain::check(a, &BTreeSet::new()).await?;
            ensure(whole.broken.is_none() && whole.entries == i64::try_from(count)?, || {
                format!("untouched, {whole:?}")
            })?;
            let (sql, at) = tampering(tamper, a, count);
            db::transaction(async |tx| {
                tx.query(db::AssertSqlSafe(format!(
                    "SET LOCAL session_replication_role = replica; {sql}; SET LOCAL session_replication_role = origin"
                )))
                .unprepared()
                .await
                .map(drop)
            })
            .await?;
            let found = chain::check(a, &BTreeSet::new()).await?.broken.and_then(|broken| broken.position);
            ensure(found == Some(i64::try_from(at)?), || {
                format!("stopped at {found:?}, not {at}")
            })
        })
        .await
    })
    .await;
    Ok(())
}

// TINs (D-163).

/// The nine digits, the branch as its number, and one way to type them.
fn typed_tin() -> impl Strategy<Value = (String, Option<u32>, String)> {
    let branch = proptest::option::of((3_usize..=5).prop_flat_map(|width| {
        (0..10_u32.pow(u32::try_from(width).expect("small"))).prop_map(move |n| (n, width))
    }));
    let gaps = vec(select(vec!["", "-", " ", "–", " - ", "\u{a0}"]), 15);
    ("[0-9]{9}", branch, gaps).prop_map(|(taxpayer, branch, gaps)| {
        let digits = match branch {
            Some((number, width)) => format!("{taxpayer}{number:0width$}"),
            None => taxpayer.clone(),
        };
        let typed = digits
            .chars()
            .zip(&gaps)
            .fold(String::new(), |typed, (digit, gap)| {
                format!("{typed}{gap}{digit}")
            });
        (taxpayer, branch.map(|(number, _)| number), typed)
    })
}

#[laravel::test]
async fn one_tin_is_found_however_it_is_typed(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, maria) = (pair.a.company, pair.both.id);
    hold(300, typed_tin(), async |(taxpayer, branch, typed)| {
        let kept = match branch {
            Some(branch) => format!("{taxpayer}{branch:05}"),
            None => taxpayer.clone(),
        };
        let read = tin::digits(typed);
        ensure(read.as_ref() == Some(&kept), || {
            format!("{typed:?} is {read:?}, not {kept}")
        })?;
        let again = tin::digits(&tin::formatted(&kept));
        ensure(again.as_ref() == Some(&kept), || {
            format!("printed, it is {again:?}")
        })
    })
    .await;
    hold(25, typed_tin(), async |(taxpayer, branch, typed)| {
        undone(async || {
            let kept = branch.map_or_else(|| taxpayer.clone(), |b| format!("{taxpayer}{b:05}"));
            let id = fixtures::contact(a, "Reyes Trading", Some(&kept), maria).await?;
            let asked = contacts::Asked {
                q: Some(typed.trim().to_owned()),
                ..contacts::Asked::default()
            };
            let (found, _) =
                tenancy::within(a, async |tx| contacts::list(tx, &asked, true, 1).await).await?;
            ensure(found.iter().any(|contact| contact.id == id), || {
                format!("{typed:?} does not find {kept}")
            })
        })
        .await
    })
    .await;
    Ok(())
}

// Files people send.

#[laravel::test]
async fn a_text_file_is_one_wherever_its_start_is_cut(_app: Application) -> laravel::Result<()> {
    // Letters of one, two, three and four bytes, so the cut falls anywhere.
    let letters = vec(select(vec!["a", "ñ", "契", "🖊", " ", "\n"]), 1..12);
    hold(500, letters, async |letters| {
        let text = letters.concat().repeat(9_000);
        let size = i64::try_from(text.len())?;
        let judged = formats::judge(&mut Cursor::new(&text), "a.txt", size)?;
        let judged = judged.map(|format| format.media_type);
        ensure(judged == Ok("text/plain"), || format!("{judged:?}"))
    })
    .await;
    Ok(())
}

#[laravel::test]
async fn a_signature_is_found_however_it_is_written(_app: Application) -> laravel::Result<()> {
    let name = vec(0_u8..3, 9).prop_map(|ways| {
        let mut name = b"/".to_vec();
        for (letter, way) in b"ByteRange".iter().zip(ways) {
            match way {
                0 => name.push(*letter),
                1 => name.extend(format!("#{letter:02x}").bytes()),
                _ => name.extend(format!("#{letter:02X}").bytes()),
            }
        }
        name
    });
    // Around it, pieces that look like it.
    let around = || {
        vec(
            select(vec![
                "/",
                "#",
                "#4",
                "/Byte",
                "/ByteRang",
                "x",
                " ",
                "%",
                "\n",
            ]),
            0..12,
        )
        .prop_map(|parts| parts.concat().into_bytes())
    };
    let case = (around(), proptest::option::of(name), around(), 1_usize..9);
    hold(2_000, case, async |(before, name, after, cut)| {
        let mut file = before.clone();
        file.extend(name.iter().flatten());
        file.extend(after);
        let mut finder = Finder::default();
        for piece in file.chunks(*cut) {
            finder.read(piece);
        }
        ensure(finder.found() == name.is_some(), || {
            format!(
                "found: {} in {:?}",
                finder.found(),
                String::from_utf8_lossy(&file)
            )
        })
    })
    .await;
    Ok(())
}

/// One cell as a spreadsheet would write it.
fn quoted(cell: &str, always: bool) -> String {
    if always || cell.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", cell.replace('"', "\"\""))
    } else {
        cell.to_owned()
    }
}

#[laravel::test]
async fn an_import_reads_what_a_spreadsheet_wrote(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    let row = (
        "[A-Za-zñÑ\",'&.][A-Za-zñÑ\",'&. ]{0,30}[A-Za-zñ\",.]",
        "[A-Za-z0-9,#\"]{1,20}(\n[A-Za-z0-9,]{1,20})?",
        any::<bool>(),
        0_usize..3,
    );
    let case = (
        vec(row, 1..8),
        select(vec!["\n", "\r\n", "\r"]),
        any::<bool>(),
        any::<bool>(),
    );
    hold(60, case, async |(rows, end, bom, last)| {
        let mut file = if *bom {
            "\u{feff}".to_owned()
        } else {
            String::new()
        };
        file.push_str("Address,Name,Kind");
        let (mut wanted, mut number) = (BTreeSet::new(), 1);
        for (name, address, always, blanks) in rows {
            // Lines left empty are nobody, and keep their number.
            file.push_str(&end.repeat(*blanks + 1));
            number += blanks + 1;
            let line = [address, name, "Person"].map(|cell| quoted(cell, *always));
            file.push_str(&line.join(","));
            let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
            wanted.insert((number, name, address.clone()));
        }
        if *last {
            file.push_str(end);
        }
        let preview = contact_import::check(a, file.as_bytes()).await?;
        ensure(preview.problems.is_empty(), || {
            format!("{:?}", preview.problems)
        })?;
        ensure(preview.rows == rows.len(), || {
            format!("{} rows", preview.rows)
        })?;
        let read: BTreeSet<_> = preview
            .sample
            .into_iter()
            .map(|found| {
                (
                    found.row,
                    found.card.name,
                    found.card.address.unwrap_or_default(),
                )
            })
            .collect();
        ensure(read == wanted, || {
            format!("{read:?}, not {wanted:?}\n{file:?}")
        })
    })
    .await;
    Ok(())
}

/// Bytes that are nothing, or nearly something.
fn bytes() -> impl Strategy<Value = Vec<u8>> {
    let near = select(vec![
        "Name,Kind\n",
        "\"",
        ",",
        "\r",
        "\n",
        "Person",
        "\u{feff}",
        "TIN",
        "=1+1",
        "\0",
    ]);
    let piece = prop_oneof![
        near.prop_map(|text| text.as_bytes().to_vec()),
        vec(any::<u8>(), 0..8)
    ];
    // Half of them have headings and a Contact, so what follows is read.
    let start = select(vec!["", "Name,Kind,TIN,Address\nReyes,Person,,"]);
    (start, vec(piece, 0..12))
        .prop_map(|(start, pieces)| [start.as_bytes(), &pieces.concat()].concat())
}

// Search (W4.4 to W4.6, D-204).

/// What a page may say, and how someone may type it.
fn on_a_page() -> impl Strategy<Value = (String, String)> {
    let known = select(vec![
        ("Parañaque", "PARANAQUE"),
        ("Receipts", "receipt"),
        ("Pag-upa", "pag-upa"),
        ("₱1,080,000.50", "1080000"),
        ("SI-2026-00123", "si202600123"),
        ("SI-2026-00124", "SI 2026 00124"),
        ("123-456-789-000", "123456789000"),
        ("123456780000", "123-456-780"),
        ("000 101 528 000", "000101528000"),
        ("0012345", "12345"),
        ("OR", "\"OR\""),
        ("ng", "ng"),
        ("(Seal)", "seal"),
        ("ﬁle", "file"),
    ])
    .prop_map(|(said, typed)| (said.to_owned(), typed.to_owned()));
    let word = "[a-zñáéíóúüA-Z]{3,9}".prop_map(|word| (word.clone(), word));
    prop_oneof![3 => known, 1 => word]
}

/// What the database finds and what the page then marks follow the same
/// rules, written twice (`0060_search.sql` and `src/search/snippets.rs`).
#[laravel::test]
async fn what_is_found_is_marked_where_it_stands(_app: Application) -> laravel::Result<()> {
    let office = support::folders::office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let id = support::search::document(a, office.general, "Slate", maria).await?;
    let version = support::search::says(a, id, maria, ("official", &["-"])).await?;
    let gap = select(vec![
        " ", "\n", ", ", ". ", "; ", " (", "  \t", "\u{a0}", "\u{2003}", "\u{3000}",
    ]);
    let page = (vec((on_a_page(), gap), 1..40), any::<Index>());
    hold(300, page, async |(pieces, which)| {
        let body: String = pieces
            .iter()
            .map(|((said, _), gap)| format!("{said}{gap}"))
            .collect();
        let (said, typed) = &which.get(pieces).0;
        db::query!("UPDATE page_texts SET body = {body} WHERE version_id = {version}")
            .update()
            .await?;
        let asked = support::search::words(typed);
        let answer = support::search::find(&Postgres, a, maria, asked).await?;
        let snippet = answer
            // "con" is in the title of another one, a contract, as well.
            .and_then(|answer| answer.documents.into_iter().find(|found| found.id == id))
            .and_then(|found| found.snippet);
        let Some(snippet) = snippet else {
            return ensure(false, || {
                format!("{typed} is not found, where it says {said}")
            });
        };
        ensure(snippet.parts.iter().any(|part| part.found), || {
            format!("{typed} is found, but not marked: {snippet:?}")
        })?;
        // What is shown is what the page says, and nothing else.
        let tidy = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let shown: String = snippet
            .parts
            .iter()
            .map(|part| part.text.as_str())
            .collect();
        ensure(tidy(&body).contains(&tidy(&shown)), || {
            format!("{shown} is not what it says")
        })
    })
    .await;
    Ok(())
}

// Importing many files at once (W15.4, D-220).

/// Paths a folder or a ZIP file may hold, most of them ordinary.
fn path() -> impl Strategy<Value = String> {
    let name = prop_oneof![
        8 => select(vec!["2026", "Leases", "leases", "Contracts", "permit.pdf", "OR 123.pdf", "a.PDF", "Plan v1.2"])
            .prop_map(ToOwned::to_owned),
        2 => select(vec!["..", ".", "", " ", "x.exe", ".DS_Store", "a\\b.pdf", "a › b", "\0"])
            .prop_map(ToOwned::to_owned),
        1 => "\\PC{1,12}",
    ];
    vec(name, 1..5).prop_map(|names| names.join("/"))
}

/// The headings of a CSV file after the first, and its rows.
type List = (Vec<&'static str>, Vec<Vec<(Index, String)>>);

/// The CSV file that goes with them: a heading for each column, and rows
/// that name one of the files or something else.
fn list() -> impl Strategy<Value = Option<List>> {
    let heading = select(vec![
        "Title",
        "Document type",
        "Status",
        "Reference",
        "Document date",
        "Amount",
        "Currency",
        "Expiry date",
        "Event date",
        "Supplier",
        "Nothing of ours",
    ]);
    let cell = prop_oneof![
        3 => Just(String::new()),
        3 => select(vec![
            "Lease", "Purchase invoice", "Draft", "Official", "INV-1", "2026-12-31", "12/31/2026",
            "31/12/2026", "1,250.50", "-1", "1e400", "PHP", "usd", "2026-02-30", "=1+1", "a\"b", "x\ny",
        ])
        .prop_map(ToOwned::to_owned),
        1 => "\\PC{0,12}",
    ];
    let row = vec((any::<Index>(), cell), 12);
    prop_oneof![
        1 => Just(None),
        3 => (vec(heading, 0..4), vec(row, 0..5)).prop_map(Some),
    ]
}

/// Whatever is chosen is planned or refused, and an import does what its
/// check said: as many files, as many new Folders, or nothing at all.
#[laravel::test]
async fn an_import_does_what_was_said(_app: Application) -> laravel::Result<()> {
    let office = support::folders::office().await?;
    let (a, maria) = (office.pair.a.company, office.pair.both.id);
    let invoice = fixtures::preset_type(a, "purchase_invoice").await?;
    let folders = async || -> laravel::Result<i64> {
        let there: Option<i64> = db::query!("SELECT count(*) FROM folders WHERE company_id = {a}")
            .scalar()
            .await?;
        Ok(there.unwrap_or_default())
    };
    let started = Cell::new(0);
    let sizes = select(vec![0, 1, 5_000, 200_000_000_000]);
    let chosen = (vec((path(), sizes), 0..6), list(), any::<bool>());
    hold(300, chosen, async |(files, list, day_first)| {
        let details = list.as_ref().map(|(headings, rows)| {
            let mut text = vec![[&["File"], &headings[..]].concat().join(",")];
            for row in rows {
                let named = files
                    .get(row[0].0.index(files.len().max(1)))
                    .map_or("elsewhere.pdf", |(path, _)| path);
                let cells = row[1..]
                    .iter()
                    .take(headings.len())
                    .map(|(_, cell)| cell.as_str());
                let cells: Vec<String> = std::iter::once(named)
                    .chain(cells)
                    .map(|cell| quoted(cell, false))
                    .collect();
                text.push(cells.join(","));
            }
            text.join("\n")
        });
        let asked = imports::Asked {
            folder: Some(office.contracts),
            document_type: Some(invoice),
            files: files
                .iter()
                .map(|(path, size)| (path.as_str(), *size))
                .collect(),
            details: details.as_deref(),
            day_first: *day_first,
            largest: 50_000_000,
        };
        undone(async || {
            let before = folders().await?;
            let said = match imports::check(a, maria, &asked).await {
                Ok(said) => Some(said),
                Err(error) if error.status().is_client_error() => None,
                Err(error) => return Err(error),
            };
            let may = said
                .as_ref()
                .is_some_and(|said| said.all_problems == 0 && said.files > 0);
            let import = match imports::start(a, maria, &asked).await {
                Ok(import) => Some(import),
                Err(error) if error.status().is_client_error() => None,
                Err(error) => return Err(error),
            };
            ensure(import.is_some() == may, || {
                format!("{said:?}, and started: {import:?}")
            })?;
            let made = usize::try_from(folders().await? - before)?;
            let (Some(said), Some(import)) = (said, import) else {
                return ensure(made == 0, || {
                    format!("{made} Folders were made for nothing")
                });
            };
            started.set(started.get() + 1);
            let to_send = imports::to_send(a, maria, import).await?.len();
            ensure((to_send, made) == (said.files, said.new_folders), || {
                format!("{to_send} files and {made} Folders, not {said:?}")
            })
        })
        .await
    })
    .await;
    assert!(started.get() > 30, "only {} were started", started.get());
    Ok(())
}

#[laravel::test]
async fn whatever_is_sent_gets_an_answer(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    hold(300, bytes(), async |file| {
        refused(contact_import::check(a, file).await).map(drop)
    })
    .await;

    // Addresses: the names each page reads, with values that fit, nearly
    // fit, or are junk.
    let list = format!("/folders?tab=documents&folder={}&", pair.a.folders[1]);
    let search = vec!["q", "kind", "role", "status", "contact", "page"];
    let list_names = vec![
        "type",
        "reference",
        "currency",
        "amount_from",
        "amount_to",
        "sensitivity",
        "paper",
        "expired",
        "expires_within",
        "official",
        "dated_from",
        "expires_to",
        "field",
        "value",
        "value_from",
        "value_to",
        "sort",
        "direction",
        "page",
    ];
    let page = select(vec![
        (list.clone(), list_names.clone()),
        (list, list_names),
        (
            "/activity?".to_owned(),
            vec!["person", "kind", "about", "from", "to", "before", "after"],
        ),
        ("/contacts?".to_owned(), search.clone()),
        ("/projects?".to_owned(), search),
    ]);
    let value = prop_oneof![
        4 => select(vec![
            "0", "-1", "7", "9223372036854775807", "99999999999999999999", "2026-02-30",
            "-009999-01-01", "9999-12-31", "1e400", "NaN", "yes", "PHP", "reference", "amount",
            "desc", "%", "a\0b", "'", "ñ",
        ])
        .prop_map(ToOwned::to_owned),
        1 => Just(pair.a.document_types[0].to_string()),
        1 => Just(pair.a.document_types[1].to_string()),
        1 => Just(pair.b.folders[1].to_string()),
        1 => "\\PC{0,30}",
    ];
    let address = (page, vec((any::<Index>(), value), 1..10)).prop_map(|((page, names), query)| {
        let query: Vec<String> = query
            .iter()
            .map(|(name, value)| {
                let value: String = value.bytes().map(|b| format!("%{b:02X}")).collect();
                format!("{}={value}", names[name.index(names.len())])
            })
            .collect();
        page + &query.join("&")
    });
    // A search is a form (D-204).
    let typed = prop_oneof![
        2 => "\\PC{0,60}",
        1 => vec(select(vec!["\"", "'", "\\", ":*", "&", "!", "<->", "(", ")", "OR", "2307", " ", "-", "a", "123", "ñ", "\0", "“"]), 0..30)
            .prop_map(|pieces| pieces.concat()),
    ];
    // Twenty at once: each answer waits for its step (D-206), and one after
    // the other they would wait for most of an hour with new cases.
    let narrowed = vec((typed, any::<Index>(), any::<String>()), 20);
    hold(15, narrowed, async |searches| {
        let names = [
            "type",
            "folder",
            "contact",
            "project",
            "status",
            "sort",
            "page",
            "dated_from",
            "amount_to",
            "currency",
            "as_typed",
        ];
        let answers = join_all(searches.iter().map(async |(text, name, value)| {
            app.post("/search")
                .acting_as(&pair.both)
                .with_session(json!({ "company_id": a.to_string() }))
                .form([
                    ("text", text.as_str()),
                    (names[name.index(names.len())], value.as_str()),
                ])
                .await
        }))
        .await;
        for (answer, (text, ..)) in answers.iter().zip(searches) {
            ensure(answer.status().is_success(), || {
                format!("{text} answered {}", answer.status())
            })?;
        }
        Ok(())
    })
    .await;
    hold(400, address, async |address| {
        let answer = app
            .get(address)
            .acting_as(&pair.both)
            .with_session(json!({ "company_id": a.to_string() }))
            .await;
        ensure(!answer.status().is_server_error(), || {
            format!("{address} answered {}", answer.status())
        })
    })
    .await;
    Ok(())
}
