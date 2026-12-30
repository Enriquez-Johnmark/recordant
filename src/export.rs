//! A company's records, all of them, in a folder that needs none of our
//! software to read (W7.3, D-033, D-083, D-181). Run by whoever operates the
//! servers (`company:export`), for an admin of the company who asked, or
//! made by such an admin as a ZIP file (`src/exports.rs`, W9.6).
//!
//! - `files/`: the Original file of every Version, as it was uploaded.
//! - `lists/`: every list twice: CSV for people, and JSON lines, exact.
//! - `manifest.json`: what is in it, with the size and SHA-256 of each file,
//!   and what is wrong, if anything. `SHA256SUMS` is the same for a standard
//!   tool, and `README.txt` explains it all.
//!
//! The lists show one moment, whatever people do meanwhile: one cursor reads
//! them all. The files follow, and each is hashed as it arrives and compared
//! with the hash stored when it was accepted; one that is missing or
//! different is named and never stops the others.
//!
//! It opens every Folder, Confidential ones too, so it is in the company's
//! Activity log and our Security log before the first file is written.

use std::collections::BTreeSet;
use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{BufWriter, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::activity::{self, Event};
use crate::storage::{Storage, Writing};
use crate::zip::Zip;
use crate::{csv, security, tenancy};

/// How many rows are read at a time.
const BATCH: usize = 1000;

/// The longest reason.
pub const REASON_LENGTH: usize = 300;

/// The lists and their columns, in the order the cursor in [`declare`] gives
/// them. A row with other columns than these is an error: what a client
/// receives never changes unnoticed.
pub const LISTS: &[(&str, &[&str])] = &[
    (
        "company",
        &[
            "id",
            "name",
            "legal_name",
            "tin",
            "created_at",
            "idle_minutes",
            "fingerprint_emails",
            "share_links",
            "upload_links",
            "sign_in_provider",
            "sign_in_organisation",
            "project_word",
            "project_words",
        ],
    ),
    (
        "roles",
        &[
            "id",
            "name",
            "abilities",
            "preset",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "people",
        &[
            "user_id",
            "name",
            "email",
            "role_id",
            "created_at",
            "deactivated_at",
            "deactivated_by",
        ],
    ),
    (
        "invitations",
        &[
            "id",
            "email",
            "name",
            "role_id",
            "invited_by",
            "by_staff",
            "sent_at",
            "expires_at",
            "accepted_at",
            "accepted_by",
            "cancelled_at",
            "created_at",
        ],
    ),
    (
        "folders",
        &[
            "id",
            "parent_id",
            "name",
            "restricted",
            "confidential",
            "marked_confidential",
            "acl_folder_id",
            "created_by",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "folder_grants",
        &[
            "id",
            "folder_id",
            "acl_folder_id",
            "role_id",
            "user_id",
            "level",
            "created_by",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "document_types",
        &[
            "id",
            "preset_key",
            "name",
            "aliases",
            "default_file_as",
            "default_sensitivity",
            "issue_statuses",
            "usually_on_paper",
            "usually_expires",
            "remind_days",
            "keep_years",
            "keep_from",
            "keep_source",
            "default_folder_id",
            "retired_at",
            "created_by",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "document_type_fields",
        &[
            "id",
            "type_id",
            "preset_key",
            "label",
            "kind",
            "options",
            "position",
            "retired_at",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "document_type_facts",
        &[
            "id",
            "type_id",
            "name",
            "kind",
            "unit",
            "several",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "document_type_steps",
        &["type_id", "position", "role_id", "user_id"],
    ),
    ("sensitivity_folders", &["sensitivity", "folder_id"]),
    (
        "connections",
        &[
            "id",
            "user_id",
            "name",
            "scopes",
            "key_end",
            "created_at",
            "expires_at",
            "last_used_at",
            "ended_at",
            "ended_by",
        ],
    ),
    (
        "outside_people",
        &[
            "id",
            "email",
            "name",
            "user_id",
            "invited_by",
            "sent_at",
            "expires_at",
            "accepted_at",
            "ended_at",
            "ended_by",
            "created_at",
        ],
    ),
    (
        "outside_folders",
        &[
            "folder_id",
            "person_id",
            "downloads",
            "opened_by",
            "opened_at",
        ],
    ),
    (
        "upload_links",
        &[
            "id",
            "user_id",
            "for_whom",
            "needed",
            "most_files",
            "most_bytes",
            "created_at",
            "expires_at",
            "taken_at",
            "ended_at",
            "ended_by",
        ],
    ),
    (
        "mail_addresses",
        &["id", "made_by", "created_at", "ended_at"],
    ),
    (
        "mail_senders",
        &["id", "email", "user_id", "created_by", "created_at"],
    ),
    (
        "mail_messages",
        &[
            "id",
            "from_email",
            "proven",
            "files",
            "arrived_at",
            "state",
            "why",
            "user_id",
            "decided_by",
            "decided_at",
        ],
    ),
    (
        "share_links",
        &[
            "id",
            "version_id",
            "user_id",
            "for_whom",
            "may_download",
            "has_password",
            "created_at",
            "expires_at",
            "ended_at",
            "ended_by",
            "opened",
        ],
    ),
    (
        "saved_filters",
        &[
            "id",
            "name",
            "asked",
            "owner_id",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "contacts",
        &[
            "id",
            "name",
            "kind",
            "client",
            "supplier",
            "tin",
            "address",
            "email",
            "phone",
            "revision",
            "import_batch",
            "created_by",
            "created_at",
            "updated_at",
            "deleted_by",
            "deleted_at",
            "erased_at",
            "merged_into",
        ],
    ),
    (
        "contact_people",
        &["id", "contact_id", "place", "name", "job", "email", "phone"],
    ),
    (
        "projects",
        &[
            "id",
            "name",
            "code",
            "contact_id",
            "status",
            "starts_on",
            "ends_on",
            "revision",
            "created_by",
            "created_at",
            "updated_at",
            "deleted_by",
            "deleted_at",
            "merged_into",
        ],
    ),
    (
        "link_types",
        &[
            "id",
            "name",
            "for_contacts",
            "for_projects",
            "retired_at",
            "created_by",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "documents",
        &[
            "id",
            "title",
            "status",
            "folder_id",
            "document_type_id",
            "document_date",
            "reference",
            "amount",
            "currency",
            "expiry_date",
            "event_date",
            "review_date",
            "type_details",
            "sensitivity",
            "paper_original",
            "paper_location",
            "paper_keeper",
            "versions_made",
            "details_revision",
            "created_by",
            "created_at",
            "filed_by",
            "filed_at",
            "updated_at",
            "trashed_at",
            "trashed_by",
            "put_aside_at",
            "put_aside_by",
            "put_aside_for",
        ],
    ),
    (
        "versions",
        &[
            "id",
            "document_id",
            "number",
            "based_on",
            "state",
            "reason",
            "unapproved",
            "changed_at",
            "revision_label",
            "issue_status",
            "trashed_at",
            "trashed_by",
            "created_by",
            "created_at",
            "filename",
            "media_type",
            "size_bytes",
            "sha256",
            "digitally_signed",
            "signature_state",
            "unchecked",
            "virus",
            "channel",
            "sent_from",
            "scan_id",
            "scan_pages",
            "scan_sha256",
            "file",
        ],
    ),
    (
        "approvals",
        &[
            "id",
            "version_id",
            "document_type_id",
            "state",
            "asked_by",
            "asked_at",
            "ended_by",
            "ended_at",
        ],
    ),
    (
        "approval_steps",
        &[
            "approval_id",
            "position",
            "role_id",
            "user_id",
            "decided_by",
            "decided_at",
        ],
    ),
    ("fixity_checks", &["version_id", "checked_at", "outcome"]),
    (
        "line_items",
        &[
            "version_id",
            "line",
            "column",
            "heading",
            "cell",
            "confirmed_by",
            "confirmed_at",
        ],
    ),
    (
        "facts",
        &[
            "id",
            "contact_id",
            "project_id",
            "name",
            "kind",
            "text_value",
            "date_value",
            "amount_value",
            "currency",
            "number_value",
            "unit",
            "valid_from",
            "valid_to",
            "beside_others",
            "recorded_by",
            "recorded_at",
            "held_until",
            "closed_as",
            "closed_by",
            "replaced_by",
            "emptied_at",
        ],
    ),
    (
        "fact_sources",
        &["fact_id", "version_id", "page", "added_by", "added_at"],
    ),
    (
        "document_links",
        &[
            "id",
            "document_id",
            "type_id",
            "contact_id",
            "project_id",
            "created_by",
            "created_at",
        ],
    ),
    (
        "checklists",
        &[
            "id",
            "name",
            "is_for",
            "document_type_ids",
            "created_by",
            "created_at",
        ],
    ),
    (
        "record_checklists",
        &["checklist_id", "contact_id", "project_id"],
    ),
    (
        "document_requests",
        &[
            "id",
            "contact_id",
            "project_id",
            "document_type_id",
            "needed",
            "asked_of",
            "asked_outside",
            "asked_by",
            "asked_at",
            "due_on",
            "state",
            "ended_at",
            "ended_by",
            "document_id",
        ],
    ),
    (
        "comments",
        &[
            "id",
            "document_id",
            "author_id",
            "body",
            "mentions",
            "created_at",
            "deleted_at",
            "deleted_by",
        ],
    ),
    (
        "support_accesses",
        &[
            "id",
            "kind",
            "staff_name",
            "ticket",
            "reason",
            "hours",
            "wants_downloads",
            "asked_at",
            "state",
            "decided_by",
            "decided_at",
            "second_name",
            "ends_at",
            "downloads",
            "folders",
            "ended_by",
            "ended_at",
        ],
    ),
    (
        "kept_longer",
        &["document_id", "keep_until", "reason", "kept_by", "kept_at"],
    ),
    (
        "disposals",
        &[
            "id",
            "prepared_by",
            "prepared_at",
            "state",
            "decided_by",
            "decided_at",
            "alone",
        ],
    ),
    (
        "disposal_items",
        &[
            "disposal_id",
            "document_id",
            "folder_id",
            "type_name",
            "keep_years",
            "keep_from",
            "keep_source",
            "counted_from",
            "kept_until",
            "versions",
        ],
    ),
    (
        "holds",
        &[
            "id",
            "name",
            "reason",
            "placed_by",
            "placed_at",
            "released_by",
            "released_at",
            "release_reason",
        ],
    ),
    (
        "hold_items",
        &[
            "hold_id",
            "document_id",
            "folder_id",
            "contact_id",
            "project_id",
            "added_by",
            "added_at",
        ],
    ),
    ("held_documents", &["hold_id", "document_id", "since"]),
    (
        "document_relations",
        &["id", "kind", "from_id", "to_id", "created_by", "created_at"],
    ),
    (
        "activity",
        &[
            "position",
            "id",
            "occurred_at",
            "actor_id",
            "action",
            "subject_type",
            "subject_id",
            "version",
            "ip",
            "device",
            "bucket",
            "payload",
            "redacted_at",
            "secret",
            "document_id",
            "payload_hash",
            "previous",
            "document_previous",
            "from_before",
            "chained_at",
            "hash",
        ],
    ),
];

/// Read every list of the company as it is now: a cursor keeps to the moment
/// it was declared. Amounts are text, so none passes through a number that
/// rounds. A person's private filters stay theirs (D-160), and an invitation
/// comes without the hash of its link.
async fn declare(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    db::query!(
        tx,
        "DECLARE company_records NO SCROLL CURSOR FOR
         SELECT 'company' AS list, row_to_json(x)::text AS record, NULL::text AS storage_key FROM (
             SELECT id, name, legal_name, tin, created_at, idle_minutes, fingerprint_emails, share_links, upload_links, sign_in_provider,
                    sign_in_organisation, project_word, project_words
             FROM companies WHERE id = app_company_id()) x
         UNION ALL SELECT 'roles', row_to_json(x)::text, NULL FROM (
             SELECT id, name, abilities, preset, created_at, updated_at FROM roles ORDER BY id) x
         UNION ALL SELECT 'people', row_to_json(x)::text, NULL FROM (
             SELECT m.user_id, u.name, u.email, m.role_id, m.created_at, m.deactivated_at, m.deactivated_by
             FROM memberships m JOIN users u ON u.id = m.user_id ORDER BY m.user_id) x
         UNION ALL SELECT 'invitations', row_to_json(x)::text, NULL FROM (
             SELECT id, email, name, role_id, invited_by, by_staff, sent_at, expires_at, accepted_at,
                    accepted_by, cancelled_at, created_at
             FROM invitations ORDER BY id) x
         UNION ALL SELECT 'folders', row_to_json(x)::text, NULL FROM (
             SELECT id, parent_id, name, restricted, confidential, marked_confidential, acl_folder_id,
                    created_by, created_at, updated_at
             FROM folders ORDER BY id) x
         UNION ALL SELECT 'folder_grants', row_to_json(x)::text, NULL FROM (
             SELECT id, folder_id, acl_folder_id, role_id, user_id, level, created_by, created_at, updated_at
             FROM folder_grants ORDER BY id) x
         UNION ALL SELECT 'document_types', row_to_json(x)::text, NULL FROM (
             SELECT t.id, t.preset_key, t.name, t.aliases, t.default_file_as, t.default_sensitivity,
                    t.issue_statuses, t.usually_on_paper, t.usually_expires, t.remind_days,
                    t.keep_years, t.keep_from, t.keep_source,
                    f.folder_id AS default_folder_id,
                    t.retired_at, t.created_by, t.created_at, t.updated_at
             FROM document_types t
             LEFT JOIN document_type_folders f ON f.company_id = t.company_id AND f.type_id = t.id
             ORDER BY t.id) x
         UNION ALL SELECT 'document_type_fields', row_to_json(x)::text, NULL FROM (
             SELECT id, type_id, preset_key, label, kind, options, position, retired_at, created_at, updated_at
             FROM document_type_fields ORDER BY type_id, position, id) x
         UNION ALL SELECT 'document_type_facts', row_to_json(x)::text, NULL FROM (
             SELECT id, type_id, name, kind, unit, several, created_at, updated_at
             FROM document_type_facts ORDER BY type_id, created_at, id) x
         UNION ALL SELECT 'document_type_steps', row_to_json(x)::text, NULL FROM (
             SELECT type_id, position, role_id, user_id FROM document_type_steps ORDER BY type_id, position) x
         UNION ALL SELECT 'sensitivity_folders', row_to_json(x)::text, NULL FROM (
             SELECT sensitivity, folder_id FROM sensitivity_folders ORDER BY sensitivity) x
         UNION ALL SELECT 'connections', row_to_json(x)::text, NULL FROM (
             SELECT id, user_id, name, scopes, key_end, created_at, expires_at, last_used_at, ended_at, ended_by
             FROM connections ORDER BY id) x
         UNION ALL SELECT 'outside_people', row_to_json(x)::text, NULL FROM (
             SELECT id, email, name, user_id, invited_by, sent_at, expires_at, accepted_at, ended_at, ended_by, created_at
             FROM outside_people ORDER BY id) x
         UNION ALL SELECT 'outside_folders', row_to_json(x)::text, NULL FROM (
             SELECT folder_id, person_id, downloads, opened_by, opened_at
             FROM outside_folders ORDER BY folder_id, person_id) x
         UNION ALL SELECT 'share_links', row_to_json(x)::text, NULL FROM (
             SELECT k.id, k.version_id, k.user_id, k.for_whom, k.may_download, k.password_hash IS NOT NULL AS has_password,
                    k.created_at, k.expires_at, k.ended_at, k.ended_by,
                    (SELECT count(*) FROM share_link_openings o WHERE o.company_id = k.company_id AND o.link_id = k.id) AS opened
             FROM share_links k ORDER BY k.id) x
         UNION ALL SELECT 'upload_links', row_to_json(x)::text, NULL FROM (
             SELECT id, user_id, for_whom, needed, most_files, most_bytes, created_at, expires_at, taken_at, ended_at, ended_by
             FROM upload_links ORDER BY id) x
         UNION ALL SELECT 'mail_addresses', row_to_json(x)::text, NULL FROM (
             SELECT id, made_by, created_at, ended_at FROM mail_addresses ORDER BY id) x
         UNION ALL SELECT 'mail_senders', row_to_json(x)::text, NULL FROM (
             SELECT id, email, user_id, created_by, created_at FROM mail_senders ORDER BY id) x
         UNION ALL SELECT 'mail_messages', row_to_json(x)::text, NULL FROM (
             SELECT id, from_email, proven, files, arrived_at, state, why, user_id, decided_by, decided_at
             FROM mail_messages ORDER BY id) x
         UNION ALL SELECT 'saved_filters', row_to_json(x)::text, NULL FROM (
             SELECT id, name, asked, owner_id, created_at, updated_at
             FROM saved_filters WHERE private_to IS NULL ORDER BY id) x
         UNION ALL SELECT 'contacts', row_to_json(x)::text, NULL FROM (
             SELECT id, name, kind, client, supplier, tin, address, email, phone, revision, import_batch,
                    created_by, created_at, updated_at, deleted_by, deleted_at, erased_at, merged_into
             FROM contacts ORDER BY id) x
         UNION ALL SELECT 'contact_people', row_to_json(x)::text, NULL FROM (
             SELECT id, contact_id, place, name, job, email, phone
             FROM contact_people ORDER BY contact_id, place, id) x
         UNION ALL SELECT 'projects', row_to_json(x)::text, NULL FROM (
             SELECT id, name, code, contact_id, status, starts_on, ends_on, revision, created_by,
                    created_at, updated_at, deleted_by, deleted_at, merged_into
             FROM projects ORDER BY id) x
         UNION ALL SELECT 'link_types', row_to_json(x)::text, NULL FROM (
             SELECT id, name, for_contacts, for_projects, retired_at, created_by, created_at, updated_at
             FROM link_types ORDER BY id) x
         UNION ALL SELECT 'documents', row_to_json(x)::text, NULL FROM (
             SELECT id, title, status, folder_id, document_type_id, document_date, reference,
                    amount::text AS amount, currency, expiry_date, event_date, review_date, type_details, sensitivity,
                    paper_original, paper_location, paper_keeper, versions_made, details_revision,
                    created_by, created_at, filed_by, filed_at, updated_at, trashed_at, trashed_by,
                    put_aside_at, put_aside_by, put_aside_for
             FROM documents ORDER BY id) x
         UNION ALL SELECT 'versions', (to_jsonb(x) - 'storage_key')::text, x.storage_key FROM (
             SELECT v.id, v.document_id, v.number, v.based_on, s.state, s.reason, s.unapproved, s.changed_at,
                    s.revision_label, s.issue_status, s.trashed_at, s.trashed_by, v.created_by,
                    v.created_at, o.filename, o.media_type, o.size_bytes, o.sha256, o.digitally_signed,
                    o.signature_state, o.unchecked, u.virus, v.channel, v.sent_from,
                    sp.scan_id, sp.pages AS scan_pages, sp.scan_sha256, o.storage_key
             FROM versions v
             JOIN version_states s ON s.company_id = v.company_id AND s.version_id = v.id
             JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
             LEFT JOIN unlockings u ON u.company_id = v.company_id AND u.version_id = v.id
             LEFT JOIN uploads pu ON pu.company_id = v.company_id AND pu.document_id = v.document_id
                 AND pu.for_document_id IS NULL AND v.number = 1
             LEFT JOIN scan_parts sp ON sp.company_id = pu.company_id AND sp.upload_id = pu.id
             ORDER BY v.document_id, v.number) x
         UNION ALL SELECT 'approvals', row_to_json(x)::text, NULL FROM (
             SELECT id, version_id, document_type_id, state, asked_by, asked_at, ended_by, ended_at
             FROM approvals ORDER BY version_id, asked_at, id) x
         UNION ALL SELECT 'approval_steps', row_to_json(x)::text, NULL FROM (
             SELECT approval_id, position, role_id, user_id, decided_by, decided_at
             FROM approval_steps ORDER BY approval_id, position) x
         UNION ALL SELECT 'fixity_checks', row_to_json(x)::text, NULL FROM (
             SELECT version_id, checked_at, outcome FROM fixity_checks ORDER BY version_id, checked_at) x
         UNION ALL SELECT 'line_items', row_to_json(x)::text, NULL FROM (
             SELECT f.version_id, l.line, c.position AS \"column\", f.lines #>> ARRAY['columns', (c.position - 1)::text] AS heading,
                    c.cell, f.decided_by AS confirmed_by, f.decided_at AS confirmed_at
             FROM version_findings f
             CROSS JOIN LATERAL jsonb_array_elements(f.lines -> 'rows') WITH ORDINALITY AS l (cells, line)
             CROSS JOIN LATERAL jsonb_array_elements_text(l.cells) WITH ORDINALITY AS c (cell, position)
             WHERE f.lines_state = 'confirmed' ORDER BY f.version_id, l.line, c.position) x
         UNION ALL SELECT 'facts', row_to_json(x)::text, NULL FROM (
             SELECT id, contact_id, project_id, name, kind, text_value, date_value, amount_value::text AS amount_value,
                    currency, number_value::text AS number_value, unit, valid_from, valid_to, beside_others,
                    recorded_by, recorded_at, held_until, closed_as, closed_by, replaced_by, emptied_at
             FROM facts ORDER BY id) x
         UNION ALL SELECT 'fact_sources', row_to_json(x)::text, NULL FROM (
             SELECT fact_id, version_id, page, added_by, added_at FROM fact_sources ORDER BY fact_id, version_id, page) x
         UNION ALL SELECT 'document_links', row_to_json(x)::text, NULL FROM (
             SELECT id, document_id, type_id, contact_id, project_id, created_by, created_at
             FROM document_links ORDER BY id) x
         UNION ALL SELECT 'checklists', row_to_json(x)::text, NULL FROM (
             SELECT c.id, c.name, c.is_for,
                    (SELECT coalesce(jsonb_agg(t.document_type_id ORDER BY t.document_type_id), '[]') FROM checklist_types t
                     WHERE t.company_id = c.company_id AND t.checklist_id = c.id) AS document_type_ids,
                    c.created_by, c.created_at
             FROM checklists c ORDER BY c.id) x
         UNION ALL SELECT 'record_checklists', row_to_json(x)::text, NULL FROM (
             SELECT checklist_id, contact_id, project_id FROM record_checklists
             ORDER BY coalesce(contact_id, project_id)) x
         UNION ALL SELECT 'document_requests', row_to_json(x)::text, NULL FROM (
             SELECT id, contact_id, project_id, document_type_id, needed, asked_of, asked_outside, asked_by, asked_at,
                    due_on, state, ended_at, ended_by, document_id
             FROM document_requests ORDER BY id) x
         UNION ALL SELECT 'comments', row_to_json(x)::text, NULL FROM (
             SELECT c.id, c.document_id, c.author_id, c.body,
                    (SELECT coalesce(jsonb_agg(m.user_id ORDER BY m.user_id), '[]') FROM comment_mentions m
                     WHERE m.company_id = c.company_id AND m.comment_id = c.id) AS mentions,
                    c.created_at, c.deleted_at, c.deleted_by
             FROM comments c ORDER BY c.document_id, c.created_at, c.id) x
         UNION ALL SELECT 'support_accesses', row_to_json(x)::text, NULL FROM (
             SELECT a.id, a.kind, a.staff_name, a.ticket, a.reason, a.hours, a.wants_downloads, a.asked_at, a.state,
                    a.decided_by, a.decided_at, a.second_name, a.ends_at, a.downloads,
                    (SELECT coalesce(jsonb_agg(f.folder_id ORDER BY f.folder_id), '[]') FROM support_access_folders f
                     WHERE f.company_id = a.company_id AND f.access_id = a.id) AS folders,
                    a.ended_by, a.ended_at
             FROM support_accesses a ORDER BY a.asked_at, a.id) x
         UNION ALL SELECT 'kept_longer', row_to_json(x)::text, NULL FROM (
             SELECT document_id, keep_until, reason, kept_by, kept_at FROM kept_longer ORDER BY document_id) x
         UNION ALL SELECT 'disposals', row_to_json(x)::text, NULL FROM (
             SELECT id, prepared_by, prepared_at, state, decided_by, decided_at, alone FROM disposals ORDER BY prepared_at, id) x
         UNION ALL SELECT 'disposal_items', row_to_json(x)::text, NULL FROM (
             SELECT disposal_id, document_id, folder_id, type_name, keep_years, keep_from, keep_source, counted_from, kept_until, versions
             FROM disposal_items ORDER BY disposal_id, document_id) x
         UNION ALL SELECT 'holds', row_to_json(x)::text, NULL FROM (
             SELECT id, name, reason, placed_by, placed_at, released_by, released_at, release_reason FROM holds ORDER BY placed_at, id) x
         UNION ALL SELECT 'hold_items', row_to_json(x)::text, NULL FROM (
             SELECT hold_id, document_id, folder_id, contact_id, project_id, added_by, added_at FROM hold_items ORDER BY added_at, id) x
         UNION ALL SELECT 'held_documents', row_to_json(x)::text, NULL FROM (
             SELECT hold_id, document_id, since FROM held_documents ORDER BY hold_id, document_id) x
         UNION ALL SELECT 'document_relations', row_to_json(x)::text, NULL FROM (
             SELECT id, kind, from_id, to_id, created_by, created_at FROM document_relations ORDER BY id) x
         UNION ALL SELECT 'activity', row_to_json(x)::text, NULL FROM (
             SELECT c.position, l.id, l.occurred_at, l.actor_id, l.action, l.subject_type, l.subject_id,
                    l.version, host(l.ip) AS ip, l.device, l.bucket, p.payload, p.redacted_at,
                    encode(p.secret, 'hex') AS secret, c.document_id, c.payload_hash, c.previous,
                    c.document_previous, c.from_before, c.chained_at, c.hash
             FROM activity_chain c
             JOIN activity_log l ON l.company_id = c.company_id AND l.id = c.entry_id
             LEFT JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
             ORDER BY c.position) x"
    )
    .statement()
    .await?;
    Ok(())
}

#[derive(db::FromRow)]
struct Record {
    list: String,
    record: String,
    storage_key: Option<String>,
}

/// A Version's Original file, still to be fetched.
struct Original {
    version: Ulid,
    /// Where it goes, from the top of the export.
    path: String,
    key: String,
    sha256: String,
    size: i64,
}

/// One file of the export.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Written {
    pub path: String,
    pub size: i64,
    pub sha256: String,
}

/// An Original file that is not in the export as it should be.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub version_id: Ulid,
    pub path: String,
    pub problem: &'static str,
}

/// What an export holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exported {
    pub documents: i64,
    pub files: usize,
    /// Versions deleted for good while it was made.
    pub deleted: Vec<Ulid>,
    pub problems: Vec<Problem>,
}

/// Why an export was not started, for whoever ran it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NoReason,
    NotAnAdmin,
    FolderInUse,
}

impl Refusal {
    #[must_use]
    pub const fn sentence(self) -> &'static str {
        match self {
            Self::NoReason => "Say why, in one line of at most 300 characters.",
            Self::NotAnAdmin => "No active admin of the company has that email address.",
            Self::FolderInUse => "Give a folder that is empty or not there yet.",
        }
    }
}

/// The reason typed for something we do at a company's request, if it is one
/// line that is not too long.
#[must_use]
pub fn why(typed: &str) -> Option<&str> {
    let reason = typed.trim();
    let fits = !reason.is_empty()
        && reason.chars().count() <= REASON_LENGTH
        && !reason.chars().any(char::is_control);
    fits.then_some(reason)
}

/// The active admin of the company with the email address `typed`, who may
/// ask us for such a thing.
///
/// # Errors
///
/// Returns the database's error.
pub async fn admin_with(tx: &mut Transaction<'_>, typed: &str) -> laravel::Result<Option<i64>> {
    let email = typed.trim().to_lowercase();
    db::query!(
        tx,
        "SELECT u.id FROM memberships m
         JOIN users u ON u.id = m.user_id
         JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
         WHERE u.email = {email} AND m.deactivated_at IS NULL AND 'admin' = ANY(r.abilities)"
    )
    .scalar()
    .await
}

/// An export whose lists are written and whose files are still to come.
pub struct Begun {
    company: Ulid,
    folder: PathBuf,
    made_at: Timestamp,
    asked_by: i64,
    reason: String,
    lists: Lists,
    originals: Vec<Original>,
}

/// Export every record of `company` into `folder`, asked for by the admin
/// with the email address `asked_by`.
///
/// # Errors
///
/// Returns the database's, the storage's or the disk's error. What was
/// written until then stays, without its manifest.
pub async fn run(
    company: Ulid,
    storage: &Storage,
    folder: &Path,
    asked_by: &str,
    reason: &str,
) -> laravel::Result<Result<Exported, Refusal>> {
    // Asked before anything is logged: without its keys nothing can be read.
    storage.originals()?;
    match begin(company, folder, asked_by, reason).await? {
        Ok(begun) => Ok(Ok(finish(begun, storage).await?)),
        Err(refusal) => Ok(Err(refusal)),
    }
}

/// Log the export and write its lists.
///
/// # Errors
///
/// Returns the database's or the disk's error.
pub async fn begin(
    company: Ulid,
    folder: &Path,
    asked_by: &str,
    reason: &str,
) -> laravel::Result<Result<Begun, Refusal>> {
    let Some(reason) = why(reason) else {
        return Ok(Err(Refusal::NoReason));
    };
    if !make_folder(folder)? {
        return Ok(Err(Refusal::FolderInUse));
    }
    let admin = tenancy::within(company, async |tx| {
        let admin = admin_with(tx, asked_by).await?;
        if let Some(asked_by) = admin {
            let event = Event::CompanyExported { asked_by, reason };
            activity::record(tx, company, None, &event).await?;
        }
        Ok(admin)
    })
    .await?;
    let Some(asked_by) = admin else {
        return Ok(Err(Refusal::NotAnAdmin));
    };
    security::record(security::Event::CompanyExported { company }).await?;

    let made_at = laravel::now().timestamp();
    let (lists, originals) = write_lists(company, folder).await?;
    Ok(Ok(Begun {
        company,
        folder: folder.to_owned(),
        made_at,
        asked_by,
        reason: reason.to_owned(),
        lists,
        originals,
    }))
}

/// Export every record of `company` into the ZIP file `out`, asked for by the
/// admin `asked_by`, who logged it (W9.6, D-212). The lists are written on
/// this server's disk first, in a folder only the app can read, and go with
/// it; no file of the company ever is.
///
/// # Errors
///
/// Returns the database's, the storage's or the disk's error.
pub async fn into_zip(
    company: Ulid,
    asked_by: i64,
    storage: &Storage,
    out: &mut Writing,
) -> laravel::Result<Exported> {
    storage.originals_to_read()?;
    let room = tempfile::Builder::new().prefix("export-").tempdir()?;
    let folder = room.path().to_owned();
    let made_at = laravel::now().timestamp();
    let (lists, originals) = write_lists(company, &folder).await?;
    let begun = Begun {
        company,
        folder: folder.clone(),
        made_at,
        asked_by,
        reason: "Made in Recordant by this admin of the company.".to_owned(),
        lists,
        originals,
    };
    let mut zip = Zip::new(made_at)?;
    let mut buffer = vec![0; 1 << 16];
    for Written { path, .. } in &begun.lists.written {
        zip.start(path, true)?;
        let mut list = File::open(folder.join(path))?;
        loop {
            let read = list.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            zip.write(&buffer[..read])?;
            send_full(&mut zip, out).await?;
        }
        zip.end()?;
    }
    let mut place = Place::Zip { zip, out };
    let exported = finish_in(begun, storage, &mut place).await?;
    if let Place::Zip { mut zip, out } = place {
        zip.finish()?;
        send_full(&mut zip, out).await?;
        out.part(zip.take()).await?;
    }
    Ok(exported)
}

/// Send what is written once it makes a whole part.
async fn send_full(zip: &mut Zip, out: &mut Writing) -> laravel::Result<()> {
    if zip.waiting() >= out.next_part() {
        out.part(zip.take()).await?;
    }
    Ok(())
}

/// Fetch every file, then say what the export holds.
///
/// # Errors
///
/// As [`run`].
pub async fn finish(begun: Begun, storage: &Storage) -> laravel::Result<Exported> {
    let mut place = Place::Folder {
        root: begun.folder.clone(),
        file: None,
    };
    finish_in(begun, storage, &mut place).await
}

async fn finish_in(
    begun: Begun,
    storage: &Storage,
    place: &mut Place<'_>,
) -> laravel::Result<Exported> {
    let Begun {
        company,
        folder: _,
        made_at,
        asked_by,
        reason,
        lists,
        originals,
    } = begun;
    let mut written = lists.written;
    let (mut files, mut deleted, mut problems) = (0, Vec::new(), Vec::new());
    for original in originals {
        // Apart from this one, which would be too large for a thread's stack.
        match Box::pin(fetch(company, storage, place, &original)).await? {
            Fetched::Whole(file) => {
                files += 1;
                written.push(file);
            }
            Fetched::Different(file) => {
                problems.push(Problem {
                    version_id: original.version,
                    path: original.path,
                    problem: "It is not the file that was accepted: its size or SHA-256 differs.",
                });
                written.push(file);
            }
            Fetched::Missing => problems.push(Problem {
                version_id: original.version,
                path: original.path,
                problem: "It is not in storage.",
            }),
            Fetched::Deleted => deleted.push(original.version),
        }
    }

    written.push(place.whole("README.txt", README.as_bytes()).await?);
    let manifest = json!({
        "format": "recordant-export-1",
        "company": { "id": company, "name": lists.name },
        "made_at": in_manila(made_at)?,
        "time_zone": "Asia/Manila",
        "asked_by": asked_by,
        "reason": reason,
        "complete": problems.is_empty(),
        "lists": lists.counts,
        "files": written,
        "deleted_meanwhile": deleted,
        "problems": problems,
    });
    let manifest = serde_json::to_string_pretty(&manifest)? + "\n";
    written.push(place.whole("manifest.json", manifest.as_bytes()).await?);
    let mut sums = String::new();
    for Written { path, sha256, .. } in &written {
        sums += &format!("{sha256}  {path}\n");
    }
    place.whole("SHA256SUMS", sums.as_bytes()).await?;
    Ok(Exported {
        documents: lists.documents,
        files,
        deleted,
        problems,
    })
}

struct Lists {
    name: String,
    documents: i64,
    counts: Map<String, Value>,
    written: Vec<Written>,
}

/// Every list, as the company is at one moment, with the files to fetch.
async fn write_lists(company: Ulid, folder: &Path) -> laravel::Result<(Lists, Vec<Original>)> {
    let mut sheets = Vec::new();
    for (list, columns) in LISTS {
        sheets.push(ListSheets::create(folder, list, columns)?);
    }
    let mut originals = Vec::new();
    let mut name = String::new();
    tenancy::within(company, async |tx| {
        // Times are written with Manila's offset (W1.12).
        let zone: Option<String> = db::query!(tx, "SELECT current_setting('TimeZone')")
            .scalar()
            .await?;
        set_zone(tx, "Asia/Manila").await?;
        declare(tx).await?;
        loop {
            let records = db::query!(tx, "FETCH 1000 FROM company_records")
                .select_as::<Record>()
                .await?;
            let last = records.len() < BATCH;
            for Record {
                list,
                mut record,
                storage_key,
            } in records
            {
                let mut fields: Map<String, Value> = serde_json::from_str(&record)?;
                if let Some(key) = storage_key {
                    let original = original(&fields, key)?;
                    fields.insert("file".to_owned(), json!(original.path));
                    record = serde_json::to_string(&fields)?;
                    originals.push(original);
                }
                if list == "company" {
                    name = text(&fields["name"]);
                }
                let sheet = sheets
                    .iter_mut()
                    .find(|sheet| sheet.list == list)
                    .ok_or_else(|| laravel::Error::msg(format!("no list is called {list}")))?;
                sheet.add(&record, &fields)?;
            }
            if last {
                break;
            }
        }
        db::query!(tx, "CLOSE company_records").statement().await?;
        set_zone(tx, zone.as_deref().unwrap_or("UTC")).await
    })
    .await?;

    let mut lists = Lists {
        name,
        documents: 0,
        counts: Map::new(),
        written: Vec::new(),
    };
    for sheet in sheets {
        if sheet.list == "documents" {
            lists.documents = sheet.rows;
        }
        lists
            .counts
            .insert(sheet.list.to_owned(), json!(sheet.rows));
        lists.written.push(sheet.csv.done()?);
        lists.written.push(sheet.lines.done()?);
    }
    Ok((lists, originals))
}

async fn set_zone(tx: &mut Transaction<'_>, zone: &str) -> laravel::Result<()> {
    db::query!(tx, "SELECT set_config('TimeZone', {zone}, true)")
        .select()
        .await?;
    Ok(())
}

/// The Original file a row of `versions` is about.
fn original(fields: &Map<String, Value>, key: String) -> laravel::Result<Original> {
    let field = |name: &str| text(&fields[name]);
    let version = field("id")
        .parse()
        .map_err(|_| laravel::Error::msg("a Version's id is no ULID"))?;
    Ok(Original {
        version,
        path: format!(
            "files/{}/v{} - {}",
            field("document_id"),
            field("number"),
            safe_name(&field("filename"))
        ),
        key,
        sha256: field("sha256"),
        size: fields["size_bytes"].as_i64().unwrap_or_default(),
    })
}

/// `name` as every common system can store it: without what Windows refuses
/// or a path would read, and short enough, its ending kept.
#[must_use]
pub fn safe_name(name: &str) -> String {
    let kept: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let kept = kept.trim().trim_end_matches(['.', ' ']);
    let (stem, ending) = match kept.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() && ending.len() <= 10 => {
            (stem, format!(".{ending}"))
        }
        _ => (kept, String::new()),
    };
    let mut short = String::new();
    for c in stem.chars() {
        if short.len() + c.len_utf8() > 180 {
            break;
        }
        short.push(c);
    }
    if short.is_empty() && ending.is_empty() {
        return "file".to_owned();
    }
    short + &ending
}

enum Fetched {
    Whole(Written),
    Different(Written),
    Missing,
    /// Its Version was deleted for good since the lists were read.
    Deleted,
}

async fn fetch(
    company: Ulid,
    storage: &Storage,
    place: &mut Place<'_>,
    original: &Original,
) -> laravel::Result<Fetched> {
    let Some(mut body) = storage.original(&original.key).await? else {
        let version = original.version;
        let there: Option<bool> = tenancy::within(company, async |tx| {
            db::query!(
                tx,
                "SELECT EXISTS (SELECT 1 FROM versions WHERE id = {version})"
            )
            .scalar()
            .await
        })
        .await?;
        return Ok(if there == Some(true) {
            Fetched::Missing
        } else {
            Fetched::Deleted
        });
    };
    place.start(&original.path)?;
    let (mut hash, mut size) = (Sha256::new(), 0);
    while let Some(bytes) = body.next().await {
        let bytes = bytes.map_err(crate::storage::s3_error)?;
        place.write(&bytes).await?;
        hash.update(&bytes);
        size += i64::try_from(bytes.len())?;
    }
    place.end().await?;
    let written = Written {
        path: original.path.clone(),
        size,
        sha256: hex::encode(hash.finalize()),
    };
    Ok(
        if written.sha256 == original.sha256 && written.size == original.size {
            Fetched::Whole(written)
        } else {
            Fetched::Different(written)
        },
    )
}

/// Where an export goes: a folder, or a ZIP file in storage.
enum Place<'a> {
    Folder {
        root: PathBuf,
        file: Option<BufWriter<File>>,
    },
    Zip {
        zip: Zip,
        out: &'a mut Writing,
    },
}

impl Place<'_> {
    fn start(&mut self, path: &str) -> laravel::Result<()> {
        match self {
            Self::Folder { root, file } => {
                *file = Some(BufWriter::new(private_file(root, path)?));
                Ok(())
            }
            // What people upload is packed already, but for plain text.
            Self::Zip { zip, .. } => zip.start(path, !path.starts_with("files/")),
        }
    }

    async fn write(&mut self, bytes: &[u8]) -> laravel::Result<()> {
        match self {
            Self::Folder { file, .. } => {
                let file = file
                    .as_mut()
                    .ok_or_else(|| laravel::Error::msg("no file is open"))?;
                Ok(file.write_all(bytes)?)
            }
            Self::Zip { zip, out } => {
                zip.write(bytes)?;
                send_full(zip, out).await
            }
        }
    }

    async fn end(&mut self) -> laravel::Result<()> {
        match self {
            Self::Folder { file, .. } => match file.take() {
                Some(file) => on_disk(file),
                None => Ok(()),
            },
            Self::Zip { zip, out } => {
                zip.end()?;
                send_full(zip, out).await
            }
        }
    }

    async fn whole(&mut self, path: &str, bytes: &[u8]) -> laravel::Result<Written> {
        self.start(path)?;
        self.write(bytes).await?;
        self.end().await?;
        Ok(Written {
            path: path.to_owned(),
            size: i64::try_from(bytes.len())?,
            sha256: hex::encode(Sha256::digest(bytes)),
        })
    }
}

/// A new file at `path` in `folder` that only its owner can read.
fn private_file(folder: &Path, path: &str) -> laravel::Result<File> {
    let full: PathBuf = folder.join(path);
    if let Some(parent) = full.parent() {
        private_folders().create(parent)?;
    }
    Ok(OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(full)?)
}

/// Written to the disk itself, and not only on its way there.
fn on_disk(file: BufWriter<File>) -> laravel::Result<()> {
    let file = file.into_inner().map_err(|e| e.into_error())?;
    Ok(file.sync_all()?)
}

/// One list as CSV and as JSON lines.
struct ListSheets {
    list: &'static str,
    columns: &'static [&'static str],
    rows: i64,
    csv: Sheet,
    lines: Sheet,
}

impl ListSheets {
    fn create(
        folder: &Path,
        list: &'static str,
        columns: &'static [&'static str],
    ) -> laravel::Result<Self> {
        let mut sheet = Sheet::create(folder, &format!("lists/{list}.csv"))?;
        sheet.write(csv::MARK.as_bytes())?;
        sheet.write(csv::line(columns.iter().map(|&column| column.to_owned())).as_bytes())?;
        Ok(Self {
            list,
            columns,
            rows: 0,
            csv: sheet,
            lines: Sheet::create(folder, &format!("lists/{list}.jsonl"))?,
        })
    }

    fn add(&mut self, record: &str, fields: &Map<String, Value>) -> laravel::Result<()> {
        let expected: BTreeSet<_> = self.columns.iter().copied().collect();
        if fields.keys().map(String::as_str).collect::<BTreeSet<_>>() != expected {
            return Err(laravel::Error::msg(format!(
                "the columns of {} are not those of its heading",
                self.list
            )));
        }
        self.rows += 1;
        self.lines.write(record.as_bytes())?;
        self.lines.write(b"\n")?;
        let cells = self.columns.iter().map(|&column| text(&fields[column]));
        self.csv.write(csv::line(cells).as_bytes())
    }
}

/// A value as a cell shows it: a list or a group of values as JSON.
fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// A file of the export, hashed as it is written.
struct Sheet {
    path: String,
    out: BufWriter<File>,
    hash: Sha256,
    size: i64,
}

impl Sheet {
    fn create(folder: &Path, path: &str) -> laravel::Result<Self> {
        Ok(Self {
            path: path.to_owned(),
            out: BufWriter::new(private_file(folder, path)?),
            hash: Sha256::new(),
            size: 0,
        })
    }

    fn write(&mut self, bytes: &[u8]) -> laravel::Result<()> {
        self.out.write_all(bytes)?;
        self.hash.update(bytes);
        self.size += i64::try_from(bytes.len()).unwrap_or(i64::MAX);
        Ok(())
    }

    fn done(self) -> laravel::Result<Written> {
        on_disk(self.out)?;
        Ok(Written {
            path: self.path,
            size: self.size,
            sha256: hex::encode(self.hash.finalize()),
        })
    }
}

/// Folders only their owner can open.
fn private_folders() -> DirBuilder {
    let mut folders = DirBuilder::new();
    folders.recursive(true).mode(0o700);
    folders
}

/// Make `folder`, or give false when there is something in it already.
fn make_folder(folder: &Path) -> laravel::Result<bool> {
    private_folders().create(folder)?;
    Ok(std::fs::read_dir(folder)?.next().is_none())
}

/// "2026-12-22T15:04:05+08:00" (W1.12).
fn in_manila(moment: Timestamp) -> laravel::Result<String> {
    let moment = moment
        .in_tz("Asia/Manila")
        .map_err(|e| laravel::Error::msg(e.to_string()))?;
    Ok(moment.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string())
}

const README: &str = include_str!("export/README.txt");

#[cfg(test)]
mod tests {
    use super::*;

    /// A disk that is full may say so only when the last of a file is written.
    #[tokio::test]
    async fn a_full_disk_ends_the_export() {
        let full = || {
            let file = OpenOptions::new().write(true).open("/dev/full");
            let mut file = BufWriter::new(file.expect("a full disk"));
            file.write_all(b"the last of a list").expect("it waits");
            file
        };
        assert!(on_disk(full()).is_err());
        let mut place = Place::Folder {
            root: PathBuf::new(),
            file: Some(full()),
        };
        assert!(place.end().await.is_err());
        assert!(place.end().await.is_ok(), "no file is open");
    }
}
