//! W2.4 (D-147): nothing a person typed or a file carried reaches a log row.
//! Every event that carries text is written with a marker in each of its
//! text fields (a title, a filename, a detail value, a reason, a name, an
//! email address), then every column of every Activity log entry and every
//! Security log row is scanned for the markers. The old and new values live
//! only in the erasable payload, where the markers must be found, which
//! proves they were planted. When search is built, its events join this test
//! with the search terms as markers.

use std::net::{IpAddr, Ipv4Addr};

use app::access::Level;
use app::activity::{self, Access, By, Event, Grantee, Origin, RoleState, TwoStepRemoved};
use app::contacts::{Card, ContactPerson, Kind};
use app::details::{Change, Paper, PaperOriginal, Standard};
use app::facts::{Did, Said, Value};
use app::links::To;
use app::projects::{Card as Project, Status, Word};
use app::put_aside::PutAsideFor;
use app::retention::{CountFrom, Rule};
use app::security;
use app::sensitivity::Sensitivity;
use app::single_sign_on::{Provider, Required};
use app::tenancy;
use app::testing::{fixtures, reentered};
use app::trash::{Category, DeletedVersion};
use app::versions::{Labels, State};
use laravel::db;
use laravel::mail;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;

const TITLE: &str = "MARKER-TITLE-Q7";
const FILENAME: &str = "MARKER-FILENAME-Q7.pdf";
const DETAIL: &str = "MARKER-DETAIL-Q7";
const REASON: &str = "MARKER-REASON-Q7";
const NAME: &str = "MARKER-NAME-Q7";
const EMAIL: &str = "marker-email-q7@luzon.test";
const PLACE: &str = "MARKER-PLACE-Q7";
const KEEPER: &str = "MARKER-KEEPER-Q7";
const REVISION: &str = "MARKER-REVISION-Q7";
const FACT: &str = "MARKER-FACT-Q7";
const VALUE: &str = "MARKER-VALUE-Q7";
const MARKERS: [&str; 11] = [
    TITLE, FILENAME, DETAIL, REASON, NAME, EMAIL, PLACE, KEEPER, REVISION, FACT, VALUE,
];

/// How many rows of `table` hold `marker` in any column.
async fn rows_holding(table: &'static str, marker: &str) -> laravel::Result<i64> {
    let pattern = format!("%{marker}%");
    let count: Option<i64> = match table {
        "activity_log" => {
            db::query!("SELECT count(*) FROM activity_log t WHERE t::text ILIKE {pattern}")
                .scalar()
                .await?
        }
        "security_log" => {
            db::query!("SELECT count(*) FROM security_log t WHERE t::text ILIKE {pattern}")
                .scalar()
                .await?
        }
        _ => {
            db::query!("SELECT count(*) FROM activity_payloads t WHERE t::text ILIKE {pattern}")
                .scalar()
                .await?
        }
    };
    Ok(count.unwrap_or_default())
}

fn typed(value: serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    value.as_object().cloned().unwrap_or_default()
}

#[laravel::test]
async fn no_log_row_holds_a_title_filename_detail_or_name(
    _app: Application,
) -> laravel::Result<()> {
    let company = fixtures::company("Luzon Freight", "luzon").await?;
    let rosa = fixtures::user("Rosa", "rosa@luzon.test").await?;
    fixtures::member(company, rosa.id, "Admin").await?;
    let document = fixtures::document(company, TITLE, rosa.id).await?;
    let role: Option<Ulid> =
        db::query!("SELECT id FROM roles WHERE company_id = {company} AND name = 'Staff'")
            .scalar()
            .await?;
    let role = role.expect("the Staff role");
    let day: laravel::time::civil::Date = "2031-01-05".parse()?;
    let rule = Rule {
        years: 5,
        from: CountFrom::EventDate,
        source: DETAIL.to_owned(),
    };
    let state = |name: &str| RoleState {
        id: role,
        name: name.to_owned(),
        abilities: vec![DETAIL.to_owned()],
    };
    let removed = TwoStepRemoved {
        user_id: rosa.id,
        app: true,
        passkeys: 1,
        recovery_codes_left: 2,
        sessions: 3,
    };
    let invitation = str::ulid();
    // A value typed into a type field (W2.3).
    let details = json!({ str::ulid().to_string(): DETAIL });
    let standard = Standard {
        reference: Some(DETAIL.to_owned()),
        // The paper original (W2.6): its place and its keeper are typed.
        paper: Paper {
            original: Some(PaperOriginal::Kept),
            location: Some(PLACE.to_owned()),
            keeper: Some(KEEPER.to_owned()),
        },
        sensitivity: Some(Sensitivity::SensitivePersonal),
        ..Standard::default()
    };
    let change = Change {
        old: typed(json!({ "title": TITLE, "reference": DETAIL })),
        new: typed(json!({ "title": NAME, "details": details })),
        labels: [(str::ulid().to_string(), REASON.to_owned())].into(),
    };
    let labels = Labels {
        revision_label: Some(REVISION.to_owned()),
        issue_status: Some(DETAIL.to_owned()),
    };
    let unlabelled = Labels::default();
    let deleted = DeletedVersion {
        number: 1,
        sha256: DETAIL.to_owned(),
        size: 1,
    };
    let card = Card {
        name: NAME.to_owned(),
        kind: Kind::Organisation,
        client: true,
        supplier: false,
        tin: None,
        address: Some(PLACE.to_owned()),
        email: Some(EMAIL.to_owned()),
        phone: Some(DETAIL.to_owned()),
        people: vec![ContactPerson {
            name: KEEPER.to_owned(),
            job: Some(TITLE.to_owned()),
            email: None,
            phone: None,
        }],
    };
    let mut contact_change = app::forms::Change::default();
    contact_change
        .old
        .insert("address".to_owned(), json!(PLACE));
    contact_change
        .new
        .insert("address".to_owned(), json!(REASON));
    let project = Project {
        name: NAME.to_owned(),
        code: Some(DETAIL.to_owned()),
        contact_id: Some(document),
        contact: Some(KEEPER.to_owned()),
        status: Status::Active,
        starts_on: None,
        ends_on: None,
    };
    let word = |many: &str| Word {
        one: DETAIL.to_owned(),
        many: many.to_owned(),
    };
    let (old_word, new_word) = (word(NAME), word(REASON));
    let fact = Said {
        name: FACT.to_owned(),
        value: Value::Text {
            value: VALUE.to_owned(),
        },
        from: None,
        until: None,
    };
    let events = [
        Event::UploadRejected {
            upload: str::ulid(),
            filename: FILENAME,
            reason: REASON,
        },
        // The checks of a file (W3.3): its name, and what our staff typed.
        Event::UploadInfected {
            upload: str::ulid(),
            filename: FILENAME,
            virus: DETAIL,
            sha256: DETAIL,
        },
        Event::UploadHeld {
            upload: str::ulid(),
            filename: FILENAME,
            held_for: "password",
            sha256: DETAIL,
        },
        Event::HeldUploadDecided {
            upload: str::ulid(),
            filename: FILENAME,
            held_for: "password",
            accepted: true,
            sha256: DETAIL,
        },
        Event::UploadReleased {
            upload: str::ulid(),
            filename: FILENAME,
            virus: DETAIL,
            reason: REASON,
        },
        // What was found when its password was given (W14.7).
        Event::VersionInfected {
            version: str::ulid(),
            number: 1,
            virus: DETAIL,
        },
        Event::DocumentUploaded {
            document,
            upload: str::ulid(),
            filename: FILENAME,
            sha256: DETAIL,
            size: 1,
            template: Some(document),
            scan: Some((document, "1-4")),
        },
        // Its name is that of the file someone sent (W14.4).
        Event::SplitScanDeleted {
            document,
            title: Some(FILENAME),
            sent_by: None,
            files: &[],
        },
        Event::VersionAdded {
            version: document,
            number: 2,
            upload: str::ulid(),
            filename: FILENAME,
            sha256: DETAIL,
            size: 1,
        },
        Event::DocumentFiled {
            document,
            document_type: document,
            type_name: NAME,
            file_as: TITLE,
            folder: document,
            title: TITLE,
            standard: &standard,
            details: &details,
            labels: &labels,
        },
        // A Version's labels (W2.6): the revision label is typed.
        Event::VersionLabelsChanged {
            version: document,
            number: 2,
            old: &unlabelled,
            new: &labels,
        },
        // Details after filing (W2.5): every old and new value is typed.
        Event::DetailsChanged {
            document,
            change: &change,
        },
        // Version states (W2.2): the note and the reason are typed.
        Event::VersionMarkedOfficial {
            version: document,
            number: 2,
            old: State::Withdrawn,
            note: Some(DETAIL),
            unapproved: Some(REASON),
        },
        // Approvals (W10.1): why one was rejected is typed, and so are the
        // names of the roles that approve.
        Event::ApprovalRejected {
            version: document,
            number: 2,
            reason: REASON,
        },
        Event::TypeStepsChanged {
            document_type: document,
            old: vec![json!({ "role": NAME })],
            new: vec![json!({ "role": TITLE })],
        },
        Event::VersionWithdrawn {
            version: document,
            number: 2,
            reason: REASON,
            note: Some(DETAIL),
        },
        // Permanent deletes (W2.10): the reason is typed, and the title kept.
        Event::DocumentPermanentlyDeleted {
            document,
            folder: document,
            category: Category::CleanUp,
            reason: REASON,
            title: Some(TITLE),
            versions: std::slice::from_ref(&deleted),
        },
        Event::VersionPermanentlyDeleted {
            version: document,
            document,
            folder: document,
            category: Category::Disposal,
            reason: REASON,
            title: Some(TITLE),
            deleted: &deleted,
        },
        // Saved filters (W2.12): the names of shared ones are typed. What a
        // filter looks for has no place in these events at all.
        Event::FilterChanged {
            filter: document,
            shared: Some((NAME, TITLE)),
        },
        Event::FilterShared {
            filter: document,
            name: NAME,
        },
        Event::FilterUnshared {
            filter: document,
            name: NAME,
        },
        Event::FilterDeleted {
            filter: document,
            shared: Some(NAME),
        },
        // Contacts (W6.1): all a Contact holds is typed.
        Event::ContactAdded {
            contact: document,
            card: &card,
        },
        Event::ContactChanged {
            contact: document,
            change: &contact_change,
        },
        Event::ContactDeleted {
            contact: document,
            name: NAME,
            deleted: true,
        },
        Event::ContactsImported {
            batch: document,
            contacts: 2,
            skipped: 0,
        },
        // Of an import (W15.4) only how many: its paths stay in its report.
        Event::ImportStarted {
            folder: document,
            import: document,
            files: 2,
            folders: 1,
        },
        Event::ImportStopped {
            folder: Some(document),
            import: document,
            not_sent: 1,
        },
        // Projects (W6.2), and the word for them.
        Event::ProjectAdded {
            project: document,
            card: &project,
        },
        Event::ProjectChanged {
            project: document,
            change: &contact_change,
        },
        Event::Merged {
            to: To::Contact,
            kept: document,
            merged: document,
            undone: false,
        },
        Event::Merged {
            to: To::Project,
            kept: document,
            merged: document,
            undone: true,
        },
        Event::ProjectDeleted {
            project: document,
            name: NAME,
        },
        Event::ProjectRestored {
            project: document,
            name: NAME,
            change: &contact_change,
        },
        Event::ProjectWordChanged {
            old: &old_word,
            new: &new_word,
        },
        // Links (W6.3): the names of their types are typed.
        Event::DocumentLinked {
            document,
            link_type: NAME,
            to: To::Contact,
            other: document,
        },
        Event::DocumentUnlinked {
            document,
            link_type: NAME,
            to: To::Project,
            other: document,
        },
        Event::TypeFactAdded {
            document_type: document,
            fact: document,
            new: json!({ "name": NAME }),
        },
        Event::TypeFactChanged {
            document_type: document,
            fact: document,
            old: json!({ "name": NAME }),
            new: json!({ "name": TITLE }),
        },
        Event::TypeFactRemoved {
            document_type: document,
            fact: document,
            name: NAME,
        },
        Event::LinkTypeAdded {
            link_type: document,
            name: NAME,
        },
        Event::LinkTypeRenamed {
            link_type: document,
            old: NAME,
            new: TITLE,
        },
        Event::LinkTypeRetired {
            link_type: document,
            name: NAME,
            retired: true,
        },
        // Folders (W2.7): a Folder's and a role's names are typed.
        Event::FolderCreated {
            folder: document,
            parent: None,
            name: NAME,
        },
        Event::InboxItemPutAside {
            document,
            why: PutAsideFor::NotNeeded,
        },
        Event::InboxItemPutBack { document },
        Event::InboxItemDeleted {
            document,
            title: Some(TITLE),
            sent_by: Some(rosa.id),
            files: std::slice::from_ref(&deleted),
        },
        Event::UploadCleared {
            upload: document,
            filename: FILENAME,
        },
        Event::FolderRenamed {
            folder: document,
            old: NAME,
            new: TITLE,
        },
        Event::FolderDeleted {
            folder: document,
            name: NAME,
            confidential: true,
        },
        Event::FolderGrantChanged {
            folder: document,
            grantee: Grantee::Role {
                id: role,
                name: NAME,
            },
            old: None,
            new: Some(Level::View),
        },
        Event::MemberRoleChanged {
            member: rosa.id,
            old: state(NAME),
            new: state(NAME),
        },
        Event::RoleAbilitiesChanged {
            role,
            name: NAME,
            old: vec![DETAIL.to_owned()],
            new: vec![DETAIL.to_owned()],
        },
        Event::RoleCreated {
            role,
            name: NAME,
            abilities: vec![DETAIL.to_owned()],
        },
        Event::RoleRenamed {
            role,
            old: NAME,
            new: TITLE,
        },
        Event::RoleDeleted {
            role,
            name: NAME,
            abilities: vec![DETAIL.to_owned()],
        },
        Event::MemberDeactivated {
            member: rosa.id,
            role: NAME,
        },
        Event::MemberReactivated {
            member: rosa.id,
            role: NAME,
        },
        Event::CompanyCorrected {
            old: &json!({ "name": NAME }),
            new: &json!({ "legal_name": NAME }),
            reason: REASON,
        },
        Event::PasswordsAllowed {
            old: &Required {
                provider: Provider::Google,
                organisation: "a.test".to_owned(),
            },
            asked_by: rosa.id,
            reason: REASON,
        },
        Event::CompanyExported {
            asked_by: rosa.id,
            reason: REASON,
        },
        Event::CompanyExportAsked,
        Event::TwoStepReset { removed },
        Event::TwoStepResetByOperator { removed },
        Event::InvitationSent {
            invitation,
            email: EMAIL,
            role: NAME,
            by: By::Admin,
        },
        Event::InvitationResent {
            invitation,
            email: EMAIL,
            role: NAME,
            by: By::Admin,
        },
        Event::InvitationCancelled {
            invitation,
            email: EMAIL,
            role: NAME,
            by: By::Staff,
        },
        Event::InvitationAccepted {
            invitation,
            email: EMAIL,
            role: NAME,
            by: By::Admin,
        },
        // Our staff asked to be let in, and were in an emergency (W9.1).
        Event::SupportAsked {
            access: document,
            emergency: false,
            ticket: DETAIL,
            reason: REASON,
            hours: 4,
            downloads: false,
        },
        Event::SupportEmergency {
            access: document,
            staff: rosa.id,
            ticket: DETAIL,
            reason: REASON,
        },
        // How long a type is kept, and one kept longer (W11.1).
        Event::TypeRetentionChanged {
            document_type: document,
            old: None,
            new: Some(&rule),
        },
        Event::DocumentKeptLonger {
            document,
            old: None,
            until: day,
            reason: REASON,
        },
        Event::DocumentKeptAsUsual { document, old: day },
        // An industry pack is named by us, not by the company (W13.1).
        Event::PackSwitchedOn {
            pack: document,
            name: "Firms",
            number: 1,
        },
        Event::PackUpdated {
            pack: document,
            name: "Firms",
            number: 2,
        },
        Event::PackSwitchedOff {
            pack: document,
            name: "Firms",
        },
        // Which Documents one is of is with each of them (W11.3).
        Event::DisposalPrepared { disposal: document },
        Event::DisposalCancelled { disposal: document },
        Event::DisposalDone {
            disposal: document,
            documents: 1,
            alone: true,
        },
        // A share link and whom it is for (W12.1).
        Event::DocumentShared {
            document,
            number: 1,
            for_whom: NAME,
            days: 7,
            download: true,
            password: false,
        },
        Event::ShareLinkEnded {
            document,
            number: 1,
            for_whom: NAME,
        },
        Event::ShareLinksEnded { links: 1 },
        // What an upload link asks for (W12.3).
        Event::UploadLinkMade {
            link: document,
            needed: DETAIL,
            days: 7,
            files: 5,
            megabytes: 50,
        },
        Event::UploadLinkUsed { link: document },
        Event::UploadLinkEnded { link: document },
        Event::UploadLinksEnded { links: 1 },
        Event::UploadLinksChanged { on: true },
        // Who sends by email (W10.4).
        Event::MailAddressMade { again: false },
        Event::MailAddressEnded,
        Event::MailSenderApproved {
            sender: document,
            email: NAME,
            person: 1,
        },
        Event::MailSenderRemoved {
            sender: document,
            email: NAME,
            person: 1,
        },
        Event::MailWasHeld { mail: document },
        Event::MailLetIn {
            mail: document,
            person: 1,
        },
        Event::MailRemoved { mail: document },
        Event::SharingChanged {
            old: "nobody",
            new: "manage",
        },
        // A legal hold and why (W11.2).
        Event::HoldPlaced {
            hold: document,
            name: NAME,
            reason: REASON,
            on: ("document", document),
        },
        Event::HoldExtended {
            hold: document,
            name: NAME,
            on: ("document", document),
        },
        Event::HoldReleased {
            hold: document,
            name: NAME,
            reason: REASON,
        },
        // What a Document says of someone (W14.12).
        Event::VersionFact {
            version: document,
            number: 1,
            did: Did::Recorded,
            fact: document,
            to: To::Contact,
            other: document,
            said: &fact,
            page: Some(1),
            proposed: true,
        },
        Event::VersionFactRefused {
            version: document,
            number: 1,
            name: NAME,
            page: 1,
        },
    ];
    tenancy::within(company, async |tx| {
        for event in &events {
            activity::record(tx, company, Some(rosa.id), event).await?;
        }
        Ok(())
    })
    .await?;
    // A real invitation too, through the app's own path.
    let _mail = mail::fake();
    app::invitations::send(&reentered(), company, &rosa, EMAIL, NAME, role).await?;
    // Access entries and the Security log, from a device whose user agent
    // carries a marker of its own.
    let origin = Origin::new(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7)), FILENAME);
    for access in [
        Access::Viewed,
        Access::Downloaded,
        Access::CopyDownloaded,
        Access::EvidencePack,
    ] {
        let _receipt =
            activity::record_access(company, rosa.id, access, document, 1, &origin).await?;
    }
    security::remember(&origin);
    security::record(security::Event::SignInLocked {
        user: Some(rosa.id),
    })
    .await?;

    for marker in MARKERS {
        assert_eq!(
            rows_holding("activity_log", marker).await?,
            0,
            "an Activity log entry holds {marker}"
        );
        assert_eq!(
            rows_holding("security_log", marker).await?,
            0,
            "a Security log row holds {marker}"
        );
    }
    // The values are in the payloads, so the markers were planted.
    for marker in MARKERS {
        assert!(
            rows_holding("activity_payloads", marker).await? > 0,
            "no payload holds {marker}: the marker was not planted"
        );
    }
    Ok(())
}

/// D-148 Q2: a sign-in with an address nobody has is a row with no person,
/// and a wrong password a row naming the person; neither keeps what was
/// typed. The rows are checked to exist, so the scan is not of an empty log.
#[laravel::test]
async fn a_failed_sign_in_keeps_nothing_typed(app: Application) -> laravel::Result<()> {
    const TYPED: &str = "marker-typed-q2@nowhere.test";
    const PASSWORD: &str = "MARKER-PASSWORD-Q2";
    let rosa = fixtures::user("Rosa", "rosa@luzon.test").await?;
    for email in [TYPED, "ROSA@luzon.test"] {
        app.post("/login")
            .from("/login")
            .form([("email", email), ("password", PASSWORD)])
            .await
            .assert_redirect_to("/login");
    }

    let people: Vec<Option<i64>> = db::query!(
        "SELECT actor_id FROM security_log
         WHERE event = 'sign_in.password_refused' ORDER BY actor_id NULLS FIRST"
    )
    .select()
    .await?
    .iter()
    .map(|row| row.try_get("actor_id"))
    .collect::<Result<_, _>>()?;
    assert_eq!(people, [None, Some(rosa.id)]);
    for marker in [TYPED, PASSWORD, "rosa@luzon.test"] {
        assert_eq!(
            rows_holding("security_log", marker).await?,
            0,
            "a Security log row holds {marker}"
        );
    }
    Ok(())
}
