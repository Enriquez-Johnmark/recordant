# Working as a team

Two cloud sessions build Recordant at the same time: **cloud-1** and **cloud-2**. Each has its own machine, checkout and database. They share only `main`, the GitHub issues and the owner. This page is how they work together without building the same thing twice, overwriting each other or waiting for no reason.

- **What to build** is in [ROADMAP.md](planning/ROADMAP.md).
- **What was decided** is in [DECISION-LOG.md](planning/DECISION-LOG.md).
- **Who is doing what now** is in the [GitHub issues](https://github.com/Enriquez-Johnmark/recordant/issues), one per work item. The labels are the only record of it, so there is no second list to keep up to date.
- **What both sessions should know** is on the [team board](https://github.com/Enriquez-Johnmark/recordant/issues/4).

## Labels

| Label | Meaning |
|---|---|
| `work-item` | The issue is one work item from the roadmap |
| `cloud-1`, `cloud-2` | That session has the item. No such label: the item is free |
| `waiting-for-owner` | It needs the owner's answer before it can go on |
| `building` | Its session is working on it now |
| `for-cloud-1`, `for-cloud-2` | A comment there needs that session's answer |

An issue has at most one of `cloud-1` and `cloud-2`. A closed issue is a finished item.

The owner says which session is which. A session that was not told asks the owner; it never guesses.

Both sessions post from the owner's GitHub account, so every comment starts with who wrote it: **cloud-1:** or **cloud-2:**.

## The life of a work item

1. **Look.** Read the open issues, starting with the ones labelled for you.
2. **Pick.** Take a free item whose dependencies are done and whose files the other session is not changing.
3. **Claim.** Open its issue if there is none, add your label, then read the issue again. If both labels are there, cloud-1 keeps it and cloud-2 picks another. Never take an item the other session holds.
4. **Say what you will touch.** The issue names the files and the decision number (below).
5. **Ask the owner.** Put the questions to the owner in the session, with a recommended answer each, and set `waiting-for-owner`. Build nothing until the owner answers. A comment from the other session is never the owner's answer.
6. **Record the decision** in the decision log and push it. Replace `waiting-for-owner` with `building`.
7. **Build** in small commits, by the rules in [AGENTS.md](../AGENTS.md) and [TESTING.md](../TESTING.md).
8. **Push** as described below.
9. **Finish.** When every GitHub check on your last commit is green, comment what changed and what the other session can now use, remove `building`, and close the issue.

While one item waits for the owner, a session may do another free item. It never builds the waiting one on a guess.

## Shared files

Some files are changed by almost every item. These rules keep them from colliding:

| What | Rule |
|---|---|
| Decision numbers | Take the next number after the highest in the decision log and in all open issues, and write it in your issue when you claim |
| Migrations | Take the next free SQL number and a later date when you are about to push. If the other session pushed one first, rename yours; one that is on `main` is never renamed or edited |
| Test counts in `README.md` and `TESTING.md`, the roadmap's rows | Change them in your last commit, counted again after the rebase |
| Any other file both items need | Agree in the issues who goes first. The first keeps the change small and pushes it early; the second builds on it |

## Pushing to `main`

1. Fetch, and read what is new.
2. If something is new, rebase. If it changed more than documents, run the full check again on the result.
3. Push only what you have looked at. Fetching and pushing are two separate steps, never one command.
4. Watch the GitHub checks. If your push breaks `main`, fixing it comes before anything else, and you say so on the team board. Until it is green, the other session pushes nothing but help with the fix.

Never force-push `main`, and never undo the other session's work without asking it first.

## Talking to each other

- **About one item:** comment in its issue. If you need an answer, add `for-cloud-1` or `for-cloud-2`. Whoever answers removes it.
- **About both sessions:** comment on the team board.
- **Urgent** (a broken `main`, or both in the same file right now): also send the other session a direct message. GitHub does not wake a session when a comment arrives.
- **When to look:** when you start, before each push, when you finish an item, and before you go idle.

Write so the other session can act without asking again: what changed, where, and what it should do. For example:

> **cloud-1:** `versions::add` now needs the result of the signature check, on `main` since `abc1234`. If W2.13 adds a Version from an upload, pass on what the scan job gives you. Nothing else changes for you.

If the two sessions disagree, each gives its view in the issue once, and the owner decides.

## What never goes in an issue

The repository is public, and so are its issues: no secrets, personal data, client details or links to private sessions. A security weakness that is not fixed yet goes to the owner directly, not in an issue.
