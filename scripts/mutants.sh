#!/usr/bin/env bash
# Changes the critical code on purpose, one small change at a time, and
# fails for each change no test notices (ROADMAP Q3, D-173). A line that ran
# is not a line that was checked: this tells them apart.
#
# Works in a throw-away copy of the committed code. Each module below is
# tried with the tests that belong to it; a survivor means one of them needs
# a better assertion. A change that changes nothing is listed, with its
# reason, in .cargo/mutants.toml.
#
# Needs what the tests need, and cargo-mutants 27.1.0:
#   cargo install cargo-mutants --version 27.1.0 --locked
#
# Usage: scripts/mutants.sh                    every module (hours)
#        scripts/mutants.sh access reentry     only those
#        scripts/mutants.sh --changed REF      those changed since REF
#        scripts/mutants.sh --part 2/6         the second of six shares of them,
#                                              each about as long as the others
#        scripts/mutants.sh --changed REF --part 1/4    a share of those changed
#        scripts/mutants.sh --list             their names
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

# module | the test files that belong to it
TESTS="
tenancy       | tenancy switching hash_chain suspension members company_settings leaving restore single_sign_on support_access
abilities     | abilities access_log roles activity_words
access        | support_access folder_pages confidential_folders related_documents document_page folder_list_page trash new_versions contacts details folders folder_model folder_changes attaching same_file facts templates quarantine trash_search usual_facts notifications reminders comments requests checklists reports approvals legal_holds retention disposals packs fact_search webhooks sharing personal_data inbox_items splitting portal fact_proposals
confidential  | confidential_notices confidential_pages people
reentry       | reentry account switching
roles         | roles roles_page people
members       | members people confidential_notices
lockout       | lockout auth sign_in_log
sessions      | sessions session_log account
passwords     | password_rules passwords password_log
mfa           | mfa authenticator auth
recovery      | recovery
factors       | factors
passkeys      | passkeys passkey_sign_in account_passkeys
security      | security_log log_retention security_copy sign_in_log console_log inbox_items
antivirus     | antivirus quarantine
quarantine    | quarantine
alerts        | restore_checks servers quarantine fixity digests security_copy restore leaving imports support_access
duplicates    | duplicates same_file permanent_delete
captures      | inbox_items templates imports api
put_aside     | inbox_items same_file splitting
splitting     | splitting
fixity        | fixity
jobs/check_files | fixity
reading       | reading reading_queue searchable_copies findings templates facts fact_proposals unlocking
jobs/read_version | reading reading_queue
search        | search search_page suggestions trash_search personal_data fact_search properties
search/postgres | search search_page suggestions trash_search personal_data
search/snippets | search properties
search/watch  | search_counts
search/words  | search search_page properties
search/meanings | search
search/nearest | search
jobs/scan_upload | quarantine uploads attaching new_versions signatures same_file
jobs/clear_quarantine | quarantine
formats       | formats
formats/text  | formats
formats/containers | formats
chain         | hash_chain digests
digests       | digests storage restore restore_checks
stamps        | digests
ledger        | restore
leaving       | leaving
exports       | company_export_page
searchable    | searchable_copies
serving       | downloads pictures searchable_copies unlocking
previews      | pictures document_page unlocking
jobs/make_pictures | pictures unlocking
console/previews | pictures
signatures    | signatures
pdfa          | pdfa searchable_copies
evidence      | evidence
personal_data | personal_data restore facts
templates     | templates
templates/word | templates
findings      | findings
findings/codes | findings
findings/lines | findings
unlocking     | unlocking
viruses       | viruses
jobs/scan_stored | viruses
imports       | imports
single_sign_on | single_sign_on
facts         | facts usual_facts merges personal_data restore properties fact_search
usual_facts   | usual_facts
fact_search   | fact_search
meaning       | fact_search
merges        | merges links facts search attaching
notifications | notifications reminders comments requests approvals
comments      | comments personal_data restore
requests      | requests checklists contacts notifications
checklists    | checklists requests
reports       | reports
support       | support_access downloads
http/middleware/support | support_access
holds         | legal_holds storage personal_data leaving
jobs/hold_files | storage legal_holds
retention     | retention
disposals     | disposals
packs         | packs
packs/builder | pack_builder
connections   | connections api
webhooks      | webhooks
sharing       | sharing activity_words
portal        | portal requests upload_links personal_data restore scan_mail
upload_links  | upload_links restore personal_data
ai            | ai proposals fact_proposals
ai/api        | ai
ai/on_page    | proposals fact_proposals
proposals     | proposals
fact_proposals | fact_proposals attaching unlocking
scan_mail     | scan_mail personal_data
scan_mail/message | scan_mail
session_store | session_store
approvals     | approvals versions requests
reminders     | reminders
zip           | zip company_export_page
activity      | activity activity_page activity_words document_page access_log roles factors invitations sign_in_log contacts same_file restore fixity personal_data notifications disposals sharing portal
versions      | versions version_states version_marking version_labels new_versions trash permanent_delete document_page inbox same_file restore reading approvals searchable_copies
storage       | storage uploads versions signatures headers permanent_delete company_export duplicates company_export_page quarantine leaving digests restore scan_mail
jobs/sweep_storage | storage
jobs/remove_files  | storage permanent_delete new_versions duplicates
trash         | trash trash_search trash_rules permanent_delete restore storage activity_words same_file company_export_page disposals inbox_items splitting
production    | production_check
invitations   | invitations invitation_links invitation_records confidential_notices
folders       | folder_changes folders folder_pages confidential_pages confidential_folders portal
relations     | related_documents
links         | links activity_words attaching same_file
attaching     | attaching same_file requests
usage         | usage reading_queue
servers       | servers
restore_checks | restore_checks
export        | company_export company_export_page
csv           | company_export activity_page contacts
"

names() { awk -F'|' 'NF == 2 { gsub(/ /, "", $1); print $1 }' <<<"$TESTS"; }
tests_of() { awk -F'|' -v name="$1" 'NF == 2 { key = $1; gsub(/ /, "", key); if (key == name) print $2 }' <<<"$TESTS"; }

mapfile -t modules < <(names)
while [[ $# -gt 0 ]]; do
  case "$1" in
    --list) names; exit ;;
    --changed)
      changed="$(git diff --name-only "$2" HEAD)"
      before="$(git show "$2:scripts/mutants.sh" 2>/dev/null || true)"
      touched=()
      for name in "${modules[@]}"; do
        # A module is tried again when other tests are named for it above,
        if ! grep -qxF "$(grep -E "^$name +\|" <<<"$TESTS")" <<<"$before"; then touched+=("$name"); continue; fi
        # or when it or one of its tests changed.
        for file in "src/$name.rs" $(tests_of "$name" | xargs -n1 printf 'tests/%s.rs '); do
          if grep -qxF "$file" <<<"$changed"; then touched+=("$name"); break; fi
        done
      done
      modules=("${touched[@]}")
      shift 2 ;;
    --part)
      # In pieces of about 30 changes: some modules have two and some over a
      # hundred, and a share that runs out of time leaves the rest untried.
      share=()
      at=0
      for name in "${modules[@]}"; do
        many="$(cargo mutants --list --file "src/$name.rs" | wc -l)"
        pieces=$(( many > 30 ? (many + 29) / 30 : 1 ))
        for (( piece = 0; piece < pieces; piece++ )); do
          if (( at++ % ${2#*/} == ${2%/*} - 1 )); then share+=("$name:$piece/$pieces"); fi
        done
      done
      modules=("${share[@]}")
      shift 2 ;;
    *) modules=("$@"); break ;;
  esac
done
if [[ ${#modules[@]} -eq 0 ]]; then echo "No critical module to try."; exit; fi

WORK="$(mktemp -d)"
trap 'git worktree remove --force "$WORK/repo" >/dev/null 2>&1; rm -rf "$WORK"' EXIT
git worktree add --detach --quiet "$WORK/repo" HEAD
[[ ! -f .env ]] || cp .env "$WORK/repo/.env"
cd "$WORK/repo"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target/mutants}"
# Small and quick to link: nobody debugs these builds.
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=1
# A change can make a loop that never ends and keeps what it finds. That test
# is stopped at 6 GB, long before the whole machine is out of memory.
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER="prlimit --as=$((6 << 30))"
# A test that skips itself would let every change pass.
export REQUIRE_STORAGE=1 REQUIRE_ANTIVIRUS=1 REQUIRE_TOOLS=1

bad=()
for piece in "${modules[@]}"; do
  module="${piece%:*}"
  only=()
  [[ "$piece" != *:* ]] || only=(--shard "${piece#*:}")
  tests="$(tests_of "$module")"
  [[ -n "$tests" ]] || { echo "mutants: no module called $module (see --list)" >&2; exit 1; }
  chosen=()
  for test in $tests; do chosen+=("--cargo-arg=--test=$test"); done
  # A module with tests of its own is tried with those too.
  if grep -q '^#\[cfg(test)\]' "src/$module.rs" 2>/dev/null; then chosen+=("--cargo-arg=--lib"); fi
  printf '\n==> src/%s.rs %s, with%s\n' "$module" "${only[*]}" "$tests"
  # The last commit is what is tried. A module that is not in it, or that holds
  # nothing to change, would otherwise pass without one test being asked.
  if [[ -z "$(cargo mutants --list --file "src/$module.rs")" ]]; then
    echo "mutants: nothing to change in src/$module.rs as last committed" >&2
    bad+=("$module")
    continue
  fi
  mkdir -p "$(dirname "$WORK/$module")"
  result=0
  # A change that never ends is known by three times a normal run: with the
  # usual five, a few of them took an hour of a share.
  cargo mutants --in-place --no-shuffle --colors never --minimum-test-timeout 60 --timeout-multiplier 3 \
    "${only[@]}" --file "src/$module.rs" --output "$WORK/$module" --cargo-arg=--locked "${chosen[@]}" || result=$?
  # 3 says a change made the tests run for ever, which is noticed too. It says
  # so even when another one survived, so the list of those is looked at.
  [[ $result -eq 0 || $result -eq 3 ]] && [[ ! -s "$WORK/$module/mutants.out/missed.txt" ]] || bad+=("$piece")
done

if [[ ${#bad[@]} -gt 0 ]]; then
  printf '\nmutants: changes nobody noticed, or a run that failed, in: %s\n' "${bad[*]}" >&2
  exit 1
fi
printf '\nEvery change was noticed.\n'
