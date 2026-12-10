# 18 — Cost Estimates and Operating Model

## 1. Purpose

Describe **what drives the cost of running Recordant** and **who runs it day to day**. This section **does not set a price** and **does not choose a host**. Both are deferred (D-125, D-126). It keeps the operating rules that still hold and lists what must be costed when hosting is chosen.

## 2. Status

**Owner agreed (Round 17, D-125, D-126), 2026-12-09.** Rewritten for the standalone app (D-115).

- **Still stand:** plan meters (D-086), the operating model (D-087), meters measured but not enforced (D-097).
- **Deferred:** pricing (D-018, D-086 quota sizes, D-088) until the owner reopens it (D-126); hosting until before our own pilot (D-125).
- **Figures:** every number below comes from the earlier cost model for the Officetul module ([R18](../research/R18-hosting-and-cost-model.md), [R19](../research/R19-backup-retention-and-disaster-recovery.md), October 2026, at ₱63.088 per US dollar, excluding 12% VAT unless stated). Each is marked "**Estimate from the earlier Officetul-module analysis; to be redone when hosting is chosen**". That model left out the web servers and database, which Officetul already paid for.

## 3. Executive Summary

- **No price yet** (D-126). The first external client gets free-pilot terms in writing (Section 17 §6.4, Gate B).
- **No host yet** (D-125). The requirements stand: S3-compatible storage with versioning, lifecycle rules and compliance-mode object lock; managed PostgreSQL with point-in-time restore; an isolated processing server; locked backups in a second region.
- **The cost drivers are known,** even without numbers: storage that grows forever, OCR pages, the fixed processing server, backups and ops time. *(R18 §4)*
- **A standalone app costs more to run** than the module did. We now pay for our own web servers, our own managed PostgreSQL, transactional email and our own monitoring. *(Working assumption)*
- **The earlier model found a fixed monthly floor** that dominated until about 50 companies. *(Estimate from the earlier Officetul-module analysis; to be redone when hosting is chosen)* The standalone floor will be higher.
- **Meters, not limits:** storage and OCR pages are measured per company and shown, not enforced (D-086, D-097).
- **Ops: 12–16 hours a month in year 1,** a named on-call person and a named backup (D-087).

## 4. Business Context

Recordant is sold on its own to paper-heavy organisations (D-117). There is no ERP subscription to absorb its costs, and no shared servers or database. Every running cost is ours.

The owner has chosen to build the complete product first (D-126) and price it later. The running cost still matters now, for two reasons:
- the hosting choice before our own pilot (D-125) fixes most of the cost;
- whatever price is set later must cover the fixed floor, not just the cost per Document.

## 5. Verified Research Findings

| Finding | Source |
|---|---|
| AWS Singapore prices for S3, EC2, RDS, SES and data transfer, read from the AWS Price List API in October 2026 | R18 §3 |
| Akamai/Linode Singapore published prices for compute, object storage and managed databases | R18 §3.2 |
| 12% VAT applies to foreign cloud services; whether it is creditable is unconfirmed | R18 §3, R06 §5 |
| Laravel for Rust runs "anywhere a Linux server runs" and recommends Laravel Cloud; whether Laravel Cloud has a Singapore region with the needed controls is unknown (OQ-035) | [REPLAN-STANDALONE.md](../REPLAN-STANDALONE.md) §2 |
| Competitor price anchors (Odoo, Dext, Juan) were collected for the module | R18 §5.1, R06; to be refreshed for standalone DMS products when pricing is reopened |

These prices were read for the module's design. They must be read again for the chosen host.

## 6. Technical Analysis

### 6.1 Cost drivers

**What the earlier model covered.** *(Estimate from the earlier Officetul-module analysis; to be redone when hosting is chosen; R18 §4)*

| Driver | Earlier figure | Matters when |
|---|---|---|
| Processing server (ClamAV, conversion, OCR), one 16 GB server (D-077) | ≈ ₱7,800 a month on AWS, ≈ ₱6,100 on Linode | Always; dominates small scale |
| Stored Documents (storage + backup + database rows) | ≈ ₱6.5 per 1,000 Documents a month; ≈ ₱99 per extra 50 GB incl. VAT | Grows every month; there is no automatic purge (D-041) |
| Locked backups in a second region (D-080) | ≈ ₱500 a month at pilot, ≈ ₱2,200 in year 1 | Grows with stored files |
| OCR pages (self-hosted, D-049) | ≈ ₱7 per 1,000 pages | Minor; bursts need capacity, not money |
| Inbound email | ≈ ₱40 per 1,000 emails | Minor; only from Stage 10 (scan-to-email) |
| Ops time | 12–16 hours a month in year 1 (D-087) | Always |
| Users | ≈ nothing | — |

At that time the earlier model put the fixed floor at about ₱13,000–21,000 a month, and the full cost per company at about ₱900–1,270 a month with ops time at a placeholder ₱600 an hour (D-088). *(Estimate from the earlier Officetul-module analysis; to be redone when hosting is chosen)*

**What a standalone app adds.** *(Working assumption; no figures until hosting is chosen)*

| New cost | Why we now pay it |
|---|---|
| **Web servers** (number and size set with hosting) | Officetul's servers served the module's pages |
| **Managed PostgreSQL** with point-in-time restore, sized for every table (D-121, D-125) | The module used Officetul's shared database |
| **Transactional email** (invitations, password resets, MFA and security notices, alerts, later reminders) | Officetul sent these |
| **Our own monitoring and logging** (uptime, errors, alerts, log storage) | Officetul's monitoring covered its servers |
| **Download domain and CDN** (D-103, D-119) | Was planned before, but now under our own brand |
| **Domains and certificates** for the app and download domain (OQ-033) | New brand |
| **Our own staff console and account support** (F1.13, D-124) | Login and accounts were Officetul's |

**Recommendation:** when hosting is chosen, re-run R18's method with these items added, for three sizes: our own pilot, about 20 companies, about 100 companies.

### 6.2 What plans measure *(D-086, D-097)*

| Meter | Rule now |
|---|---|
| Storage per company (GB) | Measured and shown per company (admin page and ops report); no limit |
| OCR pages per month | Measured and shown; no limit |
| Back-file scanning | Quoted as a separate project (D-086); processed after new captures (F4.6) |
| File size | The only hard limit: 1 GB per file (D-045) |
| Users | Not metered: they cost almost nothing (D-086) |

Quota sizes, top-up blocks and billing come with pricing (FEATURES.md F15.7).

### 6.3 Pricing *(deferred, D-126)*

Pricing waits until the owner reopens it (D-126; OQ-020). The "included in the ERP subscription" option is gone with the module (D-115).

When pricing is reopened, it needs:
- the redone cost model (§6.1), including the standalone items;
- actual ops hours and meter readings from our own pilot;
- fresh competitor prices for standalone DMS products;
- the tax adviser's answer on VAT credit.

Until then, nobody quotes a price to a client (RK-82).

### 6.4 Operating model *(D-087; R18 §6)*

The earlier task list still applies. Hours are the earlier figures. *(Estimate from the earlier Officetul-module analysis; to be redone when hosting is chosen)*

| Task | Hours a month (year 1 / growth) |
|---|---|
| Patching the processing server and tool images; urgent fixes | 3 / 5 |
| ClamAV signatures, held files, false positives | 1.5 / 4 |
| Alerts: queues, fixity, digests, disk, errors | 3 / 6 |
| Restore drills (D-085) | 1.5 / 2 |
| Security log review (D-057, D-060) | 2 / 3 |
| Incident duty and tabletop drills (D-032) | 1 / 2 |
| Capacity, cost review, upgrades | 1 / 3 |
| **Total** | **≈ 12–16 / 20–30** |

**New standalone tasks** *(Working assumption; hours not estimated)*:
- patching and upgrading our own web servers and PostgreSQL;
- framework upgrades, one release at a time with the full test suite (D-122, RK-86);
- email deliverability (sender domain, bounces);
- account help: locked-out users, MFA resets, invitations (D-124).

**People** *(D-087)*:
- a **named on-call person** and a **named backup**; the backup also carries the 24-hour breach-notice duty (D-032);
- a runbook and a break-glass kit. D-087 gives the kit to the senior partner. Who holds it if the senior partner is no longer involved is part of OQ-036.

**Managed services** reduce ops time. A managed PostgreSQL service handles backups, point-in-time restore and patching (D-121, D-125). **Recommendation:** use a managed email-sending service too, and pick deploy tooling with the host.

## 7. Alternatives and Trade-offs

| Question | Options | Choice |
|---|---|---|
| What to meter | Users / **storage and OCR pages** | Storage and pages (D-086): they match the costs |
| Limits now | Enforce quotas / **measure only** | Measure only (D-097), until pricing is decided |
| Database | Self-run / **managed PostgreSQL** | Managed (D-121, D-125) |
| Provider | AWS Singapore / Linode / Laravel Cloud / other | Deferred (D-125). The requirements decide first; cost second |
| Email sending | Own mail server / **managed service** | **Recommendation:** managed; no own mail-submission service (D-094) |

## 8. Recommendation

- When hosting is chosen (before Gate A, D-125), redo the cost model with the standalone items in §6.1.
- Record actual ops hours and meter readings from our own pilot (F8.7).
- Reopen pricing only with the redone model in hand. Any price must cover the fixed floor.

## 9. Cost and Operational Implications

This section is the cost model. The key numbers are **not known yet**: the fixed monthly floor and the ops hours of a standalone app. Both are set by the hosting choice and measured in our own pilot.

## 10. Risks and Limitations

Full detail in [Section 19](19-risk-register.md).

| ID | Risk | Mitigation |
|---|---|---|
| RK-64 | **Prices set below the fixed floor** | Redo the cost model before pricing is reopened (§8) |
| RK-65 | **Storage tail:** no automatic purge (D-041), so heavy clients grow costs forever | Meters shown per company (D-086, D-097); quotas come with pricing |
| RK-66 | **Estimates are wrong**, and now certainly out of date | Redo with the chosen host; re-run after the pilot and the OCR benchmark |
| RK-67 | **Ops time is underestimated**, more so with our own web servers and database | Track actual hours from our own pilot |
| RK-84 | **The cloud owner account** is held by one person or lacks MFA | Company address, hardware MFA, sealed copy in the break-glass kit |
| RK-89 | **Wider scope we now own** adds running work (accounts, email, support) | Managed services; invite-only accounts first (D-124) |

## 11–12. Questions and Decisions

Grilling Round 13, Q11–Q13 (meters, ops, cost model). Grilling Round 17, Q9–Q10 (hosting and pricing deferred).

## 13. Confirmed Decisions

| ID | Decision |
|---|---|
| D-086 | Plans meter storage and OCR pages, not users; back-file scanning quoted separately |
| D-087 | Ops budget and named on-call people |
| D-097 | Meters measured and shown, not enforced; 1 GB file size the only hard limit |
| D-121 | Managed PostgreSQL |
| D-125 | Hosting deferred; requirements kept |
| D-126 | Pricing deferred until the owner reopens it |

D-088 (the cost model and pricing options go to the senior partner) waits with pricing (D-126).

## 14. Open Questions

- **OQ-020:** pricing model and level. Deferred (D-126).
- **OQ-031:** the real ops hourly rate. Deferred with pricing.
- **OQ-030:** the second backup region. Decided with hosting (D-125).
- **OQ-035:** whether Laravel Cloud has a Singapore region with the needed controls. Decided with hosting.
- **OQ-036:** who besides the owner approves pricing and holds the break-glass kit.
- Whether the 12% VAT on cloud bills is creditable (tax adviser).

## 15. Dependencies

Depends on D-077, D-080, D-086, D-087, D-097, D-121, D-125, D-126, and on [Section 14](14-storage-and-server-requirements.md) (storage and servers) and [Section 15](15-backup-retention-and-disaster-recovery.md) (backups). Feeds [Section 17](17-mvp-scope-and-prioritisation.md) (Gate A hosting item) and [Section 21](21-implementation-roadmap.md) (roadmap).

## 16. Sources

[R18](../research/R18-hosting-and-cost-model.md) (accessed 2026-10-20) and [R19](../research/R19-backup-retention-and-disaster-recovery.md), both written for the Officetul module; competitor prices from R06; [REPLAN-STANDALONE.md](../REPLAN-STANDALONE.md) §2.

## 17. Next Steps

- [x] Plan meters and ops model agreed (D-086, D-087)
- [x] Pricing and hosting deferred (D-125, D-126)
- [ ] Choose hosting before Gate A (D-125)
- [ ] Redo the cost model for the chosen host, with the standalone items
- [ ] Re-run the model with data from our own pilot
