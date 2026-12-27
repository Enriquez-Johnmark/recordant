# Hosting options (CT-08)

**Decided 23 December 2026: Amazon Web Services (AWS), in Singapore (D-187), by the project owner.** Nothing is signed up for or bought, and no account is opened. Stage 3 is built on free tools until its code is ready to be tried on AWS.

- **Still to decide:** where the locked copies go (Tokyo is proposed), the monthly limit, the two domain names, who answers alerts, and whether government clients wait for the lawyer.
- **What AWS gives new accounts** (read as search results on 23 December 2026, to check again before signing up): $100 in credits and up to $100 more, on a free plan that ends after 6 months or when they are used up. A self-funded startup can apply for $1,000 in credits; that needs a company website and an account on the paid plan. Whether a Philippine company qualifies was not confirmed.
- **First cost after that:** staging alone, about $77 a month. The live servers can wait until just before Gate A.

The AWS comparison and its prices are in [the comparison made before the choice](#the-comparison-made-before-the-choice). OVHcloud, chosen on 22 December (D-182) and replaced the day after, comes first below and is kept for the record.

## OVHcloud Singapore against the requirements

From OVHcloud's own pages, read on 22 December 2026. Nothing has been tried there yet.

| Need | OVHcloud Singapore | Meets it |
|---|---|---|
| Files: versions, old ones deleted after 35 days, unfinished uploads cleaned up | Documented | Yes |
| Files nobody can delete early | Compliance mode, "by any user, including administrators" | Yes |
| Files encrypted with the provider's keys | Yes, when asked for (SSE-OMK) | Yes |
| Managed PostgreSQL 16 to 18 with our own roles, `unaccent` and `pg_trgm` | Yes. Its administrator is no superuser, which our setup script now allows for | Yes |
| **Restore the database to any minute of the last 35 days** | **2, 14 or 30 days, by plan** | **No** |
| Separate processing server | Ordinary servers with 16 GB | Yes |
| **Locked copies in a second region under a second account** | No Tokyo. **Sydney** or Mumbai. Copying to another account is not described, so our own nightly job does it | Yes, with work |
| **Downloads through a CDN that adds our headers** | None shown that does this near Singapore | **No**; our own server can do it |
| **Firewall and limits per visitor before the app** | Its web firewall runs only in France, and has no limits per visitor yet | **No**; our own front server can do it |
| **Sending email** | No service for an app's emails was found | **No**; another company sends them |
| Rebuilt from code | Yes (OpenStack and an API) | Yes |

### What must be set differently from its defaults

- **Database copies go to Canada** unless another region is named. Name Sydney.
- **A save is confirmed before it is on the disk** (`synchronous_commit` is off). `database/provision.sql` now turns it on for our logins, and CI checks it.
- **Slow queries are logged with the values in them**, which could put search terms and names in a log (D-067). Set `log_parameter_max_length` to 0, which keeps the statement and leaves the values out; `db:check-login` refuses a database without it (D-205).
- **Encryption of files** is asked for on each bucket.
- If the database's main machine fails, the last moments before it can still be lost: its standby is always slightly behind. This is within D-079 (5 minutes). Both machines are in the same place in Singapore.

### Cost

US dollars a month from OVHcloud's price list for Asia, before tax, at ₱64.25. The database has a standby from the start, because the plan without one keeps 2 days of history and promises no uptime.

| | Pilot | First paying clients | About 20 companies |
|---|---|---|---|
| Web servers (8 GB) | 44 (one) | 88 (two) | 88 (two) |
| Processing server (16 GB, 4 processors) | 88 | 88 | 88 |
| PostgreSQL with standby, 14 days | 168 (4 GB) | 168 (4 GB) | 334 (7 GB) |
| Load balancer, gateway, addresses | 14 | 14 | 31 |
| Files and copies in both regions | 3 | 3 | 10 |
| Logs, email, error reports (other companies) | 6 | 32 | 42 |
| Staging, its database always on | 102 | 102 | 102 |
| **Together** (rounded) | **≈ 426 (₱27,300)** | **≈ 496 (₱31,900)** | **≈ 696 (₱44,700)** |

30 days of history instead of 14 costs about $88 a month more at the pilot, and $167 at 20 companies. The pilot costs more than on AWS mostly because its database has a standby. Traffic out of Singapore is free up to 1 TB a month. The price list shows a 9% tax for Asia; whether that or Philippine VAT applies to us is a question for OVHcloud and the accountant.

### What OVHcloud would have needed from the owner

1. **Database history:** 14 days to the minute, and beside it a locked copy of each day for 35 days and of each month for 120. Changes D-081. *(Recommendation)*
2. **Locked copies:** in Sydney, under a second OVHcloud account. Changes "Tokyo" in D-080. *(Recommendation)*
3. **Downloads:** from our own server on the separate download domain, with the headers, and no CDN. Changes D-103. *(Recommendation)*
4. **Email:** sent by Amazon SES in Singapore, the only other company that then handles personal data. It costs about $1 a month and can receive scan-to-email later (D-094). *(Recommendation)*

### What the owner does

1. Open the OVHcloud Asia account in the company's name, with two-step sign-in, and a second one for the backups.
2. Ask OVHcloud which tax applies, and for its data processing agreement for Singapore and Sydney.
3. Set a spending alert at $500 a month.
4. Choose two domain names: one for the app and one for downloads.
5. Name who answers alerts (D-087).

### Sources

[Services by region](https://www.ovhcloud.com/asia/public-cloud/regions-availability/), [prices](https://www.ovhcloud.com/asia/public-cloud/prices/) and the [price list](https://ca.api.ovh.com/1.0/order/catalog/public/cloud?ovhSubsidiary=ASIA); [database plans, limits and defaults](https://docs.ovhcloud.com/en/llms/public-cloud-databases-postgresql/llms-full.txt), [database backups](https://docs.ovhcloud.com/en/guides/public-cloud/databases/backups); [storage features](https://docs.ovhcloud.com/en/guides/storage-and-backup/object-storage/s3-s3-compliancy.md), [Object Lock](https://docs.ovhcloud.com/en/guides/storage-and-backup/object-storage/s3-managing-object-lock), [replication](https://docs.ovhcloud.com/en/guides/storage-and-backup/object-storage/s3-asynchronous-replication); [web firewall](https://docs.ovhcloud.com/en/guides/network/ovhcloud-waf/configure-waf.md).

# The comparison made before the choice

## Recommendation at the time

**Amazon Web Services (AWS) in Singapore for everything, with the locked backup copies in Tokyo under a second AWS account.** It is the only option checked that meets every requirement on paper. The cheaper one saves about $90 a month at the pilot, but keeps database history for 14 days instead of the agreed 35, and still needs AWS for the locked copies.

| | Pilot (our own company) | First paying clients | About 20 companies |
|---|---|---|---|
| AWS, with staging, a month | $377 (≈ ₱24,200) | $501 (≈ ₱32,200) | $761 (≈ ₱48,900) |
| The same with 12% VAT | ≈ ₱27,100 | ≈ ₱36,100 | ≈ ₱54,800 |

These are estimates from list prices, at ₱64.25 to the dollar. The pilot has one web server and one database without a standby. From the first paying client there are two web servers and a standby database, so one failed machine does not stop the service.

## The options

| | A. AWS Singapore | B. Akamai (Linode) Singapore, with AWS for locked copies | C. Laravel Cloud Singapore, with AWS for files and processing | D. DigitalOcean Singapore | E. Clouds with data centres in the Philippines |
|---|---|---|---|---|---|
| Files: versions, and old ones deleted after 35 days | Yes | Documented; not tried in Singapore | Not in its own storage, so AWS | Versions yes; expiry of old ones not documented | No complete public prices or service lists found (R18) |
| Files nobody can delete early (compliance lock) | Yes | Documented for every endpoint type | Not in its own storage, so AWS | Not among its documented features | Not confirmed |
| Database history to restore from (35 days needed) | **35 days** | **14 days** | **30 days** | **7 days** | Not confirmed |
| Separate processing server, tools without network | Yes | Yes | No, so AWS | Yes | Yes |
| Locked copies in a second region and account | Yes | No, so AWS | No, so AWS | No | Not confirmed |
| Where the data is kept | Singapore, copies in Tokyo | Singapore, copies in Tokyo | Singapore, copies in Tokyo | Singapore | Philippines |
| Companies to sign a data agreement with | 1 | 2 | 2, and those behind it | 2 | 1 or 2 |
| Pilot with staging, a month | $377 | about $287 | about $363 | Not worked out: fails | Not known |
| First clients | $501 | about $409 | Not worked out: fails | | |
| About 20 companies | $761 | about $588 | Not worked out: fails | | |
| **Meets every requirement** | **Yes, on paper** | No | No | No | Not shown |

- **B** is the one to take if cost matters most. It means accepting 14 days of database history, which changes D-079 and D-081.
- **C** is the framework's own recommendation, and it does run Laravel for Rust in Singapore. But its own file storage has no versioning and cannot promise a country in Asia, so our files, processing and copies would be on AWS anyway: two providers for the price of one.
- **E:** AWS told the government in July 2026 that it is looking at a region in the Philippines. No date is given. Choosing AWS now makes that move easier later.

## Where the data is, and the law

- Executive Order 119 (13 July 2026) restricts where **government** data is kept, also when a private company holds it. Its detailed rules were still to come in what was found.
- No rule was found that makes a private company keep its data in the Philippines. This is a reading of public articles, not legal advice: it stays a question for the lawyer (A12).
- **Until the lawyer answers, do not take government agencies, or clients who keep government records, onto Singapore hosting.**

## What the AWS price is made of

US dollars a month, before tax, each line rounded.

| | Pilot | First clients | About 20 companies |
|---|---|---|---|
| Web servers (2 GB) | 17 (one) | 34 (two) | 34 (two) |
| Processing server (16 GB, 4 processors) and disks | 146 | 146 | 147 |
| PostgreSQL | 77 (one, 4 GB) | 154 (with standby, 4 GB) | 355 (with standby, 8 GB) |
| Load balancer, addresses, firewall | 43 | 47 | 51 |
| Files, backups in both regions, keys | 12 | 12 | 54 |
| Logs, email, error reports | 6 | 32 | 42 |
| **Production** | **300** | **424** | **684** |
| Staging, on for about 50 hours a week | 77 | 77 | 77 |
| **Together** | **377** | **501** | **761** |

- **Lower later:** promising to keep the database for one year saves about $31 a month at the first clients and $78 at 20 companies. Do this only after three steady months.
- **Not included:** a paid support plan, our own time, the domain names, the penetration test and the lawyer.
- **VAT:** AWS adds 12% for a Philippine account that gives no business TIN. With a TIN the company accounts for the VAT itself. Ask the accountant whether it can be claimed back.
- **Could be wrong:** the processing server. It is a type that slows down, or costs more, when busy all day, and real OCR speed is not measured yet (D-050). A steady one is about $46 a month more.

## Checked so far, and still to prove

| | |
|---|---|
| Our database setup on a managed server | **Failed, now fixed.** `database/provision.sql` needed a superuser, which no managed PostgreSQL gives. It would have stopped on the first day with any option. The fixed script and all migrations pass with an administrator who has only the rights AWS documents, and CI checks this on every push. Not yet run on AWS itself. |
| Cheaper ARM processors for the processing server | **No.** ClamAV's official image is only for ordinary (x86) processors. The prices above already count on that (RK-57). |
| Malaysia instead of Tokyo for the copies (OQ-030) | Possible now: AWS documents copies to another account and region there. Files cost 10% less, which is cents a month at the pilot. Tokyo is proposed because it is further from Singapore and has every backup feature. |
| Laravel Cloud (OQ-035) | It has Singapore, but not the controls of D-051, D-061 and D-080. |
| To prove on staging before any real document | The 35-day expiry and the lock, a restore from the copy in Tokyo, the headers on the download address, the extensions `unaccent` and `pg_trgm`, and `production:check`. |

## What the owner would have done on AWS

1. Open the AWS account in the company's name, with the company's card and TIN, and turn on two-step sign-in for the main login. Keep that login for emergencies.
2. Open the second account, for the backups, from the first.
3. Set a budget alert. $450 a month suits the pilot.
4. Choose two domain names: one for the app and a separate one for downloads (D-103).
5. Name who answers alerts (D-087).
6. Accept AWS's data processing terms, and have the lawyer look at them with A12 and A26.

Everything else is built from code (W7.7), and starts with staging: [infrastructure/README.md](../../infrastructure/README.md) says how, and what each step needs. A separate download address (4) is no longer needed: the app gives files out itself (D-192).

## Sources

All read on 22 December 2026.

- Prices: AWS price lists for Singapore, Tokyo and Malaysia, published in December 2026 ([EC2](https://pricing.us-east-1.amazonaws.com/offers/v1.0/aws/AmazonEC2/current/ap-southeast-1/index.csv), [RDS](https://pricing.us-east-1.amazonaws.com/offers/v1.0/aws/AmazonRDS/current/ap-southeast-1/index.csv), [S3](https://pricing.us-east-1.amazonaws.com/offers/v1.0/aws/AmazonS3/current/ap-southeast-1/index.csv), [Backup](https://pricing.us-east-1.amazonaws.com/offers/v1.0/aws/AWSBackup/current/ap-southeast-1/index.csv)); Linode's price API ([servers](https://api.linode.com/v4/linode/types), [databases](https://api.linode.com/v4/databases/types)); [Laravel Cloud pricing](https://laravel.com/cloud/pricing.md); [exchange rate](https://open.er-api.com/v6/latest/USD). Error reporting is counted at $26 a month, from memory; not checked again.
- AWS: [35 days of backups](https://docs.aws.amazon.com/AmazonRDS/latest/UserGuide/USER_WorkingWithAutomatedBackups.BackupRetention.html), [the administrator's rights](https://docs.aws.amazon.com/AmazonRDS/latest/UserGuide/UsingWithRDS.MasterAccounts.html), [extensions](https://docs.aws.amazon.com/AmazonRDS/latest/PostgreSQLReleaseNotes/postgresql-extensions.html), [Object Lock](https://docs.aws.amazon.com/AmazonS3/latest/userguide/object-lock.html), [vault lock](https://docs.aws.amazon.com/aws-backup/latest/devguide/vault-lock.html), [backup features by region](https://docs.aws.amazon.com/aws-backup/latest/devguide/backup-feature-availability.html), [Philippine VAT](https://aws.amazon.com/tax-help/philippines/).
- Akamai: [Object Lock](https://techdocs.akamai.com/cloud-computing/docs/protect-data-with-object-lock), [managed databases](https://techdocs.akamai.com/cloud-computing/docs/aiven-manage-database).
- Laravel Cloud: [Postgres](https://cloud.laravel.com/docs/resources/databases/postgres.md), [the storage behind it](https://developers.cloudflare.com/r2/api/s3/api/). DigitalOcean: [storage features](https://docs.digitalocean.com/products/spaces/reference/s3-compatibility/), [database backups](https://docs.digitalocean.com/products/databases/postgresql/how-to/restore-from-backups/).
- Law and region: [Executive Order 119](https://lawphil.net/executive/execord/eo2026/eo_119_2026.html), [Inquirer on the Data Privacy Act and EO 119](https://business.inquirer.net/608787/where-is-your-data-stored-dpa-vs-eo-119), [Philippine News Agency on AWS](https://www.pna.gov.ph/articles/1278994). These three were read as search summaries, not in full.
- Earlier research: [R18](research/R18-hosting-and-cost-model.md) (October 2026).
