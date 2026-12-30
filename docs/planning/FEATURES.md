# Recordant — Complete Feature List (zero to final)

**Status:** Owner agreed as the build scope (D-126), 2026-12-09. The product is named Recordant (D-132), replacing the working name Masinop (D-118).

Everything Recordant will do, from the first line of code to the final product, in the order it will be built (D-123). Each item names the decisions it comes from. Items marked **New** are not yet covered by a decision. They are a *Recommendation* and are confirmed when their stage starts. Terms follow [GLOSSARY.md](GLOSSARY.md).

## How to read this

- **Stages 0–8** build everything needed for our own pilot (Gate A) and the first external client (Gate B). This was the old MVP.
- **Stage 9** finishes what the second client needs.
- **Stages 10–16** add the rest of the product: workflow, records management, sharing, industry packs, AI, the platform, and scale.
- A stage can start before the previous one ends. The **gates** are fixed: nothing ships to that audience until its gate is met.
- **Build order inside Stages 1–7 follows D-104:** company guard → Document model → **log writer** → file pipeline → capture → search and OCR → Links → operations. In practice, F5.1–F5.6 (log writer, "no log, no access") are built during Stage 2, before downloads and previews ship in Stage 3. The rest of Stage 5 (chain, digest, fixity) can follow.
- There are no dates (D-123), and pricing is not decided (D-126). Usage is still measured (D-097).
- The work items that deliver these features, with acceptance criteria, dependencies and status, are in [ROADMAP.md](ROADMAP.md).

| Stage | Theme | Ends with |
|---|---|---|
| 0 | Framework spike and skeleton | Spike passes, or the owner chooses the fallback (D-122) |
| 1 | Accounts, companies, login and isolation | Two companies fully isolated, with tests |
| 2 | Documents, Versions, types, Folders and permissions | Documents can be created, versioned and protected |
| 3 | Capture, file pipeline, virus scanning, previews | Upload → scan → Inbox → filed → preview |
| 4 | OCR and search | Search inside every scan, only what you may see |
| 5 | Activity log and integrity | Tamper-evident log and fixity checks |
| 6 | Contacts, Projects and Links | Documents connected to clients and projects |
| 7 | Admin, export, backup and operations | **Gate A: own-company pilot** |
| 8 | First-client readiness | **Gate B: first external client** |
| 9 | Support access and conveniences | **Second-client gate** (D-109) |
| 10 | Workflow | Approvals, reminders, document requests, scan-to-email |
| 11 | Records management and evidence | Retention, legal hold, disposal, evidence pack |
| 12 | Sharing and client portal | Share links and external users |
| 13 | Industry packs | One pack per paper-heavy segment (D-117) |
| 14 | Intelligence and signing | AI extraction, auto-filing, Document memory, e-signatures |
| 15 | Platform and growth | API, integrations, mobile app, self-sign-up, billing, SSO |
| 16 | Scale and enterprise | Bigger search, own keys, government hosting options |

---

## Stage 0 — Framework spike and skeleton

**Spike built 2026-12-09** ([spike/](../spike/README.md), [report](../spike/report/SPIKE-REPORT.md)): F0.1, F0.2 and F0.4–F0.8 pass on one machine, and F0.3 (separate worker) passes in part; the worker on its own server and real bucket permissions are still to repeat before Gate A. F0.9 is done: the owner chose to go on with Laravel for Rust (D-133, 2026-12-10), which closes Gate 0.

| ID | Feature | Details | From |
|---|---|---|---|
| F0.1 | App skeleton | Laravel for Rust with Inertia, React, TypeScript, Tailwind, shadcn/ui and PostgreSQL; automated tests and checks on every change | D-116, D-121, D-129 |
| F0.2 | Spike: resumable upload | Large files upload in parts straight to quarantine storage, and resume after a dropped connection | D-046, D-122 |
| F0.3 | Spike: separate worker | A queue worker runs on another server with its own settings file and no web secrets | D-099, D-122 |
| F0.4 | Spike: Inertia pages | The Inbox list with the filing panel beside it | D-112, D-122 |
| F0.5 | Spike: login and MFA | Authenticator-app MFA; 60-minute idle logout | D-058, D-122 |
| F0.6 | Spike: database protections | PostgreSQL row-level security, triggers, and an insert-only database user for log tables, all created by migrations | D-061, D-101, D-121 |
| F0.7 | Spike: isolation test | A two-company test in the parallel test suite proves company A never sees company B | D-052, D-122 |
| F0.8 | Version pinning | The framework version is pinned; upgrades are deliberate, one at a time, with the full test suite | D-122 |
| F0.9 | Spike report | Pass/fail per criterion; the owner decides to go on, or to fall back to Laravel (PHP). **Decided: go on (D-133)** | D-122, D-133 |

## Stage 1 — Accounts, companies, login and isolation

| ID | Feature | Details | From |
|---|---|---|---|
| F1.1 | Companies | Each client organisation is a company. Our staff create companies; there is no public sign-up yet | D-124 |
| F1.2 | Invitations | Company admins invite users by email; invitations expire; users set their password | D-124 |
| F1.3 | Several companies per user | One login can belong to several companies, with a company switcher; every request is scoped to one company; every switch asks for the second step again, and tabs still on the old company stop working | D-124, D-146 |
| F1.4 | Login | Email and password, email verification, password reset, lockout after repeated failures | D-058 |
| F1.5 | MFA | Authenticator app or passkey, and recovery codes; never SMS. Required for everyone (D-144) | D-058, D-144 |
| F1.6 | Sessions | 60 minutes idle, 12 hours total; companies may shorten the idle time | D-058 |
| F1.7 | Roles and abilities | Abilities `use`, `download`, `export`, `admin` and Inbox reviewer, grouped into roles per company | D-054, D-092 |
| F1.8 | Fail-closed company guard | Any query, job or command without a known company stops with an error | D-052 |
| F1.9 | Database backstop | Composite company keys and ULIDs; PostgreSQL row-level security on every company table | D-075, D-121 |
| F1.10 | Foreign IDs return 404 | Another company's record IDs look like they don't exist | D-052 |
| F1.11 | Password re-entry | Asked again before permanent delete, access changes, export and approving support access | R20 3.8 |
| F1.12 | Security log | Logins, MFA, refused access, and later support access | D-060 |
| F1.13 | Our staff console | Create and suspend companies and see usage. **No access to document content** | D-095 |
| F1.14 | Isolation test suite | Two-company fixtures and a route sweep. Failures block every release | D-052 |
| F1.15 | Time | Stored in UTC (`timestamptz`), shown in Asia/Manila; alert on clock drift over 1 second | D-063, D-121 |

## Stage 2 — Documents, Versions, types, Folders and permissions

| ID | Feature | Details | From |
|---|---|---|---|
| F2.1 | Core model | Document → Versions → Original file and Derived files; Versions and Original files are write-once | D-035, D-075 |
| F2.2 | Version states | Draft → Official → Superseded, plus Withdrawn (reason required); at most one Official version; a Superseded version can be restored | D-038 |
| F2.3 | Official marking | Only Manage holders mark official, withdraw or restore, with an optional note; logged | D-037 |
| F2.4 | New uploads are Drafts | A later upload is a Draft that shows "based on vN" | D-036 |
| F2.5 | Preset Document types | 22 general Philippine presets (Sales Invoice, Invoice (purchase), Payment Receipt with the "OR" alias, BIR 2307, SEC GIS, Mayor's Permit, Contract …); companies rename and add types | D-023, D-024 |
| F2.6 | Custom types and fields | Company admins add Document types and type-specific fields | D-024, D-071 |
| F2.7 | Details | Typed standard details (document date, reference number, amount, expiry date, event date) with filters and sorting; type-specific details | D-071 |
| F2.8 | Details history | Every change logged with old and new values; details are not versioned | D-043 |
| F2.9 | Paper original | Kept? Where? Custodian? on every Document type | D-026 |
| F2.10 | Revision label and Issue status | Company labels ("Rev C", "For Construction"), separate from Official | D-035 |
| F2.11 | Expiry and event dates | "Expired" badge (not a state) | D-038 |
| F2.12 | Sensitivity label | Public / Internal / Confidential / Sensitive personal information. It suggests a Folder and never grants access | D-098a |
| F2.13 | Trash and permanent delete | Restorable Trash with no automatic purge. Permanent delete is company admin only, with a logged reason and category. An Official version can only be withdrawn | D-041, D-082 |
| F2.14 | Signed PDFs untouched | Signed or e-notarised PDFs are never rewritten | D-031 |
| F2.15 | Folders | Folder tree; subfolders inherit access unless Restricted | D-053 |
| F2.16 | Access levels | View, Contribute and Manage grants to roles or users. Folders alone grant access; there are no per-Document permissions | D-053, D-093; ADR 0006 |
| F2.17 | Confidential folders | Admins don't see the contents. An admin can add themselves, which is logged and announced | D-055 |
| F2.18 | "Why can I see this?" and "Who can see this?" | Panels on each Document and Folder | D-020 |
| F2.19 | No hints | Lists, counts, snippets, panels, previews, the log and empty states only reflect what the viewer may open | D-056 |
| F2.20 | Saved filters | Includes "Documents with no Official version" | D-110d |
| F2.21 | Document page and Folder list | Sketch screens 2 and 3 | D-111–D-114, D-119 |

## Stage 3 — Capture, file pipeline, virus scanning, previews

| ID | Feature | Details | From |
|---|---|---|---|
| F3.1 | Browser upload | Resumable, up to 1 GB per file, straight to quarantine storage; SHA-256 computed by our worker | D-045, D-046 |
| F3.2 | Phone capture | The phone's own scanner app, then a mobile-friendly upload page; HEIC accepted; nothing installed on client PCs | D-016, D-098g |
| F3.3 | Fail-closed pipeline | Quarantine → validate and hash → ClamAV → promote → process → Inbox; nothing is visible before a clean verdict | D-047 |
| F3.4 | Failure handling | Scanner down: files wait, alert at 15 minutes. Infected: blocked, uploader and admins told. Also covers corrupt files, timeouts, stale signatures and abandoned uploads | D-047 |
| F3.5 | Password-protected files | Held; a company admin may accept the risk (logged); "Encrypted" badge, no preview or search until someone unlocks it (F14.7) | D-048, D-219 |
| F3.6 | Tool isolation | Each file tool (ClamAV, Gotenberg/LibreOffice, Tika, Poppler, Tesseract, libvips) in its own unprivileged container, with no network and with limits; a separate ClamAV updater | D-051, D-110f |
| F3.7 | Processing server | Workers on their own server with their own settings and a limited database user | D-077, D-099 |
| F3.8 | File formats | Full support for PDF, scans, Office, images (including HEIC and multi-page TIFF) and email; SVG shown only as a cleaned picture; the text of Visio and draw.io files is read; store-only for archives, CAD, audio/video and macro files; others rejected | D-044, D-186 |
| F3.9 | Previews | Server-made page images for PDF, images, Office and email | D-044 |
| F3.10 | Downloads | Separate download domain through a CDN, 5-minute signed links, forced download, safe headers; permission checked every time | D-054, D-103 |
| F3.11 | Inbox | List with a waiting count; filing panel beside the list; the next item is selected after filing | D-111, D-112 |
| F3.12 | Filing choice | Official record or Draft, defaulting per Document type | D-036 |
| F3.13 | Capture record | Who, when, which channel and device | D-031 |
| F3.14 | Duplicates | Same fingerprint → "link to existing" or "file anyway"; one stored copy per company | D-042, D-070 |
| F3.15 | Inbox visibility | Only the capturer and Inbox reviewers see an item; rejected items are deleted after 30 days (logged) | D-092 |
| F3.16 | Storage layout | Separate buckets per class (quarantine, originals, derived, exports, digests, ledger), random keys, "object before row, row before delete", daily orphan sweep | D-075, D-100 |
| F3.17 | Original-file versioning | Accidental delete or overwrite recoverable for 35 days | D-073, D-098c |
| F3.18 | Scanner guide | One-page guide to scanners and phone apps that work | D-016 |

## Stage 4 — OCR and search

### OCR

| ID | Feature | Details | From |
|---|---|---|---|
| F4.1 | OCR engine | Self-hosted PaddleOCR for text in English, Filipino and Cebuano; Docling for tables and charts once something uses them | D-049, D-185, D-201 |
| F4.2 | What gets OCR'd | Scanned PDFs, phone photos, JPEG/PNG/HEIC and multi-page TIFF. PDFs and Office files that already contain text use that text with no OCR | D-044, D-049 |
| F4.3 | Page clean-up | Pages that lie askew, on their side or upside down are read in the right order | D-202 |
| F4.4 | Text stored separately | Text is kept page by page in the database, apart from the file; the Original file is never changed | D-026, D-031 |
| F4.5 | Signed PDFs | A text sidecar only; never rewritten | D-049 |
| F4.6 | OCR queue | Runs on the processing server; new captures first, back-file scans after; retries; backlog shown to admins | D-077, D-099, D-203 |
| F4.7 | OCR cap | Text indexed up to a cap per Version, set from benchmark throughput; "partly searchable" badge beyond it | D-098k, D-203 |
| F4.8 | Page confidence | Confidence stored per page (used by F9.6) | D-202 |
| F4.9 | Re-run OCR | A company admin can re-run OCR, for example after the reader became better | D-203 |
| F4.10 | OCR page meter | Pages OCR'd per company per month | D-097, D-203 |
| F4.11 | No cloud OCR | Documents never leave our servers for OCR | D-049 |
| F4.12 | OCR benchmark | 240 pages, no client documents; the main score is the keyword-hit rate; the owner sets the pass bar | D-050 |

### Search

| ID | Feature | Details | From |
|---|---|---|---|
| F4.13 | Search port | One swappable search interface with a PostgreSQL full-text adapter. The access filter runs inside the query; counts and facets come from the same query; shared contract tests | D-064, D-121, D-204 |
| F4.14 | Coverage by access | View: details and Official text. Contribute and Manage: Drafts too. Encrypted files: details only, until one is unlocked | D-065, D-204, D-219 |
| F4.15 | Identifiers | TINs and invoice and receipt numbers, in the details and in the text, are found with or without dashes or spaces | D-066, D-204 |
| F4.16 | Type aliases | "OR" and "2307" become Document type filters; the page says so and offers to search for the word itself | D-023, D-066, D-204 |
| F4.17 | Snippets | Built in our code from per-page text, with page numbers | R20 5.9, D-204 |
| F4.18 | Filters and sorting | Document type, Folder, dates, amount, status; Contact and Project | D-071, D-204 |
| F4.19 | Search privacy | No suggestions; search terms never stored, in the database's own log either; only daily counts | D-067, D-205 |
| F4.20 | Search measurements | How many searches were slow or found nothing, and searchable-text size, on a page of the staff console; watched for the move to a search engine (F16.1) | D-064, D-205 |
| F4.21 | Search and leak test | Taglish, typos, identifier formats; a word only in a Confidential folder must look identical to a word that doesn't exist | D-068 |

## Stage 5 — Activity log and integrity

| ID | Feature | Details | From |
|---|---|---|---|
| F5.1 | Log writer | Our own small log writer; every event in Section 09 | D-063 |
| F5.2 | Two logs | The client-facing Activity log and our Security log; no document content or search terms in either | D-060 |
| F5.3 | What is logged | Every download and export one by one; views grouped per person, per Version, per 10 minutes | D-060 |
| F5.4 | Who sees the log | Changes for Contribute and above; views, IP and device only for Manage holders and admins | D-060 |
| F5.5 | No log, no access | A download or preview is refused if its log entry can't be written | R20 7.5 |
| F5.6 | Insert-only database user | Insert-and-read only on log tables, plus blocking triggers; a separate purge user for exit and erasure | D-061, D-101 |
| F5.7 | Hash chain | One chain per company, with a redactable payload for personal details | D-061 |
| F5.8 | Log digest | Daily digest to locked storage; nightly chain verification | D-061 |
| F5.9 | Fixity checks | Re-hash on arrival, move and restore; a rolling 90-day pass plus a nightly sample; "Integrity last verified" shown; a mismatch procedure | D-031 |
| F5.10 | Activity page | Company-wide log for admins, with CSV export | R20 7.11 |
| F5.11 | Security log copy | Sent within about a minute to append-only storage outside the database, kept 2 years | D-102 |
| F5.12 | Retention | Activity log for the account's life; Security log 2 years; app logs 30 days; digests 10 years | D-062 |
| F5.13 | Claim wording | "Tamper-evident for changes after upload" is used only once F5.7 and F5.8 run in production | D-029 |

## Stage 6 — Contacts, Projects and Links

| ID | Feature | Details | From |
|---|---|---|---|
| F6.1 | Contacts | Clients, suppliers, people and agencies: name, kind, TIN, address, contact persons; CSV import | D-120 |
| F6.2 | Projects | Projects (called Matters, Cases, Jobs or Loans by industry pack): name, code, Contact, status, dates | D-120 |
| F6.3 | Labelled Links | One Document linked to many Contacts and Projects ("contract of", "receipt for") without copies; link types configurable | D-019, D-120 |
| F6.4 | Documents panel and attach | On each Contact and Project page; a file attached there is checked and filed directly, not through the Inbox | D-113, D-120 |
| F6.5 | Link while filing | Choose Contacts and Projects in the Inbox filing panel and on the Document page | D-019 |
| F6.6 | Deleted Contact or Project | Its Documents and Links stay; the Link is marked "deleted" and logged | D-069, D-120 |
| F6.7 | Contact and Project pages | Every linked Document by type, with a timeline | **New** |
| F6.8 | Who sees Contacts and Projects | Every company user with `use` sees Contacts and Projects; their Documents panel shows only Documents the viewer may open | **New** (follows D-056, D-093) |

## Stage 7 — Admin, export, backup and operations → **Gate A**

| ID | Feature | Details | From |
|---|---|---|---|
| F7.1 | Company settings | Cebuano OCR, link types, idle time, default Folders per Document type | D-033, D-058 |
| F7.2 | User admin | Invite, deactivate, roles, abilities, Inbox reviewers | D-054, D-092 |
| F7.3 | Usage page | Storage and OCR pages per company; no limits enforced | D-097, D-207 |
| F7.4 | Company export | Original files, details, Versions, Links and the Activity log. Run by our staff at first | D-033, D-090 |
| F7.5 | Exit | 30 days of read-only export; live deletion within 7 days; a deletion certificate naming the last backup expiry | D-083 |
| F7.6 | Purge ledger and restore marker | Deletions recorded outside the database and replayed after any restore; a marker records any lost log period | D-084, D-100 |
| F7.7 | Delete categories | Clean-up/mistake, disposal or data-subject erasure; only the first can be recovered from backup | D-082 |
| F7.8 | Backups | 35-day point-in-time restore; Original-file versioning; daily locked backups in a second region; monthly copies kept 120 days | D-079–D-081 |
| F7.9 | Restore checks | Restore runbook; a monthly automatic restore check of the database and of a sample of files, with an alert when one fails or none came for 40 days | D-085, D-255 |
| F7.10 | Alerts | Scanner down, stale signatures, queues, fixity, chain and digest failures, disk, clock drift, backup health | D-087 |
| F7.11 | On-call | A named on-call person and a named backup; a break-glass kit | D-087 |
| F7.12 | Infrastructure as code | The whole environment can be rebuilt in the second region | R20 9.12 |
| F7.13 | Hosting chosen | Meets the requirements in D-125 | D-125 |
| F7.14 | Manual two-company check | Before the pilot | D-091 |

**Gate A — own-company pilot:** Stages 0–7 done; our company has enough paper for a meaningful pilot (D-017); isolation suite green; manual two-company check done; hosting confirmed; processing server isolated; restore point and versioning on; alerts going to the named people; Inbox visibility enforced (D-127, Section 17).

## Stage 8 — First-client readiness → **Gate B**

| ID | Feature | Details | From |
|---|---|---|---|
| F8.1 | Integrity in production | Chain, digest, verification and fixity checks running | D-061 |
| F8.2 | Locked backups live, first restore drill | Drill with a written record | D-080, D-085 |
| F8.3 | MFA required for admins | Enforced | D-058 |
| F8.4 | Interim support policy | Our staff have no access to content; help is by screen-share with the client's admin | D-095 |
| F8.5 | Exit runbook tested | On our own company | D-083 |
| F8.6 | OCR benchmark and search test passed | F4.12, F4.21 | D-050, D-068 |
| F8.7 | Pilot report | Usage, event volume, ops hours, OCR backlog, Inbox age | D-017 |
| F8.8 | Company privacy tasks | NPC registration and a named DPO; a data processing addendum with 24-hour breach notice; a sub-processor list; an incident procedure; lawyer review of the claims list | D-032, D-029 |
| F8.9 | Guide for the people who use Recordant | One short page for each task, inside the app and open to everyone; every step tried in the app first | D-260 |

**Gate B — first external client:** Stage 8 done; the client meets D-127; free-pilot terms in writing (pricing deferred, D-126).

## Stage 9 — Support access and conveniences → **Second-client gate**

| ID | Feature | Details | From |
|---|---|---|---|
| F9.1 | Support access workflow | Request → client admin approves with MFA → read-only, 4 hours by default, auto-revoked, shown in the client's log. Break-glass needs two approvers and tells the client within 24 hours. **Built,** off until the contract allows it | D-057, D-109, D-234 |
| F9.2 | Stale-draft warning | "Based on v1, but v2 is now official" | D-039, D-090 |
| F9.3 | Related documents | An amendment "amends" the original | D-040, D-090 |
| F9.4 | Include history and Search Trash | Superseded and Withdrawn text on request; Trash search for Manage holders | D-065, D-090 |
| F9.5 | Taglish synonyms | *resibo* → receipt, and similar | D-090 |
| F9.6 | "OCR quality low" flag | From page confidence (F4.8) | D-090 |
| F9.7 | Searchable PDF/A copy | Of an unsigned scan or a photo, made when someone who may download asks for it | D-049, D-090, D-213 |
| F9.8 | Self-service export button | Company admins export without our help | D-090 |
| F9.9 | ~~Link-granted View~~ | **Dropped:** only Folders give access | D-184 |
| F9.10 | Range filters on custom fields | Number and date ranges on type-specific details | D-071 |
| F9.11 | Quarterly drill | The second drill before the second client | D-085, D-109 |

**Second-client gate:** F9.1 built and tested; second drill done; first client stable for 6 weeks (D-109).

## Stage 10 — Workflow

| ID | Feature | Details | From |
|---|---|---|---|
| F10.1 | Approval chains | Approval steps before "mark official", formal rejection, urgent bypass with a reason. **Built** | D-014, D-037, D-233 |
| F10.2 | Reminders | Review dates and expiry reminders (permits, contracts, licences) by email and in the app. **Built** | D-014, D-021 |
| F10.3 | Document requests | A placeholder with an assignee, due date and reminders, filled by an upload | **Built** |
| F10.4 | Missing-documents checklist | Per Contact or Project, from a list of required Document types | **Built** |
| F10.5 | Scan-to-email | An address for each company, which an admin makes. Files from approved senders wait in the Inbox chosen for each, once the mail service has proven who sent them; every other email is held for an admin for 30 days. Up to 50 files and 40 MB; off until a domain for it is set, and until the copier check | D-015, D-094, D-256 |
| F10.6 | Notifications | An in-app notification centre and email digests. **Built** | **New** |
| F10.7 | Comments and mentions | Comments on a Document, with @mentions; logged | **Built** |
| F10.8 | Reports | Documents per type, expiring soon, Inbox age, missing documents. **Built** | **New** |

## Stage 11 — Records management and evidence

| ID | Feature | Details | From |
|---|---|---|---|
| F11.1 | Retention rules | Per Document type, as a company's admins set it, with what requires it; a list of what is past it; one Document kept longer. **Built.** Our own periods come after the lawyer and tax adviser answer | D-014, D-027, D-236 |
| F11.2 | Legal hold | On Documents, Folders, and all of a Contact or a Project; blocks permanent deletion and erasure until an admin releases it; S3 legal hold on the Original files | D-033, D-073, D-235 |
| F11.3 | Disposal log and certified deletion | What is past its retention, prepared by one admin and approved by another, deleted for good at once; a certificate of what was destroyed, when, by whose approval and by which rule. **Built** | D-033, D-041, D-237 |
| F11.4 | Data-subject tools | One report of everything that names a person, as far as the admin who asks can open it, on screen and as a CSV file; erasing a Contact, or the details of chosen Activity log entries, while the hash chain still verifies. **Built; what may be refused and what must be kept is for the lawyer** | D-033, D-061, D-215 |
| F11.5 | Evidence pack | Original file, hash, checks, activity extract and a draft custodian affidavit in one ZIP file, for whoever manages the Folder. **Built; the lawyer still has to read it** | D-031, D-214 |
| F11.6 | Time-stamps | RFC 3161 time-stamps on the Log digest; PNPKI if DICT's service is live; weekly digest email, which a company can turn off | D-061, D-226, OQ-027 |
| F11.7 | Database audit | What anyone does in the database by hand is written down outside it, and we are told | D-061, D-121, D-223 |
| F11.8 | Retention schedules per pack | Including the National Archives' records disposition schedules for government | D-117 |

## Stage 12 — Sharing and client portal

| ID | Feature | Details | From |
|---|---|---|---|
| F12.1 | Share links | One Official Version for someone without an account: until a day, 90 at most, with a password if wanted, to look at or also to download, ended at any time, every opening in the Activity log. Off until an admin says who may share | D-014, D-248 |
| F12.2 | Client portal | People outside a company, invited by its admin, sign in to a portal with the Official Versions in the Folders opened to them, to look at or also to download | D-014, D-022, D-250 |
| F12.3 | Requests through the portal | External users answer document requests (F10.3) by uploading; uploads go through the full pipeline and wait in the Inbox of whoever asked | D-022, D-250 |
| F12.4 | Guest upload links | A link through which one person without an account sends files, once: up to 20 files of up to 200 MB, for up to 30 days. They are checked and wait in the Inbox of whoever made it. Off until an admin turns them on | D-254 |

## Stage 13 — Industry packs

Each pack adds Document types and fields, a Folder template, the right word for a Project, reminder rules and retention suggestions. A pack ships only after its research. Packs touching law, health or government also need professional review. The general pack (22 types, F2.5) is always on. Segments come from D-117. The example types are illustrative.

| ID | Pack | Project is called | Example Document types | Before it ships |
|---|---|---|---|---|
| F13.1 | Accounting, bookkeeping and audit | Engagement / Client | BIR 2307, 2316, returns, books of accounts, audited financial statements, SEC GIS, engagement letters | 8 types already catalogued (D-024); tax adviser answers. Written, not published (D-243) |
| F13.2 | Law firms | Matter | Pleadings, court orders and decisions, notarised documents, retainers, special powers of attorney, affidavits, exhibits | Lawyer answers (A13, OQ-010, OQ-022); D-025. Written, not published (D-243) |
| F13.3 | Construction, engineering, architecture | Project / Job | Drawings with revisions and Issue status, building permits, PCAB licence, contracts, change orders, progress billings, inspection reports, as-builts, warranties | OQ-023 research; D-025. Written, not published (D-243) |
| F13.4 | Government offices and LGUs | Case / Transaction | Incoming and outgoing letters with tracking numbers, resolutions, ordinances, disbursement vouchers, purchase requests and orders, permits issued | Research: records law (RA 9470), procurement, audit and hosting rules (RK-91). Written, not published (D-245) |
| F13.5 | Clinics, hospitals and laboratories | Patient file / Case | Consent forms, lab results, referrals, PhilHealth claim documents, DOH licences, equipment calibration | Research: sensitive personal information and health-records rules (RK-92). Written, not published (D-245) |
| F13.6 | Schools and universities | Student file | Enrollment forms, report cards, transcripts, diplomas, faculty files, DepEd or CHED permits | Research: education records retention. Written, not published (D-245) |
| F13.7 | Real estate and property management | Property / Unit | Titles (TCT/CCT), tax declarations, deeds of sale, contracts to sell, leases, licence to sell, HOA documents | Lawyer review. Written, not published (D-244) |
| F13.8 | Banks, lending, cooperatives, microfinance | Loan / Account | KYC documents, loan applications, promissory notes, mortgages, collateral documents | Research: BSP, CDA, SEC and AMLA rules. Written, not published (D-245) |
| F13.9 | Insurance agencies and brokers | Policy / Claim | Policies, endorsements, claims documents | Research: Insurance Commission rules. Written, not published (D-245) |
| F13.10 | HR, manpower, BPO (and every employer) | Employee 201 file | Employment contracts, SSS, PhilHealth and Pag-IBIG forms, BIR 2316, DOLE documents, IDs | Lawyer answers on labour retention (OQ-022). Written, not published (D-244) |
| F13.11 | Logistics, freight, customs brokers | Shipment | Bills of lading, airway bills, commercial invoices, packing lists, import entries, delivery receipts | Research: customs retention. Written, not published (D-245) |
| F13.12 | Manufacturing, distribution, quality (ISO) | Product / Batch | SOPs, work instructions, controlled documents with approvals, QA records, certificates of analysis, FDA licences, calibration records | Uses F10.1 approvals; ISO mapping (Section 04). Written, not published (D-242) |
| F13.13 | Pharmacies and drug distributors | Branch / Batch | FDA licences, product registrations, dangerous-drugs records | Research: FDA and dangerous-drugs rules. Written, not published (D-245) |
| F13.14 | NGOs, foundations, associations, HOAs, condominium corporations | Grant / Program | SEC registration, board resolutions, minutes, donor agreements, grant reports, membership records | Written, not published (D-242) |
| F13.15 | Travel and immigration agencies | Client trip / Application | Passport and visa copies, bookings, application forms | Research: retention of identity documents. Written, not published (D-245) |
| F13.16 | Pack builder | D-117, D-238 | Lets us (and later partners) create packs as setup data, without code; a company sees all that a pack adds before it switches it on. **Built**, for our staff | **New** |

## Stage 14 — Intelligence and signing

| ID | Feature | Details | From |
|---|---|---|---|
| F14.1 | AI field extraction | Proposes the date, amount, TIN, supplier and reference number, each with its page; the user confirms before saving; metered; never used to train models. **Built**, off until there is an account | D-014, D-033, D-262 |
| F14.2 | Auto-suggest filing | Suggests the Document type, Folder, Contact and Project from content | **New** |
| F14.3 | Auto-split scans | Splits one batch scan into Documents at blank pages or separator sheets | **New** |
| F14.4 | Barcodes and QR codes | The reference number in one is proposed when filing. **Built** | D-218 |
| F14.5 | Table extraction | Line items from invoices and statements, for someone to confirm. **Built** | D-218 |
| F14.6 | More reading engines | Opt-in picture and diagram descriptions by the Claude API; a larger self-hosted model on a GPU server, only if the benchmark requires it; handwriting through an opt-in engine | D-049, D-131, D-185 |
| F14.7 | Unlock encrypted files | Someone who knows the password has a copy made without it, checked for viruses, found by search and downloaded. **Built**, except its preview (W3.6) | D-048, D-219 |
| F14.8 | Per-user search suggestions | While someone types, up to six titles of Documents they can open; nothing that is typed is kept. **Built** | D-067, D-216 |
| F14.9 | E-signatures | Sign and request signatures, after legal research | D-014 |
| F14.13 | Signature status | Shows whether a signed PDF's signature is intact, plus the Supreme Court verification link where one applies | Section 10 |
| F14.10 | Document templates | Letters and contracts made from a Word document with places in it, filled with a Contact’s and Project’s data and filed as a Draft. **Built** | D-217 |
| F14.11 | "Copy issued from [Company] records" | Only after a lawyer approves the wording | D-030 |
| F14.12 | Ask your documents | Questions answered from permitted Documents only, with citations; opt-in per company; uses Fact search (F14.22) for questions about a date | **New** |

### Recordant Memory (the Kronomind design, built in Rust)

Recordant remembers **what Documents say and when each thing was true**. The design comes from the project owner's Kronomind project; it is rebuilt in Rust on Recordant's own PostgreSQL, with Recordant's companies, Folder access and Activity log (D-130, [ADR 0009](docs/adr/0009-document-memory-built-into-recordant.md)). It answers three questions: *what is true now*, *what was true on a date*, and *what did our records say on a date*. Example: "What is the rent under the Ayala lease?" → ₱55,000 from 1 Jan 2026, Amendment 2, page 1; "on 1 June 2025?" → ₱50,000, original lease, page 3. A company switches it on; taking Facts out of a Document uses the Claude API (D-131), and reading Facts makes no AI call.

| ID | Feature | Details | From |
|---|---|---|---|
| F14.14 | Facts with two dates | Each Fact has **valid time** (when it was true, from the Document's own effective date, not the upload date) and **recorded time** (when Recordant learned it). A Fact row is never edited: a change ends it and links it to its replacement, enforced by database triggers as for the Activity log. **Built** | D-130, D-222 |
| F14.15 | Every Fact has a source | Each Fact links to at least one Official Version and page. A Document that states a known Fact again adds a source to it instead of a duplicate. Facts come only from Official Versions. **Built** | D-130, D-222, D-038 |
| F14.16 | Fact templates per Document type | Which Facts a Document type holds (Lease: rent, start, end, lessor, lessee; Business permit: number, valid until) and whether each holds one value at a time. Industry packs supply templates; the pack builder edits them. **Built** as lists that offer and never require | D-130, D-224, D-239; F13.16 |
| F14.17 | Fact extraction (opt-in) | When a Version becomes Official, Claude reads its text (Stage 4) and proposes Facts with their dates and pages. Metered; never used for training; nothing is saved until a person approves. **Built** for the Facts on a type's list, off until there is an account | D-131, D-033, D-263 |
| F14.18 | Fact proposals and approval | A review queue shows each proposed Fact or change beside its source pages: approve or reject. Who decided is in the Activity log. A person's decision is not overridden by a later automatic one. **Built**, off until there is an account | D-130, D-263 |
| F14.19 | One value at a time, and amendments | Single-value Facts (rent, contract price, counsel of record) never overlap in time, enforced by a PostgreSQL exclusion constraint. Filing an amendment (F9.3) proposes ending the old value on the amendment's effective date and starting the new one. Every change is one of: new, restated, ended, succeeded, corrected or retracted. **Built** | D-130, D-222, D-263, D-040 |
| F14.20 | Fact timeline | On a Document, Contact or Project: the current Facts, a date picker for "as of", and each Fact's history with its sources. **Built** | D-130, D-222 |
| F14.21 | "What did our records say on…" | Facts as Recordant held them on a past date, before later corrections; for audits and disputes. **Built** | D-130, D-222; OQ-042 |
| F14.22 | Search Facts by words and meaning | PostgreSQL full-text search plus search by meaning (with a model on our own servers, so no text leaves them), in one list, with the day inside the query | D-130; D-246 |
| F14.23 | Facts follow Folder access | A Fact is shown only if the user may open the Folder of at least one of its source Documents, and only those sources are shown. Checked inside the query, under row-level security; Fact views are logged like Document views. **Built** | D-130, D-222, D-053 |
| F14.24 | Typed values | Dates, amounts with currency and numbers with units are stored as types, so Facts can drive reminders (lease ends, permit expires). **Built** | D-130, D-222; F10.2 |
| F14.25 | Self-correction when Versions change | When a source Version is Withdrawn or Superseded, Facts that rest only on it are flagged for review. Nothing changes without approval. **Built** | D-130, D-222, D-038 |
| F14.26 | Facts leave with their Documents | Disposal and erasure (F11.3, F11.4) also remove the text of Facts that came only from those Documents; the rows, dates and log entries stay. **Built** | D-130, D-222 |
| F14.27 | Things Facts are about | Contacts and Projects are the main subjects; other things (a property, a court case, a permit) are added as needed. Duplicates are merged by a company admin, and a merge can be undone at any time. **Built** for Contacts and Projects | D-130, D-225 |

**Left out of Kronomind** (built for coding agents, not needed in a DMS): the MCP server and agent tools, the code map and checks against source code, the recall hook, archiving unused Facts, and agent feedback on confidence. Kronomind's TypeScript code is not reused; its rules and table design are.

## Stage 15 — Platform and growth

| ID | Feature | Details | From |
|---|---|---|---|
| F15.1 | Public API | Connections: a key for each piece of software in a company, with scopes, in the name of whoever made it; the same permissions and logs as the app; its description is public | D-120, D-240 |
| F15.2 | Webhooks | A connection’s software is told of a Document filed, marked official, withdrawn, and others: an id and what happened, signed, and only of what its maker sees | D-120, D-241 |
| F15.3 | Integrations | Accounting and other business software link their records to Recordant through the API | D-120 |
| F15.4 | Bulk import | Back-file migration from ZIP files, folder trees or cloud drives (through their folder on the computer or their ZIP download), with CSV details and a report of every file; quoted as projects | D-086, D-220 |
| F15.5 | Mobile app | Scan, upload queue that works offline, notifications; Recordant on the phone's home screen, not an app of a store | D-252 |
| F15.6 | Self-sign-up and trial | Public sign-up, a trial company, onboarding | D-124 |
| F15.7 | Plans, quotas and billing | Storage and OCR allowances, online payment, invoices; prices set by the owner | D-086, D-126 |
| F15.8 | Single sign-on | Google and Microsoft sign-in in place of the password, which a company can require; then SAML for larger clients | D-221 |
| F15.9 | Filipino interface | Filipino UI beside English | **New** |
| F15.10 | Partner and reseller accounts | Accounting firms managing their clients' companies | **New** (builds on D-124) |
| F15.11 | Watch-folder agent or browser scanning | Only if a paying client insists; nothing is installed on client PCs otherwise | D-015 |

## Stage 16 — Scale and enterprise

| ID | Feature | Details | From |
|---|---|---|---|
| F16.1 | Search engine | Meilisearch (or similar) behind the same port, only when a D-064 trigger holds for two weeks | D-064 |
| F16.2 | Separate OCR server, autoscaling workers | When the OCR backlog requires it | D-077 |
| F16.3 | Per-company encryption keys | And crypto-shredding, only if a contract requires them | D-059 |
| F16.4 | Philippine or government hosting | For government and regulated clients; on-premises or government cloud, if research and a client require it | D-076, D-117 |
| F16.5 | Load test | Before about 1 million Documents | R20 10.9 |
| F16.6 | Yearly penetration test and full rebuild drill | External test; rebuild by the person who didn't write the runbook | R20 10.8, D-085 |
| F16.7 | ISO 27001 evidence | Access, log and backup evidence ready if the company pursues certification | D-011, D-028 |
| F16.8 | Security hardening | Sandboxed in-browser PDF viewer, a second scan engine, content disarm, stronger container sandboxing (for example gVisor), Inbox rescans on new signatures (**built**, for every stored file: D-257), archive unpacking, SIEM export | Sections 06, 12 |
| F16.9 | Recovery extras | A per-company copy-back tool (a manual runbook until then); a third backup copy with another provider; cheaper storage replication at about 1 TB | D-080; R19 |

---

## Built into every stage

- **Isolation suite** on every release; human review of guard, search, log, pipeline and access code (D-052, RK-77).
- **Accessibility** to WCAG 2.2 AA, keyboard use, and phone-friendly layouts (**New**).
- **Browsers:** current Chrome, Edge, Firefox and Safari, on desktop and phone (**New**).
- **Privacy:** client Documents are used only to serve that client: no AI training, no analytics on content (D-033).
- **Claims policy:** never "court-admissible", "tamper-proof", "BIR-compliant", "certified true copy" or "go paperless" (D-029).

## Never (by decision)

- Supplying or maintaining scanners (D-016).
- Advising clients to destroy paper originals (D-008).
- A "Certified True Copy" feature (D-030).
- SMS codes for MFA (D-058).
- AGPL tools (D-051).
- Sending files to VirusTotal (D-047).
- Check-out locking (D-039).
- Automatic purge (D-041).
- Cloud OCR without the company opting in; AWS Textract at all (D-049).

**Not planned, but not ruled out:** per-Document permissions. Folders alone grant access (D-053, ADR 0006), revisited if pilots need per-Document exceptions.
