---
name: validation-and-input
description: Validates request bodies, query strings, forms, uploads and custom rules in Recordant's Laravel for Rust code. Use when defining #[laravel::input] or #[laravel::query] structs, validating requests, handling PATCH updates, or writing custom validation rules.
---

# Validation and typed request input

Adapted from the Laravel for Rust starter template's skill (see `../README.md`). Read `validation.md` and `requests.md` in the installed docs for the full rule catalogue.

## Rules

- Never use Axum's `Form<T>`, `Json<T>` or `Query<T>`: they skip Laravel's error handling. Use `Valid<T>` with `#[laravel::input]` for bodies, and the framework's `Query<T>` with `#[laravel::query]` for query strings.
- Body and query string are separate: `Valid<T>` reads only the body, `Query<T>` only the query string.
- `Valid<T>` consumes the body, so it is the handler's **last** argument. Use `ValidRequest<T>` when you also need `Request`.
- Every `#[laravel::input]` struct declares who may submit it: `#[validate(authenticated)]`, `#[validate(anyone)]` or an `authorize` hook. Without one it doesn't compile.
- Rule arguments use parentheses: `max_length(255)`, `min_value(1)`, `one_of("official", "draft")`. Rust field types replace type rules.
- Use `Option<T>` for nullable fields, and `Sometimes<T>` for partial updates where "missing" means "keep".
- Use `laravel::numeric::Decimal`, never `f64`, for money and exact decimals.
- For custom checks inside a handler, use `invalid!(field => "Message.")` so the error lands on the right form field.
- **In Recordant:** validate against server-side lists, never values the browser sends as allowed. For example, document types are checked against `DOCUMENT_TYPES`.
- **In Recordant:** parse ids in routes as `Params<Ulid>`. A malformed id never reaches a query.
- **In Recordant:** never accept a `company_id` from a form, query string or JSON. The company comes from `tenancy::current_company`.
- **In Recordant:** dates from forms arrive as `YYYY-MM-DD` text. Parse them with `laravel::time::civil::Date` and store them as `date`, not as timestamps (W1.12).
- Put a one-off custom rule in the handler that uses it, and reused rules in `src/rules.rs`.

## Tests

For every input struct, test at least one invalid value per rule that matters, asserting the error is on the expected field (`.assert_invalid(...)`). Also test the happy path, asserting what was stored.
