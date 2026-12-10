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
            ("APP_DEBUG", "true"),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("FEATURE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("QUEUE_CONNECTION", "sync"),
            ("SESSION_DRIVER", "memory"),
            ("SESSION_LIFETIME", "60"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
        ])
        .refresh_database()
}

/// Test fixtures. They write as the test's database connection, outside the
/// company guard, the way provisioning would.
pub mod fixtures {
    use laravel::db;
    use laravel::str::{self, Ulid};

    /// Create a company and return its id.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn company(name: &str, slug: &str) -> laravel::Result<Ulid> {
        let id = str::ulid();
        db::query!("INSERT INTO companies (id, name, slug) VALUES ({id}, {name}, {slug})")
            .insert()
            .await?;
        Ok(id)
    }

    /// Make a user a member of a company.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn member(company: Ulid, user_id: i64, role: &str) -> laravel::Result<()> {
        db::query!(
            "INSERT INTO memberships (company_id, user_id, role) VALUES ({company}, {user_id}, {role})"
        )
        .insert()
        .await?;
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
    use laravel::model::create;
    use laravel::str::{self, Ulid};

    use super::fixtures;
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
        /// The shared person's upload that is ready to file in this company.
        pub ready_upload: Ulid,
    }

    impl Side {
        /// Every id of this company that a route could be given.
        #[must_use]
        pub fn ids(&self) -> Vec<Ulid> {
            self.documents
                .iter()
                .chain(&self.uploads)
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
        let both = create!(User {
            name: "Maria Santos",
            email: "maria@bookkeeping.test",
            password: "correct horse battery"
        })
        .await?;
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
        fixtures::member(company, both.id, "member").await?;
        let colleague = create!(User {
            name: "Jose Reyes",
            email: colleague_email,
            password: "correct horse battery"
        })
        .await?;
        fixtures::member(company, colleague.id, "member").await?;

        let mut documents = Vec::new();
        let mut uploads = Vec::new();
        let mut ready_upload = None;
        for (user, status) in [
            (both.id, "uploading"),
            (both.id, "quarantined"),
            (both.id, "rejected"),
            (both.id, "clean"),
            (colleague.id, "clean"),
        ] {
            let upload = str::ulid();
            let document = if status == "clean" {
                let document = fixtures::document(company, "Mayor's permit 2026", user).await?;
                db::query!(
                    "INSERT INTO document_versions (company_id, document_id, version, storage_key, sha256, size_bytes, mime_type, created_by)
                     VALUES ({company}, {document}, 1, 'k', repeat('a', 64), 10, 'application/pdf', {user})"
                )
                .insert()
                .await?;
                documents.push(document);
                Some(document)
            } else {
                None
            };
            db::query!(
                "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, document_id)
                 VALUES ({company}, {upload}, {user}, 'permit-2026.pdf', 'application/pdf', 10, 'k', 'u', {status}, {document})"
            )
            .insert()
            .await?;
            if user == both.id && status == "clean" {
                ready_upload = Some(upload);
            }
            uploads.push(upload);
        }

        let filed = fixtures::document(company, "Lease contract", both.id).await?;
        db::query!(
            "UPDATE documents SET status = 'filed', filed_by = {both.id}, filed_at = now() WHERE company_id = {company} AND id = {filed}"
        )
        .update()
        .await?;
        documents.push(filed);

        Ok(Side {
            company,
            name,
            colleague_email,
            documents,
            uploads,
            ready_upload: ready_upload.expect("a clean upload by the shared person"),
        })
    }
}
