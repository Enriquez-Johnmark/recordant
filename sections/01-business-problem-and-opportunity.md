# 01 — Business Problem and Product Opportunity

## 1. Purpose

Decide **whether there is a problem worth solving, for whom, and why us**, before any product or technology decision.

This version is for **Recordant** (D-132; first called Masinop, D-118), a standalone document management web app. It replaces the Officetul-module plan (D-115): there is no ERP to sell through, no ERP client base and no ERP records to link to.

## 2. Status

**Owner agreed (Round 17, D-115, D-117, D-118, D-123, D-126, D-127), 2026-12-09.** Rewritten for the standalone app (D-115). Decisions D-001 to D-017 (Rounds 1–4, 2026-10-18) are kept where they still apply; see §13.

**Who approves:** the project owner decided Round 17. Whether the senior partner still approves problem, customer, scope and budget after D-115 is an **Open question** ([OQ-036](../OPEN-QUESTIONS.md)). Until it is answered, the owner decides.

Research basis: [R01](../research/R01-ph-sme-market-and-demand-drivers.md) (market and regulation), [R02](../research/R02-dms-alternatives-landscape.md) (alternatives), [R03](../research/R03-iso-standards-primer.md) (ISO) and [R04](../research/R04-scanner-capture-options.md) (scanner capture). All were researched on 2026-10-18; no new research was done for this rewrite. No customer interviews were done, by decision (D-009).

## 3. Executive Summary

**What we will build** *(decided)*: **Recordant**, a standalone document management web app with its own login, users, companies and database (D-115). It is built on Laravel for Rust with Inertia and React (D-116) and PostgreSQL (D-121). The scope is the complete product in [FEATURES.md](../FEATURES.md), built stage by stage (D-126). There are no dates (D-123).

**For whom** *(decided)*: **every paper-heavy organisation in the Philippines**, served horizontally, with an industry pack per segment (D-117). The first user is **our own company**; then paper-heavy organisations we can reach directly (D-117, D-127). Government offices and healthcare need their own research before any client is onboarded (RK-91, RK-92).

**The problem it solves** *(Working assumption, to be validated by the pilot)*: organisations can't quickly find a paper document, can't tell which copy is the official one, can't connect it to the client, project or case it belongs to, and can't tell who has seen or changed it.

**Why Recordant** *(Working assumption; detail in [Section 02](02-market-and-competitor-research.md))*:
- General cloud storage (Google Drive, Microsoft 365) is the real incumbent. It is cheap, but formal document control needs higher tiers or expert setup (R02 §3).
- Enterprise DMS reaches the Philippines through resellers at about ₱6,800 per user per month (R02 §5.3, [S-014]).
- A first-pass search found no SME-focused, self-serve DMS from a Philippine company (R02 §4), and nothing with document control priced between the two (R02 (c)). That gap is where Recordant aims.
- Recordant's proposed differentiators are OCR search inside every scan, an Official version marker, Philippine document types, links to Contacts and Projects, a tamper-evident log and industry packs (*Recommendation*, Section 02 §8).

**What we must not claim** *(Verified fact, R03; decision D-029)*: software cannot be "ISO-certified", and Recordant does not make clients legally compliant. The app never says "court-admissible", "tamper-proof", "BIR-compliant", "certified true copy" or "go paperless".

**The main risks**:
- Demand is unproven (D-006, RK-01).
- **We have no sales channel.** Without an ERP client base we must find and convince every customer ourselves (RK-04, reopened by D-115).
- The framework is beta; a spike proves it first (D-122, RK-86, RK-87).

## 4. Business Context

| Factor | What we know | Label |
|---|---|---|
| Product | Recordant, a standalone web app (trademark and domain checks pending, OQ-033) | Decision D-115, D-132 |
| Stack | Laravel for Rust (beta, 0.x, breaking changes possible before 1.0) with Inertia and React; PostgreSQL | Decision D-116, D-121; Verified fact for beta status [S-023, S-024] |
| Target market | Every paper-heavy organisation in the Philippines, in 15 named segments (§4.1) | Decision D-117 |
| First customers | Our own company, then paper-heavy organisations we can reach directly | Decision D-117, D-127 |
| Sales channel | **None.** No ERP client base and no one-stop sale. Each customer is found directly | Verified fact (D-115); risk RK-04 |
| Team and timeline | No timeline or team plan for now; the team builds in the order of FEATURES.md | Decision D-123 |
| Pricing | Deferred until the owner reopens it | Decision D-126 |
| Hosting | Deferred; requirements kept, no provider chosen | Decision D-125 |
| Approver | The project owner decided Round 17. The senior partner's role after D-115 is unconfirmed | Open question (OQ-036) |
| Cancelled agreement | Owner: disregard Officetul (D-118). A lawyer reading the agreement is still recommended | Open question (OQ-032, RK-90) |
| Prior customer evidence | None recorded | Verified fact (D-006) |

**Problem statement** *(Working assumption until the pilot)*:

> Paper-heavy Philippine organisations keep most of their documents on paper, or scattered across email, chat apps and shared drives. They can't find a document quickly, can't tell which copy is the current official one, can't see every document for one client, project or case, and have no record of who saw or changed it. Paper is also exposed to loss, flood and staff turnover. Recordant lets them capture paper by upload or phone; search by the text inside it; link it to their Contacts and Projects; control who sees it; and keep a full history. They keep the paper originals (D-008).

### 4.1 Target segments and why they are paper-heavy

D-117 names 15 segments. The reasons below are short. Where no source was found, the reason is a **Working assumption** and is tested by the pack research before that pack ships (FEATURES Stage 13).

| Segment (D-117) | Why it handles a lot of paper | Label |
|---|---|---|
| Accounting, bookkeeping and audit firms | Books and "other accounting records" are kept 5 years (RA 11976) [S-004]. Manual and loose-leaf books stay in hard copy (RR 7-2024, R01 §3a). Firms also collect clients' invoices, receipts and BIR 2307s. | Verified fact (law); Working assumption (collecting clients' paper) |
| Law firms | Supreme Court filing moved to PDF in 2025 [S-008]. Notaries keep a bound register and, since 2025, email duplicate originals to the court as PDFs; eNotarization started in 2026 [S-009] (R01 §3b). Client files hold sensitive personal information (R01 §3b). | Secondary sources; Working assumption (sensitive information) |
| Construction, engineering and architecture firms | Drawings change through many revisions. Engineers and architects can be liable if a structure collapses within 15 years of completion (Civil Code art. 1723, R01 §3c). Building permits, logbooks and certificates are filed with the Building Official (R01 §3c, secondary). | Verified fact (art. 1723); secondary (Building Code) |
| Government offices and LGUs | Letters, resolutions, vouchers and permits are tracked on paper. Flood losses of government case records are reported (Ondoy 2009, Yolanda 2013; R01 §4). Records law, procurement and hosting rules are not yet researched (OQ-037). | Anecdotal (losses); Working assumption; research required (RK-91) |
| Clinics, hospitals and laboratories | Consent forms, lab results, referrals and PhilHealth claim documents. Health records are sensitive personal information. | Working assumption; research required (OQ-038, RK-92) |
| Schools and universities | Enrollment forms, report cards, transcripts, diplomas and faculty files, kept for many years. | Working assumption |
| Real estate developers, brokers and property managers | Titles, tax declarations, deeds, contracts to sell and leases. Actions on written contracts prescribe in 10 years (Civil Code art. 1144, R01 §3a). | Verified fact (art. 1144); Working assumption (document mix) |
| Banks, lending companies, cooperatives and microfinance | KYC documents, loan applications, promissory notes and collateral documents per loan. Financial and insurance activities are one of the five largest MSME sectors (52,924 MSMEs, R01 §1.2) [S-001]. | Verified fact (count, excerpt); Working assumption (documents); research required (OQ-038) |
| Insurance agencies and brokers | Policies, endorsements and claims documents per client. | Working assumption; research required (OQ-038) |
| HR, manpower and BPO firms (and every employer) | An employee "201 file" with contracts, IDs, and SSS, PhilHealth, Pag-IBIG and BIR 2316 forms. Labour retention rules need a lawyer (OQ-022). | Working assumption |
| Logistics, freight forwarders and customs brokers | Bills of lading, airway bills, commercial invoices, packing lists, import entries and delivery receipts per shipment. | Working assumption |
| Manufacturers and distributors | SOPs, controlled documents, QA records, certificates of analysis and licences. Manufacturing (140,180) and wholesale/retail (604,313) are among the largest MSME sectors (R01 §1.2) [S-001]. | Verified fact (counts, excerpt); Working assumption (documents) |
| Pharmacies and drug distributors | FDA licences, product registrations and dangerous-drugs records. | Working assumption; research required |
| NGOs, foundations and associations (incl. HOAs and condominium corporations) | Registration papers, board resolutions, minutes, donor agreements and membership records. A corporation must keep a record of all business transactions, minutes and resolutions, "regardless of the form in which they are stored" (Revised Corporation Code s.73, R01 §3a). | Verified fact (the rule); Working assumption (which organisations it covers) |
| Travel and immigration agencies | Passport and visa copies, bookings and application forms per client. These are personal information. | Working assumption |

**Common to all segments** *(Verified fact)*: every organisation that processes personal data has security, breach and disposal duties under the Data Privacy Act [S-010, S-011]. Every BIR-registered business keeps its records for 5 years [S-004].

## 5. Verified Research Findings

### 5.1 Market size (R01 §1)

| Finding | Label |
|---|---|
| 1,241,733 MSMEs in 2023, 90.43% of them micro | Verified fact, from a search excerpt [S-001] |
| Largest MSME sectors: wholesale/retail 604,313; accommodation and food 190,899; manufacturing 140,180; other services 87,197; financial/insurance 52,924 | Verified fact, from excerpt [S-001] (R01 §1.2) |
| Formal-sector counts: 970 legal establishments (2022), 2,512 construction establishments (2024). Small sole proprietors are excluded. | Verified fact, from excerpt [S-002, S-003] |
| No counts were pulled for the other D-117 segments (government offices, clinics, schools, cooperatives and others) | Open question |
| No credible data on cloud use, IT budgets, or document loss at private Philippine organisations | Open question (R01 §2, §4, §5) |

**Implication** *(Working assumption)*: the market is broad, but the national MSME count is not the addressable market. Many micro firms have little paper, and many paper-heavy organisations (hospitals, universities, banks, LGUs) are not MSMEs at all. Segment sizes are mostly unknown.

### 5.2 Evidence of pain (R01 §4)

- Reported losses of paper records in floods concern **government** offices (Ondoy 2009, Yolanda 2013). They are news reports. *(Anecdotal)*
- No credible source measures document loss, retrieval time or audit-preparation effort at Philippine **private** organisations. *(Open question)*

### 5.3 Regulatory context (R01 §3)

These shape **features and claims**. They are not the main sales trigger, because Recordant is sold horizontally.

| Area | What it means for Recordant | Label |
|---|---|---|
| Data Privacy Act + NPC Circular 2023-06 | Baseline for any app that stores client files: access control, MFA for sensitive data, backups, breach notification, disposal duties | Verified fact [S-010, S-011] |
| NPC registration (Circular 2022-04) | Organisations with 250+ employees, or processing sensitive personal information of 1,000+ people, must register. Many of our customers will cross this line. | Verified fact for the thresholds, from excerpt (R01 §3d); Working assumption for our customers |
| E-Commerce Act s.13 | An accurate, accessible electronic copy can satisfy a legal duty to keep records, and a third-party service may be used. This supports Recordant's value but doesn't make it sufficient. | Verified fact [S-006] |
| BIR (RA 11976, RR 7-2024) | Records are kept 5 years. **Manual and loose-leaf books must be kept in hard copy**, so digitising them doesn't replace the paper (D-008). | Verified fact (law) [S-004]; details secondary (R01 §3a) |
| BIR e-invoicing (RR 26-2025) | Covered taxpayers issue e-invoices by 31 Dec 2026; micro taxpayers are exempt. Whether customers expect a DMS to hold e-invoices is untested. | Verified fact [S-005]; Working assumption (relevance) |
| Revised Corporation Code s.73; Civil Code arts. 1144 and 1723 | Corporate records are kept whatever their form; contract actions prescribe in 10 years; building liability runs 15 years. These push organisations to keep records longer than the tax minimum. | Verified fact (R01 §3a, §3c) |
| Rules on Electronic Evidence | A document's evidentiary weight depends on how reliably it was stored. Activity logs and file integrity help. | Verified fact [S-007] |
| Law-firm changes (e-filing, notarial PDFs, eNotarization) | Input for the law pack (F13.2) | Secondary sources [S-008, S-009] |

### 5.4 Alternatives (R02)

Detail in [Section 02](02-market-and-competitor-research.md).

| Alternative | Price signal | Gap a client might see *(Working assumption)* |
|---|---|---|
| General cloud storage (Google Workspace, Microsoft 365, Dropbox) | About ₱280–612 per user per month for Google Workspace through PH resellers; Microsoft 365 PHP price not verified (R02 §3.1) | Audit and retention sit in higher tiers; no official-version convention or Philippine document types out of the box |
| Enterprise DMS via local resellers | ₱33,970 a month for 5 users, about ₱6,800 per user (DocuWare via 1doc.ph) [S-014] | Price and implementation effort |
| Global vertical SaaS (Clio, SmartVault, Procore and others) | Entry plans about US$39–65 per user per month, or quote only (R02 §2) | No PHP pricing; not localised for Philippine documents |
| Local DMS vendors and integrators (Archive One, U-BIX, Infobuilder) | No public pricing (R02 §4) | Enterprise and government oriented |

### 5.5 ISO (R03)

- Software can't be certified. Organisations are certified against management-system standards by accredited certification bodies. *(Verified fact)*
- ISO 9001:2026 was published 2026-09-16. ISO/IEC 27001:2022 (with its 2024 amendment) is current. The Philippine Accreditation Bureau lists no accredited 27001 certification bodies, so 27001 certification in the Philippines comes from certification bodies accredited abroad. *(Verified fact [S-012, S-013])*
- The design stance is settled: controls are built to support company-level ISO/IEC 27001 evidence (D-011). ISO certification is a **future goal**, handed to the senior partner, and **does not block this project** (D-028; [Section 04](04-iso-certification-strategy.md)). Who holds that decision now depends on OQ-036. *(Open question)*

## 6. Technical Analysis

Only what Section 01's decisions imply. The detail belongs to later sections and [FEATURES.md](../FEATURES.md).

- **Standalone app** (D-115). We build login, MFA, users, companies and roles ourselves. Accounts are invite-only at first, and one user may belong to several companies (D-124).
- **Stack** (D-116, D-121). Laravel for Rust is beta, so a framework spike must pass six criteria before the build; if it fails, the owner chooses Laravel (PHP) with the same Inertia React pages (D-122).
- **Open-source tools are components only** (ClamAV, OCRmyPDF/Tesseract, Gotenberg, Tika), not a separate DMS product. This rule carries over from D-010 into D-116.
- **Capture with nothing installed at the client** (D-015): browser upload and phone capture first. Everything lands in a review Inbox. Scan-to-email waits until a copier check shows the client's devices can use it (D-094; FEATURES F10.5). The reason, from [R04](../research/R04-scanner-capture-options.md): Microsoft 365 turns off simple password sign-in for devices sending mail by default at the end of December 2026, and Google already blocks it. *(Verified fact)*
- **Links point to built-in Contacts and Projects** (D-120), not to ERP records. Other business software connects later through the public API (FEATURES Stage 15).
- **Hosting is deferred** (D-125). The requirements stay: S3-compatible storage with object lock, managed PostgreSQL with point-in-time restore, an isolated processing server, and locked backups in a second region.

## 7. Alternatives and Trade-offs

Resolved for this section:

| Question | Options considered | Outcome |
|---|---|---|
| Commercial model | ERP module / standalone product / service / don't pursue | **Standalone product** (D-115). The ERP module (D-002) ended with the cancelled agreement. |
| How it is made | Own build / embed an open-source DMS engine | **Own build** on Laravel for Rust, open-source tools as components only (D-116); Laravel (PHP) is the fallback (D-122) |
| Market | One segment first / every paper-heavy organisation | **Every paper-heavy organisation**, with industry packs (D-117). Trade-off: a wide market, but less focus for a team with no sales channel (RK-04). |
| Scanner integration | Upload / scan-to-email / phone / PC agent / browser scanning kit | **Upload and phone first; scan-to-email later** (D-015, D-094): nothing to install or maintain at clients |
| Validation | Interviews / samples and calls / pilot | **Pilot**: our own company first, then one external client (D-009, D-127) |

## 8. Recommendation

1. **Answer OQ-036**: does the senior partner, or anyone besides the owner, still approve scope, gates and pricing? *(Open question; Partner decision required if the answer is yes)*
2. **Choose the first external client from segments that need no extra research.** That rules out law firms until lawyer item A13 is answered (D-127), and government and healthcare until their research is done (RK-91, RK-92). Accounting and bookkeeping firms are the natural candidate: their pack is already catalogued (D-024), and they serve many client companies (D-124). *(Recommendation)*
3. **The owner fills in the [client document profile](../questionnaires/client-document-profile.md)** for our own company and for the first external candidate. *(Recommendation)*
4. **Write down demand evidence as it appears**: written free-pilot terms, the pilot measures in RK-01, and how each candidate was reached. With no sales channel, this record is the only test of RK-04. *(Recommendation)*
5. **Review RK-07 in Section 19.** It was about designing without seeing Officetul's code; after D-115 there is no such code. *(Recommendation)*

## 9. Cost and Operational Implications

- **No hardware cost or client-side support** (D-015, D-016).
- **We run everything Officetul would have shared**: login, accounts, our own database, email sending and web servers (REPLAN-STANDALONE; RK-89). The cost model in [Section 18](18-cost-estimates-and-operating-model.md) is redone for the standalone app. Pricing is deferred (D-126).
- **Customer acquisition is a new cost.** Without an ERP channel, each customer needs direct contact, a demo and onboarding. No estimate exists. *(Open question)*
- **Price comparison:** buyers will compare Recordant with what they pay for Google Workspace or Microsoft 365, so hosting and support must stay lean. *(Working assumption)*
- **ISO:** recurring certification-body audit costs if the company pursues certification. No credible Philippine SME figure was found. *(Open question)*

## 10. Risks and Limitations

Section 19 is the single home for risks (D-110c). The ones that come from this section:

| ID | Risk | L / I | Mitigation (summary) |
|---|---|---|---|
| RK-01 | **Weak demand.** Organisations don't adopt or pay for Recordant. | M / H | Own pilot first, then one client (D-127); measure use. |
| RK-02 | **Incumbent good enough.** Organisations stay on Drive or chat apps. | M / M | Lead with what generic storage lacks: search inside scans, Official version, Contacts and Projects (Section 02 §8). *(Recommendation)* |
| RK-03 | **ISO over-claiming**, e.g. "ISO-certified software". | L / M | Claims policy (D-029); Section 04. |
| RK-04 | **Market too thin, no sales channel** (reopened by D-115). We must find and convince every customer ourselves. | H / H | Own pilot first; first client from a segment that needs no extra research (§8). |
| RK-05 | **Source quality.** Several figures come from search excerpts or secondary sources. | H / L | Labels on every figure; re-check before external use. |
| RK-08 | **No pre-pilot validation.** Wrong document assumptions surface late. | M / M | Client document profile; own pilot first. Accepted (D-004, D-009). |
| RK-09 | **Clients destroy paper originals** after scanning. | M / H | Never advise it (D-008); claims policy (D-029). |
| RK-86, RK-87 | **Beta framework** breaks, or lacks a capability we need. | H / M; M / H | Framework spike first, then pin the version (D-122). |
| RK-89 | **Wider scope we now own**: login, accounts, companies, user admin, Contacts and Projects, later billing. | H / M | Invite-only accounts at first (D-124). |
| RK-90 | **The cancelled agreement limits reuse** of this work. | M / H | Lawyer reads the agreement (OQ-032). |
| RK-91 | **Government is a different market** (procurement, records law, hosting). | M / H | No government client before the research (OQ-037). |
| RK-92 | **Health and other sensitive records** need stricter handling. | M / H | Those packs ship only after research and lawyer review (OQ-038). |

L and I for RK-86 to RK-92 are still a **Recommendation** until the register is reviewed (Section 19). RK-10 and RK-11 (scan-to-email) are closed by D-094 and reopen when scan-to-email is scheduled.

## 11. Questions for the Senior Partner

The project owner decided Round 17. Whether the senior partner still has a role after D-115 is an **Open question** (OQ-036). If the answer is yes, the questions are:

1. Do you agree with the target market (D-117) and the first-client approach (§8 item 2)?
2. Do you still own the ISO goal (D-028)?

The [meeting guide](../meeting-guides/01-business-problem-and-opportunity.md) holds the talking points.

## 12. Decisions Required

| Decision | Owner | Status |
|---|---|---|
| Does anyone besides the owner still approve (OQ-036)? | Project owner | Open |
| Does the cancelled agreement limit reuse of this work (OQ-032)? | Owner, then a lawyer | Owner said disregard Officetul (D-118); lawyer check recommended |
| Final brand name and domains (OQ-033) | Project owner | Recordant is chosen (D-132); checks pending, before the first external client |
| First external client's segment (§8 item 2) | Project owner | Recommendation |
| ISO goal (standard and timing) | Senior partner (D-028), if still involved | Future goal; not blocking |

## 13. Confirmed Decisions

From the [Decision Log](../DECISION-LOG.md). The Round 17 decisions (2026-12-09) override older rows.

| ID | Decision | Status now |
|---|---|---|
| D-001 | First customers: our own company first, then paper-heavy organisations we can reach directly | Reworded by D-117 |
| D-002 | Sold as a module of the ERP | **Superseded by D-115** |
| D-003 | Target market: the ERP's client base | **Superseded by D-117** |
| D-004 | No formal interview programme | Listed as reopened (REPLAN-STANDALONE §3.2); Round 17 did not change it. D-009 still rules out calls and sample collection before the pilot |
| D-005 | Team size and pilot date | Amended by D-089; **superseded on dates by D-123** (no timeline or team plan for now) |
| D-006 | No recorded demand evidence; demand is a hypothesis | Still true: no demand evidence has been recorded since |
| D-007 | Native app inside the ERP | **Superseded by D-115** |
| D-008 | Never advise destroying paper originals | Stands |
| D-009 | No client sample-document collection or calls before the pilot | Stands |
| D-010 | Built inside the Officetul codebase | **Superseded by D-115, D-116**; its component-only rule carries over into D-116 |
| D-011 | Controls designed to support company-level ISO/IEC 27001 evidence | Stands |
| D-012 | The pilot is the validation; the owner fills in a client document profile | Listed as reopened (REPLAN-STANDALONE §3.2); Round 17 did not change it. Pilot order is now D-127 |
| D-013 | ERP questionnaire and code review before the build | **Superseded by D-115**; the framework spike (D-122) takes its place |
| D-014 | First-version scope | MVP framing replaced by FEATURES Stages 0–8 (D-126); "links to Officetul records" replaced by Contacts and Projects (D-120) |
| D-015 | Capture by upload, scan-to-email and phone; nothing installed at clients | Stands; scan-to-email moved to Should (D-094), now FEATURES Stage 10 |
| D-016 | No hardware | Stands |
| D-017 | Pilot on our own company, then one client | Reworded by D-127 |
| D-028 | ISO is a future goal, handed to the senior partner, not blocking | Stands; the senior partner's role is OQ-036 |
| D-029 | Claims policy | Stands |
| D-115 | Standalone product; Officetul integration cancelled | New |
| D-116 | Stack: Laravel for Rust with Inertia and React | New |
| D-117 | Target market: every paper-heavy organisation in the Philippines, 15 segments, one industry pack each; government and healthcare researched first | New |
| D-118 | Working name Masinop (renamed by D-132) | New |
| D-132 | Product name Recordant | New |
| D-120 | Links point to built-in Contacts and Projects | New |
| D-121 | Database: PostgreSQL | New |
| D-122 | Framework spike before the build | New |
| D-123 | No timeline or team plan for now | New |
| D-125 | Hosting deferred | New |
| D-126 | Pricing deferred; scope is the complete product in FEATURES.md | New |
| D-127 | Pilot: own company first; new first-client criteria | New |

## 14. Open Questions

[OPEN-QUESTIONS.md](../OPEN-QUESTIONS.md):
- **OQ-036**: does the senior partner, or anyone besides the owner, still approve?
- OQ-032 (cancelled agreement), OQ-033 (brand and domains).
- OQ-037 (government rules), OQ-038 (health, finance and HR records).
- OQ-003, OQ-011, OQ-012 (ISO goal, data and costs).
- OQ-009, OQ-010, OQ-021, OQ-022 (lawyer and tax adviser).
- OQ-017 (do target organisations have scanners?), OQ-024 (NPC registration and DPO).

Not yet in the list *(Open question)*: how we reach customers without a channel, and how large each D-117 segment is.

OQ-008 (Officetul internals) no longer applies (D-115).

## 15. Dependencies

- **Feeds:** Section 02 (alternatives and positioning), Section 03 (workflows), Section 04 (ISO), Section 11 (legal), Section 17 and FEATURES.md (scope), Section 18 (costs), Section 19 (risks).
- **Depends on:** the owner's decisions; OQ-036 (approver); the framework spike (D-122) before the build.

## 16. Sources

Full citations with access dates are in the research notes. Primary sources used here are in the [Source Register](../sources/SOURCE-REGISTER.md) as S-001 to S-014, S-023 and S-024. Citations of the form "R01 §3a" point to sources listed in that research note.

## 17. Next Steps

**Acceptance criteria for closing Section 01:**
- [x] Problem statement and target market agreed by the owner (§4, D-117)
- [x] First customers agreed: own company, then organisations we can reach directly (D-117, D-127)
- [x] Build approach recorded (D-115, D-116, D-122)
- [x] ISO stance recorded: ISO-ready design (D-011); certification is a future goal, not blocking (D-028)
- [ ] Approver confirmed (OQ-036)
- [ ] Brand checks done before the first external client (OQ-033)
- [ ] Client document profile filled in for our own company
