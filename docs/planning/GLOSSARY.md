# Recordant

Recordant is a standalone document management app for Philippine organisations: how a company's paper and digital records are captured, identified, versioned and connected to its Contacts and Projects.

## Language

### Accounts and companies

**Company**:
A client organisation using Recordant. Every record (Documents, Folders, Contacts, Projects, logs) belongs to exactly one Company.
_Avoid_: Tenant, account, organisation, workspace

**Company membership**:
A user's place in a Company, with that Company's roles and Folder access. One user may belong to several Companies and switches between them; each request works in one Company only (D-124).
_Avoid_: Account, seat, tenant user

**Working company**:
The one Company a signed-in person is working in. Every page and request is in it; after signing in it is the Company they worked in last (D-146).
_Avoid_: Current tenant, active account, context

**Switch**:
Moving from one working company to another with the company switcher at the top of the sidebar. Every switch asks for the second step again, and tabs still open on the old Company stop working (D-146).
_Avoid_: Log in to another company, impersonate, change account

**Invitation**:
An emailed link that brings a person into one Company with one role, sent by that Company's admin, or by Recordant staff for a new Company's first admin. It works once, for 7 days; re-sending replaces the link. A person who already has an account signs in to accept it (D-145).
_Avoid_: Sign-up, registration, invite code

**Deactivated person**:
Someone whose access to one Company an admin there has ended. They keep their place, role and Folder access for when they are reactivated, their name stays on what they did, and other Companies are not affected (D-165).
_Avoid_: Deleted user, removed member, disabled account, suspended (that is a Company)

**Suspended company**:
A Company whose people cannot sign in, set by Recordant staff. Every record is kept, and reactivating it restores access unchanged.
_Avoid_: Deleted company, disabled company, closed account

**Recordant staff**:
Our own people, who manage Companies. They never belong to a Company and never see its Documents.
_Avoid_: Admin, support, superuser

**Signed-in device**:
A browser where a person is signed in to Recordant, shown on their Account page with its browser, system, IP address and last activity. A person can sign out all their other signed-in devices at once.
_Avoid_: Session (in the interface), login, token

**Single sign-on**:
Signing in with a Google or Microsoft account in place of the Recordant password; the second step stays. A company can require an account of its own organisation there (D-221). On screens it goes by the name of the provider: "Continue with Google".
_Avoid_: SSO, social login

**Two-step sign-in**:
Signing in with a password and then a second step: a passkey, a code from an authenticator app, or a recovery code. Everyone uses it (D-144).
_Avoid_: MFA and 2FA (in the interface), two-factor, SMS code

**Passkey**:
A sign-in key kept by a phone, a computer or a security key, used with a fingerprint, face or PIN. In Recordant it is the second step after the password. People name each one ("Work laptop").
_Avoid_: Security key (unless it is one), FIDO, WebAuthn (in the interface)

**Recovery code**:
One of ten single-use codes shown once when two-step sign-in is first set up, for signing in when the passkey or authenticator app is lost.
_Avoid_: Backup code, scratch code

**Password re-entry**:
Typing one's password again before a dangerous action, such as changing roles, suspending a company, permanent delete or an export. It lasts 10 minutes.
_Avoid_: Sudo mode, step-up, re-authentication, confirm password

**Connection**:
Other software at work in one Company through the API, with a key of its own and in the name of whoever made it. It can do less than they can, never more (D-240).
_Avoid_: Integration, API token, app, bot, service account; "link" (Documents are linked)

**Webhook**:
The address where a Connection's software is told that something happened, by an id alone (D-241). On screens it is said in words: what the software "is told".
_Avoid_: Callback, subscription, push; "notification" (those are for people)

**Staff console**:
Where Recordant staff create, suspend and reactivate Companies and see how much each uses.
_Avoid_: Admin panel, back office, dashboard

### Capture

**Inbox item**:
Something captured by upload, email or phone that nobody has filed yet.
_Avoid_: Pending upload, unprocessed file

**Capture record**:
The facts about how an Inbox item arrived: who, when, by which channel, and from which browser or connection.
_Avoid_: Upload log, intake metadata

**Split**:
Making several Inbox items of one scan that holds several papers, each of some of its pages. The scan is kept (D-249).
_Avoid_: Cut, burst, separate

**Separator sheet**:
The page we give to print and put between two papers, so that a scan of many is split there.
_Avoid_: Divider, cover page, patch sheet

### Documents and versions

**Document**:
A company's business record, such as "Lease with ABC Realty, Unit 3B". It holds one or more Versions.
_Avoid_: File, attachment, record

**Document type**:
The kind of Document, such as Invoice (purchase), BIR 2307 or Contract. It decides which details are asked for. Each Company has its own types: its copies of the presets and any it adds (D-153).
_Avoid_: Category, doc class

**Industry pack**:
Document types, Folders and a word for a Project that companies of one kind use, written by our staff and added by a company's admin in one go. What it added is the company's own from then on (W13.1, D-117, D-238).
_Avoid_: Template (that makes a Document), bundle, module, vertical, plug-in

**Preset**:
One of the 22 general Document types every Company starts with (D-024, D-153). A Company may rename or retire its copy; the preset key behind it never changes, so search aliases and reports still find it.
_Avoid_: Default type, template, built-in type

**Type field**:
A detail asked for on Documents of one Document type only, such as Buyer TIN on a Sales Invoice. It is text, a number, an amount, a date, a choice or yes/no (D-071, D-153).
_Avoid_: Custom field, attribute, metadata, property

**Details**:
What is recorded about a Document beside its files: its title, its standard details and the values of its type's fields. They belong to the Document, not to a Version, and every change is in the Activity log (D-043, D-156).
_Avoid_: Metadata, properties, attributes, index fields

**Standard details**:
The five details every Document can have, whatever its type: document date, reference number, amount (with its currency), expiry date and event date (D-071, D-156).
_Avoid_: Common fields, system fields

**Alias**:
Another name a Document type is found by, such as "OR" for Payment Receipt. Within a Company it points to one type only (D-153).
_Avoid_: Synonym, tag, keyword

**Retired**:
Said of a Document type or Type field that is no longer offered when filing. Documents that already have it keep and show it, and it can be restored (D-153).
_Avoid_: Deleted, archived, disabled, hidden

**Template**:
A Word Document with places in it, such as `{{contact.name}}`, from whose Official Version other Documents are made. It is a Document like any other, in a Folder that says who may use it (D-217).
_Avoid_: Form, model, master, merge document

**Place**:
Words between double brackets in a Template, filled with what a Contact, a Project or the Company has (D-217).
_Avoid_: Placeholder, merge field, variable, tag

**Import**:
Up to 10,000 files that a company admin brings in at once, from a folder or ZIP files, with a report of what became of each (D-220).
_Avoid_: Migration, bulk upload, batch

**Unlocked copy**:
A copy of a file that opens only with a password, made without the password once someone gave it. A Derived file: the Original file stays the record (D-219).
_Avoid_: Decrypted file, unprotected version

**Line items**:
The rows of a table of amounts on a page, such as those of an invoice, found when the file is read. They are a proposal until someone confirms them (D-218).
_Avoid_: Entries (those of the Activity log), rows, extracted data

**Folder**:
The place a Document lives. It decides who may see and manage it.
_Avoid_: Cabinet, workspace, directory

**Version**:
One numbered state of a Document's content (v1, v2, …). It never changes after it is created.
_Avoid_: Revision, edition, copy

**Original file**:
The exact file received for a Version, kept unchanged.
_Avoid_: Upload, source file

**Derived file**:
Something made from an Original file, such as OCR text or a preview. It is never treated as the record itself.
_Avoid_: Rendition, OCR file

**Evidence pack**:
One ZIP file about one Version, for a lawyer: the Original file with its SHA-256, every check of it, the Document's Activity log and a draft affidavit (D-214)
_Avoid_: Certified copy, legal copy, proof, court-ready file

**Personal data report**:
Everything that names one person who asked, as far as the admin who makes it can open it: Documents, Contacts, Projects, Folders, members and Activity log entries (D-215)
_Avoid_: Data dump, subject file

**Erase**:
Remove who a person was for good, at their request: a Contact, or the details of Activity log entries. That something happened, when and by whom, stays (D-215). A Document is permanently deleted instead
_Avoid_: Anonymise, scrub, wipe

**Official version**:
The single Version of a Document that the company has chosen to rely on. A Document has at most one, and may have none.
_Avoid_: Latest version, current version, approved version, master copy

**Draft**:
A Version that has not been made the Official version.
_Avoid_: Unpublished, pending

**Superseded**:
A Version that used to be the Official version and was replaced by another.
_Avoid_: Old version, obsolete

**Withdrawn**:
A Version taken out of official status because it was marked by mistake or is no longer valid.
_Avoid_: Rejected, cancelled, voided

**Revision label**:
The company's own name for a Version, such as "Rev C" or "Signed".
_Avoid_: Version number

**Issue status**:
The company's own status for a Version, such as "For Construction", picked from a list its Document type may have. It is separate from whether the Version is Official (D-157).
_Avoid_: State, version status

**Sensitivity label**:
How sensitive a Document is: Public, Internal, Confidential or Sensitive personal information. It may suggest a Folder when filing and never grants or removes access (D-098, D-157).
_Avoid_: Classification, security level, access level

**Paper original**:
The physical document a Document was scanned from: whether the company keeps it, where, and who keeps it (D-026, D-157).
_Avoid_: Hard copy, source paper

### Contacts, Projects and Links

**Contact**:
A client, supplier, person or agency a company deals with, kept in Recordant so Documents can be linked to it (D-120).
_Avoid_: Customer, party, client record

**Merge** (a duplicate):
Say that two Contacts, or two Projects, are one and the same, and which one is kept. The other leaves the lists, and what is its own is shown with the one that was kept, until the merge is undone (D-225).
_Avoid_: Combine, join, deduplicate; "link" (Documents are linked)

**Project**:
A piece of work, such as an engagement, a job or a loan, that Documents can be linked to (D-120). Some Industry packs call it a Matter, Case, Job or Loan.
_Avoid_: Record, file, folder

**Link**:
A labelled connection between a Document and a Contact or Project, such as "contract of" Project "Office renovation, Unit 3B". It gives nobody access, and stays, marked, when what it points to is deleted (D-179).
_Avoid_: Attachment, association

**Link type**:
What a Link says, from the Company's own list, which its admins keep. One is retired, never deleted (D-179).

**Default Folder**:
The Folder a Document type starts with when a file is attached on a Contact's or a Project's page. The person can choose another, and it gives nobody access (D-180).
_Avoid_: Label, relation

**Related document**:
A labelled connection between two Documents, such as an amendment that "amends" a contract. It changes neither of them, and only someone who can open both sees it (D-166).
_Avoid_: Linked document, child document

### Housekeeping

**Trash**:
Where Documents and single Versions moved to Trash wait, restorable, until a company admin deletes them permanently. Nothing leaves it on its own (D-041, D-155).
_Avoid_: Recycle bin, archive

**Permanent delete**:
Removing a Document or Version in Trash for good, by a company admin, with a Delete category and a reason, after a Password re-entry. It is recorded in the Activity log (D-155).
_Avoid_: Purge, empty trash, hard delete

**Delete category**:
Why something was deleted permanently: clean-up/mistake, disposal or data-subject erasure. Only a clean-up/mistake deletion may be recovered from backup, for up to 120 days (D-082).
_Avoid_: Delete reason, deletion type

### Access

**Access level**:
What a person may do in a Folder: View, Contribute or Manage. Each level includes the one before it.
_Avoid_: Permission level, role, share level

**Grant**:
A role or one person given an Access level on a Folder's list. A person holds the highest level of their own grant and their role's (D-151).
_Avoid_: Permission, share, ACL entry

**Restricted folder**:
A Folder that ignores the access of the Folder above it and has its own list of who may see it.
_Avoid_: Private folder, locked folder

**Confidential folder**:
A Restricted folder whose contents even company admins cannot see unless they add themselves, which is recorded and announced. Everything inside it is Confidential too (D-152).
_Avoid_: Secret folder, hidden folder, Confidential (label)

**Confidential (label)**:
One of the sensitivity labels on a Document (W2.6, D-098). It suggests a Folder when filing and never grants or removes access; it is not a Confidential folder.
_Avoid_: Confidential folder

**Support access**:
Time-limited, read-only access to Folders a company's admin chooses, for one of Recordant's staff. In an emergency a second one of our staff approves it instead, and every admin is told at once (W9.1, D-234).
_Avoid_: Impersonation, log in as user, admin override

**Legal hold**:
What keeps Documents from being deleted for good, for example during a court case, until an admin releases it. It is about Documents, Folders, or everything linked to a Contact or a Project, and only admins learn of it (W11.2, D-235).
_Avoid_: Lock, freeze, litigation hold

**Retention**:
How long the Documents of a type have to be kept: so many years from a day of the Document or from the day its Project closed, with what requires it. A company's admins set it. From the day after, a Document is past its retention: it may be deleted, and nothing deletes it by itself (W11.1, D-236).
_Avoid_: Expiry (that is the Document's own expiry date), archive period

**Disposal**:
Up to 100 Documents past their retention that one admin prepares and another approves, and which are then deleted for good together. Its certificate says what went, by which rule and by whose approval (W11.3, D-237).
_Avoid_: Purge, destruction, clean-up (that is a reason for one permanent delete)

### Document memory

**Fact**:
One thing a Document says, such as "the monthly rent is ₱55,000", with when it was true, when Recordant learned it, and the Document Version and page it came from. It is about a Contact or a Project. A Fact is never edited; a change closes it and links it to its replacement (D-222).
_Avoid_: Field, metadata, data point

**Valid time**:
When a Fact was true in the world, taken from the Document's own dates (effective date, period), not from the upload date.
_Avoid_: Effective date (as a column name), event time

**Recorded time**:
When Recordant held a Fact as true: from when it was recorded until it was corrected or retracted.
_Avoid_: Upload date, system time

**Take back** (a Fact):
Say that a Fact should never have been recorded. It is held no more and nothing replaces it; admins and people with `export` still see that it was there.
_Avoid_: Delete, remove, retract (on screens)

**Search by meaning**:
Finding a Fact that means what someone asks, though it has none of their words: "magkano ang upa" finds a monthly rent. A model on our own servers turns both into numbers that can be compared (W14.18, D-246).
_Avoid_: AI search, smart search, semantic search, vectors, embeddings (on screens)

**AI help**:
What AI proposes to fill in after reading the text of a Document’s pages: its details, or the Facts it says. An admin turns it on for the whole company. Details are read when someone asks; Facts also when a Version becomes Official whose type has a list of usual Facts. Nothing of it is saved until a person confirms it (W14.1, D-259, D-263).
_Avoid_: Smart capture, copilot, assistant, the name of a model (on screens)

**Share link**:
An address that lets whoever has it see one Official Version, without an account: to look at or also to download, until a day, with a password if its maker wants one. It works in its maker’s name and stops when they could not share the Document any more (W12.1, D-248).
_Avoid_: Public link, guest link, access link, token (on screens)

**End** (a share link):
Stop it for good, at once. It then opens nothing, like one that expired or never was.
_Avoid_: Revoke, delete, disable

**Upload link**:
An address through which one person outside, without an account, sends files to whoever made it. It works once, in one browser, for a number of files and until a day (W12.3, D-254).
_Avoid_: Guest upload, file request, dropbox, upload token (on screens)

**Scan to email**:
Files sent to the company's own address by email, by a copier or a person (W10.4, D-256).
_Avoid_: Email inbox, mail-in, email import

**Approved sender**:
An email address whose files are taken without asking, for one person's Inbox. An email from anyone else is **held** until an admin lets it in or removes it.
_Avoid_: Allowlist, whitelist, trusted sender, quarantined (of an email)

**Someone outside** (the company):
A client or other person a company admin invited to its client portal. They are no member: they have no role, open only the Folders opened to them, and send only what they are asked for (W12.2, D-250).
_Avoid_: External user, guest, client user, portal user (on screens)

**Client portal**:
The pages someone outside a company sees after signing in: the Folders opened to them, with Official Versions alone, and what the company asks them for (W12.2, D-250).
_Avoid_: Extranet, guest area, customer portal

**Open to someone outside** (a Folder):
Let someone outside see the Official Versions in a Folder and in the Folders inside that follow its list, to look at or also to download. Never a Confidential folder.
_Avoid_: Share a Folder, publish

**Usual Fact**:
A Fact that Documents of one type usually say, on a list a company admin keeps: a lease says a monthly rent, an owner and a tenant. It helps people record Facts under the same names, and requires nothing (D-224).
_Avoid_: Fact template, required Fact

**Fact proposal**:
A Fact, or a change to one, waiting for a person to approve or reject it. Nothing changes until then.
_Avoid_: Suggestion, draft fact

### Records of what happened

**Activity log**:
The company's record of what happened to its Documents and Folders and who did it. The company can see and export it.
_Avoid_: Audit trail, history, audit log

**Hash chain**:
The links between a Company's Activity log entries: each holds a fingerprint of its entry and of the link before it, so a changed, removed or added entry is found (D-161). Our own check; no screen calls the log tamper-evident before W5.6 (D-029).
_Avoid_: Blockchain, tamper-proof log, signature

**Security log**:
Recordant's own record of logins, two-factor checks, refused access and Support access.
_Avoid_: Activity log, system log

**Log digest**:
A daily fingerprint of a company's Activity log, kept where nobody can change or delete it, so later tampering would show. An outside authority puts a **time-stamp** on it: signed proof that it existed at that time.
_Avoid_: Backup, checksum file

**Fixity check**:
Re-reading a stored Original file to confirm it still matches the fingerprint taken when it arrived.
_Avoid_: Integrity scan, virus scan

**Notification**:
One line that tells a person what someone else did with a Document they took part in, for as long as they can open it.
_Avoid_: Alert (what our own staff are told of the servers)

**Reminder**:
A notification of a date: that a Document expires, so many days before as its Document type says, or that its review date came.
_Avoid_: Alert, deadline

**Comment**:
What someone who can add a Version to a Document writes beside it for the others who can. It is no part of the Document, is never edited, and leaves that it was there when it is deleted (D-230).
_Avoid_: Note, remark, message, annotation

**Mention**:
A person's name after an @ in a Comment, which tells them of it. It gives nobody access (D-230).
_Avoid_: Tag, ping

**Approval**:
What a Version of some Document types needs before it can be Official: each step says yes to that very Version, in order. It gives nobody access, and makes nothing Official by itself.
_Avoid_: Sign-off, signature, review

**Approval step**:
One role or person whose yes is needed, kept by admins on the Document type.
_Avoid_: Stage, level

**Request**:
Asking a colleague to attach a Document of one type to a Contact or a Project, with a day it is needed by if there is one. It gives nobody access, and is filled when the file attached for it is filed (D-231).
_Avoid_: Task, to-do, ticket

**Checklist**:
The Document types a Contact or a Project should have, kept by a company admin. What is missing is counted for whoever looks (D-231).
_Avoid_: Template, requirements, compliance status

**Review date**:
The day someone should look at a Document again. It says nothing about whether the Document still holds, which is the **expiry date**.
_Avoid_: Due date, reminder date
