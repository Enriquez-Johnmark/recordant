use laravel::Application;
use laravel::foundation::ApplicationBuilder;

pub fn create() -> Application {
    configure().create()
}

pub fn configure() -> ApplicationBuilder {
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            // A name, not an IP address: passkeys belong to a domain (W1.6).
            ("APP_URL", "http://localhost:8000"),
            ("APP_DEBUG", "true"),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("FEATURE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("SCAN_MAIL_DOMAIN", "in.recordant.test"),
            ("AI", "true"),
            ("QUEUE_CONNECTION", "sync"),
            ("SESSION_DRIVER", "memory"),
            ("SESSION_LIFETIME", "60"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
        ])
        .refresh_database()
}

/// A page's text without the number its scripts carry (Q6, D-170), which is
/// new on every request: what two answers must have in common to be the same.
pub fn same_text(response: &laravel::testing::TestResponse) -> String {
    let text = response.text();
    let nonce = text
        .split_once("nonce=\"")
        .and_then(|(_, after)| after.split_once('"'))
        .map(|(nonce, _)| nonce.to_owned());
    match nonce {
        Some(nonce) => text.replace(&nonce, "NONCE"),
        None => text,
    }
}

/// A password re-entry proof for tests that call dangerous functions
/// directly (`roles`), with no request to re-enter the password in. Only
/// tests may use this module (Semgrep: `recordant.test-helpers-stay-in-tests`).
pub fn reentered() -> crate::reentry::Reentered {
    crate::reentry::Reentered::minted_for_tests()
}

/// A storage receipt for tests that record Versions without a storage
/// server (W2.1). The key and hash are made up; only tests may use it.
///
/// # Errors
///
/// Returns the query's error.
pub async fn stored(
    tx: &mut laravel::db::Transaction<'_>,
    company: laravel::str::Ulid,
    sha256: &str,
    size: i64,
) -> laravel::Result<crate::storage::Stored> {
    let folder = crate::storage::Folder::of(tx, company).await?;
    Ok(crate::storage::Stored::minted_for_tests(
        folder.new_file(laravel::str::ulid()),
        sha256.to_owned(),
        size,
        "application/pdf",
        crate::storage::Marks::clean(Some(false)),
    ))
}

/// Test fixtures. They write as the test's database connection, outside the
/// company guard, the way provisioning would.
pub mod fixtures {
    use laravel::Application;
    use laravel::db;
    use laravel::str::{self, Ulid};
    use laravel::testing::TestResponse;
    use laravel::testing::prelude::*;

    use laravel::model::create;

    use crate::connections;
    use crate::links::To;
    use crate::mfa;
    use crate::models::User;
    use crate::packs::Content;
    use crate::webhooks::Kind;

    /// The password every fixture user has.
    pub const PASSWORD: &str = "correct horse battery";

    /// Create a person who has verified their email address (W1.3), with
    /// [`PASSWORD`].
    ///
    /// # Errors
    ///
    /// Returns the query's error, for example for an address already taken.
    pub async fn user(name: &str, email: &str) -> laravel::Result<User> {
        let user = unverified_user(name, email).await?;
        db::query!("UPDATE users SET email_verified_at = now() WHERE id = {user.id}")
            .update()
            .await?;
        User::find(user.id)
            .await?
            .ok_or_else(|| laravel::Error::msg("the user just created is gone"))
    }

    /// Create one of our own staff (W1.1, D-139): a verified person with
    /// [`PASSWORD`] and the staff flag, who belongs to no company.
    ///
    /// # Errors
    ///
    /// Returns the query's error, for example for an address already taken.
    pub async fn staff(name: &str, email: &str) -> laravel::Result<User> {
        let user = user(name, email).await?;
        db::query!("UPDATE users SET is_staff = true WHERE id = {user.id}")
            .update()
            .await?;
        User::find(user.id)
            .await?
            .ok_or_else(|| laravel::Error::msg("the user just created is gone"))
    }

    /// Someone of our staff asked to be let into `company` (W9.1); with
    /// `open`, an admin of it did, to these Folders alone, until so many
    /// minutes from now (before now for one that is over).
    ///
    /// # Errors
    ///
    /// Returns the database's error.
    pub async fn support(
        company: Ulid,
        staff: i64,
        open: Option<(&[Ulid], i32)>,
    ) -> laravel::Result<Ulid> {
        let id = str::ulid();
        db::query!(
            "INSERT INTO support_accesses (company_id, id, kind, staff_id, ticket, reason, hours, wants_downloads)
             VALUES ({company}, {id}, 'asked', {staff}, 'T-2041', 'A lease opens with an error.', 4, true)"
        )
        .insert()
        .await?;
        let Some((folders, minutes)) = open else {
            return Ok(id);
        };
        let chosen = crate::activity::listed(folders);
        db::query!(
            "INSERT INTO support_access_folders (company_id, access_id, folder_id, acl_folder_id, confidential)
             SELECT {company}, {id}, f.id, f.acl_folder_id, f.confidential FROM folders f
             WHERE f.company_id = {company} AND f.id = ANY (string_to_array({chosen}, ','))"
        )
        .insert()
        .await?;
        db::query!(
            "UPDATE support_accesses SET state = 'open', ends_at = now() + make_interval(mins => {minutes}),
                decided_by = (SELECT m.user_id FROM memberships m JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
                              WHERE m.company_id = {company} AND m.deactivated_at IS NULL AND 'admin' = ANY (r.abilities)
                              ORDER BY m.user_id LIMIT 1)
             WHERE company_id = {company} AND id = {id}"
        )
        .update()
        .await?;
        Ok(id)
    }

    /// Create a person who has not yet opened their verification link.
    ///
    /// # Errors
    ///
    /// Returns the query's error, for example for an address already taken.
    pub async fn unverified_user(name: &str, email: &str) -> laravel::Result<User> {
        create!(User {
            name: name,
            email: email,
            password: PASSWORD
        })
        .await
    }

    /// Sign `user` in through both steps, password then an authenticator
    /// code, enrolling an authenticator first if they have none and saving
    /// recovery codes if they never had any, and return
    /// the last response: its cookies carry the signed-in session. Unlike
    /// `acting_as`, the session is a real one, so a password change ends it.
    ///
    /// # Errors
    ///
    /// Returns an error when the password or the code step is refused.
    pub async fn sign_in(
        app: &Application,
        user: &User,
        password: &str,
    ) -> laravel::Result<TestResponse> {
        let secret = mfa::new_secret();
        let encrypted = mfa::encrypt(&secret)?;
        db::query!(
            "UPDATE users SET mfa_secret = {encrypted}, mfa_confirmed_at = now(), mfa_last_step = NULL
             WHERE id = {user.id}"
        )
        .update()
        .await?;

        let step = app
            .post("/login")
            .form([("email", user.email.as_str()), ("password", password)])
            .await;
        if !redirects_to(&step, "/login/mfa") {
            return Err(laravel::Error::msg("the password step was refused"));
        }

        let code = mfa::code_at(&secret, mfa::now())?;
        let signed_in = app
            .post("/login/mfa")
            .with_cookies_from(&step)
            .form([("code", code.as_str())])
            .await;
        if !signed_in.status().is_redirection() || redirects_to(&signed_in, "/login/mfa") {
            return Err(laravel::Error::msg("the code step was refused"));
        }

        // Someone who never had recovery codes is shown ten and says they
        // have saved them (W1.6, D-144).
        if redirects_to(&signed_in, "/mfa/recovery-codes") {
            let saved = app
                .post("/mfa/recovery-codes")
                .with_cookies_from(&signed_in)
                .form([("saved", "1")])
                .await;
            if !saved.status().is_redirection() || redirects_to(&saved, "/login") {
                return Err(laravel::Error::msg("saving the recovery codes was refused"));
            }
            return Ok(saved);
        }

        Ok(signed_in)
    }

    /// Whether `response` redirects to `path`, written as a path or a full URL.
    fn redirects_to(response: &TestResponse, path: &str) -> bool {
        response
            .headers()
            .get("location")
            .and_then(|to| to.to_str().ok())
            .is_some_and(|to| to == path || to.ends_with(path))
    }

    /// Create a company with its presets (the roles Admin, Staff and Viewer,
    /// and the General Folder, D-151) and return its id.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn company(name: &str, slug: &str) -> laravel::Result<Ulid> {
        let id = str::ulid();
        db::query!("INSERT INTO companies (id, name, slug) VALUES ({id}, {name}, {slug})")
            .insert()
            .await?;
        db::query!("SELECT add_presets({id})").select().await?;
        Ok(id)
    }

    /// Add a role to a company and return its id.
    ///
    /// # Errors
    ///
    /// Returns the query's error, for example for an unknown ability.
    pub async fn role(company: Ulid, name: &str, abilities: &[&str]) -> laravel::Result<Ulid> {
        let id = str::ulid();
        let abilities: Vec<String> = abilities.iter().map(|a| (*a).to_owned()).collect();
        let abilities = serde_json::to_string(&abilities).unwrap_or_default();
        db::query!(
            "INSERT INTO roles (company_id, id, name, abilities)
             SELECT {company}, {id}, {name}, coalesce(array_agg(a), ARRAY[]::text[]) FROM jsonb_array_elements_text({abilities}::jsonb) a"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// Make a user a member of a company, with the company's role of that
    /// name (a preset: "Admin", "Staff" or "Viewer", or one added by [`role`]).
    ///
    /// # Errors
    ///
    /// Returns the query's error, or an error when the company has no such
    /// role.
    pub async fn member(company: Ulid, user_id: i64, role: &str) -> laravel::Result<()> {
        let added = db::query!(
            "INSERT INTO memberships (company_id, user_id, role_id)
             SELECT {company}, {user_id}, id FROM roles WHERE company_id = {company} AND name = {role}"
        )
        .insert()
        .await?;
        if added.rows_affected() != 1 {
            return Err(laravel::Error::msg(format!(
                "the company has no role named {role}"
            )));
        }
        Ok(())
    }

    /// Create a document in the Inbox of a company and return its id.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn document(company: Ulid, title: &str, created_by: i64) -> laravel::Result<Ulid> {
        let id = str::ulid();
        db::query!(
            "INSERT INTO documents (company_id, id, title, created_by) VALUES ({company}, {id}, {title}, {created_by})"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// The company's General Folder (every company starts with one).
    ///
    /// # Errors
    ///
    /// Returns the query's error, or an error when it has none.
    pub async fn general(company: Ulid) -> laravel::Result<Ulid> {
        let id: Option<Ulid> = db::query!(
            "SELECT id FROM folders WHERE company_id = {company} AND parent_id IS NULL AND name = 'General'"
        )
        .scalar()
        .await?;
        id.ok_or_else(|| laravel::Error::msg("the company has no General Folder"))
    }

    /// The id of `company`'s copy of the preset with `key` (W2.3), such as
    /// `contract` or `payment_receipt`.
    ///
    /// # Errors
    ///
    /// Returns the query's error, or an error when it has none.
    pub async fn preset_type(company: Ulid, key: &str) -> laravel::Result<Ulid> {
        let id: Option<Ulid> = db::query!(
            "SELECT id FROM document_types WHERE company_id = {company} AND preset_key = {key}"
        )
        .scalar()
        .await?;
        id.ok_or_else(|| laravel::Error::msg(format!("the company has no preset {key}")))
    }

    /// The id of the field with preset `key` on Document type `type_id`.
    ///
    /// # Errors
    ///
    /// Returns the query's error, or an error when it has none.
    pub async fn preset_field(company: Ulid, type_id: Ulid, key: &str) -> laravel::Result<Ulid> {
        let id: Option<Ulid> = db::query!(
            "SELECT id FROM document_type_fields
             WHERE company_id = {company} AND type_id = {type_id} AND preset_key = {key}"
        )
        .scalar()
        .await?;
        id.ok_or_else(|| laravel::Error::msg(format!("the type has no field {key}")))
    }

    /// Add a Document type of the company's own, named `name`, with one text
    /// field labelled `label`; returns the type's id and the field's.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn custom_type(
        company: Ulid,
        name: &str,
        label: &str,
    ) -> laravel::Result<(Ulid, Ulid)> {
        let (id, field) = (str::ulid(), str::ulid());
        db::query!(
            "INSERT INTO document_types (company_id, id, name) VALUES ({company}, {id}, {name})"
        )
        .insert()
        .await?;
        db::query!(
            "INSERT INTO document_type_fields (company_id, id, type_id, label, kind)
             VALUES ({company}, {field}, {id}, {label}, 'text')"
        )
        .insert()
        .await?;
        Ok((id, field))
    }

    /// Put `name`, a text, on the list of what Document type `type_id` usually
    /// says (W14.13).
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn usual_fact(
        company: Ulid,
        type_id: Ulid,
        name: &str,
        several: bool,
    ) -> laravel::Result<Ulid> {
        let id = str::ulid();
        db::query!(
            "INSERT INTO document_type_facts (company_id, id, type_id, name, kind, several)
             VALUES ({company}, {id}, {type_id}, {name}, 'text', {several})"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// Create a Folder (top-level when `parent` is `None`) and return its id.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn folder(
        company: Ulid,
        parent: Option<Ulid>,
        name: &str,
        restricted: bool,
    ) -> laravel::Result<Ulid> {
        let id = str::ulid();
        db::query!(
            "INSERT INTO folders (company_id, id, parent_id, name, restricted)
             VALUES ({company}, {id}, {parent}, {name}, {restricted})"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// Mark a Folder with its own list Confidential (W2.8). The database
    /// still wants a person, or a role without `admin`, managing it first.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn confidential(company: Ulid, folder: Ulid) -> laravel::Result<()> {
        db::query!(
            "UPDATE folders SET marked_confidential = true
             WHERE company_id = {company} AND id = {folder}"
        )
        .update()
        .await?;
        Ok(())
    }

    /// Have a sensitivity label suggest a Folder when filing (W2.6).
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn suggest(company: Ulid, sensitivity: &str, folder: Ulid) -> laravel::Result<()> {
        db::query!(
            "INSERT INTO sensitivity_folders (company_id, sensitivity, folder_id)
             VALUES ({company}, {sensitivity}, {folder})"
        )
        .insert()
        .await?;
        Ok(())
    }

    /// A filter `owner` saved in `company` (W2.12), shared with everyone
    /// there or theirs alone.
    ///
    /// # Errors
    ///
    /// Returns the insert's error.
    pub async fn filter(
        company: Ulid,
        owner: i64,
        name: &str,
        asked: &serde_json::Value,
        shared: bool,
    ) -> laravel::Result<Ulid> {
        let (id, asked) = (str::ulid(), asked.to_string());
        db::query!(
            "INSERT INTO saved_filters (company_id, id, name, asked, owner_id, private_to)
             VALUES ({company}, {id}, {name}, {asked}::jsonb, {owner}, CASE WHEN NOT {shared} THEN {owner} END)"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// An organisation among a company's Contacts (W6.1), with one contact
    /// person.
    ///
    /// # Errors
    ///
    /// Returns the insert's error.
    pub async fn contact(
        company: Ulid,
        name: &str,
        tin: Option<&str>,
        created_by: i64,
    ) -> laravel::Result<Ulid> {
        let (id, person) = (str::ulid(), str::ulid());
        db::query!(
            "INSERT INTO contacts (company_id, id, name, kind, supplier, tin, created_by)
             VALUES ({company}, {id}, {name}, 'organisation', true, {tin}, {created_by})"
        )
        .insert()
        .await?;
        db::query!(
            "INSERT INTO contact_people (company_id, id, contact_id, place, name, job)
             VALUES ({company}, {person}, {id}, 1, 'Liza Tan', 'Accounts')"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// One of a company's Projects (W6.2).
    ///
    /// # Errors
    ///
    /// Returns the insert's error.
    pub async fn project(
        company: Ulid,
        name: &str,
        code: Option<&str>,
        contact: Option<Ulid>,
        created_by: i64,
    ) -> laravel::Result<Ulid> {
        let id = str::ulid();
        db::query!(
            "INSERT INTO projects (company_id, id, name, code, contact_id, created_by)
             VALUES ({company}, {id}, {name}, {code}, {contact}, {created_by})"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// Grant the company role named `role` a level (`view`, `contribute` or
    /// `manage`) on a Folder, and return the grant's id.
    ///
    /// # Errors
    ///
    /// Returns the query's error, or an error when there is no such role.
    pub async fn grant_role(
        company: Ulid,
        folder: Ulid,
        role: &str,
        level: &str,
    ) -> laravel::Result<Ulid> {
        let id = str::ulid();
        let added = db::query!(
            "INSERT INTO folder_grants (company_id, id, folder_id, role_id, level)
             SELECT {company}, {id}, {folder}, r.id, {level} FROM roles r
             WHERE r.company_id = {company} AND r.name = {role}"
        )
        .insert()
        .await?;
        if added.rows_affected() != 1 {
            return Err(laravel::Error::msg(format!(
                "the company has no role named {role}"
            )));
        }
        Ok(id)
    }

    /// Grant one member a level on a Folder, and return the grant's id.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn grant_person(
        company: Ulid,
        folder: Ulid,
        user_id: i64,
        level: &str,
    ) -> laravel::Result<Ulid> {
        let id = str::ulid();
        db::query!(
            "INSERT INTO folder_grants (company_id, id, folder_id, user_id, level)
             VALUES ({company}, {id}, {folder}, {user_id}, {level})"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// File an Inbox document in a Folder, as a Supporting Document unless
    /// it already has a type (W2.3).
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn file(company: Ulid, document: Ulid, folder: Ulid) -> laravel::Result<()> {
        db::query!(
            "UPDATE documents
             SET status = 'filed', folder_id = {folder}, filed_at = now(),
                 document_type_id = coalesce(document_type_id, (
                     SELECT t.id FROM document_types t
                     WHERE t.company_id = {company} AND t.preset_key = 'supporting_document'))
             WHERE company_id = {company} AND id = {document}"
        )
        .update()
        .await?;
        Ok(())
    }

    /// Add the next Version of a document, with its Original file, and
    /// return the Version's id. Written as the test's own connection, like
    /// every fixture; the app records Versions through `versions::add`.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn version(company: Ulid, document: Ulid, created_by: i64) -> laravel::Result<Ulid> {
        let id = str::ulid();
        db::query!(
            "INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
             VALUES ({company}, {id}, (SELECT storage_folder || '/' || {id} FROM companies WHERE id = {company}), repeat('a', 64), 10, 'application/pdf', 'permit-2026.pdf')"
        )
        .insert()
        .await?;
        db::query!(
            "INSERT INTO versions (company_id, id, document_id, created_by)
             VALUES ({company}, {id}, {document}, {created_by})"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// A file `user` sent, in `status`: `clean` with the Document it became,
    /// or on its way (`quarantined`) or refused (`rejected`) without one.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn upload(
        company: Ulid,
        user: i64,
        filename: &str,
        status: &str,
        document: Option<Ulid>,
    ) -> laravel::Result<Ulid> {
        let id = str::ulid();
        let held = status == "held";
        db::query!(
            "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, document_id, held_for, sha256)
             VALUES ({company}, {id}, {user}, {filename}, 'application/pdf', 10, (SELECT storage_folder || '/k' FROM companies WHERE id = {company}), 'u', {status}, {document},
                     CASE WHEN {held} THEN 'password' END, CASE WHEN {held} THEN repeat('b', 64) END)"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// A Fact (W14.12) that page 1 of the Official Version of `document` says
    /// of `contact`: "Owner", with this value.
    ///
    /// # Errors
    ///
    /// Returns the query's error, also when the Document has no Official
    /// Version.
    pub async fn fact(
        company: Ulid,
        document: Ulid,
        contact: Ulid,
        value: &str,
        by: i64,
    ) -> laravel::Result<Ulid> {
        let id = str::ulid();
        db::query!(
            "INSERT INTO facts (company_id, id, contact_id, name, kind, text_value, recorded_by, source_version_id, source_page)
             SELECT {company}, {id}, {contact}, 'Owner', 'text', {value}, {by}, version_id, 1 FROM version_states
             WHERE document_id = {document} AND state = 'official'"
        )
        .insert()
        .await?;
        db::query!(
            "INSERT INTO fact_sources (company_id, fact_id, version_id, page, added_by)
             SELECT {company}, {id}, version_id, 1, {by} FROM version_states
             WHERE document_id = {document} AND state = 'official'"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// What AI proposes from the Official `version`: that `name` is `value`
    /// (W14.15); its id.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn proposal(
        company: Ulid,
        version: Ulid,
        name: &str,
        value: &str,
    ) -> laravel::Result<Ulid> {
        let id = str::ulid();
        db::query!(
            "INSERT INTO fact_proposals (company_id, id, version_id, page, said)
             VALUES ({company}, {id}, {version}, 1, json_build_object(
                'name', {name}::text, 'kind', 'text', 'value', {value}::text, 'from', NULL, 'until', NULL)::jsonb)"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// The key of the connection that [`connection`] makes.
    #[must_use]
    pub fn key_of(company: Ulid, user: i64) -> String {
        format!("{}{company}{user:0>14}", connections::PREFIX)
    }

    /// A connection (W15.1) that `user` made in `company`, whatever their
    /// role, with these scopes and commas between; its id.
    ///
    /// # Errors
    ///
    /// Returns the database's error.
    pub async fn connection(company: Ulid, user: i64, scopes: &str) -> laravel::Result<Ulid> {
        let (id, key) = (str::ulid(), key_of(company, user));
        let end = &key[key.len() - 4..];
        db::query!(
            "INSERT INTO connections (company_id, id, user_id, name, scopes, key_hash, key_end, created_at, expires_at)
             VALUES ({company}, {id}, {user}, 'Ledger app', string_to_array({scopes}, ','),
                     encode(sha256(convert_to({key}, 'UTF8')), 'hex'), {end},
                     now(), now() + interval '90 days')"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// The software of `connection` is told of everything (W15.2), and
    /// something waits to be told; its secret is nobody's.
    ///
    /// # Errors
    ///
    /// Returns the database's error.
    pub async fn webhook(company: Ulid, connection: Ulid) -> laravel::Result<()> {
        let events: Vec<&str> = Kind::ALL.into_iter().map(Kind::name).collect();
        let events = events.join(",");
        let secret = laravel::crypt::encrypt_string("whsec_bm9ib2R5")?;
        db::query!(
            "INSERT INTO webhooks (company_id, connection_id, url, events, secret)
             VALUES ({company}, {connection}, 'https://books.example.com/', string_to_array({events}, ','), {secret})"
        )
        .insert()
        .await?;
        let (id, contact) = (str::ulid(), str::ulid());
        db::query!(
            "INSERT INTO webhook_events (company_id, id, connection_id, kind, subject_id)
             VALUES ({company}, {id}, {connection}, 'contact.added', {contact})"
        )
        .insert()
        .await?;
        Ok(())
    }

    /// A legal hold (W11.2) on this, as if the admin `by` had placed it.
    ///
    /// # Errors
    ///
    /// Returns the database's error.
    pub async fn hold(
        company: Ulid,
        name: &str,
        what: &str,
        id: Ulid,
        by: i64,
    ) -> laravel::Result<Ulid> {
        let (hold, item) = (str::ulid(), str::ulid());
        db::query!(
            "INSERT INTO holds (company_id, id, name, reason, placed_by)
             VALUES ({company}, {hold}, {name}, 'A case', {by})"
        )
        .insert()
        .await?;
        db::query!(
            "INSERT INTO hold_items (company_id, id, hold_id, document_id, folder_id, contact_id, project_id, added_by)
             SELECT {company}, {item}, {hold},
                    CASE {what} WHEN 'document' THEN {id} END, CASE {what} WHEN 'folder' THEN {id} END,
                    CASE {what} WHEN 'contact' THEN {id} END, CASE {what} WHEN 'project' THEN {id} END, {by}"
        )
        .insert()
        .await?;
        Ok(hold)
    }

    /// A disposal of a Document that waits to be approved (W11.3).
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn disposal(company: Ulid, document: Ulid, by: i64) -> laravel::Result<Ulid> {
        let disposal = str::ulid();
        db::query!(
            "INSERT INTO disposals (company_id, id, prepared_by) VALUES ({company}, {disposal}, {by})"
        )
        .insert()
        .await?;
        db::query!(
            "INSERT INTO disposal_items (company_id, disposal_id, document_id, folder_id)
             SELECT company_id, {disposal}, id, folder_id FROM documents WHERE company_id = {company} AND id = {document}"
        )
        .insert()
        .await?;
        Ok(disposal)
    }

    /// An industry pack that was never published (W13.1).
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn pack(content: &Content, by: i64) -> laravel::Result<Ulid> {
        let (id, draft) = (str::ulid(), serde_json::to_string(content)?);
        db::query!(
            "INSERT INTO packs (id, name, draft, created_by) VALUES ({id}, {content.name}, {draft}::jsonb, {by})"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// The next version of a pack, with `content` as its draft too.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn publish(pack: Ulid, content: &Content, by: i64) -> laravel::Result<()> {
        let draft = serde_json::to_string(content)?;
        db::query!(
            "UPDATE packs SET draft = {draft}::jsonb, name = {content.name} WHERE id = {pack}"
        )
        .update()
        .await?;
        db::query!(
            "INSERT INTO pack_versions (pack_id, number, content, published_by)
             VALUES ({pack}, (SELECT count(*)::int + 1 FROM pack_versions WHERE pack_id = {pack}), {draft}::jsonb, {by})"
        )
        .insert()
        .await?;
        Ok(())
    }

    /// `company` took version 1 of `pack`, whose part `key` is this type of
    /// its own.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn has_pack(
        company: Ulid,
        pack: Ulid,
        (key, document_type): (&str, Ulid),
    ) -> laravel::Result<()> {
        db::query!(
            "INSERT INTO company_packs (company_id, pack_id, number) VALUES ({company}, {pack}, 1)"
        )
        .insert()
        .await?;
        db::query!(
            "INSERT INTO pack_parts (company_id, pack_id, kind, key, document_type_id, number)
             VALUES ({company}, {pack}, 'type', {key}, {document_type}, 1)"
        )
        .insert()
        .await?;
        Ok(())
    }

    /// A comment on a Document (W10.6), as if `by` had written it.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn comment(
        company: Ulid,
        document: Ulid,
        says: &str,
        by: i64,
    ) -> laravel::Result<Ulid> {
        let id = str::ulid();
        db::query!(
            "INSERT INTO comments (company_id, id, document_id, author_id, body)
             VALUES ({company}, {id}, {document}, {by}, {says})"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// A share link to a Version (W12.1), as if `by` had made it an hour
    /// ago, for 7 more days. It opens at `/shared/` and its id twice.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn share_link(
        company: Ulid,
        version: Ulid,
        for_whom: &str,
        by: i64,
    ) -> laravel::Result<Ulid> {
        let id = str::ulid();
        db::query!(
            "INSERT INTO share_links (company_id, id, version_id, user_id, for_whom, token_hash, may_download, created_at, expires_at)
             VALUES ({company}, {id}, {version}, {by}, {for_whom}, encode(sha256(convert_to({id} || {id}, 'UTF8')), 'hex'),
                     true, now() - interval '1 hour', now() + interval '7 days')"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// An upload link (W12.3), as if `by` had made it an hour ago for 5 files
    /// of 50 MB and 7 more days. It opens at `/send/` and its id twice.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn upload_link(company: Ulid, for_whom: &str, by: i64) -> laravel::Result<Ulid> {
        let id = str::ulid();
        db::query!(
            "INSERT INTO upload_links (company_id, id, user_id, for_whom, needed, token_hash, most_files, most_bytes, created_at, expires_at)
             VALUES ({company}, {id}, {by}, {for_whom}, 'Bank statements for October',
                     encode(sha256(convert_to({id} || {id}, 'UTF8')), 'hex'), 5, 52428800,
                     now() - interval '1 hour', now() + interval '7 days')"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// Let a company's people make upload links (W12.3), or stop them.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn receiving(company: Ulid, on: bool) -> laravel::Result<()> {
        db::query!("UPDATE companies SET upload_links = {on} WHERE id = {company}")
            .update()
            .await?;
        Ok(())
    }

    /// The address of `company` for scans (W10.4), and gives what stands
    /// before its `@`.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn mail_address(company: Ulid, by: i64) -> laravel::Result<String> {
        let id = str::ulid();
        // The letters of an id that an address can have.
        let own: String = id
            .to_string()
            .to_lowercase()
            .chars()
            .rev()
            .map(|c| if matches!(c, '0' | '1') { 'x' } else { c })
            .take(12)
            .collect();
        let word = format!("scan-{own}");
        db::query!(
            "INSERT INTO mail_addresses (company_id, id, word, made_by) VALUES ({company}, {id}, {word}, {by})"
        )
        .insert()
        .await?;
        Ok(word)
    }

    /// `email` as an approved sender (W10.4), whose files go to `user`.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn mail_sender(
        company: Ulid,
        email: &str,
        user: i64,
        by: i64,
    ) -> laravel::Result<Ulid> {
        let id = str::ulid();
        db::query!(
            "INSERT INTO mail_senders (company_id, id, email, user_id, created_by) VALUES ({company}, {id}, {email}, {user}, {by})"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// An email from `from` with one file, held for an admin (W10.4).
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn held_mail(company: Ulid, from: &str) -> laravel::Result<Ulid> {
        let id = str::ulid();
        db::query!(
            "INSERT INTO mail_messages (company_id, id, storage_key, from_email, proven, files, state, why)
             VALUES ({company}, {id}, 'arrived/' || {id}, {from}, true, 1, 'held', 'sender')"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// `user` as someone outside `company` with its client portal (W12.2),
    /// as if its admin `by` had invited them and they had accepted.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn outside(company: Ulid, user: &User, by: i64) -> laravel::Result<Ulid> {
        let id = str::ulid();
        db::query!(
            "INSERT INTO outside_people (company_id, id, email, name, invited_by, sent_at, expires_at, accepted_at, user_id, created_at)
             VALUES ({company}, {id}, {user.email}, {user.name}, {by}, now() - interval '2 days', now() + interval '5 days',
                     now() - interval '1 day', {user.id}, now() - interval '2 days')"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// Open a Folder to someone outside (W12.2).
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn open_outside(
        company: Ulid,
        folder: Ulid,
        person: Ulid,
        (downloads, by): (bool, i64),
    ) -> laravel::Result<()> {
        db::query!(
            "INSERT INTO outside_folders (company_id, folder_id, person_id, downloads, opened_by)
             VALUES ({company}, {folder}, {person}, {downloads}, {by})"
        )
        .insert()
        .await?;
        Ok(())
    }

    /// Say who may share a company's Documents outside (W12.1): `nobody`,
    /// `manage` or `contribute`.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn sharing(company: Ulid, by: &str) -> laravel::Result<()> {
        db::query!("UPDATE companies SET share_links = {by} WHERE id = {company}")
            .update()
            .await?;
        Ok(())
    }

    /// A request for a Document of `document_type` (W10.3), for a Contact or
    /// a Project, as if `by` had asked `of` for it.
    ///
    /// # Errors
    ///
    /// Returns the insert's error.
    pub async fn request(
        company: Ulid,
        (to, record): (To, Ulid),
        (document_type, needed): (Ulid, Option<&str>),
        (of, by): (i64, i64),
        due_on: Option<&str>,
    ) -> laravel::Result<Ulid> {
        let id = str::ulid();
        let (contact, project) = to.either(record);
        db::query!(
            "INSERT INTO document_requests (company_id, id, contact_id, project_id, document_type_id, needed,
                                            asked_of, asked_by, due_on)
             VALUES ({company}, {id}, {contact}, {project}, {document_type}, {needed}, {of}, {by},
                     {due_on}::text::date)"
        )
        .insert()
        .await?;
        Ok(id)
    }

    /// A checklist of Document types (W10.3), for Contacts or Projects.
    ///
    /// # Errors
    ///
    /// Returns the insert's error.
    pub async fn checklist(
        company: Ulid,
        name: &str,
        to: To,
        types: &[Ulid],
        by: i64,
    ) -> laravel::Result<Ulid> {
        let (id, is_for) = (str::ulid(), to.name());
        db::query!(
            "INSERT INTO checklists (company_id, id, name, is_for, created_by)
             VALUES ({company}, {id}, {name}, {is_for}, {by})"
        )
        .insert()
        .await?;
        for one in types {
            db::query!(
                "INSERT INTO checklist_types (company_id, checklist_id, document_type_id)
                 VALUES ({company}, {id}, {one})"
            )
            .insert()
            .await?;
        }
        Ok(id)
    }

    /// Move a Version to `state` (`official`, `superseded` through marking
    /// another, `withdrawn` with a reason), through the database's own moves
    /// (W2.2): marking one Official supersedes the Document's current one.
    ///
    /// # Errors
    ///
    /// Returns the query's error, which is the database's refusal of a move
    /// it does not allow.
    pub async fn state(company: Ulid, version: Ulid, state: &str) -> laravel::Result<()> {
        let reason = (state == "withdrawn").then_some("Replaced by a signed copy");
        db::query!(
            "UPDATE version_states SET state = {state}, reason = {reason}
             WHERE company_id = {company} AND version_id = {version}"
        )
        .update()
        .await?;
        Ok(())
    }
}

/// Two companies with look-alike names and the same shape of data, and one
/// person who works for both (W1.11, F1.14). The isolation suite signs her in
/// to the first and tries every route with the second's ids.
///
/// She is the hard case: her records in the other company pass every
/// "created by this user" filter, so only the company filter (row-level
/// security) keeps them out.
pub mod look_alike {
    use laravel::db;
    use laravel::str::{self, Ulid};

    use super::fixtures;
    use crate::links::To;
    use crate::models::User;

    /// One company's side of the pair.
    pub struct Side {
        pub company: Ulid,
        pub name: &'static str,
        /// A colleague who works only for this company.
        pub colleague_email: &'static str,
        /// Every document id in this company.
        pub documents: Vec<Ulid>,
        /// Every upload id in this company, one per status.
        pub uploads: Vec<Ulid>,
        /// Every Folder: General, Contracts, Payroll (Restricted, inside
        /// Contracts), and Personnel (Confidential, managed by the colleague).
        pub folders: Vec<Ulid>,
        /// Every Folder grant.
        pub grants: Vec<Ulid>,
        /// Every Version: the Inbox items' first ones, and the filed
        /// Document's two (Version 1 Official, Version 2 a Draft).
        pub versions: Vec<Ulid>,
        /// The shared person's upload that is ready to file in this company.
        pub ready_upload: Ulid,
        /// Saved filters (W2.12): the shared person's private one, and one the
        /// colleague shares.
        pub filters: Vec<Ulid>,
        /// A Document type of the company's own, Waybill, and its one field,
        /// Driver (W2.3).
        pub document_types: Vec<Ulid>,
        /// Contacts (W6.1): Santos Hardware, and Old Supplier, deleted.
        pub contacts: Vec<Ulid>,
        /// Projects (W6.2): Office renovation, for Santos Hardware, and Old
        /// audit, deleted. Both have the code 2026-001.
        pub projects: Vec<Ulid>,
        /// The export the shared person made two days ago (W9.6).
        pub export: Ulid,
        /// The shared person asks the colleague for a Waybill for the
        /// renovation (W10.3), which has a checklist with that type.
        pub request: Ulid,
        pub checklist: Ulid,
    }

    impl Side {
        /// Every id of this company that a route could be given.
        #[must_use]
        pub fn ids(&self) -> Vec<Ulid> {
            self.documents
                .iter()
                .chain(&self.uploads)
                .chain(&self.folders)
                .chain(&self.grants)
                .chain(&self.versions)
                .chain(&self.document_types)
                .chain(&self.filters)
                .chain(&self.contacts)
                .chain(&self.projects)
                .chain([&self.export, &self.request, &self.checklist])
                .copied()
                .collect()
        }
    }

    /// The pair and the person who works for both.
    pub struct Pair {
        pub both: User,
        pub a: Side,
        pub b: Side,
    }

    /// Create the pair. Both companies get the same file names, titles and
    /// statuses, so a test can tell them apart only by id and company name.
    ///
    /// # Errors
    ///
    /// Returns the first query's error.
    pub async fn create() -> laravel::Result<Pair> {
        let both = fixtures::user("Maria Santos", "maria@bookkeeping.test").await?;
        let a = side(
            &both,
            "Dela Cruz Trading",
            "dela-cruz",
            "jose@delacruz.test",
        )
        .await?;
        let b = side(
            &both,
            "Dela Cruz Trading Corp",
            "dela-cruz-corp",
            "jose@delacruz-corp.test",
        )
        .await?;
        Ok(Pair { both, a, b })
    }

    async fn side(
        both: &User,
        name: &'static str,
        slug: &str,
        colleague_email: &'static str,
    ) -> laravel::Result<Side> {
        let company = fixtures::company(name, slug).await?;
        // Admin in both: every ability, including the Inbox reviewer's (W1.8),
        // so nothing but the company filter keeps the other side out.
        fixtures::member(company, both.id, "Admin").await?;
        let colleague = fixtures::user("Jose Reyes", colleague_email).await?;
        fixtures::member(company, colleague.id, "Staff").await?;

        let mut documents = Vec::new();
        let mut uploads = Vec::new();
        let mut ready_upload = None;
        let mut versions = Vec::new();
        for (user, status) in [
            (both.id, "uploading"),
            // Waits for an admin's decision (W3.3).
            (both.id, "held"),
            (both.id, "quarantined"),
            (both.id, "rejected"),
            (both.id, "clean"),
            (colleague.id, "clean"),
        ] {
            let document = if status == "clean" {
                let document = fixtures::document(company, "Mayor's permit 2026", user).await?;
                versions.push(fixtures::version(company, document, user).await?);
                documents.push(document);
                Some(document)
            } else {
                None
            };
            let upload =
                fixtures::upload(company, user, "permit-2026.pdf", status, document).await?;
            if user == both.id && status == "clean" {
                ready_upload = Some(upload);
            }
            uploads.push(upload);
        }

        // Folders and grants of every kind (W2.7), the same in both.
        let general = fixtures::general(company).await?;
        let contracts = fixtures::folder(company, None, "Contracts", false).await?;
        let payroll = fixtures::folder(company, Some(contracts), "Payroll", true).await?;
        let mut grants = Vec::new();
        grants.push(fixtures::grant_role(company, contracts, "Staff", "contribute").await?);
        grants.push(fixtures::grant_person(company, payroll, colleague.id, "manage").await?);
        grants.push(fixtures::grant_person(company, contracts, both.id, "view").await?);
        // A Confidential folder (W2.8) the shared person, an admin, cannot open.
        let personnel = fixtures::folder(company, None, "Personnel", false).await?;
        grants.push(fixtures::grant_person(company, personnel, colleague.id, "manage").await?);
        fixtures::confidential(company, personnel).await?;
        // A sensitivity label that suggests a Folder (W2.6).
        fixtures::suggest(company, "confidential", contracts).await?;

        let filed = fixtures::document(company, "Lease contract", both.id).await?;
        fixtures::file(company, filed, contracts).await?;
        documents.push(filed);
        let first = fixtures::version(company, filed, both.id).await?;
        fixtures::state(company, first, "official").await?;
        versions.push(first);
        versions.push(fixtures::version(company, filed, both.id).await?);
        let (waybill, driver) = fixtures::custom_type(company, "Waybill", "Driver").await?;
        let consignee = fixtures::usual_fact(company, waybill, "Consignee", false).await?;
        let leases = serde_json::json!({ "reference": "LEASE" });
        let filters = vec![
            fixtures::filter(company, both.id, "My leases", &leases, false).await?,
            fixtures::filter(company, colleague.id, "Our leases", &leases, true).await?,
        ];

        let tin = Some("12345678900000");
        let contacts = vec![
            fixtures::contact(company, "Santos Hardware", tin, both.id).await?,
            fixtures::contact(company, "Old Supplier", None, both.id).await?,
        ];
        let (gone, admin) = (contacts[1], both.id);
        db::query!(
            "UPDATE contacts SET deleted_at = now() - interval '1 hour', deleted_by = {admin}
             WHERE company_id = {company} AND id = {gone}"
        )
        .update()
        .await?;

        // The deleted one first: it gives its code back.
        let code = Some("2026-001");
        let audit = fixtures::project(company, "Old audit", code, None, both.id).await?;
        db::query!(
            "UPDATE projects SET deleted_at = now() - interval '1 hour', deleted_by = {admin}
             WHERE company_id = {company} AND id = {audit}"
        )
        .update()
        .await?;
        let santos = Some(contacts[0]);
        let renovation =
            fixtures::project(company, "Office renovation", code, santos, both.id).await?;

        let export = str::ulid();
        db::query!(
            "INSERT INTO company_exports (company_id, id, asked_by, asked_at, state, storage_key, size_bytes, documents, files, problems, until)
             SELECT id, {export}, {admin}, now() - interval '2 days', 'ready', storage_folder || '/export.zip', 1000, 4, 6, 0,
                    now() + interval '5 days'
             FROM companies WHERE id = {company}"
        )
        .insert()
        .await?;

        let to = (To::Project, renovation);
        let waybills = (waybill, Some("Signed by the driver"));
        let request =
            fixtures::request(company, to, waybills, (colleague.id, both.id), None).await?;
        let checklist =
            fixtures::checklist(company, "Works", To::Project, &[waybill], both.id).await?;
        db::query!(
            "INSERT INTO record_checklists (company_id, checklist_id, project_id)
             VALUES ({company}, {checklist}, {renovation})"
        )
        .insert()
        .await?;

        // An admin approves Waybills; and the lease's Draft was asked to be
        // approved once, which was stopped (W10.1).
        db::query!(
            "INSERT INTO document_type_steps (company_id, type_id, position, role_id)
             SELECT company_id, {waybill}, 1, id FROM roles WHERE company_id = {company} AND name = 'Admin'"
        )
        .insert()
        .await?;
        let (approval, draft, colleague_id) =
            (str::ulid(), versions[versions.len() - 1], colleague.id);
        db::query!(
            "INSERT INTO approvals (company_id, id, version_id, document_type_id, state, asked_by, ended_by, ended_at)
             SELECT company_id, {approval}, {draft}, document_type_id, 'cancelled', {colleague_id}, {colleague_id}, now()
             FROM documents WHERE company_id = {company} AND id = {filed}"
        )
        .insert()
        .await?;
        db::query!(
            "INSERT INTO approval_steps (company_id, approval_id, position, role_id)
             SELECT company_id, {approval}, 1, id FROM roles WHERE company_id = {company} AND name = 'Admin'"
        )
        .insert()
        .await?;

        Ok(Side {
            company,
            name,
            colleague_email,
            documents,
            uploads,
            folders: vec![general, contracts, payroll, personnel],
            grants,
            versions,
            ready_upload: ready_upload.expect("a clean upload by the shared person"),
            document_types: vec![waybill, driver, consignee],
            filters,
            contacts,
            projects: vec![renovation, audit],
            export,
            request,
            checklist,
        })
    }
}
