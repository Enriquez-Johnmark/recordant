---
name: queues-and-workflows
description: Builds queued jobs, durable workflows, events, listeners and scheduled tasks in Recordant's Laravel for Rust code, including the separate scanning worker. Use when adding or changing jobs under src/jobs/, workflows, events, listeners or scheduled tasks.
---

# Queues, workflows, events and scheduling in Recordant

Adapted from the Laravel for Rust starter template's skill (see `../README.md`). Read `queues.md`, `workflows.md`, `events.md`, `scheduling.md` and `tasks.md` in the installed docs.

## Choosing the primitive

- **Queued job** (`src/jobs/`): work off the request, with retries and durability, such as scanning an upload or building an export.
- **Workflow**: multi-step processes that span hours or days, or wait for outside events.
- **Event and listener**: side effects decoupled from the main action.
- **`laravel::task`**: light in-process concurrency without durability.

## Rules

- `#[job]`, `#[workflow]`, `#[listener]`, `#[command]` and `#[schedule::tasks]` are found only in modules that compile. Declare every new module in `src/lib.rs` or the parent `mod.rs`. A forgotten `mod` line silently drops the file.
- Store owned values or ids in job structs, never references. Derive `Queueable`.
- **In Recordant:** every job that touches company data carries the company's `Ulid` (`company_id`) and does all its database work inside `tenancy::within(self.company_id, ...)`. A job without a company never touches data (W1.2).
- **In Recordant:** jobs can run more than once. Make them idempotent: check the row's state first (`if upload.status != "quarantined" { return Ok(()) }`), and use content-addressed or fixed storage keys so a retry writes the same object.
- **In Recordant:** file handling runs on the separate worker, on its own queue (`queue = "scan"`), never in the web process. Only the worker holds the documents bucket keys (D-122 criterion 2, D-099). It logs in to the database as `recordant_worker` and has no `APP_KEY`, mail or web settings (W3.5, D-189): its jobs use `tenancy::within_for_worker`, and what they need of a table is granted by column in a new migration. A job on another queue than `scan` runs elsewhere, because the database shows the worker no other.
- **In Recordant:** dispatch inside `tenancy::within` so the job is queued only if the transaction commits.
- Workflows must be deterministic on replay: wrap side effects in `run.step(...)`, and never block with `tokio::time::sleep`.
- Keep scheduled callbacks thin: dispatch a job or call an action, so the logic is tested directly.
- Tests run jobs on the `sync` connection unless you fake the queue (`let queue = queue::fake();`, always bound to a name).

## Tests

Test a job directly with `app.job(MyJob { ... }).await.assert_succeeded()`, and also cover:
- running it twice (idempotent);
- a row that belongs to another company (nothing touched);
- the failure path (what is recorded, what stays in quarantine).
