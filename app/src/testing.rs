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
