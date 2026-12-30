# On call: our alerts and the break-glass kit

**For:** W7.6 in [ROADMAP.md](ROADMAP.md), decisions D-087 and D-208. **Who:** the person on call and their backup, named in CT-09. Their names and numbers are in the kit, not here: this repository is public.

## How we hear that something is wrong

- **By email**, to every address in `ALERTS_TO` on the web server: once when it starts, once a day while it lasts, and once when it is over. No company and no file is named.
- **From a monitor outside our servers**, which asks `https://<our address>/health` every minute and tells us when the answer is not `ok`. A server that is down, a scheduler that stopped or a mail provider that refuses us cannot send an email about it. It is AWS's own, Route 53, from several countries (W7.7, D-209), and tells the addresses in `told`: the person on call sets their phone to ring for its emails, or gets a text message, which is one line more in `infrastructure/site/watch.tf`.

Try both before the pilot, and again whenever the people or the addresses change:

1. `alerts:try` sends a test to everyone. Each person says whether it arrived, and whether they would have seen it at night.
2. Stop the scheduler on staging for 20 minutes. The monitor must reach the person on call.

## A command of ours on a server

Every page here names commands such as `server:status`. Unless a page says otherwise, they run on the web server, as the app's own user and with its settings. Sign in with `aws ssm start-session --target <its id>`, and put the command last in this line:

```bash
sudo systemd-run --pipe --wait --uid=recordant --property=EnvironmentFile=/etc/recordant/settings --working-directory=/opt/recordant/current /opt/recordant/current/recordant server:status
```

Only `migrate` runs elsewhere: it needs the database owner's login, which no server has ([infrastructure/README.md](../../infrastructure/README.md#a-release)). Commands that take a company want its id, which `activity:verify` shows beside each name.

## What to do

First run `server:status`. It shows each server's disk and clock, what waits in each queue, and everything that is wrong now. When the web server's scheduler stopped it says that first: then no email was sent, and what is wrong since then is not in the list.

| The email says | How soon | Do this |
|---|---|---|
| Our staff was let into a company in an emergency | At once, day or night | Ask the two whose names are in the console (Support access) whether it was them, and what the incident is. If nobody says it was them, it is an incident. The company's admins were told by email already (W9.1, D-234) |
| A stored file is not what was stored | At once, day or night | [FIXITY-PROCEDURE.md](FIXITY-PROCEDURE.md) |
| An Activity log is not as it was written | At once, day or night | Keep the database and its backups as they are. `activity:verify` says which company, from which entry on, and why |
| The monitor says `not ok`, or nothing answers | At once, day or night | The web server, its scheduler, the database and the mail worker, in this order |
| Emails are not being sent | Within the hour | The mail worker, then the mail provider. Every other alert waits behind this |
| Files are waiting to be checked | Within the hour | The scan worker, its queue and its failed jobs. Nothing is let through meanwhile. The files of an import may wait for two days (`scan-later`, W15.4), and count only after that |
| The virus scanner does not answer | Within the hour | The worker and the scanner's container |
| A server's disk is nearly full | The same day | Make room. Never delete a file of a company by hand |
| A server's clock is wrong | The same day | The server's time service |
| Permanent deletes are not being kept outside the database | The same day | `ledger:copy` says why. Restore no backup before it is over |
| The Security log is not being copied | The same day | `security:copy` says why |
| A backup did not come back whole | The same day | Recordant itself works. `journalctl -u recordant-restore-check` on the web server says what is wrong with the copy, and AWS Backup under Restore testing whether AWS could make it. [RESTORE-PROCEDURE.md](RESTORE-PROCEDURE.md) says how to try again |
| Backups were not tried for 40 days | This week | The same two places: the restore testing plan and its jobs, and the timer `recordant-restore-check` |
| An Activity log could not be checked | The same day | `activity:verify --keep` says for which company, and why |
| Fingerprints of Activity logs get no time-stamp | This week | Usually the authority is down. `activity:verify --keep` adds what is missing that day once it answers. If it stays away, choose another in `TIMESTAMP_URL` (D-226) |
| A job failed for good | The same day | `queue:failed` says which, and the worker's log why; then `queue:retry` |
| Nobody works on a queue | The same day | That queue's worker |
| The virus scanner's signatures are old | The same day | The updater's container. After 7 days files are no longer checked, and wait |
| Someone signed in to the database by hand (AWS sends it) | At once, unless one of us is doing so now, as in a migration | Ask who it was. What they did is in AWS's CloudWatch, in the log group the email names. If nobody says it was them, it is an incident (below) |
| A virus was found in a stored file | The same day | Nobody can download it any more, and the company's admins know. `viruses:report` says which company, the scan worker's log which file and which virus. If the scanner may be wrong, only the company may send the file to ClamAV, never we. It comes back by itself once the signatures are corrected |
| Stored files are not being checked | This week | The scan worker, `fixity:report` and `viruses:report` |
| A company that left is still there | This week | [EXIT-PROCEDURE.md](EXIT-PROCEDURE.md) |

Someone who should not be there, or data of one company seen by another, is an incident whatever the alert says: write down the time, and follow the incident procedure (CT-06). We tell a client within 24 hours (D-032).

After each alert, write down when it came, what it was, what you did and how long it took. An alert that came for nothing is a fault of ours: change its limit or its cause.

## Checking a time-stamp

Someone wants proof that an Activity log's fingerprint existed on a day (W11.6). In the storage for digests, under the company's id and the day, are the digest (`.json`) and its time-stamp (`.tsr`). Take the newest version of both when there are more. The authority's certificate is on its own site, for FreeTSA `https://freetsa.org/files/cacert.pem`, whose SHA-256 fingerprint was `A6:37:9E:7C:EC:C0:5F:AA:3C:BF:07:60:13:D7:45:E3:27:BB:BA:A3:8C:0B:9A:F2:24:69:D4:70:1D:18:AA:BC` on December 28, 2026.

```bash
openssl ts -verify -data digest.json -in digest.tsr -CAfile cacert.pem
```

It says `Verification: OK`. The day and the time are in:

```bash
openssl ts -reply -in digest.tsr -text
```

`activity:verify` then says whether the log still gives that fingerprint. Keep the authority's certificate with the break-glass kit: the site may be gone when it is needed.

## The break-glass kit

What lets a second person run Recordant when the first cannot be reached. It is on paper in a sealed envelope, with the senior partner (D-087), and nowhere in this repository or in an email.

**In the envelope**

- [ ] The names and phone numbers of the person on call, the backup, the senior partner, the lawyer and the person who answers for data protection.
- [ ] How to sign in to the hosting account as its owner: the address, the password and a second key of its own for the second step.
- [ ] The same for the domain name, the mail provider, the monitor and GitHub.
- [ ] The app's key (`APP_KEY`) and the ones before it. Without it nobody's authenticator app works any more, also after a restore.
- [ ] The database owner's login, and how to reach the database.
- [ ] Where the backups are, and the key that opens them.
- [ ] The address of this repository, with the names of these pages: this one, [RESTORE-PROCEDURE.md](RESTORE-PROCEDURE.md), [FIXITY-PROCEDURE.md](FIXITY-PROCEDURE.md) and [EXIT-PROCEDURE.md](EXIT-PROCEDURE.md).
- [ ] The date, and who sealed it.

**Rules**

1. Opening it is written down: who, when and why. The owner is told the same day.
2. Afterwards every password and key in it is replaced, and a new envelope is sealed.
3. It is checked every six months, and whenever something in it changes: someone other than its writer signs in with each entry, on a computer that never did so before.
