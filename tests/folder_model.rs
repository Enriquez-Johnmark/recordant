//! W2.7 (D-151, Q4): who can open which Folder, checked two ways.
//!
//! - An access matrix: each level a person holds against each level an
//!   action needs, as a 404 (cannot View), a 403 (holds less) or allowed,
//!   and another company's Folder a 404 whatever the person is there.
//! - A model-based test: random Folder trees, grants, moves, Restricted and
//!   Confidential changes (W2.8, D-152), made through the app's own
//!   functions by a company admin, compared after every step with a small
//!   model of the rules: whose list each Folder follows, which grants exist,
//!   which Folders are Confidential, and every person's level on every
//!   Folder, with every way each person gets in and everyone who can open
//!   each Folder, as its panels show them (W2.9, D-154). Where the admin
//!   cannot manage a Folder involved, because it is Confidential, the change
//!   must be refused and change nothing. The cases come from a seeded
//!   generator, with no new dependency, so a failure names the seed and step
//!   that replay it.

use std::collections::{BTreeMap, BTreeSet};

use app::access::{self, Level, Via, Way};
use app::folders::{self, GranteeId};
use app::tenancy;
use app::testing::{self, fixtures};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;

#[laravel::test]
async fn each_level_opens_what_it_should(_app: Application) -> laravel::Result<()> {
    let company = fixtures::company("Luzon Freight", "luzon").await?;
    let other = fixtures::company("Luzon Freight Visayas", "luzon-visayas").await?;
    let folder = fixtures::folder(company, None, "Contracts", false).await?;
    let theirs = fixtures::folder(other, None, "Contracts", false).await?;

    // One person per level held, each a Viewer here (View on General only)
    // and an admin in the other company, where they manage everything.
    let mut people = Vec::new();
    for (i, held) in [
        None,
        Some(Level::View),
        Some(Level::Contribute),
        Some(Level::Manage),
    ]
    .into_iter()
    .enumerate()
    {
        let user = fixtures::user("Clerk", &format!("clerk{i}@luzon.test")).await?;
        fixtures::member(company, user.id, "Viewer").await?;
        fixtures::member(other, user.id, "Admin").await?;
        if let Some(level) = held {
            fixtures::grant_person(company, folder, user.id, level.name()).await?;
        }
        people.push((user.id, held));
    }
    // A company admin holds Manage with no grant at all.
    let admin = fixtures::user("Rosa", "rosa@luzon.test").await?;
    fixtures::member(company, admin.id, "Admin").await?;
    people.push((admin.id, Some(Level::Manage)));
    // A Document filed in the Folder opens as the Folder does; an Inbox item
    // is in no Folder and opens for no one here.
    let lease = fixtures::document(company, "Lease, Unit 3B", admin.id).await?;
    fixtures::file(company, lease, folder).await?;
    let inbox = fixtures::document(company, "Scan", admin.id).await?;

    for (user, held) in people {
        for needs in Level::ALL {
            let result = access::within(company, user, async |tx, gate| {
                gate.folder(tx, folder, needs).await
            })
            .await;
            let outcome = match &result {
                Ok(level) => Ok(*level),
                Err(error) => Err(error.status().as_u16()),
            };
            let expected = match held {
                None => Err(404),
                Some(held) if held < needs => Err(403),
                Some(held) => Ok(held),
            };
            assert_eq!(outcome, expected, "holding {held:?}, needing {needs:?}");

            let result = access::within(company, user, async |tx, gate| {
                gate.document(tx, lease, needs).await
            })
            .await;
            let outcome = match &result {
                Ok(_) => Ok(()),
                Err(error) => Err(error.status().as_u16()),
            };
            assert_eq!(
                outcome,
                expected.map(|_| ()),
                "the Document, holding {held:?}, needing {needs:?}"
            );
            let result = access::within(company, user, async |tx, gate| {
                gate.document(tx, inbox, needs).await
            })
            .await;
            assert_eq!(result.err().map(|error| error.status().as_u16()), Some(404));

            // The other company's Folder of the same name does not exist here.
            let result = access::within(company, user, async |tx, gate| {
                gate.folder(tx, theirs, needs).await
            })
            .await;
            assert_eq!(
                result.err().map(|error| error.status().as_u16()),
                Some(404),
                "another company's Folder, needing {needs:?}"
            );
        }
    }
    Ok(())
}

/// A small, seeded generator (xorshift64*): every case can be replayed.
struct Cases(u64);

impl Cases {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(n).unwrap_or(1)).unwrap_or(0)
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }

    fn level(&mut self) -> Level {
        Level::ALL[self.below(3)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Who {
    Role(usize),
    Person(usize),
}

struct Folder {
    id: Ulid,
    parent: Option<usize>,
    restricted: bool,
    /// Marked Confidential (W2.8).
    marked: bool,
}

/// The rules, written out plainly.
#[derive(Default)]
struct Model {
    folders: Vec<Folder>,
    /// (Folder whose list it is, who) → level.
    grants: BTreeMap<(usize, Who), Level>,
    /// Each role's id and whether it has `admin`.
    roles: Vec<(Ulid, bool)>,
    /// Each person's id and role.
    people: Vec<(i64, usize)>,
    /// Each role's name.
    names: Vec<String>,
}

impl Model {
    /// The Folder whose list applies: its own at the top or when
    /// Restricted, otherwise the one above's.
    fn list(&self, mut folder: usize) -> usize {
        loop {
            match self.folders[folder].parent {
                Some(parent) if !self.folders[folder].restricted => folder = parent,
                _ => return folder,
            }
        }
    }

    /// Confidential: marked, or inside a marked Folder.
    fn confidential(&self, mut folder: usize) -> bool {
        loop {
            if self.folders[folder].marked {
                return true;
            }
            match self.folders[folder].parent {
                Some(parent) => folder = parent,
                None => return false,
            }
        }
    }

    /// An admin manages every Folder that is not Confidential; elsewhere,
    /// and for everyone else, the highest of their own and their role's
    /// grant on the Folder's list.
    fn level(&self, person: usize, folder: usize) -> Option<Level> {
        let (_, role) = self.people[person];
        if self.roles[role].1 && !self.confidential(folder) {
            return Some(Level::Manage);
        }
        let list = self.list(folder);
        let own = self.grants.get(&(list, Who::Person(person)));
        let roles = self.grants.get(&(list, Who::Role(role)));
        own.max(roles).copied()
    }

    /// Every way the person gets into `folder`, highest level first and at
    /// one level their own grant before their role's (W2.9).
    fn ways(&self, person: usize, folder: usize) -> Vec<Way> {
        let (_, role) = self.people[person];
        let list = self.list(folder);
        let name = || Some(self.names[role].clone());
        let mut ways = Vec::new();
        if let Some(level) = self.grants.get(&(list, Who::Person(person))) {
            ways.push(Way {
                via: Via::Person,
                role: None,
                level: *level,
            });
        }
        if let Some(level) = self.grants.get(&(list, Who::Role(role))) {
            ways.push(Way {
                via: Via::Role,
                role: name(),
                level: *level,
            });
        }
        if self.roles[role].1 && !self.confidential(folder) {
            ways.push(Way {
                via: Via::Admin,
                role: name(),
                level: Level::Manage,
            });
        }
        // Stable, so one level keeps the order above.
        ways.sort_by_key(|way| std::cmp::Reverse(way.level));
        ways
    }

    /// Each role that gets into `folder`: its level and its members.
    fn roles_in(&self, folder: usize) -> BTreeMap<Ulid, (Level, i64)> {
        let list = self.list(folder);
        let mut found = BTreeMap::new();
        for (role, (id, admin)) in self.roles.iter().enumerate() {
            let level = if *admin && !self.confidential(folder) {
                Some(Level::Manage)
            } else {
                self.grants.get(&(list, Who::Role(role))).copied()
            };
            if let Some(level) = level {
                let members = self.people.iter().filter(|(_, r)| *r == role).count();
                found.insert(*id, (level, members as i64));
            }
        }
        found
    }

    /// Whether `folder` is `ancestor` or inside it.
    fn within(&self, mut folder: usize, ancestor: usize) -> bool {
        loop {
            if folder == ancestor {
                return true;
            }
            match self.folders[folder].parent {
                Some(parent) => folder = parent,
                None => return false,
            }
        }
    }

    /// Whether the admin who makes every change (person 0) manages it.
    fn managed(&self, folder: usize) -> bool {
        self.level(0, folder) == Some(Level::Manage)
    }

    /// Whether someone besides the admins manages `list`: a person, or a
    /// role without `admin`.
    fn has_manager(&self, list: usize) -> bool {
        self.grants.iter().any(|((at, who), level)| {
            *at == list
                && *level == Level::Manage
                && match who {
                    Who::Person(_) => true,
                    Who::Role(role) => !self.roles[*role].1,
                }
        })
    }

    fn copy_list(&mut self, from: usize, to: usize) {
        let copied: Vec<_> = self
            .grants
            .iter()
            .filter(|((list, _), _)| *list == from)
            .map(|((_, who), level)| ((to, *who), *level))
            .collect();
        self.grants.extend(copied);
    }

    fn drop_list(&mut self, folder: usize) {
        self.grants.retain(|(list, _), _| *list != folder);
    }

    fn grantee(&self, who: Who) -> GranteeId {
        match who {
            Who::Role(role) => GranteeId::Role(self.roles[role].0),
            Who::Person(person) => GranteeId::Person(self.people[person].0),
        }
    }
}

/// Compare the database with the model, naming the case on a difference.
async fn agree(company: Ulid, model: &Model, case: &str) -> laravel::Result<()> {
    for (i, folder) in model.folders.iter().enumerate() {
        let list: Option<Ulid> =
            db::query!("SELECT acl_folder_id FROM folders WHERE id = {folder.id}")
                .scalar()
                .await?;
        assert_eq!(
            list,
            Some(model.folders[model.list(i)].id),
            "{case}: the list of Folder {i}"
        );
        let confidential: Option<bool> =
            db::query!("SELECT confidential FROM folders WHERE id = {folder.id}")
                .scalar()
                .await?;
        assert_eq!(
            confidential,
            Some(model.confidential(i)),
            "{case}: whether Folder {i} is Confidential"
        );
    }

    let rows = db::query!(
        "SELECT folder_id, role_id, user_id, level FROM folder_grants WHERE company_id = {company}"
    )
    .select()
    .await?;
    let mut stored = BTreeSet::new();
    for row in &rows {
        let folder: Ulid = row.try_get("folder_id")?;
        let role: Option<Ulid> = row.try_get("role_id")?;
        let user: Option<i64> = row.try_get("user_id")?;
        let level: String = row.try_get("level")?;
        stored.insert((folder, role, user, level));
    }
    let expected: BTreeSet<_> = model
        .grants
        .iter()
        .map(|((list, who), level)| {
            let (role, user) = match who {
                Who::Role(role) => (Some(model.roles[*role].0), None),
                Who::Person(person) => (None, Some(model.people[*person].0)),
            };
            (model.folders[*list].id, role, user, level.name().to_owned())
        })
        .collect();
    assert_eq!(stored, expected, "{case}: the grants");

    for (person, (user, _)) in model.people.iter().enumerate() {
        let rows = tenancy::within(company, async |tx| {
            db::query!(
                tx,
                "SELECT folder_id, level_rank FROM folder_access({user})"
            )
            .select()
            .await
        })
        .await?;
        let mut seen = BTreeMap::new();
        for row in &rows {
            let folder: Ulid = row.try_get("folder_id")?;
            let rank: i16 = row.try_get("level_rank")?;
            seen.insert(folder, rank);
        }
        let expected: BTreeMap<_, _> = model
            .folders
            .iter()
            .enumerate()
            .filter_map(|(i, folder)| {
                model
                    .level(person, i)
                    .map(|level| (folder.id, level.rank()))
            })
            .collect();
        assert_eq!(seen, expected, "{case}: the levels of person {person}");
    }
    panels_agree(company, model, case).await
}

/// Compare what the Folders page's two panels say of every Folder with the
/// model (W2.9, D-154): each person's ways in, and everyone who can open it.
async fn panels_agree(company: Ulid, model: &Model, case: &str) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        for (i, folder) in model.folders.iter().enumerate() {
            let everyone = access::everyone(tx, folder.id).await?;
            let roles: BTreeMap<_, _> = everyone
                .roles
                .iter()
                .map(|role| (role.id, (role.level, role.members)))
                .collect();
            assert_eq!(
                roles,
                model.roles_in(i),
                "{case}: the roles that open Folder {i}"
            );
            let people: BTreeMap<_, _> = everyone
                .people
                .iter()
                .map(|person| (person.id, (person.level, person.ways.clone())))
                .collect();
            let expected: BTreeMap<_, _> = (0..model.people.len())
                .filter_map(|person| {
                    model
                        .level(person, i)
                        .map(|level| (model.people[person].0, (level, model.ways(person, i))))
                })
                .collect();
            assert_eq!(people, expected, "{case}: the people who open Folder {i}");
            assert_eq!(
                everyone.people.len(),
                people.len(),
                "{case}: each person once"
            );

            // One person per Folder, a different one each step: "Why can I
            // open this?" gives the same ways, and none where they have none.
            let person = (i + case.len() + model.grants.len()) % model.people.len();
            let why = access::why(tx, model.people[person].0, folder.id).await?;
            let ways: Vec<_> = why.iter().map(|reason| reason.way.clone()).collect();
            assert_eq!(
                ways,
                model.ways(person, i),
                "{case}: why person {person} opens Folder {i}"
            );
        }
        Ok(())
    })
    .await
}

/// Seeds tried; each is one company with its own tree.
const SEEDS: u64 = 24;
/// Changes made to each tree after it is built.
const STEPS: usize = 30;

#[laravel::test]
async fn random_folders_and_grants_follow_the_rules(_app: Application) -> laravel::Result<()> {
    let reentered = testing::reentered();
    // How often each kind of step ran, so a generator that stopped making
    // some kind of change would fail here rather than pass quietly.
    let mut ran: BTreeMap<&str, usize> = BTreeMap::new();
    for seed in 1..=SEEDS {
        let mut cases = Cases(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let company = fixtures::company(&format!("Model {seed}"), &format!("model-{seed}")).await?;
        fixtures::role(company, "Clerk", &["use", "download"]).await?;
        let mut model = Model::default();
        for (name, admin) in [
            ("Admin", true),
            ("Staff", false),
            ("Viewer", false),
            ("Clerk", false),
        ] {
            let id: Option<Ulid> =
                db::query!("SELECT id FROM roles WHERE company_id = {company} AND name = {name}")
                    .scalar()
                    .await?;
            model.roles.push((
                id.ok_or_else(|| laravel::Error::msg("a preset role"))?,
                admin,
            ));
            model.names.push(name.to_owned());
        }
        // The first person is the admin who makes every change.
        for person in 0..5 {
            let role = if person == 0 { 0 } else { cases.below(4) };
            let user = fixtures::user("Member", &format!("m{person}@model-{seed}.test")).await?;
            fixtures::member(
                company,
                user.id,
                ["Admin", "Staff", "Viewer", "Clerk"][role],
            )
            .await?;
            model.people.push((user.id, role));
        }
        let actor = model.people[0].0;
        let abilities = app::abilities::of(company, actor).await?;

        // General, as every company starts.
        model.folders.push(Folder {
            id: fixtures::general(company).await?,
            parent: None,
            restricted: false,
            marked: false,
        });
        model.grants.insert((0, Who::Role(1)), Level::Contribute);
        model.grants.insert((0, Who::Role(2)), Level::View);

        // A tree of up to 12 Folders, some Restricted.
        for i in 1..=(4 + cases.below(9)) {
            let parent = if cases.chance(30) {
                None
            } else {
                Some(cases.below(model.folders.len()))
            };
            let parent_id = parent.map(|p| model.folders[p].id);
            let id = folders::create(
                company,
                actor,
                abilities,
                parent_id,
                &format!("F{seed}-{i}"),
            )
            .await?;
            model.folders.push(Folder {
                id,
                parent,
                restricted: false,
                marked: false,
            });
            let index = model.folders.len() - 1;
            if parent.is_some() && cases.chance(30) {
                folders::set_restricted(&reentered, company, actor, id, true).await?;
                let list = model.list(index);
                model.folders[index].restricted = true;
                model.copy_list(list, index);
            }
        }
        agree(company, &model, &format!("seed {seed}, built")).await?;

        for step in 0..STEPS {
            let case = format!("seed {seed}, step {step}");
            let folder = cases.below(model.folders.len());
            let id = model.folders[folder].id;
            match cases.below(5) {
                // Give or change a grant: only a Folder with its own list takes one.
                0 => {
                    let who = if cases.chance(50) {
                        Who::Role(cases.below(model.roles.len()))
                    } else {
                        Who::Person(cases.below(model.people.len()))
                    };
                    let level = cases.level();
                    let result = folders::set_grant(
                        &reentered,
                        company,
                        actor,
                        id,
                        model.grantee(who),
                        level,
                    )
                    .await;
                    if !model.managed(folder) {
                        assert!(
                            result.is_err(),
                            "{case}: a grant where the admin cannot manage"
                        );
                        *ran.entry("refused to the admin").or_default() += 1;
                    } else if model.list(folder) == folder {
                        result?;
                        model.grants.insert((folder, who), level);
                        *ran.entry("grant given").or_default() += 1;
                    } else {
                        assert!(
                            result.is_err(),
                            "{case}: a grant on a Folder that follows another"
                        );
                        *ran.entry("grant refused").or_default() += 1;
                    }
                }
                // Remove a grant, when the Folder's list has one.
                1 => {
                    let list = model.list(folder);
                    let on_list: Vec<Who> = model
                        .grants
                        .keys()
                        .filter(|(at, _)| *at == list)
                        .map(|(_, who)| *who)
                        .collect();
                    if on_list.is_empty() {
                        continue;
                    }
                    let who = on_list[cases.below(on_list.len())];
                    let (role, user) = match model.grantee(who) {
                        GranteeId::Role(role) => (Some(role), None),
                        GranteeId::Person(user) => (None, Some(user)),
                    };
                    let list_id = model.folders[list].id;
                    let grant: Option<Ulid> = db::query!(
                        "SELECT id FROM folder_grants
                         WHERE folder_id = {list_id} AND (role_id = {role} OR user_id = {user})"
                    )
                    .scalar()
                    .await?;
                    let grant =
                        grant.ok_or_else(|| laravel::Error::msg(format!("{case}: no grant")))?;
                    let result =
                        folders::remove_grant(&reentered, company, actor, list_id, grant).await;
                    if !model.managed(list) {
                        assert!(
                            result.is_err(),
                            "{case}: a removal where the admin cannot manage"
                        );
                        *ran.entry("refused to the admin").or_default() += 1;
                        continue;
                    }
                    result?;
                    model.grants.remove(&(list, who));
                    *ran.entry("grant removed").or_default() += 1;
                }
                // Move: to the top or into another Folder, never into itself.
                2 => {
                    let parent = if cases.chance(25) {
                        None
                    } else {
                        Some(cases.below(model.folders.len()))
                    };
                    let parent_id = parent.map(|p| model.folders[p].id);
                    let result =
                        folders::move_folder(&reentered, company, actor, abilities, id, parent_id)
                            .await;
                    let old_parent = model.folders[folder].parent;
                    let unmanaged = !model.managed(folder)
                        || (old_parent != parent
                            && [old_parent, parent]
                                .into_iter()
                                .flatten()
                                .any(|p| !model.managed(p)));
                    if unmanaged {
                        assert!(
                            result.is_err(),
                            "{case}: a move where the admin cannot manage"
                        );
                        *ran.entry("refused to the admin").or_default() += 1;
                        continue;
                    }
                    if old_parent != parent
                        && model.folders[folder].marked
                        && parent.is_some()
                        && !model.folders[folder].restricted
                    {
                        assert!(
                            result.is_err(),
                            "{case}: a Confidential folder losing its list"
                        );
                        *ran.entry("confidential keeps its list").or_default() += 1;
                        continue;
                    }
                    if parent.is_some_and(|p| model.within(p, folder)) {
                        assert!(result.is_err(), "{case}: a Folder moved inside itself");
                        *ran.entry("move refused").or_default() += 1;
                        continue;
                    }
                    result?;
                    if model.folders[folder].parent == parent {
                        continue;
                    }
                    let had_own = model.list(folder) == folder;
                    let gets_own = parent.is_none() || model.folders[folder].restricted;
                    let followed = model.list(folder);
                    if had_own && !gets_own {
                        model.drop_list(folder);
                        *ran.entry("move dropping a list").or_default() += 1;
                    }
                    model.folders[folder].parent = parent;
                    *ran.entry("move").or_default() += 1;
                    if !had_own && gets_own {
                        model.copy_list(followed, folder);
                        *ran.entry("move copying a list").or_default() += 1;
                    }
                }
                // Mark Restricted, or no longer.
                3 => {
                    let restricted = !model.folders[folder].restricted;
                    let result =
                        folders::set_restricted(&reentered, company, actor, id, restricted).await;
                    let parent = model.folders[folder].parent;
                    if !model.managed(folder)
                        || (!restricted && parent.is_some_and(|p| !model.managed(p)))
                    {
                        assert!(
                            result.is_err(),
                            "{case}: Restricted where the admin cannot manage"
                        );
                        *ran.entry("refused to the admin").or_default() += 1;
                        continue;
                    }
                    if !restricted && parent.is_some() && model.folders[folder].marked {
                        assert!(
                            result.is_err(),
                            "{case}: a Confidential folder losing its list"
                        );
                        *ran.entry("confidential keeps its list").or_default() += 1;
                        continue;
                    }
                    result?;
                    if model.folders[folder].parent.is_some() {
                        if restricted {
                            let followed = model.list(folder);
                            model.copy_list(followed, folder);
                            *ran.entry("restricted").or_default() += 1;
                        } else {
                            model.drop_list(folder);
                            *ran.entry("restriction lifted").or_default() += 1;
                        }
                    }
                    model.folders[folder].restricted = restricted;
                }
                // Mark Confidential, or no longer. Before marking, most of the
                // time someone (sometimes the admin herself) is given Manage, so
                // the mark is allowed.
                _ => {
                    let marked = !model.folders[folder].marked;
                    let own = model.list(folder) == folder;
                    if marked && own && model.managed(folder) && cases.chance(70) {
                        let person = if cases.chance(40) {
                            0
                        } else {
                            1 + cases.below(model.people.len() - 1)
                        };
                        let who = Who::Person(person);
                        folders::set_grant(
                            &reentered,
                            company,
                            actor,
                            id,
                            model.grantee(who),
                            Level::Manage,
                        )
                        .await?;
                        model.grants.insert((folder, who), Level::Manage);
                    }
                    let result =
                        folders::set_confidential(&reentered, company, actor, id, marked).await;
                    if !model.managed(folder) {
                        assert!(
                            result.is_err(),
                            "{case}: Confidential where the admin cannot manage"
                        );
                        *ran.entry("refused to the admin").or_default() += 1;
                        continue;
                    }
                    if marked && !(own && model.has_manager(folder)) {
                        assert!(
                            result.is_err(),
                            "{case}: a mark without a list or a manager"
                        );
                        *ran.entry("confidential refused").or_default() += 1;
                        continue;
                    }
                    result?;
                    model.folders[folder].marked = marked;
                    *ran.entry(if marked {
                        "confidential marked"
                    } else {
                        "confidential unmarked"
                    })
                    .or_default() += 1;
                }
            }
            agree(company, &model, &case).await?;
        }
    }
    for kind in [
        "grant given",
        "grant refused",
        "grant removed",
        "move",
        "move refused",
        "move dropping a list",
        "move copying a list",
        "restricted",
        "restriction lifted",
        "confidential marked",
        "confidential unmarked",
        "confidential refused",
        "confidential keeps its list",
        "refused to the admin",
    ] {
        assert!(
            ran.get(kind).copied().unwrap_or(0) >= 3,
            "too few steps of `{kind}`: {ran:?}"
        );
    }
    Ok(())
}
