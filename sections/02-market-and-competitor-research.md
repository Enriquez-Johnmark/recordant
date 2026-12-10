# 02 — Market and Competitor Research

## 1. Purpose

Learn what a Philippine paper-heavy organisation would **compare Recordant with**: what to **copy**, what to **avoid**, and where Recordant can **differ**.

Re-scoped on 2026-12-09. The earlier version studied ERP-embedded document apps (Odoo Documents, ERPNext) and how to price a module inside an ERP. This replaces the Officetul-module plan (D-115): there is no ERP to sit inside, so buyers will see Recordant as a separate product beside the tools they already use. ERP and accounting suites stay in this section only as one kind of alternative (§5.6).

Prices in this section are **market context only**. Recordant has no price; pricing is deferred (D-126).

## 2. Status

**Owner agreed (Round 17, D-115, D-117, D-120, D-126), 2026-12-09.** Rewritten for the standalone app (D-115). Round 5 decisions D-018 to D-022 are kept where they still apply; see §13.

Research basis, all researched 2026-10-18; **no new research was done for this rewrite**:
- [R02](../research/R02-dms-alternatives-landscape.md): standalone DMS, cloud storage, vertical and local alternatives. A first-pass snapshot, not a deep comparison.
- [R05](../research/R05-erp-embedded-document-apps.md): document apps inside ERPs. Its web-search quota ran out partway, so NetSuite and SAP Business One are thin.
- [R06](../research/R06-capture-addons-and-pricing.md): capture add-ons, Philippine price anchors, unit costs and VAT.
- [R01](../research/R01-ph-sme-market-and-demand-drivers.md): Philippine market and regulation.

Prices may have changed since 2026-10-18. Re-check them before any external use (RK-05).

## 3. Executive Summary

- **The real incumbent is general cloud storage.** Google Workspace, Microsoft 365 and Dropbox all keep version history. Audit logs and retention sit in their higher tiers, none has a Philippine data region, and none ships document-control conventions such as revision codes or review dates. *(Verified fact for the features, R02 §3.2; the conventions gap is an Open question, R02 §3.3)*
- **There is a price gap.** Nothing with document control was found between Google Workspace through PH resellers (about ₱280–612 per user per month) and DocuWare through a PH reseller (₱33,970 a month for 5 users, about ₱6,800 per user). *(Verified fact for the published prices [S-014]; that buyers want to pay for the middle is unproven, R02 (c))*
- **The local supply is thin and enterprise- or government-oriented.** A first-pass search found no SME-focused, self-serve DMS from a Philippine company. *(Open question: absence in one search, R02 §4)*
- **No global vendor checked publishes PHP prices.** PHP prices exist only through resellers. *(Verified fact, R02 §5.3)*
- **Vendors meter AI data extraction, not storage or capture.** Odoo charges €0.05–0.15 per digitised document; Zoho Books caps "autoscans" per plan. *(Verified fact, R05 §1, R06 §1, §3)*
- **An "official version" marker is rare.** None of the ERP and accounting suites reviewed documents one (R05 §10). Among DMS products, NetDocuments (law, quote only) has one, and SharePoint offers major/minor versions with content approval that needs setup (R02 §2.2, §3.2). *(Verified fact for the products checked)*
- **Filipino OCR is not a gap at engine level.** Tesseract ships a Filipino model. Handwriting is an Open question. *(Verified fact, R02 §5.1)*
- **Philippine data residency is not a legal requirement.** The Data Privacy Act does not impose general localisation, and no AWS, Azure or Google Cloud region exists in the Philippines. *(Verified fact (secondary), R02 §5.2)*

**Recommendation:** position Recordant on six differentiators: (1) OCR search inside every scan with no per-page OCR fee; (2) an Official version marker; (3) Philippine document types; (4) links to Contacts and Projects; (5) a tamper-evident activity log; (6) industry packs. Detail and safe wording in §8.

## 4. Business Context

- Recordant is a **standalone product** (D-115). Buyers adopt it beside whatever they already use: paper, email, chat apps, Google Drive or Microsoft 365, and an accounting system. *(Working assumption, R01 §2)*
- The target is **every paper-heavy organisation in the Philippines** (D-117). A buyer in each segment may also see a vertical tool built for that segment (§5.4).
- **There is no sales channel** (RK-04). Each comparison is made in a direct conversation, usually against free or already-paid storage. *(Working assumption)*
- **Pricing is deferred** (D-126). Usage is still measured (D-097), so a pricing decision later has real data.

## 5. Verified Research Findings

### 5.1 General cloud storage: the real incumbent (R02 §3)

| | Google Workspace | Microsoft 365 (SharePoint, OneDrive) | Dropbox |
|---|---|---|---|
| Price | US$7–22 per user per month (USD on the PH page). PH resellers: about ₱280 a month (vendor's claim) to ₱509–612 (anecdotal) | PHP price not verified; about US$7 Basic (secondary) | US$15 Standard, US$24 Advanced per user per month |
| Versions | Uploaded files: may be purged after 30 days or 100 newer versions unless "Keep forever" | Strong: major/minor versions, required check-out, content approval | 180 days (Standard), 1 year (Advanced) |
| Approvals | Business Standard and above | Content approval in libraries; Teams Approvals | Not listed |
| Retention, legal hold | Vault in Business Plus and Enterprise only | Business Premium: basic retention labels | Not verified |
| Audit log | Enterprise-tier editions (Business tiers: Open question) | Purview Audit Standard, 180 days | File-event log on Advanced only |
| OCR | Basic, files up to 2 MB | Pay-as-you-go, US$0.001 per page | Not verified |
| Data region | US or Europe only | APAC includes Singapore; no Philippines | US, Australia, Japan only |

All **Verified fact** from official pages except where marked (R02 §3.1, §3.2).

**What they lack for formal document control** *(Open question until tested with users, R02 §3.3)*: no revision schemes or review and expiry dates out of the box; no client- or matter-centred structure; audit and retention gated to higher tiers. Microsoft 365's building blocks are strong; the gap is likely setup and ease of use for small organisations.

### 5.2 Open-source and self-hosted DMS (R02 §1)

| Product | Licence and cost | Main limit for a Philippine organisation |
|---|---|---|
| Paperless-ngx | Free, GPL-3.0 | A personal or small-office archive; no approvals; no multi-company setup documented |
| Mayan EDMS | Free, GPL-2.0 | Heavy to host; single-maintainer risk |
| OpenKM | Community 7.0+ is a free binary, no longer open source; Professional by quote | Audit log is Professional only |
| LogicalDOC | Community free (LGPL); paid editions by quote | No OCR or workflow in Community |
| Alfresco Community | Free, LGPL-3.0 | Needs at least 13 GB RAM; audit off by default |
| Nextcloud | Free (AGPL); Enterprise from €71.29 per user per **year**, minimum 100 users | OCR only through a third-party plugin |
| Seafile | Community free; Pro free up to 3 users, then US$48 per user per year | Audit is Pro only; image OCR only |

All **Verified fact** (R02 §1). **Takeaway:** every option needs someone to host and run it. Only Alfresco and Mayan ship approvals in a free edition, and both are heavy to run.

### 5.3 Commercial DMS (R02 §2.1)

| Product | Published price | Notes |
|---|---|---|
| DocuWare | Vendor range US$30–125+ per user per month. **PH reseller 1doc.ph: ₱33,970 a month (5 users), ₱76,970 (15), ₱174,970 (40)**; paid support ₱11,600–38,280 a month extra | Version control, workflow, audit and OCR. Reseller status is the reseller's own claim [S-014] |
| M-Files | €65 per seat per month, billed annually | OCR is an optional module; no PH presence found |
| Laserfiche | US$73 per user per month, minimum 5 users; implementation excluded | Records management is an add-on; nearest office Hong Kong |
| Zoho WorkDrive | US$2.50–11 per user per month, minimum 3 users | Audit trail in Business only; no PH or Singapore data centre; no PHP pricing |

All **Verified fact** from vendor or reseller pages (R02 §2.1). Common complaints are cost and a steep learning curve (DocuWare, *anecdotal*).

### 5.4 Vertical tools by segment (R02 §2.2–§2.4)

| Segment | Products | What the research found |
|---|---|---|
| Law | Clio (from US$49 per user), NetDocuments and iManage (quote only), PracticePanther (US$49–124 per user per month) | NetDocuments has an "Official Version" and Approve option. Clio has no native OCR (older help article). No PH presence found. Local legal tools (LawSys, MyLegalWhiz, Beveron) are case management first. |
| Accounting | SmartVault (US$65–110 per user per month), Karbon (US$59–99), TaxDome (US$800–1,200 per user per **year**, US), Suralink (quote) | Client portals, document requests and e-signature are mature. **None shows PHP pricing, Philippine tax forms or any BIR workflow.** |
| Construction | Procore (by annual construction volume), Autodesk Docs and Oracle Aconex (quote), Fieldwire (free to US$89 per user per month) | Large PH contractors already use these (Makati Development Corp., First Balfour, Malolos–Clark Railway). Whether small and mid contractors do is an Open question. |
| Government, health, schools, real estate, finance, insurance, HR, logistics, manufacturing, pharmacy, NGOs, travel | Not researched | **Open question.** Only Archive One (local) says it targets HR, LGUs and hospitals (vendor's claim, R02 §4). |

**Verified fact** for prices and features as published, except where marked.

### 5.5 Philippine vendors and integrators (R02 §4)

| Vendor | Offer | Evidence |
|---|---|---|
| 1doc.ph, Makati | DocuWare reseller with PHP plan prices; claims "BIR-compliant archiving" without citing a rule | Vendor's claim |
| Paperless Trail, Archive One | Local DMS (SaaS, on-premises, private Azure); audit trail, full-text search, scanning services; no pricing | Vendor's claim |
| Infobuilder, U-BIX, Copylandia | OpenText integrator; own DMS "DocuVu" with scanning; DOKMEE distributor | Vendor's claim |
| Edamame (Kintone partner) | Blog quotes Kintone from ₱1,050 and DocuWare about ₱2,500 per user per month | Vendor's claim, biased source |

Local support exists only through resellers and integrators. Whether small organisations feel a support gap is an Open question (R02 §5.5).

### 5.6 Accounting and ERP suites with document features (R05, R06)

An organisation's finance team may already keep receipts in one of these. Recordant sits beside them, and connects through its public API later (D-120; FEATURES Stage 15).

| Product | Price (published) | Document features | Limits |
|---|---|---|---|
| Odoo Documents 19 | Enterprise only: US$11.20 per user per month (Custom US$20.40 for automations) | Folders, one "Linked to" record, email alias per folder, document requests | OCR €0.05–0.15 per document; no official-version marker documented; 30-day trash only; 64 MB per file on Odoo Online |
| Zoho Books | US$0–200 per organisation per month | Documents Inbox, one email address per organisation, autoscan | 50–1,000 scans a month by plan, then US$8–10 per 50; 5 MB per file; a cleared Inbox item can't be retrieved |
| Xero (PH) with Hubdoc | US$7–75 per month; Hubdoc included in every PH plan (standalone US$12) | Capture by email, phone and upload | No document cap published |
| Business Central | US$80–110 per user per month | Attachments and Incoming Documents | Two separate file stores; OCR from third parties or paid AI |
| ERPNext | Free, open source | Files attached to records | Exactly one record per file; no file-content versioning; 25 MB default |
| Juan (local) | ₱2,000 a month per organisation (Essentials) | Receipt photos in the mobile app | No document management module |

All **Verified fact** (R05 §1–§4, R06 §1–§2), except ERPNext's missing content versioning, which R05 infers from the schema.

### 5.7 Pricing models and price anchors (market context only; R06 §3, §7)

| Model | Example | Published figure |
|---|---|---|
| Bundled into an accounting plan | Hubdoc in Xero PH; QuickBooks receipt capture | ₱0 extra |
| Per user | Odoo Standard; most DMS and vertical tools | ≈ ₱562–703 per user per month for Odoo (Estimate) |
| Flat per organisation | Juan Essentials; Zoho Books; Hubdoc standalone | ₱2,000; US$10–200; US$12 a month |
| Quota plus top-up packs | Zoho autoscan | US$10 per 50 scans (≈ US$0.20 each) |
| Prepaid credits per document | AutoEntry; Odoo IAP | US$0.19–0.26 per credit; €0.05–0.15 per document |
| Storage tiers | Odoo Online; DigitalOcean Spaces | "Up to 100 GB" unmetered; US$5 for 250 GiB |

**Takeaways** *(Estimate, R06 §1–§2)*:
- Capture and attachments are bundled in the main accounting products. AI extraction is what gets metered.
- Local SME accounting software clusters around ₱2,000 a month per organisation.
- Foreign tools sell to Philippine buyers in USD.

**VAT** *(Verified fact, R06 §5)*: RA 12023 and RR 3-2025 put 12% VAT on digital services, for resident and nonresident sellers. Philippine businesses buying from foreign cloud providers withhold the 12% VAT themselves (reverse charge). Sales of ₱3,000,000 a year or less are VAT-exempt.

### 5.8 Possible gaps and how strong the evidence is (R02 (c))

| Possible gap | Strength |
|---|---|
| Price gap between free storage and the PH DocuWare entry plan | **Medium.** Prices verified; demand for the middle unproven |
| No PHP pricing or self-serve PH billing from global SaaS | **Medium-strong** for the fact; **weak** that it blocks purchase |
| No PH-localised accounting-firm portal (BIR forms, 5-year retention, tax calendar) | **Medium** for absence; demand unknown |
| SMB legal DMS with approvals and audit, PH-priced | **Weak-medium**; law-firm demand unvalidated |
| Small and mid contractors underserved | **Weak-medium**; Fieldwire's free and Pro tiers may cover them |
| PH data residency | **Weak** as a legal driver; Open question as a trust driver |
| Filipino OCR | **Not a gap** for printed text; handwriting is an Open question |

**What would show Recordant is not needed** (R02 (d)): target organisations are satisfied with Drive or SharePoint folders; a local IT partner can configure Microsoft 365 document control cheaply; local resellers already quote SME-friendly prices; or each segment is already served by its vertical tool.

## 6. Technical Analysis

Product principles the comparison supports. All are already decided or listed in [FEATURES.md](../FEATURES.md).

- **Self-hosted OCR** (OCRmyPDF and Tesseract, English and Filipino; D-049). It keeps OCR cost to server time (§9), which is what makes "no per-page OCR fee" affordable. Cloud OCR is used only if a company opts in.
- **Many-to-many labelled Links** to built-in Contacts and Projects (D-019, D-120). This avoids ERPNext's one-record limit and Business Central's two stores.
- **Folders alone grant access** (D-093, ADR 0006), with "Why can I see this?" panels (D-020). Link-granted View comes later (FEATURES F9.9).
- **Files up to 1 GB** (D-045), well above Zoho's 5 MB, ERPNext's 25 MB and Odoo Online's 64 MB.
- **The Inbox is a to-do list**: an item waits until someone files it, with a waiting count (D-112, FEATURES F3.11). Nothing is destroyed by clearing it. Rejected items are deleted after 30 days, and the deletion is logged (D-092).
- **Store identical files once** within a company (D-070), as Frappe does with content hashes.

## 7. Alternatives and Trade-offs

| Question | Options | Trade-off |
|---|---|---|
| Who to position against | Cloud storage / enterprise DMS / vertical tools | Cloud storage is the habit and costs little; enterprise DMS sets the high price anchor; vertical tools are deeper in one segment but foreign-priced and not localised |
| Horizontal or vertical | One product with industry packs (D-117) / separate vertical products | Packs reuse one core; verticals may still be deeper in their own segment |
| OCR charging | Per page or quota (Odoo, Zoho) / no per-page fee | No per-page fee is simpler to sell, but needs self-hosted OCR and fair-use limits; settled when pricing reopens (D-126) |
| Build or adopt open source | Wrap Paperless-ngx or Mayan / own build | Own build (D-115, D-116); open source as components only. Several DMS candidates are GPL or AGPL, and AGPL tools are excluded (D-051) |
| Local hosting | Philippine data centre / Singapore or other region | Residency is a trust argument, not a legal one (R02 §5.2); hosting is deferred (D-125) |

## 8. Recommendation

1. **Position Recordant on six differentiators.** Each one is a *Recommendation*; the claim wording follows D-029 and [Section 10](10-authenticity-and-certified-true-copies.md) §10.

   | Differentiator | Evidence it differs | Built in | Safe wording |
   |---|---|---|---|
   | **Search inside every scan, with no per-page OCR fee** | Odoo charges per document; Zoho caps scans; Google's built-in OCR handles files up to 2 MB (R05 §1, R06 §1, R02 §3.2) | FEATURES Stage 4 (D-049) | "Search the words inside every scan." "No per-page OCR fee" only once pricing is decided (D-126) |
   | **Official version marker** | None of the ERP and accounting suites reviewed documents one; NetDocuments has one but is quote-only for law firms (R05 §10, R02 §2.2) | F2.2–F2.3 (D-038) | "Always know which version is official." |
   | **Philippine document types** | No global product advertises BIR-specific features; TaxDome is not localised for PH (R02 §2.3, §5.4) | F2.5 (D-023, D-024), identifier search F4.15 (D-066) | "Ready for Sales Invoices, 2307s, permits and other Philippine documents." Never "BIR-compliant" |
   | **Links to Contacts and Projects** | Cloud storage has no client- or matter-centred structure (R02 §3.3); ERPNext allows one record per file (R05 §2) | Stage 6 (D-019, D-120) | "See every document for a client or project in one place." |
   | **Tamper-evident activity log** | Dropbox and Zoho WorkDrive keep file audit logs for their top tiers; Google Workspace lists them for Enterprise editions (R02 §2.1, §3.2) | Stage 5 (D-061) | "Tamper-evident for changes after upload", only once the hash chain and digest run in production (F5.13). Never "tamper-proof" |
   | **Industry packs** | Vertical tools exist for law, accounting and construction, but not localised; other segments were not researched (R02 §2) | Stage 13 (D-117) | "Set up for your industry." Each pack ships only after its research |

2. **Positioning line** *(Recommendation)*: "Recordant: find paper fast. Search inside every scan, link it to the right client or project, and always know which version is official." It avoids "go paperless" (D-029).
3. **Copy these patterns** *(Recommendation; R05 §8)*. All are already in FEATURES.md:
   - an email address per company for scans, with approved senders only (Odoo, Zoho; F10.5);
   - the Inbox as a to-do list (Zoho, Business Central; F3.11);
   - document requests with an assignee and reminders (Odoo; D-022, F10.3);
   - a missing-documents checklist per Contact or Project, in place of the old expenses report (F10.4, D-120);
   - a person confirms extracted data before it is saved (Zoho, NetSuite; F14.1).
4. **Avoid these pitfalls** *(Recommendation; R05 §9, R02)*:
   - audit or core features locked to the top tier (Odoo, Workspace, Dropbox);
   - surprise per-document OCR charges;
   - small file limits;
   - destructive Inbox clearing (Zoho);
   - OCR with no progress shown: show the backlog to admins (F4.6);
   - a steep learning curve, the common complaint about DocuWare, Procore and TaxDome (*anecdotal*).
5. **Research competitors per industry pack** before that pack ships, starting with the segments §5.4 did not cover. *(Recommendation)*
6. **When pricing reopens**, quote in PHP, flat per company, and say whether 12% VAT is included. Foreign competitors' USD pricing is then a point in Recordant's favour. *(Recommendation, R06 §9; pricing deferred, D-126)*

## 9. Cost and Operational Implications

Unit costs from R06 §8, as inputs for Section 18. They are not Recordant prices. The AWS Singapore figures are reference prices only; no provider is chosen (D-125).

| Cost | Unit price | ≈ PHP |
|---|---|---|
| Object storage (AWS S3, Singapore) | US$0.025 per GB per month | ₱1.57 |
| Plain OCR, cloud (Google, AWS, Azure) | US$1.50 per 1,000 pages | ₱94 |
| Plain OCR, self-hosted Tesseract | Server time only | ≈ ₱1–2 per 1,000 pages (Estimate) |
| AI receipt and invoice extraction | US$10 per 1,000 pages | ₱628 |

- **Variable costs are small; fixed costs dominate.** The earlier "about ₱48 per company a month" figure counted only storage, OCR and email. Section 18 found the fixed processing server and ops time far larger. *(Estimate, [Section 18](18-cost-estimates-and-operating-model.md))*
- **The standalone app adds costs** that Officetul would have shared: web servers, our own database and email sending (REPLAN-STANDALONE). Section 18 is redone for the standalone app.
- **Foreign cloud bills carry 12% VAT** under the reverse charge (R06 §5).
- **Selling against free tools takes time per customer:** a demo, onboarding, and help moving the first documents in. *(Working assumption; no estimate)*

## 10. Risks and Limitations

Risks live in [Section 19](19-risk-register.md) (D-110c). The ones this section informs:

| ID | Risk | Mitigation (summary) |
|---|---|---|
| RK-02 | **Incumbent good enough**: organisations stay on Drive or chat apps | Lead with the six differentiators (§8) |
| RK-04 | **No sales channel** (reopened by D-115) | Own pilot first; first client from a segment that needs no extra research (Section 01 §8) |
| RK-05 | **Source quality**: some figures are search excerpts, vendor claims or secondary sources | Labels on every figure; re-check before external use |
| RK-14 | **OCR quality too low** on poor scans and phone photos | OCR benchmark before the first external client (D-050) |
| RK-64 | **Prices below the fixed cost floor** | Pricing deferred (D-126); usage measured meanwhile (D-097) |

RK-12 (merged into RK-64) and RK-13 (closed for the first release by D-093) no longer need action here.

**Limitations:**
- The research is from 2026-10-18 and is a first pass.
- Only law, accounting and construction tools were researched. The other 12 segments in D-117 were not.
- Microsoft 365 and Odoo PHP prices were not verified. NetSuite and SAP Business One are thin.
- Several local vendors' features are their own claims.

## 11. Questions for the Senior Partner

The project owner decided Round 17. Whether the senior partner still has a role after D-115 is an **Open question** ([OQ-036](../OPEN-QUESTIONS.md)). If the answer is yes:

1. Do you agree with the six differentiators and the positioning line (§8)?
2. Should competitor research per industry pack be budgeted (§8 item 5)?

The [meeting guide](../meeting-guides/02-erp-document-apps-and-pricing.md) holds the talking points.

## 12. Decisions Required

| Decision | Owner | Status |
|---|---|---|
| Positioning and differentiators (§8 items 1–2) | Project owner (and the senior partner, if OQ-036 says so) | Recommendation, pending |
| Competitor research per industry pack (§8 item 5) | Project owner | Recommendation, pending |
| Pricing: OCR fee, per-company or per-user, VAT wording | Project owner | Deferred (D-126) |

## 13. Confirmed Decisions

From the [Decision Log](../DECISION-LOG.md). The Round 17 decisions (2026-12-09) override older rows.

| ID | Decision | Status now |
|---|---|---|
| D-018 | Pricing deferred until the cost estimate (Section 18) | Still deferred; it now waits until the owner reopens pricing (D-126) |
| D-019 | Many-to-many labelled Links between Documents and records | Stands; Links now point to Contacts and Projects (D-120) |
| D-020 | The folder decides who sees a Document; link visibility opt-in, with "why can I see this" | Stands; link-granted View moved to Should by D-093 (FEATURES F9.9) |
| D-021 | Add an expenses report and Philippine preset document types | Preset types stand (amended by D-023, D-024); the expenses report is dropped by D-120 |
| D-022 | Document requests come with the client portal, after the first release | Stands; FEATURES F10.3 and F12.3 |
| D-023, D-024 | Philippine preset document types, "OR" alias, accounting-firm pack | Stand (FEATURES F2.5, F13.1); D-023's report part is dropped by D-120 |
| D-029 | Claims policy | Stands |
| D-049 | Self-hosted OCR; cloud OCR only if the company opts in | Stands |
| D-115 | Standalone product; Officetul integration cancelled | New |
| D-117 | Every paper-heavy organisation in the Philippines; one industry pack per segment | New |
| D-120 | Links point to built-in Contacts and Projects; expenses report dropped | New |
| D-126 | Pricing deferred; scope is the complete product in FEATURES.md | New |

## 14. Open Questions

- Do Philippine organisations want to pay for the middle of the price gap? *(Open question; demand is a hypothesis, D-006)*
- Who competes in the 12 D-117 segments not yet researched? *(Open question; regulatory side in OQ-037, OQ-038)*
- Is Philippine data residency a buying factor? (R02 §5.2)
- Do local resellers quote SME-friendly prices below their published plans? (R02 (d))
- Odoo PHP prices; whether Odoo searches inside PDFs; whether any ERP offers retention (R05 §11).
- Microsoft 365 PHP prices (R02 §3.1).
- OQ-020 (pricing): deferred by D-126.

## 15. Dependencies

- **Depends on:** Section 01 decisions; [FEATURES.md](../FEATURES.md).
- **Feeds:** Section 05 (Official version), Section 07 (OCR), Section 10 (claims), Section 17 (scope), Section 18 (costs and future pricing), Section 19 (risks), and each industry pack (FEATURES Stage 13).

## 16. Sources

Details are in R02, R05, R06 and R01. Sources already in the [Source Register](../sources/SOURCE-REGISTER.md): S-014 (DocuWare reseller pricing) and S-015 to S-022 (Odoo, Frappe, Zoho, Xero, Juan, AWS). Citations of the form "R02 §3.2" point to sources listed in that research note; R02 sources used here are not yet in the register.

## 17. Next Steps

**Acceptance criteria for closing Section 02:**
- [x] Re-scoped from ERP-embedded apps to standalone alternatives (D-115)
- [x] Competitor pricing kept as market context only; no Recordant price (D-126)
- [ ] Owner accepts or changes the positioning and differentiators (§8)
- [ ] R02 sources used here added to the Source Register
- [ ] Prices re-checked before any external use (RK-05)
- [ ] Competitor scan done for each industry pack before it ships
