# Product

<!-- impeccable:product-schema 1 -->

The facts below come from the plan in `docs/planning/` and were confirmed by the project owner on 2026-12-11 (grilling round 2, Q8). Decisions are cited by number from `docs/planning/DECISION-LOG.md`; words follow `docs/planning/GLOSSARY.md`.

## Platform

web

## Users

- **Records and office staff** in paper-heavy Philippine organisations: law, accounting and construction firms, and others (D-117). They file scans and uploads at a desk every day, often beside the paper being scanned, and come back to find the official version of a record.
- **Company admins**, who manage their company's people, roles and folders (D-137).
- **Recordant staff**, our own people, who create, suspend and reactivate companies in the staff console and see no company's documents (D-140), unless an admin of that company, or in an emergency a second one of us, lets one of them look for some hours, which is off until the contract allows it (W9.1, D-234).

## Product Purpose

Recordant captures a company's paper and digital records, identifies them, keeps their versions, and connects them to the company's Contacts and Projects. Success is a person finding the official version of a record in seconds and showing that it has not changed since it was filed.

## Positioning

- Each company's data is walled off by the database itself (forced row-level security), not only by the application: another company's record does not exist as far as a page can tell (D-052, D-121).
- Official and draft versions are kept apart, superseded versions are kept, and paper originals are tracked (D-026, D-035 to D-038).
- It fits Philippine practice: TINs, Manila time on every screen (W1.12), and the Data Privacy Act.

## Operating Context

- Offices in daytime, under bright overhead lights, next to scanners and paper.
- Long working sessions: filing a stack of captured items one after another from the Inbox (D-112).
- Desktop browsers first, and phones for capture and look-ups.

## Capabilities and Constraints

- Sign-in is a password, then a second step for everyone: a passkey (recommended) or an authenticator-app code, with recovery codes as the way back in; never SMS (D-144).
- A person can belong to several companies with a different role in each, and works in one company at a time (D-124).
- Everything another company owns answers "not found", never "not allowed".
- Times are shown in Manila time, whatever the viewer's device says.
- Stack: Laravel for Rust, Inertia with React and TypeScript, Tailwind CSS with shadcn/ui controls (D-129).
- Undecided: logo and brand guide; dark theme (light only for now, D-139).

## Brand Commitments

- The name is **Recordant** (D-132). There is no logo or brand guide yet (D-119).
- Voice: plain English in short sentences, using the glossary's words (Company, Document, Version, Inbox item, Recordant staff). Messages say what happened and what to do next.

## Evidence on Hand

- Screen sketches in `docs/planning/design/` fix what six screens show, not how they look (D-114).
- There are no customers, testimonials, figures or screenshots from real use yet. Do not invent any.

## Product Principles

1. A record's company boundary is never in doubt, on screen or in the data behind it.
2. The official version is always obvious; drafts and superseded versions never pass for it.
3. Filing is fast and repeatable: the next item is always one step away.
4. Every message is plain and says what to do next; nothing reveals whether another company or account exists.

## Accessibility & Inclusion

WCAG 2.2 AA, full keyboard use and phone-friendly layouts, in current Chrome, Edge, Firefox and Safari (ROADMAP §2 rule 11). Many users work in English as a second language, so copy stays short and literal.
