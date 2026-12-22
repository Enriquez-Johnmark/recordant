# Document-Type Catalogue (proposed)

**Status:** agreed by the project owner 2026-10-19 (D-023 to D-026), in [Section 03](../sections/03-philippine-sme-workflows.md). Sources and legal detail: [R07](../research/R07-doc-types-general-sme-and-accounting.md) (general SME, accounting) and [R08](../research/R08-doc-types-law-and-construction.md) (law, construction).

Each preset is configuration data that clients can extend. It is not a separate feature. Field names are business-level; the data model comes in Phases 6 and 9.

## Fields on every document type

| Field | Why |
|---|---|
| Title, document date, document type | Basic findability |
| Linked Contacts and Projects (many-to-many, labelled) | D-019, D-120 |
| Sensitivity: Public / Internal / Confidential / **SPI** (preset default per type) | Data Privacy Act; suggests a default Folder when filing, never grants or removes access (D-098) |
| **Paper original kept? Where? Custodian** | D-008: never advise destroying originals. Several rules require paper originals (R08 §3.5). |
| Expiry / valid-until date (types that expire) | Captured now; reminders in the next release |
| Event date (e.g. completion, matter closed, fiscal year end) | Future retention rules count from events, not upload dates (R08 §3.7) |
| Revision label (free text, e.g. "Rev C") and status (e.g. Draft, For Approval, For Construction, Superseded) | Separate from the system's "official version" marker (R08 §3.3) |
| Optional **notarial details** group: Doc No., Page No., Book No., Series of | On every notarized PH document; searchable (R08 §3.10) |

## MVP presets: every SME (22)

"Typical links" was first written for Officetul records (Expenses, Payments, Customers). Since D-120 a Document links to a **Contact** (customer, supplier, employee, bank, agency) or a **Project**; entries such as "payment" or "tax return" now describe what the Document relates to, recorded as a Link label or a Related document. "Company" means the Document is about the company itself and needs no Link.

| # | Preset | Typical links | Key extra fields | Default sensitivity | Paper original | Expires |
|---|---|---|---|---|---|---|
| 1 | **Sales Invoice (issued)** | Sales invoice, customer | Invoice no., type, buyer TIN, gross, VAT, VAT class | Confidential | Keep per BIR (copy) | — |
| 2 | **Invoice (purchase)** | Expense/bill, supplier | Supplier TIN, invoice no., gross, VAT, e-invoice flag, converted-OR flag | Confidential | Open question (tax adviser) | — |
| 3 | **Payment Receipt (OR / CR / AR)**; searchable as "Official Receipt", "OR" | Payment, expense, sales invoice | Receipt kind, linked invoice no., "not valid for input tax" flag, legacy-OR flag | Confidential | Open question | — |
| 4 | **BIR 2307** | Customer or supplier, payment | Direction, payor/payee TIN, period, ATC, tax withheld | Confidential | Open question (RR 2-2015 mentions hard copies) | — |
| 5 | Tax Return / BIR Filing | Company | Form no. (pick-list), period, amount, filing ref. | Confidential | — | — |
| 6 | Tax Payment Proof | Tax return | Form, period, amount, channel, reference | Confidential | — | — |
| 7 | Financial Statements (AFS) | Company | FY end, audited, auditor, eAFS / eFAST refs | Confidential | — | — |
| 8 | Books of Accounts | Company | Book type, format (manual / loose-leaf / CAS), FY | Confidential | **Yes for manual and loose-leaf** (RR 7-2024) | — |
| 9 | BIR Notice / Assessment | Company | Notice type, received, period, amount, **response deadline** | Confidential | Yes | Deadline |
| 10 | Bank Statement | Bank account | Bank, last 4 digits, period | Confidential | — | — |
| 11 | BIR Certificate of Registration (2303) | Company, branch | TIN, branch code, RDO, tax types | Internal | **Yes (displayed)** | — |
| 12 | DTI Business Name Certificate | Company | BN no., scope, registration date | Internal | — | **5 years** |
| 13 | SEC Registration Documents | Company | Subtype, SEC no., date | Internal | — | — |
| 14 | SEC General Information Sheet | Company | Year, meeting date, filed date | Internal | — | Annual |
| 15 | **Permit / Licence** | Company, branch, project | Subtype (Mayor's/Business Permit, Barangay, FSIC, Sanitary, PCAB, professional licence…), issuer, no., issue date | Internal | Often displayed | **Yes** |
| 16 | Government Employer Records | Company, payroll period | Agency (SSS / PhilHealth / Pag-IBIG / DOLE), subtype, period, ref., amount | Confidential | — | — |
| 17 | **Employee Document** | Employee | Subtype (contract, ID, clearance, medical, 201 item, payslip, 2316) | **SPI** | — | IDs, clearances |
| 18 | **Contract / Agreement** | Customer, supplier, project, employee | Parties, type, start, end, value, notarized flag | Confidential | **Yes (signed original)** | End date |
| 19 | Notarized Document (other) | Any | Notarial details group, instrument type | Confidential | Yes | — |
| 20 | Correspondence | Any | From, to, date received/sent, channel | Internal | — | — |
| 21 | Bond / Guarantee / Insurance Policy | Project, supplier, company | Issuer, policy/bond no., amount, beneficiary | Confidential | Yes | **Yes** |
| 22 | Supporting Document (PO, DR, SOA, quotation, photo, other) | Any | Subtype, reference no. | Internal | — | — |

## The presets as built (W2.3, D-153)

Every company gets its own copy of these 22 types. The preset key never changes, even when a company renames its copy; aliases and reports follow the key. Type fields leave out what the standard details hold (W2.5: reference number, amount, document date, expiry date, event date), so "invoice no." is the reference and "gross" the amount. Every field is optional. Kinds: text, number, amount (exact, with currency), date, choice, yes/no.

| # | Preset key | Name | Aliases | Type fields |
|---|---|---|---|---|
| 1 | `sales_invoice` | Sales Invoice (issued) | | Invoice type (choice: Cash, Charge, Service, Billing), Buyer TIN, VAT (amount), VAT class (choice: VATable, VAT-exempt, Zero-rated), Branch code |
| 2 | `purchase_invoice` | Invoice (purchase) | | Supplier TIN, VAT (amount), VAT class (choice), E-invoice (yes/no), Converted from an OR (yes/no) |
| 3 | `payment_receipt` | Payment Receipt (OR / CR / AR) | Official Receipt, OR, Collection Receipt, Acknowledgement Receipt | Receipt kind (choice: OR, CR, AR, Other), Linked invoice no., Not valid for input tax (yes/no), Legacy OR before 27 Apr 2024 (yes/no) |
| 4 | `bir_2307` | BIR 2307 | 2307 | Direction (choice: Received, Issued), Payor TIN, Payee TIN, Period from (date), Period to (date), ATC, Income payment (amount), Tax withheld (amount) |
| 5 | `tax_return` | Tax Return / BIR Filing | | Form no. (choice: 1601-C, 0619-E, 1601-EQ, 1604-C, 1604-E, 2550Q, 2551Q, 1701Q, 1701, 1702Q, 1702, Other), Period, Filing reference, Date filed (date) |
| 6 | `tax_payment` | Tax Payment Proof | | Form, Period, Channel |
| 7 | `financial_statements` | Financial Statements (AFS) | AFS | FY end (date), Audited (yes/no), Auditor, eAFS reference, SEC eFAST reference |
| 8 | `books_of_accounts` | Books of Accounts | | Book type (choice: Journal, Ledger, Subsidiary), Format (choice: Manual, Loose-leaf, CAS), Fiscal year |
| 9 | `bir_notice` | BIR Notice / Assessment | | Notice type, Date received (date), Tax type, Period, Response deadline (date) |
| 10 | `bank_statement` | Bank Statement | | Bank, Account (last 4 digits), Period from (date), Period to (date) |
| 11 | `bir_registration` | BIR Certificate of Registration (2303) | COR, 2303 | TIN, Branch code, RDO, Tax types |
| 12 | `dti_business_name` | DTI Business Name Certificate | | Business name, Territorial scope (choice: Barangay, City or Municipality, Regional, National) |
| 13 | `sec_registration` | SEC Registration Documents | | Subtype (choice: Certificate of Incorporation, Articles, By-laws, Amendment, Other), SEC registration no. |
| 14 | `sec_gis` | SEC General Information Sheet | GIS | Year (number), Annual meeting date (date), Date filed (date) |
| 15 | `permit_licence` | Permit / Licence | Mayor's Permit, Business Permit | Subtype (choice: Mayor's or Business Permit, Barangay Clearance, FSIC, Sanitary Permit, PCAB Licence, Professional Licence, Other), Issuer |
| 16 | `government_employer` | Government Employer Records | | Agency (choice: SSS, PhilHealth, Pag-IBIG, DOLE), Subtype (choice: Registration, Contribution or Remittance, Annual register, Other), Period |
| 17 | `employee_document` | Employee Document | | Employee (text until Contacts, W6), Subtype (choice: Contract, Government ID, Clearance, Medical, 201 file item, Payslip, BIR 2316, Other) |
| 18 | `contract` | Contract / Agreement | | Parties, Contract type (choice: Sales, Supply, Lease, Employment, Service, Other), Start date (date), End date (date), Notarized (yes/no) |
| 19 | `notarized_document` | Notarized Document (other) | | Instrument type, Doc no., Page no., Book no., Series of |
| 20 | `correspondence` | Correspondence | | From, To, Direction (choice: Received, Sent), Channel (choice: Letter, Email, Courier, Hand-delivered, Other) |
| 21 | `bond_insurance` | Bond / Guarantee / Insurance Policy | | Issuer, Beneficiary |
| 22 | `supporting_document` | Supporting Document | | Subtype (choice: Purchase order, Delivery receipt, Statement of account, Quotation, Photo, Other) |

Fields without a kind in brackets are text. Each preset's sensitivity label and its hints *usually kept on paper* and *usually expires* are set by its preset key (W2.6, D-157), and admins can change them.

## Optional pack: accounting and bookkeeping firms (8, configuration only)

Now industry pack F13.1 in [FEATURES.md](../FEATURES.md) Stage 13 (D-117, D-126).

Engagement Letter · Client Submission (period, category, completeness) · Audit Working Paper · Management Representation Letter · Auditor's Report · Filing Confirmation · Client Authorization / SPA · Professional Accreditation (expires).

## Later packs (need new features, not only presets)

The law and construction packs are now part of the build scope as industry packs F13.2 (law) and F13.3 (construction) in [FEATURES.md](../FEATURES.md) Stage 13 (D-126). Each still ships only after its research and professional review.

| Pack | Needs | Main document types |
|---|---|---|
| **Law** | Projects called Matters (F6.2), court deadlines, privilege and ethical walls, PDF/A e-filing export, notarial register and monthly transmittal, client-file turnover | Pleading, Court Order/Decision, Evidence/Annex, Affidavit, Notarial Register entry |
| **Construction** | Drawing register with revision chain, transmittals, RFI/submittal logs, change orders with written approval, daily log and photos, closeout checklist | Drawing, Specification, RFI, Submittal, Change Order, Progress Billing / SWA, Logbook, As-Built, Certificate of Completion |
| **Government contractor** (sub-pack) | PhilGEPS bid checklist, NOA–NTP timeline, warranty and security tracking | Bid documents, NOA, NTP, Performance Security |
