//! Takes the NUL characters out of what a request sends (Q4, D-167).
//! PostgreSQL's text holds none, so one inside a name or a filter was a
//! server error; here every form and address is spared it, before its rules
//! are checked. Passwords stay as typed, as the framework's own trimming
//! leaves them.

use laravel::http::{Next, Request, Response, middleware};
use serde_json::Value;

/// Never touched: these are hashed as they are, not stored as text.
const PASSWORDS: [&str; 3] = ["password", "password_confirmation", "current_password"];

#[middleware]
pub async fn without_nul(mut request: Request, next: Next) -> Response {
    request.transform_input(|input| {
        for (name, value) in input.iter_mut() {
            if !PASSWORDS.contains(&name.as_str()) {
                clean(value);
            }
        }
    });
    next.run(request).await
}

fn clean(value: &mut Value) {
    match value {
        Value::String(text) => text.retain(|c| c != '\0'),
        Value::Array(values) => values.iter_mut().for_each(clean),
        Value::Object(values) => values.values_mut().for_each(clean),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}
