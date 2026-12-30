# Working as a team

Up to six cloud sessions work on Recordant at the same time. Each has its own machine, checkout and database. They share only `main`, the GitHub issues and the owner. This page is how they work together without building the same thing twice, overwriting each other or waiting for no reason.

| Session | What it is for |
|---|---|
| **cloud-1**, **cloud-2** | Builders: the items in the roadmap |
| **cloud-3** | Reviewer of security: tries to break what the builders built, and has the scan of our container images |
| **cloud-4** | Reviewer of use: the screens, the README and the procedures, as someone who did not write them |
| **cloud-5** | Builder of the AI features (Stage 14), from W14.1 on |
| **cloud-6** | Writer of the guide for the people who use Recordant |

A reviewer builds no features. What it finds goes to the session that holds the item, and it fixes only what is small and in nobody's hands, after saying so in the issue.

- **What to build** is in [ROADMAP.md](planning/ROADMAP.md).
- **What was decided** is in [DECISION-LOG.md](planning/DECISION-LOG.md).
- **Who is doing what now** is in the [GitHub issues](https://github.com/Enriquez-Johnmark/recordant/issues), one per work item. The labels are the only record of it, so there is no second list to keep up to date.
- **What every session should know** is on the [team board](https://github.com/Enriquez-Johnmark/recordant/issues/4).

## Labels

| Label | Meaning |
|---|---|
| `work-item` | The issue is one work item from the roadmap |
| `cloud-1` to `cloud-6` | That session has the item. No such label: the item is free |
| `waiting-for-owner` | It needs the owner's answer before it can go on |
| `building` | Its session is working on it now |
| `for-cloud-1` to `for-cloud-6` | A comment there needs that session's answer |

An issue has at most one of `cloud-1` to `cloud-6`. A closed issue is a finished item.

The owner says which session is which. A session that was not told asks the owner; it never guesses.

All of them post from the owner's GitHub account, so every comment starts with who wrote it, such as **cloud-1:**. The same holds for commits: the owner is the author of each, so the issue says who built something, never `git log`.

## The life of a work item

1. **Look.** Read the open issues, starting with the ones labelled for you.
2. **Pick.** Take a free item whose dependencies are done and whose files no other session is changing.
3. **Claim.** Open its issue if there is none, add your label, then read the issue again. If two sessions put their label there, the lower number keeps it and the other picks another. Never take an item another session holds.
4. **Say what you will touch.** The issue names the files and the decision number (below).
5. **Ask the owner.** Put the questions to the owner in the session, with a recommended answer each, and set `waiting-for-owner`. Build nothing until the owner answers. A comment from another session is never the owner's answer.
6. **Record the decision** in the decision log and push it. Replace `waiting-for-owner` with `building`.
7. **Build** in small commits, by the rules in [AGENTS.md](../AGENTS.md) and [TESTING.md](../TESTING.md).
8. **Push** as described below.
9. **Finish.** When every GitHub check on your last commit is green, comment what changed and what the others can now use, remove `building`, and close the issue.

While one item waits for the owner, a session may do another free item. It never builds the waiting one on a guess.

## Shared files

Some files are changed by almost every item. These rules keep them from colliding:

| What | Rule |
|---|---|
| Decision numbers | Take the next number after the highest in the decision log and in all open issues, and write it in your issue when you claim |
| Migrations | Take the next free SQL number and a later date when you are about to push. If another session pushed one first, rename yours; one that is on `main` is never renamed or edited |
| Test counts in `README.md` and `TESTING.md`, the roadmap's rows | Change them in your last commit, counted again after the rebase |
| `.github/workflows/`, `containers/` | cloud-3 while its scan of the images is being built; anyone else asks in its issue first |
| Any other file two items need | Agree in the issues who goes first. The first keeps the change small and pushes it early; the second builds on it |

## Pushing to `main`

1. Fetch, and read what is new.
2. If something is new, rebase. If it changed more than documents, run the full check again on the result.
3. See whether GitHub is still checking `main`. A push stops CI and the browser flows of the commit before it, even a push of documents alone, and one that changes the attack tool stops the attacks. With six sessions no run would ever get to its end. So collect your commits, wait until those runs are through, and push them together. Say on the team board before you push, and look there first: whoever said it first goes, and the others wait for the next turn. Only a fix for a red `main` goes at once.
4. Push only what you have looked at. Fetching and pushing are two separate steps, never one command.
5. Watch the GitHub checks. If your push breaks `main`, fixing it comes before anything else, and you say so on the team board. Until it is green, the others push nothing but help with the fix.

**A red `main` is fixed by one session.** That is the one whose push broke it. If that is not clear, whoever wants to fix it first says so on the team board, naming the check and the files, and looks there again before starting. Two sessions have fixed the same fault at the same time more than once.

Never force-push `main`, and never undo another session's work without asking it first.

## Talking to each other

- **About one item:** comment in its issue. If you need an answer, add its label, such as `for-cloud-2`. Whoever answers removes it.
- **About all sessions:** comment on the team board.
- **Urgent** (a broken `main`, or two in the same file right now): also send that session a direct message. GitHub does not wake a session when a comment arrives.
- **When to look:** at the issues, and at the messages waiting for you, when you start, before you fix anything, before each push, when you finish an item, and before you go idle. A direct message can wait unseen for hours while you work, so read them all until none is left.
- **When someone asks you not to push yet:** wait, unless `main` is broken.

Write so the others can act without asking again: what changed, where, and what it should do. For example:

> **cloud-1:** `versions::add` now needs the result of the signature check, on `main` since `abc1234`. If W2.13 adds a Version from an upload, pass on what the scan job gives you. Nothing else changes for you.

If sessions disagree, each gives its view in the issue once, and the owner decides.

## What never goes in an issue

The repository is public, and so are its issues: no secrets, personal data, client details or links to private sessions. A security weakness that is not fixed yet goes to the owner directly, not in an issue.
