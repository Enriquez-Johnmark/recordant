---
name: Recordant
description: Registry green. A calm working interface for filing and finding records, light only, in IBM Plex.
colors:
  page: "oklch(0.984 0.004 200)"
  surface: "oklch(1 0 0)"
  panel: "oklch(0.958 0.01 205)"
  ink: "oklch(0.235 0.028 225)"
  ink-muted: "oklch(0.47 0.022 220)"
  registry-teal: "oklch(0.395 0.072 196)"
  shell: "oklch(0.305 0.055 205)"
  shell-ink: "oklch(0.88 0.025 200)"
  hover-wash: "oklch(0.935 0.018 200)"
  rule: "oklch(0.895 0.012 205)"
  input-edge: "oklch(0.64 0.02 210)"
  focus-ring: "oklch(0.56 0.095 196)"
  ok: "oklch(0.47 0.105 155)"
  ok-soft: "oklch(0.955 0.035 155)"
  warn: "oklch(0.48 0.105 62)"
  warn-soft: "oklch(0.955 0.05 85)"
  danger: "oklch(0.52 0.185 27)"
  danger-soft: "oklch(0.96 0.025 25)"
typography:
  page-title:
    fontFamily: IBM Plex Sans
    fontSize: 1.5rem
    fontWeight: 600
    letterSpacing: -0.025em
  section-title:
    fontFamily: IBM Plex Sans
    fontSize: 1rem
    fontWeight: 600
  body:
    fontFamily: IBM Plex Sans
    fontSize: 0.875rem
    fontWeight: 400
  label:
    fontFamily: IBM Plex Sans
    fontSize: 0.875rem
    fontWeight: 500
  hint:
    fontFamily: IBM Plex Sans
    fontSize: 0.75rem
    fontWeight: 400
  identifier:
    fontFamily: IBM Plex Mono
    fontSize: 0.8125rem
    fontWeight: 400
rounded:
  control: 0.375rem
  panel: 0.5rem
  tab: 0.5rem
  pill: 9999px
spacing:
  page-gutter: 1.5rem
  page-gutter-phone: 1rem
  section-gap: 1.5rem
  cell-x: 1rem
  cell-y: 0.75rem
components:
  button-primary:
    backgroundColor: "{colors.registry-teal}"
    textColor: "{colors.surface}"
    rounded: "{rounded.control}"
    height: 2.25rem
  index-tab-current:
    backgroundColor: "{colors.page}"
    textColor: "{colors.ink}"
    rounded: "{rounded.tab}"
  status-active:
    backgroundColor: "{colors.ok-soft}"
    textColor: "{colors.ok}"
    rounded: "{rounded.pill}"
  status-suspended:
    backgroundColor: "{colors.warn-soft}"
    textColor: "{colors.warn}"
    rounded: "{rounded.pill}"
---

# Design System: Recordant

Decided in D-139, with navigation moved to a sidebar by D-142, and built first in the staff console (W1.1). The tokens above are the values in `resources/css/app.css`; that file is the source, and this one must agree with it. Product facts are in `PRODUCT.md`.

## Overview

Recordant is a working tool, used for long sessions in bright offices beside paper being scanned. The look is a records registry: a deep ink-teal shell that holds navigation, a cool white page, and white surfaces for the work itself. Layout, navigation and controls are the standard ones for web apps; the identity comes only from the palette, IBM Plex, a calm density, and one signature touch, the index tab.

Light only for now. The dark tokens in `app.css` are kept but unused until offices ask for them.

## Colors

### Primary

- **Registry teal** (`registry-teal`): main actions (one per view), links in the work area, the current sort direction. White text on it is 9:1.
- **Shell** (`shell`): the sidebar that holds navigation, and the phone strip that opens it; nothing else. Its text is `shell-ink` (9:1); the product name and hovered items are white.

### Neutral

- **Page** is a cool white, so white **surfaces** (tables, forms, dialogs) stand off it without shadows. **Panel** tints table headers and the hover wash.
- **Ink** for text (15:1 on the page), **ink-muted** for hints, secondary lines and column headers (6:1 or better on every ground).
- **Rule** for dividers; **input-edge** for form controls, which must be 3:1 against their surface.

### Named Rules

- **State colours carry meaning only.** `ok` is an active or finished state, `warn` a suspended state or one that needs attention, `danger` an error or an action that locks people out. Never as decoration, never as a theme accent.
- **Every text pair is 4.5:1 or better**, focus rings and control edges 3:1. Check new pairs by calculation before using them.
- **No grey on colour.** Secondary text on a tinted ground takes that ground's own darker hue (for example `ok` on `ok-soft`).

## Typography

IBM Plex Sans for everything, self-hosted from npm (Latin, weights 400, 500 and 600). IBM Plex Mono only for identifiers people read and copy, such as TINs and document references, never as decoration.

### Hierarchy

- **Page title**: 1.5rem semibold, slightly tightened. One per page.
- **Section title**: 1rem semibold.
- **Body and table text**: 0.875rem. Numbers in tables use tabular figures and are right-aligned.
- **Hints**: 0.75rem in `ink-muted`, under the field they describe. An error replaces the hint rather than stacking under it.
- Prose stays within 65 to 75 characters a line (`max-w-prose`).

## Layout

- Content sits beside the sidebar in a centred column up to 72rem wide, with 1.5rem gutters (2.5rem on wide screens, 1rem on phones).
- More space above a heading than below it; 1.5rem between the blocks of a page.
- Tables may scroll sideways inside their own box on a phone; the page itself never does. A table's scroll box is positioned, so hidden screen-reader text cannot escape it.
- Forms open in place, above what they add to. A dialog is used only when an action needs protected focus, such as suspending a company.

## Elevation & Depth

Flat. Surfaces are separated by tone and a 1px rule, not shadows. Only dialogs float, over an overlay of `ink` at 40%.

## Shapes

Controls have small radii (0.375rem) and panels 0.5rem. Status labels are pills. The index tab has rounded left corners and small curved feet where it meets the page.

## Components

- **Index tab (the signature touch):** in the sidebar, the current section is drawn as a folder's index tab in the page colour, reaching out of the sidebar into the page with curved feet above and below. Other sections are plain text with an icon in `shell-ink`. Used in navigation only. `aria-current="page"` marks it, and its focus ring turns `focus-ring` because it sits on a light ground. In the phone panel the sidebar floats over the page, so the tab is a plain rounded block without feet.
- **Sidebar (D-142):** one for every signed-in page (`ShellLayout`), 15rem wide and full height: the product name with the console or the company being worked in under it (the company switcher for someone in two or more companies), the sections that exist (never greyed-out ones for features not built), then the person's name, which opens their Account page, and Sign out at the foot. Staff have Companies and Account; company users have Inbox, Folders, Contacts, Projects (by the company's own word), Trash, People, Document types, Activity and Company settings (admins only), and Account. Below 1024px it folds into a 3.5rem strip with a Menu button that opens it from the left as a panel: focus stays inside, Esc or a tap outside closes it, and its slide honours reduced motion. A page may fill the whole area beside it (the Inbox's two panes); others sit in the centred column.
- **Buttons:** one primary (`registry-teal`) per view; outline buttons for row actions; ghost for Cancel; `danger` only for the confirming button of an action that locks people out or deletes for good. Busy buttons say what they are doing ("Creating…").
- **Password re-entry dialog (W1.9, D-143):** one shared dialog for every dangerous action (`useReentry`). When the server asks for the password again, the action's own dialog closes and this one opens with focus in its single password field: "Enter your password to continue", one line on why, a hint that it lasts 10 minutes (replaced by the error when the password is wrong), Cancel as ghost and Continue as the primary button ("Checking…" while busy). Once the password is accepted the action is sent again by itself, so the person never repeats it.
- **Tables:** a tinted header row; sortable headers are buttons with an arrow that shows the direction, and the header carries `aria-sort`. Row actions name their row for screen readers ("Suspend Luzon Freight").
- **Status labels:** a pill with a dot and the state in words, with the date underneath when a state has one ("since Dec 11, 2026").
- **Messages:** the result of an action appears once, under the page title, in an `output` region, in the state colour of its meaning.
- **A notice for the whole company (W7.3, D-200):** one strip across the top of every page, under the phone strip, in `warn` on `warn-soft` with an icon and a rule below it: one sentence with what is so, until when, and what follows. Only for what holds on every page, such as a company that is leaving, and never more than one. A change refused because of it says so in a toast, and what was typed stays.
- **Lists of the person's own things** (signed-in devices): rows in a white panel divided by rules, a lucide icon, the name in medium weight, a neutral pill for "This device", and a secondary line with identifiers in Plex Mono. The panel's action sits in its own footer row and opens its confirmation in place.
- **Two-step sign-in (W1.6, D-144):** at the first sign-in, "Add a passkey (recommended)" comes first, named after the device, with "Use an authenticator app instead" one click away; at the code step the passkey is asked for first, with the other ways the person has beneath it. On the Account page it is one panel of three rows (passkeys, authenticator app, recovery codes), each with a lucide icon and a secondary line. Passkeys are listed under their row, divided by rules rather than boxed, with when each was added and last used; actions sit in line with the row's text and open their confirmation in place. The last way in shows no Remove. Recovery codes are shown once, in Plex Mono, with Copy and Download.
- **People page (W1.4, D-145):** admins only, in the sidebar after the Inbox. A one-line summary under the title, then "Invite someone" (the page's primary button), which opens the form in place as a panel: Name, Email and Role (Staff by default), with a line saying the link works once for 7 days. Below it: "Invitations waiting" (person and address, role, until when the link works or a warn-coloured "Expired" pill, then Re-send and Cancel as row actions; Cancel confirms in its own cell, "Its link stops working at once.") and "Members". Sending and re-sending ask for the password again through the shared dialog; cancelling does not.
- **Members, Roles and Company settings (W7.1, D-165):** People and Roles are two addresses under one sidebar item, linked by two tabs like a Folder's. **Members** is one ruled list: name (with a neutral "You") and address, role, and a warn "Deactivated" pill with since when; deactivated people come last. "Manage", an outline button on every row but one's own, opens three ruled lines in the row: Role, Two-step sign-in and Access, each with one muted line saying what it is for. Reset and Deactivate confirm in place, saying what happens; Deactivate's confirming button is `danger`, and a warn note above it names a Confidential folder nobody else manages. Closing gives focus back to Manage. **Roles** is one ruled list: name, what it allows, who has it, then Edit and, for an unused role of the company's own, Delete; Admin says "Always the same". "New role" is the primary button and opens in place: Name, Start from, and one tick per thing allowed with a hint under it. **Company settings** has one panel per setting with its own Save, off until something changed, and the company's record as plain label and value.
- **Connections and the API reference (W15.1, D-240):** Connections is a tab of Company settings, whose tabs are one row that scrolls on a phone with the open one in sight; someone else whose role may connect software has it in the sidebar, with their own. One ruled list: name with a state pill (`ok` "Works", warn "Stopped", neutral "Expired" and "Ended"), what it can do as one sentence, then who made it, until when, and when it was last used, muted. "New connection" opens in place: Name, one tick per thing it can do with a hint, and how long. The new key stands once above the list in a warn panel headed "Copy the key now", in Plex Mono with Copy beside it, and takes the focus. "End" confirms in the row. The API reference is a page of its own for anyone: the shell colour as a bar, the headings at the left from 1024px, and one white panel of routes per heading, each with its method and address in Plex Mono and what it takes, answers and refuses as label and value.
- **What a connection is told (W15.2, D-241):** on the row of one's own connection that can read, "Tell it of changes", then "What it is told", opens in place under it: the address, ticks in four columns by what they are about (Documents, Versions, Contacts, Projects; two on a tablet, one on a phone), Save, and once there is one a ruled row of quiet buttons: "Send a test", "Make a new secret", "Stop telling it". The new secret stands above the list in the same warn panel as a new key. The row says in one sentence where it is told and of how many kinds of changes, and under it how the last message went, muted, or in warn when nothing gets through.
- **Share links (W12.1, D-248):** "Shared outside" is a panel in the right column of the Document page, for whoever may share or has links there. Each link is a ruled row: whom it is for, what it gives as one muted sentence, a state pill (`ok` "Works until", neutral "Opens nothing now"), then how often it was opened and who made it; "End the link" confirms in the row. "Make a share link" opens in place, with who it is for first. The new link stands once under the title in the warn panel of a new key, "Copy the link now", and takes the focus. The page for someone outside has the shell colour as a bar with our name and nothing to press in it: who shared it, the title, the file, Download when the link gives it, then the same preview as inside; under it until when it works and what the company can see. A password is asked in one narrow panel that says nothing of the Document, and a link that opens nothing is one heading and one sentence.
- **Folders page (W2.7, D-151):** for everyone, in the sidebar after the Inbox; each person sees only the Folders they can open. A one-line summary under the title, with "New Folder" as the primary button for admins (a top-level Folder starts with no one on its list, and the form says so). Below, two columns from 1024px (stacked under it): the tree, a 17rem white panel of links with a folder icon per row, indented by depth, a lock icon for a Restricted Folder and the count of Documents at the right; and the chosen Folder's panel: its name with a neutral "Restricted" pill, "In …" for its place, and its two tabs. **Tabs (W2.13, D-158):** Documents, which comes first, and Access and settings; each has its own address, so they are links underlined in `registry-teal`, not a tab widget. Below 1024px the tree folds into a full-width "Folders" button, so the list comes first. **Documents tab:** Type and the document dates in one row, with Apply and "More filters", which opens the rest in place; choosing a type applies at once, what is typed applies with Enter or the button. Under them, how many Documents there are, "Sort by", and the filters in use as removable pills; taking one away moves focus to the count. The table has Title (the reference under it in Plex Mono, a warn "Expired" pill beside it), Type, Document date, Amount and Status; Title, Document date and Amount sort from their headers. Status is an `ok` "Official" or a neutral "No Official version", with "v3 is a Draft" under it only for those who may know. Where the panel is too narrow for the table, each Document is stacked instead. An empty Folder says how to file into it and shows no filters; a list no Document matches offers to clear them. An admin's Confidential folders they can't open are a link at the foot of the tree here, and listed under the other tab. **Access and settings tab (W2.7):** one line saying what the person's level lets them do. Manage holders get row actions under it (New Folder inside, Rename, Move as outline buttons, Delete as ghost), each opening its form in place, never a dialog. Their panel also has "Who can open it": a Folder with its own list shows each grant (a role as "Everyone with this role", a person with their address) with its level as a select and Remove, which confirms in place, and an add row; a Folder that follows another names that Folder and links to it. The Restricted switch sits at the foot, with its effect spelled out before it is confirmed. Changes to who can open what, Restricted and moves ask for the password again through the shared dialog. Someone who can open no Folder sees an empty state saying whom to ask. **Confidential folders (W2.8, D-152):** a Confidential Folder has a folder-with-key icon in the tree and a neutral "Confidential" pill beside "Restricted"; its "Who can open it" says admins open it only from its list. A Confidential switch sits under the Restricted one, for a Folder with its own list, with its effect spelled out before it is confirmed in place (admins lose sight at once, may add themselves, and its managers are told); a Folder inside a marked one says why it is Confidential, and one that follows another says only a top-level or Restricted folder can be. Below the tree and panel, an admin gets "Confidential folders you can't open": a white list with each Folder's name, who can open it (read-only) and "Add myself" as an outline button, which opens in place (not a dialog, as for every task that can happen in place) with the level (View first), who will be told by email, and the shared password dialog when needed. **Who can open it, and why (W2.9, D-154):** under that line, "Why can I open this?" is a disclosure, folded shut, for everyone: a short list with one sentence per way in, highest level first, and "The highest level counts" when there is more than one. Under a Manage holder's "Who can open it", "Everyone who can open it" shows what the list comes to: two ruled lists, roles with their number of members, then people with their address and every way they get in, the level at the right of each row. Both only state facts; changes stay in the list above.
- **Saved filters (W2.12, D-160):** a row of buttons at the top of a Folder's Documents tab, above the filter form: "All", the three built-in ones and the first three saved, each with how many Documents it finds there; the open one is outlined in the primary colour, and a shared one has a people icon. "Save this filter" appears only when the list asks for something not saved yet, and opens in place. "More" opens the list of every saved filter, one ruled list with who sees each under its name and, for those who may, Rename, Share (or Stop sharing) and Delete, each confirmed in its row. On a phone the buttons scroll sideways in their own box.
- **Document page (W2.13, D-158):** opened from a title in a Folder's list; the sidebar keeps Folders selected. A link back to the Folder by its path, the title, then one line with the type, an `ok` "Official: v2" or a neutral "No Official version", and a warn "Expired" with its date. From 1024px two columns: Versions and Activity at the left; Details (with the paper original) and Who can open it in a 20rem column at the right. Below that, one column in the order Versions, Details, Who can open it, Activity, the longest last. **Preview (W3.6, D-192):** above the Versions, the Official one, or the newest where there is none; "Preview", a ghost button in another Version's row, shows that one and moves focus to the panel's title. One page at a time on the panel tone, with "Page 2 of 12" between two icon buttons; a page opens on its own in a new tab. Text and CSV are a field that takes no typing. While a preview is being made the panel says so and it comes by itself. What cannot be shown says why in one muted line, and "Download the file to see it" only to those who may. The same goes for a file that nobody could check completely, that is locked, or that is no longer what was stored. **Versions:** one row each, the newest first: "v2 · Rev B" with its state (Draft and Superseded neutral, Official `ok`, Withdrawn warn), "Based on v1", who added it and when, and who marked or withdrew it with the reason and note as typed. **Details:** what is recorded, label over value, the reference in Plex Mono; what is not recorded is one muted line of names. **Activity:** plain sentences with the person's name first, old and new values under them, 20 at a time with "Show more", which moves focus to the first entry added. **By level:** View gets one panel, "Official Version", and no Activity; nothing on the page or in its data may say there is more. Views and downloads, and "Everyone who can open it", are for Manage only. **Stored file (W5.3, D-196):** under a Version's file name one muted line "Integrity last verified" with the day, once it was checked. When the last check did not find what was stored, a `danger` line says so instead, and Download is gone. **Actions:** beside the title, or under it when it is long, one primary button (*Mark v2 Official* when a newer Draft waits, otherwise *Upload new version*), then Edit details and Move as outline buttons and Move to Trash as a ghost; a Version's own (Mark Official or Restore as Official, Withdraw, Edit labels, Move to Trash) are ghost buttons under its row, whose spoken names start with the words on them ("Withdraw, v2"). A person sees only what they may do. Each opens in place, one form at a time, with focus on its first field; Escape or Cancel closes it and gives focus back to its button, or to the title when that is gone. A save from an older page says so in a warn box with "Start again from what is there now". **A new Version** on its way sits above the Versions, for the person who sent it: the file name with a progress bar, then "Security check", then a line in `ok` that it was added as a Draft, or in `danger` why it was not.
- **Related documents and a Draft out of date (W9.2, D-166):** a panel in the Document page's right column, after Details: one muted label per relation ("Amended by"), each Document under it as a link with one muted line (type, date, reference) and a ghost "Remove". "Add related document" is an outline button under them and opens in the panel: "This Document" (amends, is amended by, …), then "The other Document", a text box whose results are a ruled list of radio buttons, at most 20, with one line that always says how many or what to do. With View and nothing to show there is no panel. An out-of-date Draft has a warn line with a triangle under its name, in place of the muted "Based on v1", and the same words in the hint of its Mark Official form.
- **Activity page (W5.4, D-162):** admins only, in the sidebar after Document types. Under the title one line: who did what in the company, newest first, in Manila time, and "Activity in Confidential folders you can't open is not shown.", always there. "Export as CSV" ("Export these as CSV" with a filter on) is an outline button at the right; its result shows once under it. One white panel: Person and What, which apply as soon as they are chosen, From and To with Apply; the filters in use as pills that remove themselves; then a table of When, What happened (the person in medium weight, then the sentence, old and new values, notes, and the device and address of a view) and About (a link when it can be opened), with a small funnel button for "Everything about this". On a phone each entry is stacked: sentence, what it is about, time. "Newer" and "Older" at the foot, never a count. The Document page's Activity panel links here for admins.
- **Contacts pages (W6.1, D-163):** for everyone, in the sidebar after Folders. A one-line summary under the title, with "New Contact" as the primary button for those who may change Contacts, and "Import from CSV" and "Deleted Contacts" for admins. One white panel: search with Kind and Client or supplier, then a table of Name (a link), Kind, Client or supplier, TIN in Plex Mono (or a muted "TIN on record") and Email and phone; on a phone each Contact is stacked. The form opens in place: Kind has no choice made in advance, and a warning that a Contact is already there names it, links to it and offers "Save anyway". A Contact's page has its details and contact persons with Edit in place, and its history for those who may change it. **Import:** three steps on one page: the template and the file, then either every problem in a table of row, column and what is wrong, with nothing to press but another file, or what will be added, with one choice for those already there. The list then says how many came in and how many were skipped.
- **Projects pages (W6.2, D-164):** for everyone, in the sidebar after Contacts, always under the company's own word ("Matters"), with no article before it. "New {word}" is the primary button; admins also have "Change the word" (outline) and "Deleted {words}" (ghost). One white panel: search, then the status as five links in a row, "Not closed" first and chosen, then a table of Name, Code, Contact, Status (a pill: Active ok, On hold warn, Closed neutral) and Dates; on a phone each one is stacked. The form opens in place, says that everyone in the company can see the name, and takes its Contact in a text box with the browser's own list. Choosing Closed fills in today as the end date and says why. A page has its details at the right and its history beside them; a Viewer sees the details alone. A Contact's page lists its Projects, those not closed first. **The word** is six radio buttons and "Your own word", which asks for one and for more than one. **Deleted ones** are a plain list with Restore; the row asks for another code only when its own was taken.
- **Search page (W4.6, D-204):** for everyone, in the sidebar after Folders. One box with "Search" as the primary button; the filters stand at the left of the results, and on a phone above them behind one button. Each result is a row in a white panel: the title as a link, its type, Folder and date in `ink-muted`, and under them the words around what was found, with the page they are on. What was found is marked with `warn-soft` behind it and in semibold, never colour alone. Each type and Folder says how many results it would leave. A word read as a type is said in one line, with the way to search for the word itself. Nothing found says what to try, and never that something is hidden. **Facts (W14.18, D-246)** that were found have a panel of their own in the same column, "Facts true today" or the day that was chosen: above the results when one is near what was asked, below them otherwise, and nothing at all when none was found. Each names what it is and of whom at the left, and at the right its value, its days and the pages that say it, as on a Contact's Facts page. No screen says how near one is or how it was found.
- **Error page:** what happened as the title, one plain sentence, the number small, and a button back to the start page. A page that is not there and one the person cannot open read the same.
- **Trash page (W2.10, D-155):** for everyone, in the sidebar after Folders; each person sees only what they may restore, latest first. One table: the item (a Document by its title, a Version as "v3 of …", with what it is under it), its Folder's path, the date with its year and who moved it, then Restore as an outline button, which works at once, and, for admins, Delete permanently as ghost. That one opens a dialog, because it needs protected focus: what goes, "Why is it deleted?" as three radio buttons each saying whether it can be recovered, a Reason, and the `danger` button, off until both are given. The password dialog takes its place when needed and what was typed is kept. The empty page is one plain panel, the same whether Trash is empty or holds only what the person may not see. No bulk actions.
- **Document types page (W2.3, D-153):** admins only, in the sidebar after People. A one-line summary under the title, with "New type" as the primary button, which opens the form in place: Name, Aliases (one line, separated by commas, with a hint) and "Filed as" (Official or Draft, as a toggle). Below, two columns from 1024px (stacked under it): the list, a 17rem white panel of links with a file icon per row, the name truncated (full on hover) and the count of fields offered at the right; retired types fold away under it in a "Retired (n)" disclosure. Beside it the chosen type's panel: its name with a neutral "Preset" pill and a warn "Retired" pill, "Also found as …" for its aliases, one line on its default and how many fields filing asks for, then Edit and Retire (or Restore) as outline buttons and Delete as ghost for a type of the company's own (a preset has none). Under a rule, "Fields": an ordered list divided by rules, each with its label, its kind in words (a choice lists its options, a preset's field says so), Move up and Move down as icon buttons named for the field, then Edit, Retire or Restore, and Delete for a field of the company's own. Every confirmation opens in place and shows the server's reason when it refuses (a type or field in use can only be retired). "Add field" opens its form in place: Label, Kind (which cannot change later) and, for a choice, Choices, one per line. **Labels, statuses and reminders (W2.6, D-157):** the type's form also has its Sensitivity label, Issue statuses (one per line; an empty list offers "Use the common ones") and two checkboxes under "Reminders when filing"; the panel says only what is set, one line each. Under both columns, "Suggested Folders" is a white list with one Folder select per label, saved as soon as it is chosen; a Confidential Folder the admin cannot open says so beside its name, and one whose name they may not see is "A Folder you can't see".
- **Filing panel (W2.3 to W2.6):** four numbered steps, the order a person reads a paper in: what it is, details, where it goes, paper original. What the type or label puts in is ordinary field content with a hint under it saying so, and the person's own choice is never replaced. A question that does not apply is not shown: Issue status only for a type that has a list, where the paper is and who keeps it only once "We keep it" is chosen.
- **Invitation link page (W1.4, D-145):** on the sign-in layout. The title names the company ("Join Carmen Foods") and the line under it who invited whom as what. A new person sees their address (read-only), their name to check, and the password fields with the reset's hint, then "Join and continue" and a line saying two-step setup comes next. Someone with an account gets "Sign in to join", then, once signed in, one "Join Carmen Foods" button. Another signed-in account, a staff address and a link that no longer works each get one plain explanation, and the last shows nothing of the invitation.
- **Company switcher (W1.5, D-146):** the company name under the product name becomes a shell button with a two-way chevron, read to screen readers as "{name}, switch company". It opens a white menu, "Switch to", listing the person's other companies with a building icon; arrow keys, Enter and Esc work as in any menu, and the phone panel has the same button. Someone in one company sees the name as plain text. Choosing a company never switches at once: it opens the switch step.
- **Switch step (W1.5, D-146):** on the sign-in layout, titled "Switch to {company}", with "Confirm it's you to start working there." and how to answer. The passkey comes first, with "Use your authenticator app instead" one click away (and back); a code goes in the shared code form whose button says "Switch to {company}". "Stay in {current company}" goes back to the Inbox. Recovery codes are not offered here. A switch lands on the new company's Inbox with a toast, "You're now working in {company}.", and a tab left on the old company reloads there with "You switched to {company} in another tab."
- **Search in the console (W4.7, D-205):** one sentence under the heading says whether anything is to be decided; then the limits with both weeks and a state in words, each company, and the days, the newest first. Numbers stand to the right with their share small beside them; no chart, for the question is only whether a limit holds. On a phone each table scrolls inside its own box.
- **First admin in the console (W1.4):** a company with no members has "Invite first admin" among its row actions; the form opens in place under the row (Name, Email). Once sent, the company cell's second line says "Admin invited · works until Dec 19" (warn-coloured once expired), never the address, and the row offers Re-send and Cancel.
- **Uploads (W3.2, D-191):** one row for each file, the same on every page: its name, how far it is, a bar, and Stop; "Waiting for the connection" when it dropped; when it was refused, why in `danger`, with Try again only where that could help, and Put away. A page shows its own uploads in place. Those of other pages are in a panel in the bottom corner, closed to one line that says how they are together and as wide as the page on a phone; it goes by itself when all have arrived. A check of more than 15 minutes "takes longer than usual" (W3.3). In the Inbox the Upload files button comes first, 48px high and as wide as the page on a phone.
- **Inbox (W3.7, D-111, D-112, D-247):** three columns from 1280px: the list (18rem), the file on its preview's soft ground, and the form (25rem) with its foot always in view. From 1024px the list and the form, with "Show the file" above the form, which then takes at most half the height; below that the list and an item are each a page of their own, with a link back. The number beside Inbox in the sidebar is quiet and tabular, never red: it says how much there is, not that something is wrong. The foot has "Not needed" as an outline button at the left and "File document" at the right; asking happens in the foot itself, says what happens in 30 days, and the keyboard goes with it and back. "Taken out" is a closed line under the list, with why, by whom and the day each goes.
- **Splitting a scan (W14.4, D-249):** above the form, on the same quiet ground as the notice of the same file, how many Documents a scan looks like, with "Check the split" as its one filled button; where nothing was found, "Split this scan" alone, as an outline button. Checking takes the place of the file and its form: the pages in small under a line for each Document that says its pages, as many beside each other as fit and two on a phone. A page is drawn the same wherever it goes; one that is left out is faded and says so. Under each page is what can be done with it in words, never by dragging, and the keyboard stays on the page it moved. The foot says how many Documents there will be. "Split scans" is a closed line of its own under the list, because those are kept.
- **Held files (W3.3, D-193):** for admins, above the Inbox's list on `warn-soft`, only while there are any: what it is about in one line, then each file with who sent it, when, its size and why it could not be checked, with "Accept the risk" as an outline button and Refuse as a ghost. Accepting asks for the password. A file that was accepted says "Encrypted" or "Not fully checked" in `warn` in the Inbox, and on the Document page beside what that means, and never "Checked". Its sender reads "Held" and why, in `warn`; `danger` is for what was refused.
- **Scanner guide (W3.9, D-195):** reached from the Inbox, whose tab stays marked. One white panel in ruled parts, each with its title at the left and its steps at the right (stacked on a phone), so people find their own device by its title. Names of buttons are medium weight, as the maker writes them. No pictures of other makers' screens: they age.
- **Empty states** teach the next step: what the thing is, what you need to create one, and the button to start.

## Do's and Don'ts

- Do use the glossary's words in every label and message.
- Do show times and dates only through `formatTime` and `formatDate` (Manila time), and TINs through `formatTin`.
- Don't add a second signature touch, an eyebrow label above a heading, gradient text, glass effects, a coloured bar down one side of a box, or emoji as icons. Icons come from lucide, at one stroke weight.
- Don't nest cards, or lead a page with a big number and small label.
- Don't use a dialog for a task that can happen in place.
