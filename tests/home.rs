use app::testing::fixtures;
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_welcome_page_renders(app: Application) {
    app.get("/").await.assert_ok().assert_see("Recordant");
}

/// An address that is none of ours is told as any other 404 (D-056): a page
/// with a way back, for someone signed in or not, and never the bare text of
/// the framework.
#[laravel::test]
async fn an_address_that_is_not_there_is_a_page_with_a_way_back(
    app: Application,
) -> laravel::Result<()> {
    let alice = fixtures::user("Alice", "alice@acme.test").await?;
    for page in [
        app.get("/nothing-here").await,
        app.get("/nothing-here").acting_as(&alice).await,
    ] {
        page.assert_not_found();
        page.assert_inertia().component("Error");
    }
    Ok(())
}
