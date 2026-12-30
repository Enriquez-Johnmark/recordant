YOUR RECORDS, EXPORTED FROM RECORDANT

This folder holds everything your company kept in Recordant at the moment
named in manifest.json. No software of ours is needed to read it.

files/      Every file, exactly as it was uploaded: one folder for each
            Document, named by its id, with each Version in it ("v1 - ...").
            A character some systems refuse in a name is written as "_"; the
            full name is in lists/versions.
lists/      Every list twice:
              .csv    for a spreadsheet;
              .jsonl  the same rows, exact, one JSON object on each line.
manifest.json
            What is here: how many rows each list has, the size and SHA-256
            fingerprint of every file, and whatever is missing or different.
            "complete" is true when nothing is.
SHA256SUMS  The fingerprints again, for a standard tool. In this folder:
              sha256sum --check SHA256SUMS        (Linux)
              shasum -a 256 --check SHA256SUMS    (Mac)

THE LISTS
company               The company and its settings.
roles, people         Who is a member, with which role. Someone deactivated
                      has the time in deactivated_at.
invitations           Who was invited, and whether they accepted.
folders               The Folders; parent_id is the Folder one is inside.
folder_grants         Who can open which Folder: a role or a person, and the
                      level (view, contribute, manage).
document_types, document_type_fields
                      The types, and the details each asks for. remind_days:
                      how many days before its expiry date a Document of the
                      type is reminded of. keep_years, keep_from and
                      keep_source: how long they are kept, from which day,
                      and what says so.
document_type_facts   The Facts each type usually says.
document_type_steps   Who approves a Version of a type before it is Official,
                      in turn: a role or a person.
sensitivity_folders   The Folder suggested for each sensitivity label.
connections           The other software that worked here, in whose name and
                      with what it could do. Only the last characters of a
                      key are kept.
outside_people        People outside the company who were invited to its client
                      portal. user_id is who they are in the Activity log.
outside_folders       The Folders open to them, and whether they may download.
share_links           Links that gave a Version to someone outside the company,
                      in whose name, for whom while they worked, and how
                      often they were opened. The links themselves are not
                      kept, so none can be used from here.
upload_links          Links through which someone outside the company sent
                      files: in whose name, for whom, how much they took, and
                      when they were used and ended. The links themselves are
                      not kept.
mail_addresses        That the company had an address to which scans were sent
                      by email, and when. The addresses themselves are not
                      kept.
mail_senders          Who may send files to it, and in whose Inbox they wait.
mail_messages         The emails that arrived: from whom while something of it
                      is here, whether that was proven, how many files, and
                      what became of it. What they said was never kept.
saved_filters         Those shared with the company. A person's own are
                      theirs alone and are not here.
contacts, contact_people, projects
                      Contacts, the people named on them, and Projects. A
                      Contact with a time in erased_at was erased for good at
                      a person's request: only its id is left. One with
                      merged_into was a duplicate of the one with that id: its
                      links and Facts still name it, and count as that one's.
documents             Every Document and its details. status is "inbox" until
                      it is filed; one in Trash has the time in trashed_at.
                      One taken out of the Inbox unfiled has the time in
                      put_aside_at, and why in put_aside_for: "same_file" was
                      there already, "not_needed", or "split" for a scan
                      that was split into other Documents.
                      type_details holds its type's own details, by field id.
versions              Every Version: its state, labels, file name, SHA-256,
                      and in "file" where it is in this folder. "unchecked"
                      says why one could not be checked for viruses
                      completely: "password" or "unfinished", and "virus"
                      names the one found in the file since, when its password
                      was given or when it was scanned again: take care
                      before you open it.
                      Of a signed PDF, signature_state says how it was when it
                      arrived: "intact" since it was last signed, "added_to"
                      after that, "changed" after it was signed, or "unclear"
                      when that could not be told. Who signed was not checked.
                      channel and sent_from say how it arrived: from a
                      "person", and with which browser; made from a
                      "template"; in an "import"; by a "connection", and its
                      name; in the client "portal", and by whom in
                      outside_people; through an upload "link", and which in
                      upload_links; or by "email", and which in
                      mail_messages. A file that was split off a scan is a
                      copy of the pages of it in scan_pages; scan_sha256 is of
                      the scan, and scan_id its Document while it is kept.
approvals, approval_steps
                      Each time a Version was asked to be approved, with the
                      steps as they were then, and who approved which. In
                      versions, "unapproved" is true for one that was made
                      Official without it. Why is in the Activity log.
fixity_checks         Each time a Version's stored file was compared with its
                      SHA-256: "sound" when it was the same, "changed" or
                      "missing" when not. Files are checked at least every 90
                      days.
line_items            The lines of an invoice or the like that were found on
                      the pages of a Version and that someone confirmed: one
                      row for each cell, with its line, its column and the
                      heading of that column, as they are on the page.
facts, fact_sources   What your people recorded that a Document says of a
                      Contact or a Project, and the Version and page that
                      say it. It is true from valid_from until the day before
                      valid_to. One with a time in held_until is no longer
                      held: closed_as says why, and replaced_by what took its
                      place. One with a time in emptied_at has lost its words,
                      with the last Document that said it or at a person's
                      request.
link_types, document_links
                      Which Document belongs to which Contact or Project,
                      and how.
checklists            The Document types a Contact or a Project should have.
record_checklists     Which Contact or Project has which of them.
document_requests     Who was asked for which Document, by when, and what
                      filled it: a member in asked_of, or someone of
                      outside_people in asked_outside. What was needed in words is kept only while
                      a request is open.
comments              What people said of each Document, and in mentions the
                      people it names. One with a time in deleted_at was
                      deleted, with its words.
support_accesses      Which of our staff asked to be let in and why, who
                      decided, until when, and the Folders it opened. The
                      Activity log has every page they opened.
kept_longer           The Documents an admin keeps longer than their type
                      says, until when and why.
disposals             What was past its retention and prepared to be deleted
                      for good, and who approved it; alone says that no
                      other admin could. disposal_items has each Document,
                      and once it is deleted what allowed it and the
                      SHA-256 of its Versions. Its title is in the Activity
                      log.
holds                 The legal holds, why each was placed and by whom, and
                      why it was released. hold_items has what each is
                      about, held_documents every Document it keeps now.
document_relations    Which Document amends, replaces or is attached to which.
activity              The Activity log, oldest first.

GOOD TO KNOW
- An id joins one list to another. People are numbers: user_id in people is
  created_by, filed_by, actor_id and the like elsewhere.
- A number that is not in people is one of our staff. An entry of the Activity
  log without actor_id was made by us or by the system.
- Times are ISO 8601 with their offset, in Manila's time (+08:00).
- In the .csv files a cell that starts with = + - or @ has an apostrophe
  before it, so that no spreadsheet runs it as a formula. The .jsonl files
  hold every value unchanged.
- Not here: passwords and second steps, files refused or still being checked,
  and copies made from the files, such as previews.

THE ACTIVITY LOG'S FINGERPRINTS
Each entry's "hash" is the SHA-256 of these fields, in this order, each
written as its length in bytes, a colon and its text, or as "-" when it is
empty, with commas between:
  recordant-chain-1, the company's id, position, previous, document_id,
  document_previous, from_before, chained_at, id, occurred_at, actor_id,
  action, subject_type, subject_id, version, ip, device, bucket, payload_hash
Times count as microseconds since 1970, from_before as true or false, and ip
with its length, such as 203.0.113.7/32. "previous" is the hash of the entry
before. payload_hash is the SHA-256 of the 32 bytes in "secret" (written as
hexadecimal) followed by the payload as it stands in activity.jsonl. A payload
that was erased has the time in redacted_at, and no secret.
