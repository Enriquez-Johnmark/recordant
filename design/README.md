# Screen Sketches

Low-detail sketches of six main Recordant screens. They were made on 2026-10-21 for the senior partner meeting, when the product was planned as an Officetul module, and updated on 2026-12-09 for the standalone app (D-115, D-119, D-120). They show **what the agreed decisions look like**; they add no new scope. Sample company, people, projects and amounts are fictional.

- **Live canvas (private until shared):** https://claude.ai/artifact/5wmzY5kg24w1774v4k8L1Z. The live canvas linked above still shows the earlier Officetul version until it is republished.
- **Source files:** [`screens/`](screens/) (one `.dc.html` per screen plus `canvas.json`; they render only in the canvas). File names are kept from the first version, so screen 5 is still `Expense.dc.html` and screen 6 is `Report.dc.html`.

| # | Screen | File | Shows | Decisions |
|---|---|---|---|---|
| 1 | Inbox: filing a captured file | `Main.dc.html` | Captured files with their state (ready, security check pending, password-protected, possible duplicate); filing form with Document type, Folder, details, "File as Official record / Draft", link to a Contact or Project, Paper original | D-014, D-026, D-036, D-042, D-047, D-048, D-092, D-120 |
| 2 | Document page | `Document.dc.html` | Versions with Draft / Official / Superseded, Revision labels, expiry badge, details, Paper original, Links to Contacts and Projects, preview, integrity check, "Why can I see this?", history | D-026, D-035–D-038, D-043, D-053, D-061, D-120 |
| 3 | Folder list | `Folder.dc.html` | Folder tree with Restricted and Confidential folders, access summary, saved filters (incl. "No Official version"), document list with what each is linked to | D-053, D-055, D-110d |
| 4 | Search results | `Search.dc.html` | Full-text results with page-numbered snippets, filters with counts from permitted documents only, identifier tip | D-056, D-064–D-067 |
| 5 | Documents panel on a Project page | `Expense.dc.html` | Project "Office renovation, Unit 3B" with its Contact; linked Contract (Official), a just-attached receipt being checked and filed directly, attach area; only Documents the viewer may open are shown | D-019, D-098h, D-113, D-120 |
| 6 | Missing documents checklist | `Report.dc.html` | For one Project or Contact: the required Document types, the linked Document for each, and whether it has an Official version, with the reason when not (no document, Draft, still being checked, Withdrawn). A later feature (FEATURES F10.4), not part of the first pilot | D-120 |

**Agreed in Round 16 (D-111 to D-114), as amended by D-119 and D-120:** Recordant has its own main navigation: Inbox (with a count), Folders, Search, Contacts, Projects and Admin (D-119 replaces the Officetul menu section of D-111); filing happens in a panel beside the Inbox list (D-112); a file attached on a Contact or Project page is checked and filed directly, without the Inbox (D-113, D-120); the sketches fix content, and the final look comes from the framework's React, TypeScript and Tailwind starter with shadcn/ui components, not Officetul's style (D-114 as amended by D-119 and D-129). The Officetul "Expenses without an invoice or receipt" report (D-072) is dropped and replaced by the missing-documents checklist (D-120).

**Not shown (by decision):** link-granted access (D-093), scan-to-email (D-094), staff support access (D-095), "Include history" and "Search Trash" (D-090). Contacts and Admin have no sketch yet; their menu items link nowhere.
