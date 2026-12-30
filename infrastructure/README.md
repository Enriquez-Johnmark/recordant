# Our AWS set-up

Everything Recordant needs on AWS, as code (ROADMAP W7.7, D-187, D-209). [OpenTofu](https://opentofu.org) makes it from what is here, once for staging and once for production, each in an AWS account of its own, with a third account for the locked copies.

**Nothing of this has met AWS yet.** It is applied to a stand-in on every change, and a new Ubuntu machine sets itself up as each of our servers ([below](#how-it-is-checked-without-aws)). The first real try is staging, and the boxes of W7.7 stay open until then.

| Folder | What it is |
|---|---|
| `site/` | The network, database, storage, servers, load balancer, emails, alarms and daily copies of one environment, in Singapore |
| `backup/` | The backup account's part, in Tokyo: a vault and two buckets that nobody can empty early |
| `server/` | How a server sets itself up, and the programs it runs |
| `settings/` | What differs between staging and production. What only the owner knows goes in a file next to them that is never committed |

The buckets and what each key may do are not here: they are in `scripts/storage_layout.py`, for AWS and for every development machine alike (D-188).

## What is where

- **People** reach the load balancer and nothing else. It takes TLS 1.2 and later, for our own address alone, behind AWS's web firewall.
- **The web servers** answer, send emails and run what has its time. **The processing server** opens people's files, in containers without a network. Neither can reach the other, and nobody can reach them from outside: we get in through AWS's Session Manager, which knows who we are and writes it down. There is no SSH.
- **The database** has no address outside and no way there. It goes back to any minute of 35 days. What anyone does in it by hand is written down in CloudWatch, for two years, and an email says that someone signed in: a migration does too (D-223).
- **Each day** the database and the Original files are copied to the backup account, for 35 days, and each month for 120. The Activity log's fingerprints and the ledger of permanent deletes are copied there as they are written. What is there is locked: whoever takes over the other accounts cannot remove it.
- **Settings** are in AWS's Parameter Store, encrypted, one for each line of a server's `.env`. Each server may read its own. The database's owner login, for migrations, is there too, and no server may read that one.

## What you need

- A Linux computer (or WSL) with Python 3.12 and `boto3`, `psql` 16, OpenTofu 1.12, the [AWS CLI](https://docs.aws.amazon.com/cli/) and its Session Manager plugin.
- Three AWS accounts: staging, production, backup. Production and staging can start as one of the two, whichever is first.
- A login for each, with two steps, and **no access key of the root user**. `AWS_PROFILE` says which one a command uses; each command stops if it is for another account.
- A domain, whose registrar lets you change its name servers.

Then write `infrastructure/settings/staging.private.tfvars.json` (and later `production.private.tfvars.json`). It is not committed: this repository is public.

```json
{
  "account": "111111111111",
  "backup_account": "222222222222",
  "host": "staging.example.com",
  "domain": "example.com",
  "told": ["someone@example.com"],
  "also_sends": ["_spf.google.com"]
}
```

`told` are those who hear of trouble and of costs. `also_sends` is for who keeps the domain's own mailboxes; leave it out if nobody does. `"support_access": true` lets our staff ask a company's admins to be let in (W9.1); leave it out until the contracts say so. `"filipino": true` offers the pages in Filipino (W15.9); leave it out until a native speaker has read them. `"scan_to_email": true` takes in mail to `in.<domain>`, for companies that send scans by email (W10.4); an account has one active set of rules for that in each region, so leave it out if something else takes in mail there. If other things use the domain, their DNS records must be added to the new zone before the registrar is told of it, or they stop.

## The first time

In this order. Each command can be run again.

1. With the **backup account's** login, the locked copies. In production the vault's lock can be undone for three days, and then never, by AWS neither: look at it before.

   ```bash
   scripts/infrastructure.py apply-backup staging
   ```

2. With **staging's** login from here on, everything else. It stops to wait for the domain: at that point give the registrar the four name servers of the new zone (AWS console, Route 53), and it goes on by itself.

   ```bash
   scripts/infrastructure.py apply staging
   ```

3. Confirm the emails AWS sends to `told`: it alerts nobody who has not. Ask AWS to let us send emails to anyone ("SES production access"): until then it sends only to addresses we have confirmed.

4. The database's roles, the storage keys and the servers' other settings. None of them is shown.

   ```bash
   scripts/infrastructure.py database staging
   ```

   ```bash
   scripts/infrastructure.py keys staging
   ```

   ```bash
   scripts/infrastructure.py settings staging
   ```

5. A release, as below.

6. What the app itself says of the servers: the worker's first minutes go to making the images of the file tools. Then `https://<host>/health` says `ok`, and `docs/planning/ON-CALL.md` says how to try the alerts.

## Signing in with Google or Microsoft

Optional (W15.8, D-221): without it the sign-in page offers a password alone. Each is free, and made once for staging and once for production.

**Google.** In the [Google Cloud console](https://console.cloud.google.com/), make a project, set up its consent screen for "External" users with only `openid`, `email` and `profile`, and publish it. Then make an OAuth client of the kind "Web application" with one redirect address: `https://<host>/auth/google/callback`.

**Microsoft.** In the [Entra admin center](https://entra.microsoft.com/), under App registrations, register an app for "Accounts in any organizational directory and personal Microsoft accounts" with one redirect address of the kind "Web": `https://<host>/auth/microsoft/callback`. Under Token configuration, add the optional claim `xms_edov` to the ID token: without it Microsoft does not say whether an address is confirmed, and nobody is let in by it the first time. Under Certificates & secrets, make a client secret. **It ends after two years at most:** put the day in the calendar.

Then, for each, which asks for the id and the secret and shows neither:

```bash
scripts/infrastructure.py sign-in staging google
```

`deploy staging` afterwards. A new secret goes in the same way.

## AI, later

Off until we have an account for it and the lawyer agrees (W14.1, D-259, CT-15). Then this asks for its key, the model by the name the API knows, and what a million tokens of it cost in US dollars, sent and answered; the worker alone has them:

```bash
scripts/infrastructure.py ai staging
```

`"ai": true` in the settings file, `settings staging` and `deploy staging` turn it on, in no company before an admin there does too. A company can use US$10 of it a month; `AI_LIMIT_USD`, on both servers, is another amount. `recordant ai:used <year-month>` on a web server says what each used, to compare with the provider's own page.

## Search by meaning, later

Search finds Facts by their words on these servers, and by their meaning (W14.18, D-246) once each web server also runs the model, which needs 1 GB of memory beside the app: `web_type` with 4 GB in place of 2, the two files that `scripts/meaning.sh model` makes, its container started from `start.sh`, `MEANING_SOCKET` in the settings, and an alarm when it stops. None of that is here yet, because the bigger server costs more each month and that is the owner's to decide. Nothing fails without it.

## A release

Build it on Ubuntu 24.04, as the servers are, from a commit that is on `main` with every check green:

```bash
npm ci && npx vite build && cargo build --release --locked --bin recordant
```

```bash
scripts/infrastructure.py release staging
```

```bash
scripts/infrastructure.py migrate staging
```

```bash
scripts/infrastructure.py deploy staging
```

`deploy` goes from server to server, the worker first, and stops at one that does not start. A server takes a release only if it has the fingerprint it was made with and if the app finds every setting safe (`production:check`, `db:check-login`); otherwise the one that runs goes on. Migrations come first and must suit the release that still runs, which `scripts/check-migrations.sh` looks at (D-124).

To go back: `rollback staging <commit>`, then `deploy staging`. The database stays as it is.

## Now and then

- **New storage keys**, once a year and when someone leaves us: `keys staging --renew`, then `deploy staging`, then `keys staging --remove-old`.
- **New database passwords**: `database`, then `deploy` at once: between the two, a server that starts again cannot sign in.
- **A bigger server or database**: change `settings/`, run `plan staging` and read it, then `apply staging`.
- **A new server in place of an old one**: `apply staging -replace=aws_instance.worker` (or `'-replace=aws_instance.web[0]'`). It puts the current release on itself.
- **Security updates** of the system install themselves. A new kernel restarts a server at 02:05 in Manila.

## How it is checked without AWS

- `scripts/check-infrastructure.sh` applies both parts to [moto](https://docs.getmoto.org), a stand-in for AWS, for staging and for production, and asks it what is there: who reaches what, what each key and server may do, what is locked and for how long, and what D-125 asks of a host. It needs no account and takes some ten minutes.
- `scripts/restore-check-try.py` gives the program that looks at restored backups (W7.5) every kind of restore, with AWS's own description of what it may be asked.
- `scripts/database-audit.sh` works by hand on a PostgreSQL with the settings of `site/database.json`, and asks its log what it says.
- `scripts/infrastructure-server.sh`, on GitHub alone, sets a new Ubuntu machine up as a web server and another as the processing server, with the release, the settings and the passwords made by the functions the real script uses. It looks at what runs, as whom and with what rights, and that an unsafe setting and a changed release are refused.

What neither can show, and staging must: that AWS accepts every setting as written, that its certificate and emails arrive, that copies reach the backup account, that what AWS restores each month passes its check, and how long a rebuild takes.
