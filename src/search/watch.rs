//! How search does, for us (W4.7, D-205): how many searches a day, how often
//! nothing was found or it took long, and how much text there is. What was
//! searched for, and by whom, is written nowhere (D-067): the database takes
//! counts alone (`database/sql/0061_search_counts.sql`).
//!
//! [`watched`] sets them beside the triggers of D-064, which say when Search
//! needs an engine of its own (W16.1).

use std::collections::BTreeMap;
use std::time::Duration;

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use laravel::time::civil::Date;
use laravel::time::{Span, ToSpan};
use serde::Serialize;

use super::Answer;
use crate::{details, tenancy};

/// A week with fewer searches says nothing yet about how often.
pub const ENOUGH: i64 = 100;

/// More searchable text than this is a trigger: 20 GB.
pub const MOST_TEXT: i64 = 20 << 30;

/// Add one search to today's counts of the open transaction's company. The
/// next pages of the same answer are no search of their own.
///
/// # Errors
///
/// Returns the database's error.
pub async fn count(
    tx: &mut Transaction<'_>,
    answer: &Answer,
    took: Duration,
) -> laravel::Result<()> {
    // Nor what our staff search for in it, who may only read (W9.1).
    if answer.asked.page.is_some_and(|page| page > 1) || tenancy::is_reading() {
        return Ok(());
    }
    let today = details::today()?;
    let found_nothing = answer.total == 0;
    let ms = i32::try_from(took.as_millis()).unwrap_or(i32::MAX);
    db::query!(tx, "SELECT count_search({today}, {found_nothing}, {ms})")
        .select()
        .await?;
    Ok(())
}

/// Write down how much text the open transaction's company has to search.
///
/// # Errors
///
/// Returns the database's error.
pub async fn measure_text(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let today = details::today()?;
    db::query!(tx, "SELECT measure_text({today})")
        .select()
        .await?;
    Ok(())
}

/// The searches of some days.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub searches: i64,
    pub found_nothing: i64,
    pub over_500_ms: i64,
    pub over_1500_ms: i64,
}

impl Counts {
    const fn add(&mut self, other: Self) {
        self.searches += other.searches;
        self.found_nothing += other.found_nothing;
        self.over_500_ms += other.over_500_ms;
        self.over_1500_ms += other.over_1500_ms;
    }
}

/// Whether a trigger of D-064 holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    Holds,
    DoesNot,
    /// Too few searches in one of the two weeks, or no measure yet.
    TooEarly,
}

#[derive(Debug, Serialize)]
pub struct Day {
    pub day: Date,
    #[serde(flatten)]
    pub counts: Counts,
}

#[derive(Debug, Serialize)]
pub struct Company {
    pub id: Ulid,
    pub name: String,
    #[serde(flatten)]
    pub counts: Counts,
    pub text_bytes: Option<i64>,
}

/// What the staff console shows: two whole weeks up to yesterday, and today.
#[derive(Debug, Serialize)]
pub struct Watched {
    pub last_week: Counts,
    pub week_before: Counts,
    pub text_bytes: Option<i64>,
    /// More than one search in twenty took over a second and a half.
    pub slow: Trigger,
    /// More than one in ten found nothing.
    pub nothing: Trigger,
    pub text: Trigger,
    /// The newest first.
    pub days: Vec<Day>,
    /// The one that searches most first.
    pub companies: Vec<Company>,
}

#[derive(db::FromRow)]
struct Row {
    company_id: Ulid,
    company: String,
    day: Date,
    searches: i64,
    found_nothing: i64,
    over_500_ms: i64,
    over_1500_ms: i64,
    text_bytes: Option<i64>,
}

/// The counts of every company, for our staff.
///
/// # Errors
///
/// Returns the database's error.
pub async fn watched() -> laravel::Result<Watched> {
    let today = details::today()?;
    let ago =
        |days: i64| -> laravel::Result<Date> { Ok(today.checked_sub(Span::new().days(days))?) };
    let (last_week, since) = (ago(7)?, ago(14)?);
    let rows = db::query!(
        "SELECT company_id, company, day, searches, found_nothing, over_500_ms, over_1500_ms, text_bytes
         FROM console_search_counts({since}) ORDER BY day"
    )
    .select_as::<Row>()
    .await?;

    let mut days: BTreeMap<Date, Counts> = BTreeMap::new();
    let mut day = since;
    while day <= today {
        days.insert(day, Counts::default());
        day = day.checked_add(1.day())?;
    }
    let mut companies: BTreeMap<Ulid, Company> = BTreeMap::new();
    let mut weeks = [Counts::default(); 2];
    for row in rows {
        let counts = Counts {
            searches: row.searches,
            found_nothing: row.found_nothing,
            over_500_ms: row.over_500_ms,
            over_1500_ms: row.over_1500_ms,
        };
        days.entry(row.day).or_default().add(counts);
        if row.day < today {
            weeks[usize::from(row.day < last_week)].add(counts);
        }
        let company = companies.entry(row.company_id).or_insert_with(|| Company {
            id: row.company_id,
            name: row.company,
            counts: Counts::default(),
            text_bytes: None,
        });
        company.counts.add(counts);
        // The rows come by day, so the last measure stays.
        company.text_bytes = row.text_bytes.or(company.text_bytes);
    }

    let text_bytes = companies
        .values()
        .filter_map(|company| company.text_bytes)
        .reduce(|all, one| all + one);
    let mut companies: Vec<Company> = companies.into_values().collect();
    companies.sort_by_key(|one| (-one.counts.searches, one.name.to_lowercase()));
    Ok(Watched {
        last_week: weeks[0],
        week_before: weeks[1],
        text_bytes,
        slow: more_than_one_in(20, weeks.map(|week| (week.over_1500_ms, week.searches))),
        nothing: more_than_one_in(10, weeks.map(|week| (week.found_nothing, week.searches))),
        text: match text_bytes {
            None => Trigger::TooEarly,
            Some(bytes) if bytes > MOST_TEXT => Trigger::Holds,
            Some(_) => Trigger::DoesNot,
        },
        days: days
            .into_iter()
            .rev()
            .map(|(day, counts)| Day { day, counts })
            .collect(),
        companies,
    })
}

/// A trigger holds after two weeks of it in a row.
fn more_than_one_in(many: i64, weeks: [(i64, i64); 2]) -> Trigger {
    if weeks.iter().any(|(_, searches)| *searches < ENOUGH) {
        Trigger::TooEarly
    } else if weeks.iter().all(|(such, searches)| such * many > *searches) {
        Trigger::Holds
    } else {
        Trigger::DoesNot
    }
}
