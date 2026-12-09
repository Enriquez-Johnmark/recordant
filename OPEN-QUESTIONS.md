# Open Questions

Questions that block a decision. Facts that research can find are research tasks, not entries here, unless research has already failed to find them.

**Owner:** who must answer. **Round:** the grilling round where it is asked.

| ID | Question | Why it matters | Owner | Round / source | Status |
|---|---|---|---|---|---|
| OQ-001 | Who is the first customer? | | | Round 1 Q1 | **Answered → D-001** |
| OQ-002 | What is the product for? | | | Round 1 Q2 | **Answered → D-002** (ERP module) |
| OQ-003 | ISO goal: certification is a **future goal**; which standard (ISO/IEC 27001, ISO 9001:2026, both) and when. App stays ISO-ready (D-011). | Section 04; claims we can make | Senior partner | Round 1 Q3 → Round 3 Q5 | **Future goal; senior partner decides; not blocking (D-028)** |
| OQ-004 | How the module is made | | | Round 3 Q1 | **Answered → D-010** (native build in Officetul) |
| OQ-005 | Which segment first? | | | Round 1 Q5 | **Answered → D-003, D-004** (all ERP clients; no interviews) |
| OQ-006 | Team, timeline, budget | | | Round 1 Q6 | **Answered → D-005** |
| OQ-007 | Existing evidence of demand | | | Round 1 Q7 | **Answered → D-006** |
| OQ-008 | How is the ERP's multi-tenancy implemented, and what are its auth, roles, file storage, queues and hosting? The ERP is multi-tenant Laravel; repository access comes after design. | Decides tenant isolation, file namespaces and search isolation in the DMS | Whoever maintains the ERP | Round 3 Q7 (questionnaire) | **Not applicable (D-115):** no Officetul integration |
| OQ-013 | MVP shape | | | Round 4 Q1 | **Answered → D-014** |
| OQ-014 | Scanner-to-DMS route | | | Round 4 Q2–Q3 | **Answered → D-015, D-016** (details pending R04) |
| OQ-015 | Paper originals | | | Round 2 Q4 | **Answered → D-008** |
| OQ-016 | Client samples and calls | | | Round 2 Q6 | **Answered → D-009** (not feasible) |
| OQ-017 | Do target organisations already have office scanners or multifunction printers? | Decides whether we ever supply hardware | Owner | Round 3 Q4 | Unknown; mitigated by phone capture (D-016). Captured in the client document profile. |
| OQ-018 | Should the DMS run its own authenticated mail-submission service for scanners, or rely on clients' email accounts? | Microsoft 365 and Google are dropping password-only device mail; a service of our own is more to operate and secure | Owner (Phase 7 grilling) | R04 §0, §9 | **Answered → D-094** (no own mail service; scan-to-email after the pilots) |
| OQ-019 | Do Philippine ISPs (PLDT, Globe, Converge) block outgoing mail ports on business lines? Which scanner models do pilot clients actually have? | Whether scan-to-email works on site | Pilot (device census) | R04 §10 | Pilot task |
| OQ-020 | Price the Documents app: included in the subscription or a separate add-on? How is Officetul priced today (per user, per company, tiers), and what margin is needed? | Revenue model; the one-stop pitch | Senior partner | Round 5 Q1 | **Deferred (D-126):** pricing waits until the owner reopens it |
| OQ-021 | Tax adviser: can scans replace paper purchase invoices and 2307s; does RR 5-2014's e-storage standard survive; e-invoice retention; default review period of 5 or 10 years? | Claims we can make; paper-original defaults | Tax adviser | R07 §4 | Needs professional |
| OQ-022 | Lawyer: client-file retention and copies after turnover; notarial records custody; cloud hosting of privileged files; AMLA coverage; DOLE, PhilHealth and Pag-IBIG retention; digital logbooks | Law pack; retention defaults; privacy terms | Philippine lawyer | R07 §4, R08 §5 | Needs professional |
| OQ-023 | Research gaps: current PCAB cycle, RA 12009 IRR warranty and retention terms, COA retention for contractors, FSIC validity, official SC e-filing text | Construction and law packs | Research (later) | R07, R08 | Deferred to pack design |
| OQ-024 | Is the company already registered with the NPC (as PIC/PIP for Officetul), with a named DPO? Who owns the D-032 pre-launch privacy tasks? | Pre-launch gate for external clients | Senior partner / owner | Round 7 Q4 | Not answered |
| OQ-025 | How does Officetul decide who may open a record (expense, project): roles only, record ownership, or branch/department? Can one user belong to several companies? Is there a "log in as" feature? | Link visibility (D-053), company switching, Support access (D-057) | Owner (ERP questionnaire Q18–Q24) | R15 §12 | **Not applicable (D-115):** we design our own roles and company membership (Round 17 Q8) |
| OQ-026 | Where will the Log digest live: AWS Singapore Object Lock, or a local store with WORM? | Tamper-evidence claim (D-061) | Owner (Phase 10 hosting) | R14 §12 | **Answered → D-076, D-080** (AWS Singapore Object Lock; replicated to the backup account) |
| OQ-027 | Is the PNPKI (DICT) time-stamp service live and open to private users? | Next-release time-stamps | Research (ask DICT) | R14 §2.4 | Before the next release |
| OQ-028 | Which MySQL version does Officetul run? If 8.0 or MariaDB, how much effort is the upgrade to MySQL 8.4 LTS for all apps, and who does it? | D-074 requires 8.4 LTS before the pilot | Owner / Officetul maintainer | Round 12 Q11 | **Not applicable (D-115):** database engine reopened (Round 17 Q5) |
| OQ-029 | Link labels can name people ("Expense #881 · Juan dela Cruz"). Must they be blanked when a person's data is erased? | Privacy (RA 10173 s.16) vs Link history | Lawyer (with the retention release) | R17 §10 | Open |
| OQ-030 | Second backup region: Tokyo (proposed) or Malaysia (cheaper, but locked-vault support unclear)? | Backup location named in the addendum (D-080) | Owner (technical check) | R19 §11 | **Deferred (D-125):** decided with hosting |
| OQ-031 | What hourly rate should the cost model use for ops time (placeholder ₱600)? | Cost per company and break-even (Section 18) | Owner / senior partner | R18 §4 | **Deferred (D-126):** with pricing |
| OQ-032 | Does the cancelled Officetul agreement restrict reusing this discovery work, the Officetul name, or contacting Officetul's clients? | Whether the plan can proceed as written; risk RK-90 | Owner, then a lawyer | Round 17 Q2 | **Owner: disregard Officetul (D-118).** A lawyer reading the agreement is still recommended (RK-90) |
| OQ-033 | What is the product called, and which domains do we register (app and separate download domain, D-103)? | Every screen, the claims list (D-029), the addendum | Owner | Round 17 Q3 | **Working name Masinop (D-118).** Trademark (IPOPHL) and domain checks pending |
| OQ-034 | Does Laravel for Rust (beta, 0.x) support MFA or passkeys, resumable S3 upload, row-level security, triggers and restricted database users in migrations, and separate workers? Not found on the pages read 2026-12-09. | Security and pipeline decisions (D-046, D-052, D-058, D-061, D-099); risks RK-86, RK-87 | Developers (framework spike) | Round 17 Q6 | **Answered 2026-12-09 by the spike** ([report](spike/report/SPIKE-REPORT.md)): row-level security, triggers, roles and separate workers work through migrations and the built-in queue; MFA and resumable multipart upload are not built in and were filled with `totp-rs` and the AWS SDK. Still to repeat on real servers and storage before Gate A. |
| OQ-035 | Does Laravel Cloud offer a Singapore region with the controls in D-051, D-061 and D-080? | Whether the framework's recommended host is usable | Research | Round 17 Q9 | **Deferred (D-125):** decided with hosting |
| OQ-036 | Does a senior partner (or anyone besides the project owner) still approve scope, gates and pricing after D-115? | Who signs off Gates A and B | Owner | Round 17 Q2 (unanswered) | Open; the owner decides until told otherwise |
| OQ-037 | Government: which procurement, records (RA 9470, National Archives disposition schedules), audit and hosting rules apply to a cloud DMS for government offices and LGUs? | Government pack (F13.4) and hosting (F16.4); RK-91 | Research, then lawyer | D-117 | Open; before any government client |
| OQ-038 | Health, finance and HR records: what stricter handling, retention and regulator rules apply (sensitive personal information, BSP, CDA, Insurance Commission, DOH)? | Packs F13.5, F13.8, F13.9, F13.10; RK-92 | Research, then lawyer | D-117 | Open; before those packs |
| OQ-039 | With no ERP sales channel, how do we reach customers, and how large is each D-117 segment? | Go-to-market; RK-04 | Owner | Section 01 rewrite | Open |
| OQ-040 | Who competes in the 12 D-117 segments R02 did not cover? Would organisations pay for the middle of the price gap? Does Philippine data residency affect buying? | Positioning and later pricing | Research | Section 02 rewrite | Open |
| OQ-009 | Do scanned manual or loose-leaf books of accounts satisfy the BIR, given RR 7-2024's hard-copy rule and RA 8792 s.13? | Accounting-segment feature scope | Philippine lawyer / tax adviser | R01 §3a | Needs professional |
| OQ-010 | Does the CPRA set a minimum retention period for client files? | Law-firm retention rules | Philippine lawyer | R01 §3b | Needs professional |
| OQ-011 | How many Philippine organisations hold ISO 9001 and ISO 27001 certificates? | Sizes goal B | Senior partner (optional free CertSearch login) | R03 §8 | Future goal; senior partner decides (D-028) |
| OQ-012 | What would a Philippine certification body quote an SME of the partner's size for 9001:2026 or 27001:2022? | ISO goals A and C cost | Senior partner (request quotes) | R03 §8 | Future goal; senior partner decides (D-028) |
