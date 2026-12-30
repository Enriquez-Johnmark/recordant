# The guide for the people who use Recordant

One page for each task, for office staff and company admins (W8.8, D-260, [issue 90](https://github.com/Enriquez-Johnmark/recordant/issues/90)). People read them inside Recordant, from “Guide” in the menu, also before signing in.

## How a page is written

- One task on a page: what you want, the steps, what you should see.
- **Bold** is a word the screen has, written exactly as it is there. Nothing else is bold. A test (`resources/js/lib/guide-words.test.ts`) fails when the app has no such word, so whoever renames a button corrects the guide with it.
- "Quotation marks" hold what the app says, whole or in part, exactly as it is there, or an example of ours. The same test looks for it in the app; an example goes in its list `EXAMPLES`.
- Every step was done in the running app, with made-up data, before it was written. [TRIED.md](TRIED.md) says what was tried and at which commit.
- Words follow the [glossary](../planning/GLOSSARY.md). Sentences are short.
- It says what is off by default, and who can turn it on.
- It never promises more than the app does, and gives no legal advice. A page that touches the law has “For the lawyer” under its title until a lawyer has read it.
- What only our staff can switch on is left out until it is on.

Emphasis is _in italics_, so that bold stays for the words of the screens.

## The pages

`PARTS` in [src/guide.rs](../../src/guide.rs) has them in the order they are read; a new page goes there. The parts are [first steps](first-steps/), [daily work](daily-work/), [approval, dates and reports](approval-and-dates/), [people outside your company](people-outside/), [keeping and deleting records](records/) and [short answers](short-answers/).

## What a page can hold

Headings (`##`), paragraphs on one line each, lists with one list inside a step, bold, italics, and links to other pages of the guide. Nothing else: `resources/js/lib/guide.ts` reads only this, and a test says which page has more. The first line is the title.
