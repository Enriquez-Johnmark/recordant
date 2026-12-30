//! Commands about what is sent to AI (W14.1, D-259).

use laravel::config::Section;
use laravel::console::{Console, command};
use laravel::db;
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::time::civil::Date;

use crate::ai::{self, Ai, Dollars};

#[derive(db::FromRow)]
struct Company {
    id: Ulid,
    name: String,
}

async fn companies() -> laravel::Result<Vec<Company>> {
    db::query!(
        "SELECT id, name FROM console_companies() WHERE deleted_at IS NULL ORDER BY lower(name), id"
    )
    .select_as()
    .await
}

/// Tell the admins of a company that reached its limit for AI this month.
#[command("ai:watch")]
pub async fn watch(settings: Section<Ai>) -> laravel::Result<u8> {
    if !settings.on {
        return Ok(0);
    }
    for company in companies().await? {
        // One company's failure keeps no other from being told.
        if let Err(error) = ai::tell(company.id, settings.limit).await {
            laravel::report(error);
        }
    }
    Ok(0)
}

/// What each company used of AI in a month, to compare with the provider's own numbers, which are in UTC.
#[command("ai:used")]
pub async fn used(
    /// The month, such as 2027-01; this one when left out.
    month: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let first = match &month {
        None => laravel::now().in_tz("UTC")?.date().first_of_month(),
        Some(month) => match format!("{month}-01").parse::<Date>() {
            Ok(first) => first,
            Err(_) => {
                console.error(format!("`{month}` is not a month, such as 2027-01."));
                return Ok(1);
            }
        },
    };
    let end = first.checked_add(1.month())?;
    let (mut input, mut output, mut nanos) = (0, 0, 0);
    for company in companies().await? {
        for used in ai::used(company.id, &first.to_string(), &end.to_string()).await? {
            console.line(format!(
                "{} ({}), {}: {} answered, {} tokens sent, {} tokens answered, US${}{}",
                company.name,
                company.id,
                used.feature,
                used.requests,
                used.input_tokens,
                used.output_tokens,
                Dollars(used.nanos),
                if used.unsure > 0 {
                    format!("; {} without an answer counted in full", used.unsure)
                } else {
                    String::new()
                },
            ));
            input += used.input_tokens;
            output += used.output_tokens;
            nanos += used.nanos;
        }
    }
    console.line(format!(
        "All: {input} tokens sent, {output} tokens answered, US${}",
        Dollars(nanos)
    ));
    Ok(0)
}
