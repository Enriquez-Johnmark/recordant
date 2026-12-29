# Research Index

> **Note (2026-12-09):** R01–R22 were written while the DMS was planned as an Officetul module. Their research findings still hold; their Officetul-specific recommendations are replaced by D-115 to D-128 (see [REPLAN-STANDALONE.md](REPLAN-STANDALONE.md)). Notes are historical records and are not renamed.

Raw research notes live in [`research/`](research/). Each note cites its own sources with access dates and labels its claims. Section documents summarise and link to these notes.

| ID | Title | Question | Status | Used by |
|---|---|---|---|---|
| R01 | [Philippine SME market and demand drivers](research/R01-ph-sme-market-and-demand-drivers.md) | How big is the market, how digital is it, and which regulations create document-management demand in each candidate segment? | Done 2026-10-18 | Section 01 |
| R02 | [DMS alternatives landscape (first pass)](research/R02-dms-alternatives-landscape.md) | What already solves this, at what price, and where are the gaps? | Done 2026-10-18 | Sections 01, 02 |
| R03 | [ISO standards primer](research/R03-iso-standards-primer.md) | Which standards are certifiable, what's current, and what can a DMS contribute? | Done 2026-10-18 | Sections 01, 04 (ISO is a future goal owned by the senior partner, D-028) |
| R04 | [Scanner capture options](research/R04-scanner-capture-options.md) | How do scans get from an office scanner into a cloud app, and what does each route cost and require? | Done 2026-10-18 | Sections 01, 06, 12 |
| R05 | [ERP-embedded document apps](research/R05-erp-embedded-document-apps.md) | How do Odoo Documents, ERPNext/Frappe, Zoho, Business Central, NetSuite and SAP B1 handle documents, and what can we copy or avoid? | Done 2026-10-18 | Section 02 |
| R06 | [Capture add-ons and pricing](research/R06-capture-addons-and-pricing.md) | How are receipt-capture and document add-ons priced, what do PH SME tools cost, and what are the unit costs? | Done 2026-10-18 | Sections 02, 18 |
| R07 | [Document types: general SME and accounting firms](research/R07-doc-types-general-sme-and-accounting.md) | Which documents does every PH SME and every accounting firm handle, and which belong in the MVP presets? | Done 2026-10-18 | Section 03 |
| R08 | [Document types: law firms and construction](research/R08-doc-types-law-and-construction.md) | Which documents do law firms and contractors handle, and what belongs in later industry packs? | Done 2026-10-18 | Section 03 |
| R09 | [Electronic records, evidence and certified copies](research/R09-electronic-records-evidence-and-certified-copies.md) | What may the app claim about electronic copies, signatures, authenticity and certified true copies? | Done 2026-10-19 | Sections 10, 11 |
| R10 | [Data privacy for a SaaS DMS](research/R10-data-privacy-for-saas-dms.md) | What do the DPA, IRR and NPC rules require of clients (controllers) and Officetul (processor)? | Done 2026-10-19 | Sections 11, 12, 15 |
| R11 | [File formats and previews](research/R11-file-formats-and-previews.md) | Which formats to accept, preview and extract text from; tool licences and risks | Done 2026-10-20 | Section 06 |
| R12 | [OCR engines and benchmark](research/R12-ocr-engines-and-benchmark.md) | Which OCR engine for English/Filipino search, at what cost, and how to test it | Done 2026-10-20 | Section 07 |
| R13 | [Upload security and scanning](research/R13-upload-security-and-scanning.md) | How to receive large files safely, scan them, and fail closed | Done 2026-10-20 | Section 12 |
| R14 | [Activity log and integrity](research/R14-activity-log-and-integrity.md) | What to log, how to make the log tamper-evident, fixity checks, PH log rules | Done 2026-10-20 | Section 09 |
| R15 | [Tenant isolation and permissions](research/R15-tenant-isolation-and-permissions.md) | Keeping companies separate, folder permissions, permission-aware search, support access, MFA | Done 2026-10-20 | Sections 09, 12 |
| R16 | [Search architecture](research/R16-search-architecture.md) | Which search engine and design for details and OCR text, with exact access filtering | Done 2026-10-20 | Section 13 |
| R17 | [Data model and ERP integration](research/R17-data-model-and-erp-integration.md) | Tables, keys, Links to Officetul records, app contract, storage layout, MySQL vs PostgreSQL | Done 2026-10-20 | Sections 13, 16 |
| R18 | [Hosting and cost model](research/R18-hosting-and-cost-model.md) | Where to host, monthly cost per tier and per company, pricing implications, ops model | Done 2026-10-20 | Sections 14, 18 |
| R19 | [Backup, retention and disaster recovery](research/R19-backup-retention-and-disaster-recovery.md) | Recovery targets, backups, exit deletion, restore testing, disaster scenarios | Done 2026-10-20 | Section 15 |
| R20 | [MVP scope synthesis](research/R20-mvp-scope-synthesis.md) | MVP feature inventory from D-001–D-088, conflicts, effort vs timeline, release gates | Done 2026-10-21 | Section 17 |
| R21 | [Architecture proposal](research/R21-architecture-proposal.md) | Context, components, key flows, deployment, cross-cutting concerns, code-review checks; ADRs in `docs/adr/` | Done 2026-10-21 | Section 20 |
| R22 | [Risk register and roadmap](research/R22-risk-register-and-roadmap.md) | All risks RK-01–RK-85 ranked with owners; month-by-month roadmap, critical path, next release | Done 2026-10-21 | Sections 19, 21 |
| R23 | [E-signatures and eNotarization](research/R23-e-signatures-and-enotarization.md) | What W14.9 must know of e-signature law, and what changed since R09 | Partly done 2026-12-28 | W14.9 |
| R24 | [What goes in the first industry packs](research/R24-industry-packs.md) | Document types, fields and Folders for quality (ISO), non-profits, accounting, law, construction, HR and real estate, with what says so, and questions for the advisers | Partly done 2026-12-29 | W13.2–W13.4, W13.8, W13.11, W13.13, W13.15 |
| R25 | [What goes in the packs for government and licensed trades](research/R25-industry-packs-licensed-trades.md) | Document types for government, clinics, schools, finance, insurance, logistics, pharmacies and travel, from the laws themselves; the implementing rules and later amendments were not read | Partly done 2026-12-29 | W13.5–W13.7, W13.9, W13.10, W13.12, W13.14, W13.16; RS-01, RS-02, RS-05, RS-06 |
| R26 | [Which model finds a Fact by what a question means](research/R26-search-by-meaning.md) | Eight open models against 105 made-up questions in English, Filipino and both, on our own machine | Done 2026-12-29 | W14.18; RS-07, OQ-041 |

## Not yet researched (planned)

- Philippine legal research in depth: e-Commerce Act, Rules on Electronic Evidence, notarial rules, certified true copies (Phase 5)
- Industry workflow mapping per segment (Phase 3, mostly from interviews)
- OCR tool benchmark design, including Filipino-language support (Phase 7)
