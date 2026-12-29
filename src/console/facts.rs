//! `facts:read`, every minute: has the model on our server read the Facts it
//! has not (W14.18, D-246). See `super::schedule`.

use laravel::config::Section;
use laravel::console::{Console, command};

use crate::fact_search;
use crate::meaning::Meaning;

/// Read what new Facts mean, so that they are found by it.
#[command("facts:read")]
pub async fn read(meaning: Section<Meaning>, console: &mut Console) -> laravel::Result<u8> {
    let read = fact_search::read_waiting(&meaning).await?;
    if read > 0 {
        console.info(format!("Facts read: {read}"));
    }
    Ok(0)
}
