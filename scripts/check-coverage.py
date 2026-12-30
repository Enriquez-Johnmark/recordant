#!/usr/bin/env python3
"""Fail when line coverage drops below its floor (ROADMAP Q3).

Reads the JSON summary from `cargo llvm-cov report --json --summary-only`.
The floors are the coverage measured when each was set, rounded down: they
only ever go up. Security-critical modules have their own floor, so a drop
there cannot hide inside a good total. The target for critical code is 95%.

Usage: scripts/check-coverage.py coverage.json
"""

import json
import sys

TOTAL_FLOOR = 94.0
TARGET_CRITICAL = 95.0

# Security-critical modules and their floors (measured 2026-12-10).
CRITICAL = {
    "src/tenancy.rs": 98.0,
    # The ability check and role changes (W1.8), measured 2026-12-11.
    "src/abilities.rs": 97.0,
    "src/roles.rs": 100.0,
    # Sign-in safety (W1.3), measured 2026-12-11.
    "src/passwords.rs": 98.0,
    "src/lockout.rs": 100.0,
    "src/http/handlers/passwords.rs": 100.0,
    # The uncovered lines pass on an error other than a bad link, which the
    # framework's verify cannot be made to return from outside.
    "src/http/handlers/verification.rs": 94.0,
    "src/http/handlers/auth.rs": 96.0,
    "src/http/handlers/inbox.rs": 96.0,
    "src/http/handlers/uploads.rs": 95.0,
    "src/jobs/scan_upload.rs": 95.0,
    # What a file is, and the containers that open one (W3.4), measured
    # 2026-12-23.
    "src/formats.rs": 96.0,
    "src/formats/text.rs": 100.0,
    "src/formats/containers.rs": 98.0,
    "src/tools.rs": 98.0,
    # Asking the virus scanner (W3.4), measured 2026-12-23.
    "src/antivirus.rs": 97.0,
    # What did not pass the checks, and who is told (W3.3), measured
    # 2026-12-27.
    "src/quarantine.rs": 98.0,
    "src/alerts.rs": 98.0,
    "src/duplicates.rs": 98.0,
    "src/jobs/clear_quarantine.rs": 95.0,
    "src/jobs/ask_scanner.rs": 95.0,
    # Whether stored files stay as they were (W5.3), measured 2026-12-27.
    "src/fixity.rs": 98.0,
    # Viruses that became known since (W16.8), measured 2026-12-30.
    "src/viruses.rs": 98.0,
    "src/jobs/scan_stored.rs": 95.0,
    "src/reading.rs": 95.0,
    # Search (W4.4 to W4.6), measured 2026-12-27.
    "src/search.rs": 95.0,
    "src/search/meanings.rs": 95.0,
    "src/search/nearest.rs": 95.0,
    "src/search/postgres.rs": 95.0,
    "src/search/snippets.rs": 95.0,
    "src/search/watch.rs": 95.0,
    "src/search/words.rs": 95.0,
    # A company's own export and searchable copies (W9.6, W9.5), measured
    # 2026-12-27.
    "src/exports.rs": 96.0,
    "src/zip.rs": 98.0,
    "src/http/handlers/company_export.rs": 100.0,
    "src/searchable.rs": 95.0,
    "src/pdfa.rs": 98.0,
    # The evidence pack (W11.5), measured 2026-12-27.
    "src/evidence.rs": 98.0,
    # What a company holds about one person (W11.4), measured 2026-12-27.
    "src/personal_data.rs": 98.0,
    "src/http/handlers/personal_data.rs": 98.0,
    # Documents made from a template (W14.10).
    "src/templates.rs": 95.0,
    "src/templates/word.rs": 95.0,
    # What codes and tables on a page say (W14.5).
    "src/findings.rs": 95.0,
    "src/findings/codes.rs": 95.0,
    "src/findings/lines.rs": 95.0,
    # The password of a file and the copy without it (W14.7).
    "src/unlocking.rs": 95.0,
    # Importing many files at once (W15.4).
    "src/imports.rs": 95.0,
    "src/http/handlers/imports.rs": 95.0,
    "src/single_sign_on.rs": 95.0,
    "src/http/handlers/single_sign_on.rs": 95.0,
    # What Documents say of a Contact or a Project (W14.12).
    "src/facts.rs": 95.0,
    "src/http/handlers/facts.rs": 95.0,
    "src/usual_facts.rs": 95.0,
    # Finding Facts (W14.18).
    "src/fact_search.rs": 95.0,
    "src/meaning.rs": 95.0,
    "src/console/facts.rs": 95.0,
    "src/merges.rs": 95.0,
    # Who is told of what others did (W10.5).
    "src/notifications.rs": 95.0,
    "src/reminders.rs": 95.0,
    "src/comments.rs": 95.0,
    "src/requests.rs": 95.0,
    "src/checklists.rs": 95.0,
    "src/reports.rs": 95.0,
    "src/support.rs": 95.0,
    "src/http/middleware/support.rs": 95.0,
    "src/http/handlers/support_access.rs": 95.0,
    # What nobody may delete for now (W11.2).
    "src/holds.rs": 95.0,
    "src/http/handlers/holds.rs": 95.0,
    "src/jobs/hold_files.rs": 90.0,
    # How long what is filed has to be kept (W11.1).
    "src/retention.rs": 95.0,
    "src/http/handlers/retention.rs": 95.0,
    "src/disposals.rs": 95.0,
    "src/http/handlers/disposals.rs": 95.0,
    # Other software, its keys and what they open (W15.1).
    "src/connections.rs": 95.0,
    "src/http/handlers/connections.rs": 95.0,
    "src/webhooks.rs": 95.0,
    "src/console/webhooks.rs": 95.0,
    "src/sharing.rs": 95.0,
    "src/http/handlers/shared.rs": 95.0,
    "src/portal.rs": 95.0,
    "src/upload_links.rs": 95.0,
    "src/http/handlers/upload_links.rs": 95.0,
    # Whose files are taken without anyone asking (W10.4).
    # What leaves for AI (W14.1), measured 2026-12-30.
    "src/ai.rs": 95.0,
    "src/ai/api.rs": 95.0,
    "src/ai/on_page.rs": 95.0,
    "src/fact_proposals.rs": 95.0,
    "src/proposals.rs": 95.0,
    "src/http/handlers/ai.rs": 95.0,
    "src/scan_mail.rs": 95.0,
    "src/scan_mail/message.rs": 98.0,
    "src/http/handlers/scan_mail.rs": 95.0,
    "src/jobs/take_mail.rs": 95.0,
    "src/session_store.rs": 95.0,
    "src/http/middleware/session_read.rs": 95.0,
    "src/http/handlers/portal.rs": 95.0,
    "src/http/handlers/api/mod.rs": 95.0,
    "src/http/handlers/api/documents.rs": 95.0,
    "src/http/handlers/api/records.rs": 95.0,
    "src/http/handlers/api/uploads.rs": 95.0,
    # Industry packs, and how our staff build them (W13.1).
    "src/packs.rs": 95.0,
    "src/packs/builder.rs": 95.0,
    "src/http/handlers/packs.rs": 95.0,
    "src/http/handlers/console_packs.rs": 95.0,
    # Who approves a Version before it is Official (W10.1).
    "src/approvals.rs": 95.0,
    "src/http/handlers/approvals.rs": 95.0,
    "src/jobs/check_files.rs": 95.0,
    # The uncovered lines map errors from the TOTP and QR libraries that
    # cannot be triggered from outside; corrupt secrets are tested.
    "src/mfa.rs": 93.0,
    # The uncovered lines are the success message, reached only with a real
    # recordant_app login: scripts/check-managed-postgres.sh runs that path.
    "src/console/database_login.rs": 92.0,
    # Our staff and the staff console (W1.1), measured 2026-12-11.
    "src/console/staff.rs": 97.0,
    "src/http/handlers/console.rs": 98.0,
    "src/http/middleware/staff.rs": 100.0,
    # The session limits (W1.7), measured 2026-12-11.
    "src/sessions.rs": 100.0,
    "src/http/middleware/session_limit.rs": 100.0,
    # The Account page (W1.7, D-141), measured 2026-12-11; raised with W1.9.
    "src/http/handlers/account.rs": 98.0,
    # Password re-entry (W1.9, D-143), measured 2026-12-11. The rest of
    # reentry.rs is the security log's fields, read only when a log
    # subscriber listens.
    "src/reentry.rs": 95.0,
    "src/http/handlers/reentry.rs": 100.0,
    # Two-step sign-in (W1.6, D-144), measured 2026-12-12. The rest of
    # passkeys.rs and recovery.rs maps errors from webauthn-rs and the
    # app key that cannot be triggered from outside.
    "src/passkeys.rs": 94.0,
    "src/recovery.rs": 95.0,
    "src/factors.rs": 100.0,
    "src/console/two_step.rs": 100.0,
    "src/http/handlers/passkeys.rs": 100.0,
    "src/http/handlers/authenticator.rs": 98.0,
    # Invitations (W1.4, D-145), measured 2026-12-12. The rest of
    # invitations.rs is reached only when two people use one link at once.
    "src/invitations.rs": 98.0,
    "src/http/handlers/people.rs": 100.0,
    "src/http/handlers/invitations.rs": 97.0,
    # Switching company and old tabs (W1.5, D-146), measured 2026-12-12 and
    # raised when its app-log lines became Security log rows (W1.10). The
    # rest of switching.rs is the 404 for a company suspended between the
    # page and the answer.
    "src/http/handlers/switching.rs": 98.0,
    "src/http/middleware/company_tabs.rs": 100.0,
    # The log writers and "no log, no access" (W2.4, D-147), measured
    # 2026-12-12.
    "src/activity.rs": 99.0,
    "src/security.rs": 100.0,
    # The core Document model (W2.1, D-149), measured 2026-12-12, and
    # Version states (W2.2), 2026-12-13. The rest of versions.rs is the error
    # for a Version the database gave no number or no known state, which its
    # triggers and checks never allow.
    "src/versions.rs": 98.0,
    # How each file arrived, and what left the Inbox unfiled (W3.7), measured
    # 2026-12-29.
    "src/captures.rs": 100.0,
    "src/put_aside.rs": 100.0,
    # Splitting a scan (W14.4), measured 2026-12-30.
    "src/splitting.rs": 95.0,
    # Giving files to people (W3.6), measured 2026-12-23.
    "src/serving.rs": 100.0,
    "src/previews.rs": 98.0,
    "src/jobs/make_pictures.rs": 95.0,
    "src/console/previews.rs": 100.0,
    "src/storage.rs": 98.0,
    # Finds a digital signature in a PDF (W2.11, D-159), measured 2026-12-22.
    "src/signatures.rs": 100.0,
    # The check of the Activity log's hash chain (W5.1, D-161), measured
    # 2026-12-22. A gap here could call a changed log whole.
    "src/chain.rs": 99.0,
    "src/console/activity_chain.rs": 100.0,
    # The daily digests (W5.2), measured 2026-12-27.
    "src/digests.rs": 98.0,
    # Their time-stamps (W11.6), measured 2026-12-28.
    "src/stamps.rs": 97.0,
    # The ledger of permanent deletes and finishing a restore (W7.4).
    "src/ledger.rs": 97.0,
    "src/console/restore.rs": 97.0,
    # Whether a backup comes back (W7.5, D-255). What the command says of a
    # whole copy is seen in scripts/large-database.sh, which has a real one.
    "src/restore_checks.rs": 98.0,
    "src/console/restore_checks.rs": 85.0,
    # A company that leaves, and is deleted whole (W7.3, D-200).
    "src/leaving.rs": 97.0,
    "src/console/exit.rs": 97.0,
    # Folders and access levels (W2.7, D-151), measured 2026-12-13. The
    # rest of access.rs and folders.rs is the error for a level or grant the
    # database's checks never allow; of the Folders page's handlers, a
    # Folder that vanishes between the check and the access list.
    "src/access.rs": 98.0,
    "src/folders.rs": 98.0,
    "src/http/handlers/folders.rs": 97.0,
    "src/http/handlers/documents.rs": 100.0,
    # Version states (W2.2, D-150), measured 2026-12-13.
    "src/http/handlers/versions.rs": 100.0,
    # Document types and filing with their fields (W2.3, D-153), measured
    # 2026-12-16. The rest of document_types.rs is the error for a field kind
    # the database's check never allows.
    "src/document_types.rs": 99.0,
    # The Document types page's routes (W2.3, D-153), measured 2026-12-16.
    # The rest passes on a flash message that cannot fail to be written, and
    # a kind the form's validation already refused.
    "src/http/handlers/document_types.rs": 97.0,
    # Details and a Folder's list (W2.5, D-156), measured 2026-12-22. The
    # rest of details.rs is the 404 for a Document or type that vanishes
    # between the Folder check and the read.
    "src/details.rs": 99.0,
    "src/document_list.rs": 100.0,
    # Saved filters (W2.12, D-160), measured 2026-12-22. A gap here could show
    # someone a colleague's private filter, or a count of what they cannot
    # open. The rest is a filter that vanishes between two reads.
    "src/saved_filters.rs": 99.0,
    # The Activity page and its export (W5.4), measured 2026-12-22.
    "src/activity_list.rs": 97.0,
    "src/activity_words.rs": 96.0,
    "src/http/handlers/activity.rs": 100.0,
    "src/http/handlers/saved_filters.rs": 98.0,
    # Contacts and their import (W6.1, D-163), measured 2026-12-22. A gap here
    # could give a person's TIN to someone who may not have it, or import half
    # a file. The rest is a kind the database's check never allows, names of
    # columns no test gets wrong, and Contacts that vanish between two reads.
    "src/contacts.rs": 98.0,
    "src/contact_import.rs": 98.0,
    "src/tin.rs": 100.0,
    # The check of production settings (Q6, D-177), measured 2026-12-22.
    "src/production.rs": 98.0,
    "src/http/handlers/contacts.rs": 100.0,
    # Projects and the typed-text rules shared with Contacts (W6.2, D-164),
    # measured 2026-12-22. A gap here could let a Viewer change a Project or
    # log a change wrong. The rest is a kind the database's check never
    # allows and rows that vanish between two reads.
    "src/projects.rs": 99.0,
    "src/http/handlers/projects.rs": 100.0,
    "src/forms.rs": 98.0,
    # People, roles and company settings (W7.1, D-165), measured 2026-12-22.
    # The rest of confidential.rs and company_settings.rs is what a broken
    # queue or a company that vanishes would do.
    "src/members.rs": 100.0,
    "src/confidential.rs": 98.0,
    "src/company_settings.rs": 98.0,
    "src/http/handlers/roles.rs": 100.0,
    "src/http/handlers/company_settings.rs": 100.0,
    # What a company uses (W7.2, D-207), measured 2026-12-27.
    "src/usage.rs": 100.0,
    # Our servers and their queues (W7.6, D-208). The rest is a disk that
    # cannot be asked.
    "src/servers.rs": 97.0,
    "src/http/handlers/usage.rs": 100.0,
    # Security headers (Q6, D-170), measured 2026-12-22.
    "src/http/middleware/headers.rs": 100.0,
    # Related documents (W9.2, D-166), measured 2026-12-22. A gap here could
    # name a Document to someone who cannot open it. The rest is a kind the
    # database never allows and a relation that goes between two reads.
    "src/relations.rs": 97.0,
    "src/http/handlers/relations.rs": 100.0,
    # Links and the company's list of types (W6.3, D-179), measured 2026-12-22.
    "src/links.rs": 99.0,
    "src/http/handlers/links.rs": 100.0,
    "src/http/handlers/link_types.rs": 98.0,
    # Attaching a file to a Contact or Project (W6.4, D-180), measured
    # 2026-12-23. A gap here could file into a Folder the person cannot open,
    # or count a Document for someone who cannot.
    "src/attaching.rs": 98.0,
    "src/http/handlers/files.rs": 100.0,
    # A company's export of all its records (W7.3, D-181), measured 2026-12-22.
    # A gap here could leave something out unsaid, or put another company's
    # in. The rest is the errors of a disk, and a line about deleted Versions.
    "src/export.rs": 96.0,
    "src/csv.rs": 100.0,
    "src/console/company_export.rs": 91.0,
    # Which Folder a sensitivity label suggests, and to whom (W2.6, D-157).
    # A gap here could name a Confidential Folder to someone. Measured 2026-12-22.
    "src/sensitivity.rs": 100.0,
    # Trash and permanent delete (W2.10, D-155), measured 2026-12-22. The
    # rest of trash.rs is the 404 for an item that vanishes between the
    # Folder check and the change; of the job, its derive line.
    "src/trash.rs": 98.0,
    "src/http/handlers/trash.rs": 100.0,
    "src/jobs/remove_files.rs": 96.0,
    # Files no Version names (W3.1, D-188): it removes on its own at night.
    "src/jobs/sweep_storage.rs": 95.0,
}


def main(path: str) -> int:
    with open(path, encoding="utf-8") as handle:
        report = json.load(handle)
    data = report["data"][0]
    files = {
        entry["filename"]: entry["summary"]["lines"]["percent"] for entry in data["files"]
    }
    total = data["totals"]["lines"]["percent"]

    failures = []
    print(f"total lines: {total:.2f}% (floor {TOTAL_FLOOR}%)")
    if total < TOTAL_FLOOR:
        failures.append(f"total {total:.2f}% is below {TOTAL_FLOOR}%")

    for module, floor in CRITICAL.items():
        matches = [percent for name, percent in files.items() if name.endswith("/" + module)]
        if len(matches) != 1:
            failures.append(f"{module}: not found in the report (renamed? update the floors)")
            continue
        percent = matches[0]
        note = "" if percent >= TARGET_CRITICAL else f" (target {TARGET_CRITICAL}%)"
        print(f"{module}: {percent:.2f}% (floor {floor}%){note}")
        if percent < floor:
            failures.append(f"{module} {percent:.2f}% is below its floor {floor}%")

    for failure in failures:
        print(f"coverage: {failure}", file=sys.stderr)
    return 1 if failures else 0


if __name__ == "__main__":
    if len(sys.argv) != 2:
        print(__doc__, file=sys.stderr)
        sys.exit(2)
    sys.exit(main(sys.argv[1]))
