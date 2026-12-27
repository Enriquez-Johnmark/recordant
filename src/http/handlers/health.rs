//! Whether Recordant works, for a monitor outside our servers (W7.6, D-208).
//! Anyone may ask, so it says yes or no and never what is wrong.

use laravel::http::StatusCode;

use crate::servers;

pub async fn show() -> (StatusCode, &'static str) {
    match servers::healthy().await {
        Ok(true) => (StatusCode::OK, "ok"),
        Ok(false) => (StatusCode::SERVICE_UNAVAILABLE, "not ok"),
        Err(error) => {
            laravel::report(error);
            (StatusCode::SERVICE_UNAVAILABLE, "not ok")
        }
    }
}
