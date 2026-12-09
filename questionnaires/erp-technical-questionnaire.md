# Officetul Technical Questionnaire

> **Retired (D-115, 2026-12-09).** The Officetul agreement is cancelled, so this questionnaire will not be sent. Kept for history.

**Purpose:** the document management module will be built inside Officetul. The repository isn't available until design is done, so these answers let us design the module to fit Officetul instead of guessing. A design review against the real code follows once access is granted (decision D-013).

**From:** the project owner. **To:** whoever builds or maintains Officetul. **How your answers will be used:** they go into the design documents in this planning repository. No code or credentials are needed. Please don't include passwords, keys or client data.

## How to answer

About 20–30 minutes. Short answers are fine. "I don't know" is useful too: mark anything you're unsure of rather than skipping it.

## Multi-tenancy

### 1. How does Officetul keep each client's data separate?
For example: one database with a `tenant_id` (or `company_id`) column on every table, a separate database per client, or a package such as `stancl/tenancy` or `spatie/laravel-multitenancy`.

_Why this matters: the DMS must isolate files, search results and background jobs in exactly the same way, or one client could see another's documents._

>

### 2. How does Officetul know which client a request belongs to?
For example: subdomain (`client.officetul.com`), custom domain, URL path, or the logged-in user's company.

>

### 3. Can one user belong to more than one client company?

>

## Application structure

### 4. Which versions are in use: PHP, Laravel, Inertia, React, MySQL (or MariaDB), Node?

>

### 5. How are apps such as Accounting and Inventory organised in the code?
For example: folders under `app/`, a modules package such as `nwidart/laravel-modules`, or separate Composer packages. How is an app added to the main menu?

>

### 6. Do any Officetul apps already let users attach files to records (e.g. a receipt on an expense)? If yes, where are those files stored?

>

## Users and permissions

### 7. How do users log in?
For example: Breeze, Jetstream, Fortify, custom, or SSO. Is two-factor authentication available?

>

### 8. How are roles and permissions managed?
For example: `spatie/laravel-permission`, a custom table, or per-app permissions. Can a client admin create their own roles?

_Why this matters: document access (who can see which folder) has to plug into the same permission system._

>

### 9. Is there an existing activity or audit log?
For example: `spatie/laravel-activitylog` or a custom log. What does it record?

>

## Infrastructure

### 10. Where are uploaded files stored today?
For example: the server's local disk, Amazon S3, DigitalOcean Spaces, or another S3-compatible service. Are files separated by client?

>

### 11. Are background jobs and queues used?
Which driver (database, Redis)? Are workers kept running (Supervisor, Horizon)? Is the scheduler (`schedule:run`) set up?

_Why this matters: OCR and virus scanning must run in the background, not while the user waits._

>

### 12. Where is Officetul hosted, and on how many servers?
Provider, rough server size (CPU, RAM, disk), operating system, and who manages it.

>

### 13. How are the database and files backed up, how often, and where to? Has anyone ever restored from a backup to test it?

>

### 14. Does Officetul send or receive email? Which service (SMTP provider, Mailgun, SES, Postmark…)?

>

### 15. Is any search engine used (MySQL FULLTEXT, Laravel Scout, Meilisearch, Elasticsearch), or only normal database filters?

>

## Scale and process

### 16. Roughly how many client companies and users are on Officetul today? How many users does the largest client have?

>

### 17. How is a new version deployed? Is there a staging environment? Are there automated tests?

>

## Security details (added after Phase 8)

These follow up questions 1, 8 and 9. "I don't know" is fine.

### 18. If code runs without a current client company (a background job, a scheduled command), what happens to database queries?
For example: they return every company's rows, they return nothing, or they stop with an error.

_Why this matters: the Documents app will stop with an error in that case (decision D-052), and we need to know whether the rest of Officetul behaves the same way._

>

### 19. How does Officetul decide who may open a particular record, such as an expense or a project?
For example: any user with the right role, only the record's owner, or by branch or department.

_Why this matters: a document linked to a record can be shown to people who may open that record (D-053)._

>

### 20. Is there a "log in as user" (impersonation) feature, or do staff ever query the production database directly?

_Why this matters: Officetul staff will see client documents only with the client's approval (D-057)._

>

### 21. Which database user does the app connect with? Is it an admin or root user? Do migrations run with the same user? Is the database on Amazon RDS or self-managed?

_Why this matters: the activity log will be insert-only, which needs a separate user for migrations (D-061)._

>

### 22. Are record IDs in URLs plain numbers (`/expenses/881`) or random IDs (UUID or ULID)?

>

### 23. Is anything cached in front of logged-in pages (a CDN, a reverse proxy, page caching)? Are cache keys separated per company?

>

### 24. Which PHP version is in use, and does Officetul use Laravel Octane or other long-running workers?

>

## Data and search details (added after Phase 9)

### 25. Do any Officetul tables already use MySQL full-text indexes? Have the server's full-text settings (minimum word length, stopwords) or the default character set and collation been changed?

_Why this matters: some full-text settings apply to the whole server, so changing them for Documents would rebuild other apps' indexes._

>

### 26. Is there a global search bar in Officetul? Is Laravel Scout installed, and if so, with which engine?

>

### 27. What type are the ID columns: the company ID and record IDs such as an expense's? (Plain numbers, UUIDs or ULIDs?)

_Why this matters: Links store a reference to the Officetul record, and must use the same type._

>

### 28. Do any tables store class names for polymorphic relations (e.g. `App\Models\Expense` in an `attachable_type` column)? Is a morph map in use?

_Why this matters: Documents will turn on Laravel's enforced morph map, which applies to every app (D-075)._

>

### 29. How are records deleted in Officetul? For example soft deletes, permanent deletes, bulk deletes, or "void" instead of delete for posted accounting entries.

_Why this matters: Documents keeps its files and marks the Link "record deleted" when a record goes (D-069), so it needs to know every way records disappear._

>

### 30. Is there an Expense (or Bill) model, and what is its table called? Which fields hold the supplier, amount and date?

_Why this matters: the "Expenses without an invoice or receipt" report (D-023, D-072) reads it._

>

## Operations (added after Phase 10)

### 31. Is Officetul's infrastructure described in code (Terraform, CDK, Forge or similar), or set up by hand?

_Why this matters: rebuilding in another region within 2 business days (D-079) needs it._

>

### 32. Are `APP_KEY` and other secrets backed up somewhere outside the servers? Who can get to them?

_Why this matters: a lost `APP_KEY` makes encrypted data unreadable even after a perfect database restore._

>

### 33. Is Officetul hosted in one cloud account or several? Who holds the root/owner login, is it protected by MFA, and is it on a company email address?

>

## Anything else?

Anything about Officetul that a new module should know about, or must not break?

>
