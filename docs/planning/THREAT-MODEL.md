# Threat model: Stages 1 and 2, and what was built early of Stages 5 to 9

Who could attack Recordant, what stops them, and what proves it (Q6, D-177). Written on 2026-12-22 by reading the code that is on `main`. It is read again, and changed, when a stage starts: a new way in, a new kind of data or a new server gets its lines here before it is built.

There is no production yet (AWS Singapore is chosen, but no account is opened yet: CT-08, D-187), so section 4 lists what hosting must add. This file is public: a weakness nobody has fixed yet goes to the project owner, never in here. Every test named here must exist (`scripts/check-criteria.py`).

## 1. What we protect

| What | Why someone wants it |
|---|---|
| Companies' Documents, their details and their Versions | Contracts, permits and personal data of our clients and their clients |
| The wall between companies | Many share one database; two may be opponents in the same case |
| Who may open what inside a company | A Confidential folder hides even that it exists |
| The Activity log | Evidence: whoever did wrong wants it changed or gone |
| Accounts, second steps, sessions, links in emails | The way to all of the above |
| Keys: `APP_KEY`, database, storage, mail | They skip every check in the app |

## 2. Who could attack, and where

| Who | Has | Comes in through |
|---|---|---|
| A stranger | Nothing | The sign-in and password pages, invitation links, an address someone forwarded |
| Another website | A signed-in person's browser | Forms and scripts that send requests as them |
| A member | An account, a role, some Folders | Every page and address, typed by hand with ids of what they may not open |
| Someone who left | An old session, link or tab | The same |
| A company admin | Everything the company may do | Rights: letting themselves or others in where nobody notices |
| Someone in another company | An account there, perhaps in both | Ids, names and addresses of the other company |
| A file | Whatever its maker put in it | The scan worker, and whoever downloads it |
| Our own staff | The console, and the servers for some | The console, commands, the database |

The lines nothing crosses unchecked: browser to app; app to database, as `recordant_app` with row-level security forced; scan worker to database, as `recordant_worker`, with fewer rights and the same security (D-189); browser to quarantine storage, with signed addresses; quarantine to the originals bucket, by the scan worker alone; app to mail provider.

## 3. What could go wrong, and what stops it

### Getting in

| Threat | What stops it | Proof |
|---|---|---|
| Guessing a password or a code | Ten failures lock the address everywhere for 15 minutes; one IP address gets 100 an hour; codes count too, and each works once; new passwords are long and not in known breaches | `ten_failures_lock_the_address_for_15_minutes_from_everywhere`, `wrong_recovery_codes_are_slowed_and_count_toward_the_lock`, `a_new_password_must_be_long_uncommon_and_unbreached` |
| A stolen password | A second step for everyone, or no company page; dangerous actions ask for the password again | `tests/auth.rs`, `tests/passkey_sign_in.rs`, `tests/reentry.rs` |
| Getting in with a Google or Microsoft account that only looks like someone's | Only an address counts of which the provider knows who has it now, and only the first time; after that its own id of the account. A second account for the same person is refused, a first one is told by email, and the second step follows as always | `an_account_that_is_nobodys_here_signs_nobody_in`, `the_account_takes_the_place_of_the_password_alone`, `nothing_is_kept_before_the_second_step` |
| Getting round a company's own sign-in with a password, or an account of elsewhere | What a session signed in with is asked at every click, by the company guard itself; so whoever loses the company's account loses Recordant | `no_other_session_works_in_the_company`, `it_holds_for_those_already_signed_in` |
| Finding out who has an account | Sign-in and reset answer the same for every address, and sign-in takes as long | `an_unknown_address_locks_and_reads_the_same`, `known_and_unknown_addresses_get_the_same_answer` |
| Making up one's IP address, to dodge the limits or lock everyone out | Only the load balancer's own addresses may say whose request it is (`TRUSTED_PROXIES`); "anyone" is refused as a value | `only_the_balancer_says_who_is_asking`, `only_addresses_and_networks_can_be_trusted` |
| A stolen or old link | Reset links work once, for 60 minutes; invitation links once, for 7 days, and only their hash is stored; a used, re-sent or cancelled one is dead | `a_reset_link_works_once`, `a_reset_link_expires_after_60_minutes`, `a_link_works_for_seven_days`, `resending_ends_the_old_link_and_restarts_the_days`, `cancelling_ends_the_link` |
| An old session | A new one at every sign-in; it ends after 60 idle minutes (less where the company says so) and after 12 hours; a reset, a deactivation or a suspension ends it at once | `a_busy_session_ends_12_hours_after_sign_in`, `a_reset_signs_out_every_session`, `someone_deactivated_is_out_everywhere_at_once`, `a_suspension_ends_access_on_the_next_request` |
| Reading secrets out of the database | Passwords and recovery codes are hashed; authenticator secrets are encrypted, also while someone sets one up | `only_a_keyed_hash_of_each_code_is_stored`, `secrets_are_stored_encrypted`, `first_sign_in_enrols_an_authenticator` |
| Reading the password of a file someone unlocks | It is used once and kept nowhere. Until the worker tried it, it waits encrypted with a key that is in no database, bound to that one file; the web app may write it there and not read it | `the_password_is_nowhere`, `a_waiting_password_opens_nowhere_else`, `what_a_lost_job_left_is_finished_at_night` |
| An admin reading the names of closed Folders in someone else’s import | An import and its report are there for whoever started it alone, a 404 for every other admin, and the Activity log says how many files, never their paths | `only_whoever_started_an_import_sees_it`, `each_file_is_filed_where_and_as_the_list_says` |

### Through someone else's browser

| Threat | What stops it | Proof |
|---|---|---|
| Another site makes requests as the person | Every route that changes something refuses them; the session's cookie is `SameSite=Lax` | `no_route_that_changes_something_answers_another_site`, `the_session_cookie_is_ours_alone` |
| Script put in a name, a title or a file name | React and the mail templates write text as text; the content policy runs only our own scripts | `each_script_of_a_page_carries_the_number`, `every_answer_has_them` |
| Our page shown inside another | No page may be framed | `every_answer_has_them` |
| The next person at the computer | Pages are never stored on it; an idle session ends | `every_answer_has_them` |
| The next person at the phone (W15.5) | The one page it keeps names nobody; scans that were not sent are shown to their own person alone. Someone who opens the phone's own storage finds those scans, as they find its photos | `the_page_is_the_same_for_a_guest_and_for_someone_signed_in`, `tests/browser/scan-flow.cjs` |
| A formula in the exported Activity log or in a company's export, run by a spreadsheet | No cell starts as one | `no_cell_is_a_formula`, `every_list_is_exact_and_holds_nothing_of_another_company` |
| A tab left on another company | It is refused, and reloads into the current one | `a_tab_still_on_the_old_company_is_refused_and_reloads_into_the_current_one` |

### Between companies

| Threat | What stops it | Proof |
|---|---|---|
| Another company's id in an address or a form | Every company query runs inside the guard; the database refuses what the code forgets; the answer is a 404 | `company_a_never_reaches_company_b`, `every_route_is_in_the_sweep`, `company_tables_have_forced_row_level_security` |
| A query that skips the guard | Without a company, the database gives no rows; the app's login has no special powers | `tests/tenancy.rs`, `the_app_role_is_an_acceptable_login`, `table_rights_are_exactly_as_designed` |
| A job for the wrong company | A job carries its company and works inside the guard | `a_scan_job_for_the_wrong_company_touches_nothing` |
| An admin of one company weakens or ends someone's access to another, or a company that leaves takes it along (D-261) | Someone belongs to a company as one of its people or through its client portal, and also while it is suspended. An admin resets nobody's second step who belongs to another company too, deactivating leaves the sessions of whoever can still open one, and an account ends with the only company it belonged to | `a_client_portal_and_a_suspended_company_count_as_another`, `another_companys_client_portal_stays_open`, `clients_go_with_their_only_company_and_with_no_other` |

### Inside a company

| Threat | What stops it | Proof |
|---|---|---|
| Doing what a role or a level does not allow | The ability and the Folder's level are checked on every route, in the database's own words | `a_role_without_the_ability_reaches_nothing`, `each_level_reaches_what_it_allows_and_no_more`, `tests/folder_model.rs` |
| Learning that something hidden exists | Counts, lists, names, the log and error answers leave it out | `tests/no_hints.rs`, `a_confidential_folder_leaves_no_trace_for_an_admin_outside_it` |
| Learning from a Fact, or from a value that is in the way of one, what a closed Document says | A Fact is shown only with a source the person can open, and only those are named; a value they cannot open is never told of, and theirs is recorded beside it | `a_fact_is_known_to_whoever_can_open_a_source_and_to_nobody_else` |
| Finding out by searching what a closed Document says, or that it is there | The Folders a person can open are in the search itself, so the results, the total and the counts never hold more; a word that is only in something closed gives the same page as a word that is nowhere. The functions that look words up do so inside one company | `what_is_closed_looks_like_what_is_nowhere`, `words_are_looked_up_in_one_company` |
| Finding out by how fast Search answers that closed Documents hold a word | Answers leave only at whole quarters of a second | `a_closed_word_gives_the_page_of_a_word_that_is_nowhere`, `an_answer_leaves_at_whole_steps` |
| What someone searched for is read later, by us or a colleague | It is sent as a form and answered at once: in no address, log, table or session. We keep counts alone, and the app refuses a database whose own log would hold the words | `what_was_typed_is_kept_nowhere`, `what_was_typed_is_in_no_table_and_no_log`, `a_database_that_keeps_what_people_type_is_named` |
| A question about a Contact or what its Facts say reaches someone else’s model, or the numbers made of them tell more than the reader may know (W14.18) | The model is on our own server in a container without network, which logs nothing. The numbers are the company’s own, in no answer, log or export, and only those of Facts the reader can open are compared | `it_reaches_nothing`, `what_facts_mean_is_the_companys_own`, `closed_ones_take_no_place`, `what_it_means_goes_with_what_it_says` |
| AI is given what the person who asks may not open, or what the company never agreed to send (W14.1) | The database gives the text of pages only for a request that is written down in the same transaction, and refuses that for a company that is off, a Version the person cannot open, and anything in a Confidential folder. Each request is in the Activity log. The key is on the processing server alone | `what_someone_cannot_open_is_never_sent`, `while_it_is_off_nothing_reaches_the_api`, `the_database_gives_no_page_without_a_request` |
| A Document tells AI what to do (W14.1) | Its text goes as data in a message of its own, never beside our instructions; the model has no tools and changes nothing; what comes back is checked against the page and confirmed by a person | `what_no_page_says_is_thrown_away`, `what_no_page_says_is_never_proposed`, `orders_in_a_document_stay_text` |
| A Fact AI proposes tells someone of a value in a Folder they cannot open (W14.15) | What a proposal would change is worked out for whoever looks, from the Facts they can read, and is kept nowhere; recording it goes the ordinary way, where a value they cannot open is never told of either (D-222) | `what_it_changes_is_worked_out_from_what_the_person_can_read` |
| Someone, or a mistake of ours, runs up the bill for AI (W14.1) | What a request may cost is taken from the company's month before it goes out; at the limit nothing does | `at_the_limit_it_stops_and_the_admins_are_told`, `what_is_under_way_counts_in_full` |
| An admin opens a Confidential folder unnoticed | They must add themselves, or give someone a role that opens it; the people who manage it are told by email | `tests/confidential_pages.rs`, `tests/confidential_notices.rs` |
| Giving oneself more rights | Nobody changes their own role; role changes need the password again and are logged | `tests/roles.rs`, `tests/roles_page.rs` |
| Hiding what was done | Entries are written with the change or the change fails; the app can neither alter nor delete them; each is chained to the one before | `tests/hash_chain.rs`, `only_one_function_adds_to_each_log`, `the_app_deletes_and_blanks_nothing_directly` |
| Someone with full access to the database rewrites a whole log, or cuts off its end | Every night each log is compared with fingerprints kept in storage that locks them for 10 years, and we are told | `a_rewritten_log_shows_against_its_digest`, `nobody_removes_or_changes_a_digest` |
| We make a fingerprint of a changed log and give it an earlier day | An authority that is not us puts a time-stamp on each, and the client's admins get one by email every week | `each_digest_has_a_time_stamp`, `admins_get_the_fingerprint_once_a_week` |
| The same person changes our Security log, or the database is lost with it | Each row is copied outside within a minute, with a key that only adds; it is deleted here only after that | `every_row_is_copied_within_a_minute`, `the_web_apps_keys_start_uploads_read_checked_files_and_nothing_else`, `a_row_without_its_copy_stays` |
| A restore from backup brings back what someone asked us to erase | Each permanent delete is kept outside the database, which refuses one that is not, and is done again before anyone signs in | `what_was_erased_after_the_backup_is_erased_again`, `nothing_goes_without_its_entry` |
| Someone deletes what a court case needs, an admin among them (W11.2) | What is on legal hold is deleted by no login of the database, whatever was filed or linked there later included, and storage refuses to delete its files for every key but the worker’s that lifts the hold. Releasing it takes an admin, the password again and a reason, and is in the log | `nobody_deletes_what_is_on_hold`, `a_hold_reaches_what_is_there_and_what_comes`, `a_held_file_cannot_be_deleted_in_storage` |
| What has to be kept by law is deleted too early, or a period we made up is taken for the law (W11.1) | Nothing is deleted by itself; an admin who deletes before the time is told until when it is to be kept; we ship no period, and a company’s own rule names what requires it. Changes to a rule are in the log | `trash_says_what_goes_before_its_time`, `an_admin_says_how_long_a_type_is_kept` |
| One admin destroys records alone, or a certificate says a second person looked when nobody did (W11.3) | Whoever prepares a disposal approves it only when no other admin could, and the certificate says so; the database refuses the rest. What is on hold, kept longer or in time again stays. Each Document has its entry in the log and in the ledger, and an admin who may not know of one of them learns of no disposal | `an_admin_alone_is_said_to_be_alone`, `the_database_keeps_a_disposal_in_order`, `what_may_not_go_any_more_stays`, `who_may_not_know_of_all_is_told_of_none` |
| What our staff publish in an industry pack changes what a company has, or a page of a pack tells of closed Folders or Documents (W13.1) | A published version never changes, by the database too. Nothing of a pack is added before an admin ticks it, a retention period is never ticked for them, and an update adds only. A part in a Folder the admin does not manage says that and no more; switching off says how many types stayed, never why | `an_update_leaves_what_the_company_changed_as_it_is`, `the_page_says_what_a_pack_adds_and_what_it_leaves_out`, `the_database_keeps_a_published_version_as_it_is` |
| A key of other software is stolen, or does more than its owner thought (W15.1) | A key is shown once and only its hash is kept; it does what was ticked and never what an admin alone does, opens what its maker opens at that moment, lasts a year at most and is ended at once by its maker or any admin. The Activity log names it with everything it changed or downloaded, the page says when it was last used, and it may ask 120 times a minute | `a_key_does_what_its_scopes_say`, `a_key_sees_no_more_than_whoever_made_it`, `a_key_stops_when_its_maker_may_not`, `the_log_says_what_was_done_through_it`, `a_key_asks_so_often_a_minute` |
| Someone who may no longer work here still does through software they connected (W15.1) | Every request asks their role again; deactivating them ends their connections for good, and so does ending the company's work with us | `a_deactivated_person_has_none_left`, `a_key_stops_when_its_maker_may_not` |
| A client has our server ask an address inside our own network, or uses it to look around there (W15.2) | An address is https on the usual port and of the internet; the name is looked up by code of ours that leaves out every other address, each time it is used; no redirect is followed; and of the answer the page says its status alone | `only_the_internet_is_public`, `a_name_that_leads_inside_leads_nowhere`, `an_address_is_given_and_its_secret_shown_once`, `a_test_says_what_came_back` |
| Software is told of what its maker may not see, or a message falls into the wrong hands (W15.2) | A message is an id and what happened. Whether the maker may know is asked when it is sent, by the pages' own rules, and what may not be told is dropped without a sign | `it_is_told_what_its_maker_can_see`, `trash_is_told_of_as_the_pages_show_it`, `a_message_is_signed_and_holds_ids_alone` |
| Someone else sends a client's software messages in our name (W15.2) | Each is signed over its id, time and body with a secret that only the two have, shown once, kept encrypted and changed at any time | `a_signature_is_as_the_standard_has_it` |
| A Document leaves the company by a link nobody meant to give, or that someone passed on (W12.1) | Nobody can share until an admin says who may. A link shows one Official Version, for 90 days at most, to whoever has it; the form says so, and that a picture can always be taken. It works only while its maker could still share it, may have a password, and can be ended at once. Each opening is in the log with its time, address and device before anything is shown | `an_admin_says_who_may`, `who_may_share_is_what_the_company_set`, `one_that_does_not_work_is_like_one_that_never_was`, `someone_outside_looks_or_downloads` |
| Someone tries addresses or passwords until a share link opens (W12.1) | A token is 40 random letters and digits, of which we keep a hash; every link that does not work gives the same page; ten wrong passwords close a link for 15 minutes, and its page says nothing of what it is for | `one_that_does_not_work_is_like_one_that_never_was`, `a_password_keeps_it_closed` |
| Someone outside a company reaches more than was opened to them (W12.2) | They are no member and have no role, so every page of the company refuses them as it refuses a stranger; the portal's pages ask at every request whether their access still stands, and the Folder check gives them View alone. They see Official Versions, with title, type and date, and nothing that says more is there. A Confidential Folder is never opened, which the database refuses too | `someone_outside_reaches_only_the_portal`, `a_folder_shows_only_its_official_documents`, `only_a_folder_with_an_open_list_of_its_own_is_opened` |
| Someone goes on reading after a company let them go (W12.2) | Ending their access closes every Folder and cancels what was asked of them in the same transaction, also when a Folder is being opened to them at that moment. Whoever becomes a member loses the portal for good, and a restore from backup lets nobody back in | `access_ends_at_once_and_for_good`, `someone_who_joins_the_company_is_outside_it_no_more`, `a_restore_lets_nobody_outside_back_in`; the race in `scripts/large/at-once.cjs` |
| A client's computer sends a virus, or files nobody asked for (W12.2) | A file is sent only for an open request of their own, 20 at most, and is checked before anyone sees it, like every other | `they_send_only_what_they_are_asked_for`, `what_they_send_is_checked_and_waits_for_whoever_asked` |
| Someone fills a company's storage, or sends it a virus, through an upload link that was passed on (W12.3) | No company has them until its admin turns them on. A link takes 20 files of 200 MB at most, which the database counts too, from the one browser that sent the first; its address is 40 random letters and digits, of which we keep a hash. Every file is checked before anyone sees it, and the sender is not told what the check said | `a_link_takes_no_more_than_it_says`, `what_someone_sends_waits_for_whoever_made_the_link`; the race in `scripts/large/at-once.cjs` |
| An upload link tells a stranger something of the company (W12.3) | Its page says whose company it is, who asks and what for, which the maker typed to be read. One that does not work, for whatever reason, is the same page as one that never was | `a_link_that_may_not_work_opens_nothing`; `tests/isolation.rs` |
| Someone sends files to a company's address for scans, in the name of its copier (W10.4) | Knowing the address is not enough, and neither is writing an approved sender's name: the mail service has to have proven the domain it is from, by DMARC, or by SPF or DKIM of that very domain. Only its own line on top counts; a second one that claims to be its own, or anything unclear, proves nothing. Whatever is not proven or not approved is held for an admin, and the database refuses any other way into an Inbox | `what_is_not_known_waits_for_an_admin`, `a_sender_is_proven_by_dmarc_or_by_a_check_of_the_same_domain`, `the_database_lets_nothing_in_by_another_way`; the fuzz target `scan_mail` |
| Someone fills a company's storage or our worker with emails (W10.4) | At most 50 new emails are read at a time and 50 files taken of one; the mail service takes 40 MB. What nobody lets in is gone after 30 days, and everything in the bucket after 40. Admins are told once a day, however many arrive | `mail_that_brings_nothing_is_thrown_away`, `what_nobody_decides_goes_and_so_does_who_sent_it` |
| Deleting for good by mistake or in anger | Trash first; then an admin who manages the Folder, the password again, and a reason that stays | `a_permanent_delete_needs_all_of_it` |
| Two people at the same moment slip past a rule | Such changes take turns | `scripts/large/at-once.cjs` |

### Files

| Threat | What stops it | Proof |
|---|---|---|
| A program sent as a PDF | The worker looks at the file itself, not at its name; it stays in quarantine until then | `tests/uploads.rs`, `programs_scripts_and_web_pages_are_refused` |
| A file with a virus | Every file is scanned before anyone sees it, and one with a virus never leaves quarantine | `a_virus_stops_in_quarantine_and_people_are_told` |
| A file with a virus nobody knew when it arrived (W16.8) | Every stored file is shown to the scanner again, most in its first days and never later than after 90. One with a virus is given to nobody from then on, and nobody can wave it through | `a_virus_that_becomes_known_later_closes_the_file`, `a_file_is_shown_again_after_twice_as_long`, `nobody_waves_a_file_through` |
| The scanner stopped, or left with old signatures, so that files pass | No answer is never a yes: files wait, and we are told | `without_the_scanner_a_file_waits`, `with_old_signatures_files_wait_and_we_are_told` |
| A file the scanner cannot look into, sent to get past it | It is held until an admin accepts it after their password, and says so for good | `a_file_with_a_password_waits_for_an_admin`, `an_admin_accepts_one_content_and_no_other` |
| A file made to use up the machine | Each tool has a limit on time, memory, processes and what it hands back | `a_tool_that_hangs_is_stopped_at_the_limit`, `a_tool_that_takes_too_much_is_stopped` |
| A file that takes over the program reading it | The worker holds no key of the web server's, and its database login reads no password, session, name or title, and no queue but its own. It can still reach each company's files, one company at a time, because it checks them all. The tools that open files run in a container for each file, with no network, no rights and nothing of any other file (W3.4) | `a_tool_can_reach_nothing`, `each_unsafe_setting_of_the_worker_is_named`, `the_worker_reads_nothing_that_signs_people_in`, `the_worker_sees_its_own_queues_alone`, `tests/browser/processing-flow.cjs` |
| Filling our storage | A signed address takes one part of its exact size, for 15 minutes; a file has a largest size | `an_address_is_for_a_part_of_its_own_size` |
| A file changed after it was checked | Originals never change and keep their SHA-256; the web server has no key that writes there | `tests/versions.rs`, `each_unsafe_setting_is_named` |
| Someone with our storage keys changes or removes a stored file, or the provider loses it | Every file is read again within 90 days and compared with its fingerprint. One that does not match is not given out, and its company's admins and we are told | `a_changed_file_is_found_and_never_given_out`, `a_missing_file_is_found` |
| Someone who takes over the web app reads or plants files | It can plant or change none: its keys start uploads and read a checked file by its name, and can neither list files nor open an unchecked one. A name is random and only in the database. Whoever holds the web app can read files that way, as the app itself does for a download (D-192) | `the_web_apps_keys_start_uploads_read_checked_files_and_nothing_else` |
| An address of a file passed on, or kept after the access is gone | Each request asks again what the person may open, and is logged before the first byte | `an_address_is_worth_nothing_once_the_access_is_gone`, `with_the_log_unwritable_no_file_is_given` |
| A downloaded file that runs as a page of ours | The browser saves it, under the kind we found in it, and gives it no rights if it is opened after all | `a_download_is_the_file_itself_and_is_logged_each_time` |
| A file shown on a page of ours attacks its reader | The browser never gets the file: it gets a picture of each page, or its words as plain text, made in the containers above and given with no rights. An email loads nothing from its sender | `a_drawing_becomes_a_picture_and_none_of_its_code`, `every_kind_is_shown_or_says_why_not`, `an_email_cannot_pass_its_subject_off_as_a_sender` |
| A file made to keep our worker busy for ever | A tool is stopped at its limit, a file at 200 pages and 20 minutes, and it is marked as one we do not show | `a_tool_that_hangs_is_stopped_at_the_limit`, `a_page_that_never_ends_is_given_up`, `a_very_long_file_shows_its_first_200_pages` |
| A row that names another company's file | The database refuses it: a file is inside its company's own folder | `a_row_names_a_file_of_its_own_company` |
| A list of our storage gets out | Names are random and say nothing of a company or a file | `a_name_in_storage_says_nothing` |
| Copies left after an erasure | Every stored copy goes, of Versions deleted before too. One that another Document uses as well stays, and the admin reads so first | `what_is_erased_leaves_no_copy`, `an_admin_reads_that_a_copy_stays` |
| Someone sends a file to find out whether the company has it | Nothing is said of a Document they cannot open, in any way they are answered. A second copy is stored a moment faster, which we accept: they would need the exact file | `a_duplicate_out_of_sight_changes_nothing` |
| A QR code or a table on a page that says something false, or leads somewhere | An address in a code is never opened or shown. What a page says is only proposed, and recorded when someone who can change the Document takes it | `a_code_is_a_reference_only_when_it_says_so`, `only_what_was_confirmed_is_shown_to_everyone` |
| A signed PDF broken by us | It is never rewritten | `tests/signatures.rs` |
| A signed PDF changed before it came here, and taken for the signed one | We check what was signed when it arrives, and the page says "not intact". What was hidden in the place of the signature itself, which tools call valid, is not called intact | `a_change_after_signing_is_noticed` |

### Our side

| Threat | What stops it | Proof |
|---|---|---|
| Our staff read clients' Documents | The console shows sizes and members, never content; staff belong to no company | `no_console_route_shows_document_content`, `a_company_member_never_becomes_staff` |
| Our staff use support access to see more than they were let into, or change something (W9.1) | Off until the contract allows it (D-095). An admin chooses the Folders and the hours; every request asks the time and the Folders again; only the pages on a list open; the company's transaction is read-only in the database; each page is in the company's log before it is shown | `our_staff_reach_nothing_of_a_company`, `every_page_they_open_is_in_the_companys_log`, `our_staff_download_only_when_the_admin_said_so` |
| Our staff act unseen | Every console action is in the Security log, which the app cannot read or change | `every_console_action_is_logged`, `the_app_adds_rows_but_cannot_read_change_or_delete_them` |
| One of us looks at or changes something in the database itself | Whatever is done by hand is written down outside the database, turning that off too, and an email says that someone signed in (W11.7) | `scripts/database-audit.sh`; on AWS once we have an account |
| All records of a company taken out unseen | The export needs one of its admins, by name, and a reason; it is in their Activity log and our Security log before the first file is written | `the_company_and_our_security_log_hear_of_it`, `only_for_an_admin_who_asked_and_a_reason_into_an_empty_folder` |
| A server started with a developer's settings | `production:check` names each unsafe one, `db:check-login` a login that is too strong; both are in the [release list](../../RELEASING.md) | `each_unsafe_setting_is_named`, `a_superuser_login_is_refused` |
| Typed text or secrets in logs | Log rows hold ids; typed text is only in the part that can be erased | `no_log_row_holds_a_title_filename_detail_or_name` |
| A bad dependency, or a secret in the code | Exact versions, advisories, licences, provenance, code scanning and a scan of the whole history, on every push; the images our servers run, looked through weekly (D-258) | `.github/workflows/ci.yml`, `.github/workflows/codeql.yml`, `.github/workflows/images.yml` |

## 4. What hosting must add

Each belongs to the item that builds it, and is checked in Gate A.

| What | Why | Item |
|---|---|---|
| The balancer overwrites, or adds to the end of, `X-Forwarded-For`, and sends `X-Forwarded-Proto` | The app believes what it says | W7.7 |
| Nobody reaches the app, the database or the originals bucket past the balancer | Every check in front of them would be skipped | W7.7 |
| Access logs leave out the addresses under `/invitations/` and `/reset-password/` | Such an address is the key itself until it is used | W7.7 |
| A limit on requests for each address, before the app | Pages for signed-in people have no limit of their own | W7.7 |
| Files are opened by tools shut away from the rest | A file made to break its reader is then alone with it | W3.4 |
| Backups encrypted, their keys elsewhere, and restores tried | A backup is the whole database | W7.5 |

## 5. Accepted for now

| What | Why |
|---|---|
| The name an admin types for someone they invite is in our email | Only companies we know can send one, 20 an hour for each person, and each is logged |
| Someone with an account can start many uploads | They are known, each is recorded under their name, and unfinished ones go with W3.3 |
| Inline styles are allowed by the content policy | The notification library needs them; scripts stay ours alone (D-170) |
| Someone who may open a Document can photograph the screen | No software stops it; the Activity log says who opened it |
| Someone with full access to the database can change the Activity log's entries of the last day | A digest is kept every night; one every hour would leave a gap too, that only our own staff could use (D-197) |
