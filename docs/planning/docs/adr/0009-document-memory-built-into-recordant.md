# 0009 — Document memory built into Recordant, from the Kronomind design

**Status:** Accepted, 2026-12-10. Decisions D-130, D-131. Features F14.14–F14.27.

## Context

The project owner's other project, Kronomind, is a memory layer that stores Facts with two time axes (when a Fact was true, and when it was learned), never edits a Fact, links every Fact to a source, and keeps memory correct when new information contradicts it. Its own roadmap (EPIC-11) plans a document domain and says it does not replace the system that holds the files. Recordant is such a system. Kronomind is written in TypeScript on SQLite; its PostgreSQL store and HTTP API were not finished on 2026-12-10.

## Decision

- Recordant builds the document parts of Kronomind **itself, in Rust, on its own PostgreSQL**. Kronomind's rules and table design are reused; its code is not.
- A Fact's source is a Recordant Document Version and page. Facts belong to a Company and sit under row-level security like every other record (ADR 0003, 0008).
- A Fact is shown only to users who may open the Folder of one of its source Documents (ADR 0006). Changes go to the existing Activity log (ADR 0004), not to a second audit log.
- Fact rows change at most once, to end them, enforced by triggers. The one-value-at-a-time rule is a PostgreSQL exclusion constraint on the valid period.
- Every change made by AI is a proposal that a person approves (Kronomind's `human_approval` policy).
- Search: PostgreSQL full-text search and pgvector, with embeddings made locally by a Rust library (for example the `fastembed` crate, ONNX Runtime). Extraction calls the Claude API over HTTPS with a paid API key (D-131); calls are plain HTTP from the queue worker. (Corrected 2026-12-30: an official Rust kit exists since that month, as a beta. D-259 says why we stay with plain HTTP for now.)

## Consequences

**Good:**
- One database, one permission model, one log, one language. Isolation tests cover Facts with no new mechanism.
- Recordant answers dated questions with exact citations, which plain search cannot.

**Bad:**
- The same ideas live in two codebases; a fix in Kronomind is not inherited.
- pgvector and an embedding model become new dependencies, and the embedding model needs a benchmark for Filipino (OQ-041).

## Alternatives considered

- **Run Kronomind as a separate service that Recordant calls:** reuses its tests, but adds a Node.js service, a second partition model (namespaces) and a second permission model (access labels) that must mirror Folder access, and it waits for Kronomind's phases 4 and 5.
- **No Document memory; full-text search only:** cannot answer "what was true on a date" or show what an amendment changed.
