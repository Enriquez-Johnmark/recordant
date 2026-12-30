# Releasing Recordant

One pass through this list for every release (ROADMAP Q8). Copy it into the release's record, tick each line as it is done, and write down who did it, when, and the commit. A line that cannot be ticked stops the release.

There is no production yet: AWS Singapore is chosen, but no account is opened yet (CT-08, D-187). [infrastructure/README.md](infrastructure/README.md) has the commands for the lines marked **(host)** (W7.7, D-209); they were tried on a stand-in alone, and the first full pass is the Gate A release.

## 1. Before

- [ ] The commit is on `main`, and every GitHub workflow is green on it: CI, CodeQL, Browser flows, Large database, Check the checks, and Infrastructure when something in `infrastructure/` changed. A workflow that did not run on that commit is started by hand.
- [ ] The weekly and nightly runs since the last release are green (Generated cases, Large database, Mutation testing, Attacks, Virus scanner, Search by meaning, Infrastructure).
- [ ] What changed since the last release is written down in words the company's admins understand.
- [ ] Every new migration is listed, with what it does to a running app. One that cannot be undone says so. The previous release must still work after they have run: add first, switch the code, remove in a later release.
- [ ] New environment variables and secrets are listed, and are set in staging and production. None is in the repository.
- [ ] For a gate, its checklist in the [ROADMAP](docs/planning/ROADMAP.md#9-gate-checklists) is done.

## 2. Staging

- [ ] The build that will go to production is on staging: the same files, not a second build. `release staging` and later `release production` are run from the same folder, with nothing built in between. **(host)**
- [ ] `migrate` ran as the owner, never as the app's login.
- [ ] `db:check-login` passes for the web server's login, and `db:check-login --worker` for the scan worker's.
- [ ] The file tools (W3.4): Podman runs as the worker's own user, `TOOLS_ENGINE=podman scripts/tools-image.sh` has made their image there, and `podman run --rm --memory 64m --pids-limit 10 recordant-tools true` works: without the limits that the tools ask for, no file is opened. **(host)**
- [ ] The virus scanner (W3.4): `scripts/clamav.sh start` ran as the worker's own user with `ANTIVIRUS_FOLDER` in a folder of its own, `scripts/clamav.sh update` runs every few hours, and `scripts/clamav-check.py` passes. It needs 4 GB of memory. **(host)**
- [ ] `production:check` passes with the web server's settings, and `production:check --worker` with the worker's.
- [ ] Smoke tests, as a member of a made-up company: sign in with a second step, upload a file, see it checked, file it, open it and see its pages, download it, find it with Search by a word in the file, find its entries in the Activity log. Then sign in to a second made-up company and see none of it, with Search too.
- [ ] The previous release is put back on staging and works with the new database, then the new one again. **(host)**

## 3. Production

- [ ] A backup point is taken, and its time is written down. **(host)**
- [ ] The scan and mail workers are stopped, after the job in hand, by whatever keeps them running: the scan worker does not hear `queue:restart` (D-189).
- [ ] `migrate` runs as the owner. If it fails, stop: each migration is applied whole or not at all, and the old release still works.
- [ ] `db:check-login` passes for the web server's login and `db:check-login --worker` for the scan worker's, and `production:check` for both servers' settings.
- [ ] The web server, both workers and the scheduler run the new release. **(host)**
- [ ] The smoke tests pass in our own test company.

## 4. After

- [ ] `activity:verify` finds every company's log chain whole.
- [ ] `mfa:check` lists no admin without a second step.
- [ ] Errors, response times and the queues are watched for an hour. **(host)**
- [ ] The release is recorded: commit, time, who, and anything that did not go as written here. This list is corrected in the same change.

## Putting the previous release back

Do it when people cannot work, when data could be wrong, or when anyone might see what they should not. Do not wait for the cause.

1. Put the previous release back. **(host)** The database stays as it is: the previous release works with it (section 1).
2. If data is wrong, restore to the backup point in a database beside the real one, run `ANALYZE` on it, and compare before replacing anything (W7.5).
3. If anyone may have seen another company's data, stop the app first and follow the incident procedure (CT-06).
4. Write the cause down, add a test that fails on it, and add the check that would have caught it.
