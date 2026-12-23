# 14 — Storage and Server Requirements

## 1. Purpose

Set out **what Recordant needs from its hosting**: servers, database, file storage and network, and how much storage it needs as it grows. No provider is chosen here (D-125). Costs are in [Section 18](18-cost-estimates-and-operating-model.md); backups are in [Section 15](15-backup-retention-and-disaster-recovery.md).

## 2. Status

**Owner agreed (Round 17, D-121, D-125), 2026-12-09.** Rewritten for the standalone app (D-115). Hosting is deferred: the design stays provider-neutral and keeps its requirements (D-125). This replaces the earlier rule of running beside Officetul's servers with its provider (D-076's provider part, amended by D-125) and the managed MySQL decision (D-078, superseded by D-121). The processing-server rule (D-077) still stands. Research: [R18](../research/R18-hosting-and-cost-model.md), with sizing from [R16](../research/R16-search-architecture.md) and [R17](../research/R17-data-model-and-erp-integration.md). The provider is chosen before the own-company pilot (D-125; FEATURES F7.13).

## 3. Executive Summary

- **AWS Singapore is chosen (D-187)**, and nothing is bought yet. Any provider that meets the requirements in §6.1 could host Recordant. *(D-125)*
- **The requirements stay** *(D-125)*:
  - S3-compatible file storage with versioning, lifecycle rules and compliance-mode object lock;
  - managed PostgreSQL with point-in-time restore (D-121);
  - an isolated processing server (D-051, D-077);
  - locked backups in a second region (D-080).
- **Recordant now runs everything itself:** web servers, database, email sending and login. Nothing is shared with another product (D-115).
- **One dedicated 16 GB processing server** for ClamAV, Gotenberg/LibreOffice, Tika and OCR, separate from the web servers. *(D-077)*
- **Downloads come from a separate domain through a CDN**, with short signed links and safe headers. *(D-103)*
- **Singapore is the working default region.** No Philippine hosting in the first stages unless the lawyer or a paying client requires it. *(Working assumption, from D-076 and R18; confirmed when hosting is chosen)*

## 4. Business Context

Clients care that their files are safe, fast to open from Manila, and handled under a clear data processing agreement. For a small team, every server we run is work: patching, alerts, restores. So the design uses managed services where they remove ops work, and keeps the one server we must run ourselves (the processing server) isolated and simple.

Choosing the provider later is safe only if the requirements are fixed now. Each one below comes from an agreed decision, so any candidate can be checked against the list.

## 5. Verified Research Findings

| Finding | Source |
|---|---|
| Laravel for Rust runs "anywhere a Linux server runs"; the framework recommends Laravel Cloud; the build needs Rust 1.99+, Node.js LTS and Git | [S-023, S-024](../sources/SOURCE-REGISTER.md); REPLAN §2 |
| Laravel for Rust offers local and S3-compatible storage, and queues on the database, Redis or SQS | REPLAN §2 |
| AWS has no Region in the Philippines; the Manila Local Zone offers compute only, with no S3 or managed database | R18 §2, R19 §3 |
| AWS S3 Singapore supports versioning, lifecycle rules and compliance-mode Object Lock; SES inbound email is available in Singapore | R18 §2, R14 §2.3 |
| Akamai/Linode, DigitalOcean and Vultr have Singapore locations; Linode's compliance-mode lock in Singapore is unconfirmed; DigitalOcean Spaces' lifecycle support for old versions is unclear | R18 §2, R14 §2.3 |
| Storage lifecycle rules filter by leading key prefix, so the storage class must come first in the key or be its own bucket | R17 §5.1 |
| ClamAV needs about 3–4 GB of RAM, plus a reload spike | R13 §3 |
| OCR takes about 9 CPU-seconds per page (laptop test of 10 generated pages; to be replaced by the D-050 benchmark) | R18 §1 |

Whether Laravel Cloud offers a Singapore region with the controls in D-051, D-061 and D-080 is open (OQ-035).

## 6. Technical Analysis

### 6.1 Hosting requirements *(D-125)*

Any provider, or mix of providers, must meet every row.

| Need | Requirement | From |
|---|---|---|
| File storage | S3-compatible API, with multipart upload for resumable uploads | D-046, D-075 |
| | Versioning on Original files, with old versions expiring after 35 days | D-073, D-098c |
| | Lifecycle rules, including expiry of old versions | D-073 |
| | Compliance-mode object lock (Log digests) and locked storage for the purge ledger | D-061, D-100 |
| | Append-only, versioned storage for the Security log copy | D-102 |
| | Separate buckets per storage class (§6.3); short-lived signed URLs | D-075, D-100, D-103 |
| Database | Managed PostgreSQL, current major version | D-121 |
| | Point-in-time restore for 35 days | D-079, D-081 |
| | Row-level security, triggers and separate database roles usable by us | D-061, D-101, D-121 |
| | Extensions `unaccent` and `pg_trgm` (Section 13 §6.4) | D-121 *(Recommendation)* |
| | Statement logging that can leave out parameter values, so search terms stay out of logs | D-067 *(Recommendation)* |
| Processing | One server separate from the web servers, running each file tool in its own container with no network, plus a ClamAV updater container that has network | D-051, D-077, D-110f |
| | Pipeline workers on that server with their own settings file and a limited database user | D-099 |
| Downloads | A CDN on a separate registrable domain that can add `nosniff` and `Content-Security-Policy: sandbox` headers, with caching off | D-103 |
| Backups | Daily locked copies of the database and Original files in a second region, under a separate account | D-080, D-081 |
| Encryption | Storage, database, backups and exports encrypted with the provider's keys; TLS everywhere | D-059 |
| Email | Sending for invitations, password resets and alerts from our own domain | F1.2, F1.4 *(Recommendation)* |
| | Inbound mail for scan-to-email, in the same region, when Stage 10 starts | D-094 |
| Operations | The whole environment can be rebuilt from code in the second region; alerts reach the named on-call person | D-085, D-087, F7.12 |
| Location | Singapore by default; Philippine hosting only if the lawyer or a client requires it | D-076 *(Working assumption under D-125)* |

### 6.2 Components *(R18 §1)*

| Component | Where | Notes |
|---|---|---|
| Web servers (Laravel for Rust with Inertia) and light queue jobs | Our web servers | Login, pages, API; no file tools |
| File-pipeline workers (validate, scan, convert, OCR, fixity), with their own settings, database user and storage role (D-099) | Processing server, outside the tool containers | Only these may read Quarantine |
| File tools (ClamAV, Gotenberg/LibreOffice, Tika, OCRmyPDF/Tesseract, Poppler, libvips), each in its own container with no network (D-051) | One dedicated 16 GB processing server | ClamAV updater in its own container (D-110f) |
| PostgreSQL (managed) | Our own database | All Recordant tables (Section 16) |
| Queue | The database at first *(Recommendation; spike item 2, D-122)* | Redis or a hosted queue only if the database queue can't keep up |
| Object storage | S3-compatible, six buckets (§6.3) | Original files versioned; digests and ledger locked |
| CDN and download domain | In front of the derived and originals buckets | 5-minute signed links (D-103) |
| Outbound and inbound email | An email service in the same region | Inbound only from Stage 10 (D-094) |
| Backups | Separate account, second region (Section 15) | Locked (D-080) |

### 6.3 Storage classes *(D-075, D-100)*

| Bucket | Versioning | Lock | Clean-up |
|---|---|---|---|
| Quarantine | Off | None | Abandoned uploads after 1–7 days; infected files after 30 days (D-047) |
| Originals | **On**, 35 days (D-098c) | None (D-073) | Old versions expire after the window |
| Derived | Off | None | Deleted with the Original file; not backed up (D-080) |
| Exports | Off | None | Expire after 7 days |
| Digests | On | Compliance | Kept 10 years (D-062) |
| Ledger | On | Locked, at least 120 days | Replicated to the second region (D-100) |

The Security log copy (D-102) also needs append-only, versioned storage, kept 2 years. Which bucket holds it is not yet fixed (Section 15).

### 6.4 Storage growth *(Estimate; R17 §6.1, R19 §9.1)*

| Size | Companies × Documents | Originals | Derived | Database |
|---|---|---|---|---|
| Pilot | 2 × 5,000 | ≈ 19 GB | ≈ 8 GB | ≈ 5 GB |
| Year 1 | 20 × 5,000 | ≈ 189 GB | ≈ 80 GB | ≈ 25–35 GB |
| Growth | 100 × 50,000 | ≈ 9.5 TB | ≈ 4 TB | ≈ 300–400 GB |

These figures come from the earlier analysis. The database column included MySQL full-text indexes; PostgreSQL index sizes are measured in the load test (Section 13 §6.3). Accounts, Contacts and Projects add little. At growth the search text passes the 20 GB trigger in D-064, so a search-engine server is likely to be added then.

### 6.5 Server sizes *(Estimate; R18 §3)*

| Size | Processing server | Database |
|---|---|---|
| Pilot / Year 1 | One 16 GB server (4 vCPU) | Managed, about 2 vCPU and 8 GB with a standby (the size R18 §3 assumed for the shared database) |
| Growth | Intake server + 8-vCPU OCR server (D-077) | A step up to about 32 GB of RAM, for a 16–32 GB memory cache |

The database sizes were worked out for MySQL. **Working assumption:** PostgreSQL needs a similar memory cache for the same hot tables. Web servers were never sized, because Officetul's were to be reused; their size is measured in the spike (**Open question**).

## 7. Alternatives and Trade-offs

| Question | Options | Choice |
|---|---|---|
| Region | **Singapore** / Philippines / Tokyo | Singapore as the working default: about 30 ms from Manila, full services; Philippine regions lack managed storage and databases (R18 §2) |
| Provider | AWS / Akamai/Linode / Laravel Cloud / others | **Not chosen (D-125).** Each candidate is checked against §6.1; Linode's lock and Laravel Cloud's region are unconfirmed |
| Processing | Run on the web servers / **dedicated server** / serverless | Dedicated: isolation (D-051), predictable cost |
| Database | **Managed** / self-managed | Managed: backups, restore and patching handled (D-121) |
| Queue | **Database** / Redis / hosted queue | Database first: nothing extra to run at this scale *(Recommendation)* |

## 8. Recommendation

Keep §6.1 as the checklist for choosing a provider *(Recommendation)*:
1. Before the own-company pilot, score each candidate against every row of §6.1.
2. Prove the riskiest rows on the candidate: compliance-mode lock, old-version expiry, CDN headers, row-level security with our database roles, and the extensions.
3. Prefer one provider for everything. If none meets every row, keep files, processing and backups together and say so in the data processing addendum.

## 9. Cost and Operational Implications

See [Section 18](18-cost-estimates-and-operating-model.md). Hosting is not chosen, so there is no current figure.

**Estimate, from the earlier analysis; hosting not chosen (D-125).** For reference only, the earlier figures were (ex VAT, at ₱63.088 per US dollar):

| Item | Earlier example | Notes |
|---|---|---|
| 16 GB processing server | ≈ ₱7,800/month on AWS; ≈ ₱6,100 on Linode | D-077 |
| Object storage (S3 Standard, Singapore) | $0.025 per GB-month | R18 §2.1 |
| Locked backups | ≈ ₱500/month pilot; ≈ ₱2,200 year 1 | D-080 |
| Whole increment on AWS | ≈ ₱8,500/month pilot; ≈ ₱13,800 year 1 | R18 §3.1; excluded web servers, the base database and email, which Recordant now pays for itself |

Most of the fixed cost at pilot and year 1 was the processing server. A standalone app adds its own web servers, database and email on top.

## 10. Risks and Limitations

Section 19 is the single home for risks (D-110c).

| ID | Risk | Mitigation |
|---|---|---|
| RK-56 | **Recordant spans two providers** because no single one meets every requirement | Keep files, processing and backups together; one data processing addendum lists both |
| RK-57 | **Container images don't run on ARM servers**, about 24% more cost | Check before choosing server types |
| RK-58 | **A client or the lawyer requires Philippine hosting** | Revisit; Alibaba and Huawei Manila are the candidates to research; government options in FEATURES F16.4 |
| RK-59 | **OCR is slower than the laptop estimate** | D-050 benchmark on the real server class |
| — | **The managed PostgreSQL lacks an extension or role control** we need | Part of the §8 check; the search port allows another adapter *(New; for Section 19)* |

## 11–12. Questions and Decisions

Grilling Round 13, Q1–Q2; Round 17 Q5 (D-121) and Q9 (D-125).

## 13. Confirmed Decisions

| ID | Decision |
|---|---|
| D-051 | Each file tool in its own unprivileged container, no network; workers separate from web servers |
| D-073 | Storage versioning for Original files; no object lock on them |
| D-076 | Singapore; no Philippine hosting in the MVP. Amended by D-125: no provider chosen |
| D-077 | One dedicated 16 GB processing server; a separate OCR server at growth |
| D-080 | Locked daily backups in a second region, separate account |
| D-099 | Pipeline workers on the processing server with their own settings and limited access |
| D-100 | Purge ledger in its own locked storage class |
| D-103 | Downloads through a CDN on a separate domain, 5-minute signed links, safe headers |
| D-121 | Managed PostgreSQL (supersedes D-078) |
| D-125 | Hosting deferred; provider-neutral requirements kept |

## 14. Open Questions

- Which provider? Decided before the own-company pilot against §6.1 (D-125).
- Does Laravel Cloud offer a Singapore region with the controls in D-051, D-061 and D-080? (OQ-035.)
- Linode Singapore compliance lock; DigitalOcean lifecycle support for old versions.
- D-080's fallback for non-AWS hosting named MySQL tools (XtraBackup, binlogs). What is the PostgreSQL equivalent with a locked copy? (Section 15.)
- Web server size for a Rust app at pilot scale. (Spike, D-122.)
- ARM compatibility of the tool images.
- Real OCR speed (D-050).
- Lawyer A12: any reason to prefer Philippine hosting?

## 15. Dependencies

Depends on D-045 to D-051, D-059, D-061, D-064, D-073 to D-075, D-079 to D-081, D-099 to D-103, D-121 and D-125. Feeds Sections 15, 18 and 20, and FEATURES F7.13.

## 16. Sources

R18 (accessed 2026-10-20), especially the AWS Price List API and the Akamai/Linode pricing pages; R13, R14, R16, R17 and R19. Laravel for Rust pages S-023 and S-024 (accessed 2026-12-09).

## 17. Next Steps

- [x] Processing server agreed (D-077)
- [x] Database engine agreed (D-121)
- [x] Hosting deferred with requirements kept (D-125)
- [ ] Provider checklist scored before the own-company pilot (§8)
- [ ] PostgreSQL backup fallback for non-AWS hosting (Section 15)
- [ ] Image ARM check and OCR benchmark on the server class