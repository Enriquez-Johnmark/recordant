# With 100,000 Documents

What the main pages read and how long they take in a company with 100,000 Documents, 133,000 Versions and 300,000 Activity log entries, beside a second company a tenth that size (Q5, D-174). Measured on 22 December 2026 by [`scripts/large-database.sh`](../../scripts/large-database.sh), with everything made up, on a development machine. GitHub measures again every week and when the code behind it changes: the run's summary has the newest table, and its `large-results` the full plans.

- **Admin** opens a Folder with 5,000 Documents; **Team** is someone in one of ten teams, in the largest Folder they may add to.
- **Slowest** is the slowest of eleven openings, after one to warm up. The limit is one second.
- **Queries** counts those inside database functions too.
- **Most rows read** is the most one query read of a large table. The limit is a tenth of the Documents, except for looking for words in titles, which reads every title until there is a search index (W4.4).

Before the fixes of D-174, the Activity page took 3 seconds and stopped answering at the eleventh opening, a Folder's list took up to 1.1 seconds, and the Inbox, Trash and a Document's page each read all 100,000 Documents.

| Who | Page | Slowest | Queries | Most rows read of a large table |
|---|---|---|---|---|
| Admin | `/inbox` | 129 ms | 113 | 60 of `uploads` (Index Scan on uploads_by_document) |
| Admin | `/folders?folder=…` | 406 ms | 53 | 6,666 of `versions` (Index Scan on versions_id_with_document) |
| Admin | `/folders?folder=…&page=3` | 425 ms | 53 | 6,666 of `versions` (Index Scan on versions_id_with_document) |
| Admin | `/folders?folder=…&sort=amount&direction=desc` | 415 ms | 53 | 6,666 of `versions` (Index Scan on versions_id_with_document) |
| Admin | `/folders?folder=…&sort=reference` | 419 ms | 53 | 6,666 of `versions` (Index Scan on versions_id_with_document) |
| Admin | `/folders?folder=…&official=yes&dated_from=2021-01-01&expired=no` | 352 ms | 53 | 6,666 of `versions` (Index Scan on versions_id_with_document) |
| Admin | `/folders?folder=…&reference=ref-1` | 348 ms | 53 | 6,666 of `versions` (Index Scan on versions_id_with_document) |
| Admin | `/documents/…` | 165 ms | 279 | 3 of `activity_log` (Index Scan on activity_log_by_subject) |
| Admin | `/documents/…/related?text=invoice` | 285 ms | 27 | 99,198 of `documents` (Index Scan on documents_in_folder_index) |
| Admin | `/contacts` | 54 ms | 39 | none |
| Admin | `/contacts?q=santos&role=client` | 50 ms | 39 | none |
| Admin | `/contacts/…` | 46 ms | 42 | 0 of `activity_log` (Index Scan on activity_log_by_subject) |
| Admin | `/projects` | 51 ms | 39 | none |
| Admin | `/projects?q=P-12&status=active` | 47 ms | 39 | none |
| Admin | `/projects/…` | 42 ms | 41 | 0 of `activity_log` (Index Scan on activity_log_by_subject) |
| Admin | `/account` | 33 ms | 32 | none |
| Admin | `/folders?folder=…&type=…` | 316 ms | 55 | 6,666 of `versions` (Index Scan on versions_id_with_document) |
| Admin | `/folders?folder=…&tab=access` | 166 ms | 492 | 0 of `documents` (Index Only Scan on documents_in_folder_index) |
| Admin | `/trash` | 228 ms | 1040 | 1,000 of `documents` (Index Scan on documents_trash_index) |
| Admin | `/activity` | 112 ms | 44 | 51 of `activity_chain` (Index Scan on activity_chain_pkey) |
| Admin | `/activity?kind=access` | 113 ms | 44 | 151 of `activity_chain` (Index Scan on activity_chain_pkey) |
| Admin | `/activity?person=5` | 160 ms | 44 | 9,292 of `activity_chain` (Index Scan on activity_chain_pkey) |
| Admin | `/activity?kind=access&person=5&from=2020-01-01` | 112 ms | 44 | 1,492 of `activity_log` (Index Scan on activity_log_by_actor) |
| Admin | `/activity?kind=people` | 78 ms | 43 | 0 of `activity_log` (Index Only Scan on activity_log_by_actor) |
| Admin | `/activity?about=…` | 102 ms | 46 | 3 of `activity_chain` (Index Scan on activity_chain_document_index) |
| Admin | `/activity?from=2020-01-01&to=2020-02-01` | 104 ms | 43 | 0 of `activity_log` (Index Only Scan on activity_log_by_actor) |
| Admin | `/people` | 96 ms | 262 | none |
| Admin | `/roles` | 47 ms | 39 | none |
| Admin | `/document-types` | 96 ms | 43 | 0 of `documents` (Index Only Scan on documents_in_folder_index) |
| Admin | `/company-settings` | 43 ms | 39 | none |
| Team | `/folders?folder=…` | 124 ms | 52 | 288 of `versions` (Index Scan on versions_id_with_document) |
| Team | `/folders?folder=…&sort=amount&direction=desc` | 124 ms | 52 | 288 of `versions` (Index Scan on versions_id_with_document) |
| Team | `/folders?folder=…&sort=reference` | 132 ms | 52 | 288 of `versions` (Index Scan on versions_id_with_document) |
| Team | `/folders?folder=…&official=yes&dated_from=2021-01-01&expired=no` | 121 ms | 52 | 288 of `versions` (Index Scan on versions_id_with_document) |
| Team | `/folders?folder=…&reference=ref-1` | 122 ms | 52 | 288 of `versions` (Index Scan on versions_id_with_document) |
| Team | `/documents/…` | 122 ms | 279 | 3 of `activity_log` (Index Scan on activity_log_by_subject) |
| Team | `/documents/…/related?text=invoice` | 97 ms | 27 | 37,976 of `documents` (Index Scan on documents_in_folder_index) |
| Team | `/contacts` | 56 ms | 40 | none |
| Team | `/contacts?q=santos&role=client` | 54 ms | 40 | none |
| Team | `/contacts/…` | 50 ms | 43 | 0 of `activity_log` (Index Scan on activity_log_by_subject) |
| Team | `/projects` | 58 ms | 40 | none |
| Team | `/projects?q=P-12&status=active` | 54 ms | 40 | none |
| Team | `/projects/…` | 47 ms | 42 | 0 of `activity_log` (Index Scan on activity_log_by_subject) |
| Team | `/account` | 30 ms | 32 | none |

## Exporting all of it

Timed once, by hand, on 2026-12-30, in an environment with 4 cores: `company:export` (W7.3) for the large company, with 100,060 Documents, 133,393 files and 300,000 entries of the Activity log.

- **The lists** took about 100 seconds, 918 MB on disk and 131 MB of memory. The export a company makes itself (W9.6) writes the same lists to the web server's disk first, in `/var/lib/recordant`, which has 20 GB for everything.
- **The files** are fetched one after the other. The made-up company has none in storage, so only asking for each was timed: about 80 a second here, or 27 minutes for all of them. How long real files take depends on their size and on AWS, and is not known. An export a company makes itself may take 12 hours (`src/jobs/make_export.rs`).
