# After a restore from backup

What we do when the database has to go back to an earlier moment (W7.4, D-084, D-199), and how we know each month that a backup would come back (W7.5, D-085, D-255). Nobody signs in before all of it is done.

**Not tried on AWS yet.** The commands for AWS below are checked against its own description of them and no further: the first drill on staging tries them, and someone other than their writer follows this page then.

A restore brings back what was deleted since the backup, and loses what was saved since then. The two things outside the database say what those were: the ledger of permanent deletes, which also has who was erased at their request, and the digests of each Activity log.

## Before

1. **Close the app**: stop the web server, the scheduler and the queue workers, and leave them stopped. Write down the time. On each server (`aws ssm start-session --target <its id>`):

   ```bash
   sudo systemctl stop recordant-web recordant-mail recordant-export recordant-schedule recordant-restore-check.timer
   ```

   and on the worker:

   ```bash
   sudo systemctl --user --machine recordant@ stop recordant-scan recordant-read recordant-pictures recordant-ai
   ```
2. **Keep the old database** as it is. Restore into a new one.
3. **Note the moment of the backup** with its time zone, such as `2026-12-27T10:00:00+08:00`.

## Make the restored database

Choose where it comes from:

| What happened | Take |
|---|---|
| Someone or something changed or deleted records, or the database is damaged | A moment of the last 35 days, to the minute (A) |
| The database and what AWS keeps with it are gone, and the account is ours | The newest daily copy of the last 7 days, in the vault of this account (B) |
| The account or the region is lost | The locked copies in the backup account, in the other region: 35 days, and the first of each month for 120 (C) |

The names below are production's; staging's end in `-staging`. What it is and who reaches it must be the same as before, so read these first:

```bash
aws rds describe-db-instances --db-instance-identifier recordant-production --query 'DBInstances[0].{subnets:DBSubnetGroup.DBSubnetGroupName,groups:VpcSecurityGroups[].VpcSecurityGroupId,settings:DBParameterGroups[].DBParameterGroupName,key:KmsKeyId}'
```

**A. A moment.** Take the last minute at which all was well:

```bash
aws rds restore-db-instance-to-point-in-time --source-db-instance-identifier recordant-production --target-db-instance-identifier recordant-production-restored --restore-time 2026-12-27T02:00:00Z --db-subnet-group-name recordant-production --vpc-security-group-ids <groups> --db-parameter-group-name <settings> --no-publicly-accessible --deletion-protection --enable-cloudwatch-logs-exports postgresql --backup-retention-period 35 --manage-master-user-password --master-user-secret-kms-key-id <key>
```

**B. The newest daily copy.** Find it, ask AWS what it restores it with, change the name, the network and the settings in that file to those above, and start:

```bash
aws backup list-recovery-points-by-backup-vault --backup-vault-name recordant-production --by-resource-type RDS --query 'sort_by(RecoveryPoints,&CreationDate)[-1].RecoveryPointArn'
```

```bash
aws backup get-recovery-point-restore-metadata --backup-vault-name recordant-production --recovery-point-arn <arn> --query RestoreMetadata > restore.json
```

```bash
aws backup start-restore-job --recovery-point-arn <arn> --iam-role-arn arn:aws:iam::<account>:role/recordant-production-restore --metadata file://restore.json
```

The Original files come back the same way, with `S3` in place of `RDS`. Usually they need not: storage keeps what was removed or written over for 35 days.

**C. The locked copies.** Only the backup account opens that vault. When this account still works, sign in there and copy the newest one into this account's vault, which has to let it in first (`aws backup put-backup-vault-access-policy`, with `backup:CopyIntoBackupVault` for the backup account), and go on with B:

```bash
aws backup start-copy-job --recovery-point-arn <arn> --source-backup-vault-name recordant-production --destination-backup-vault-arn arn:aws:backup:ap-southeast-1:<account>:backup-vault:recordant-production --iam-role-arn <a role of the backup account that may copy>
```

When it does not, everything is built again from `infrastructure/` in another account or region, with the copies restored there in place of a new database. That is the yearly rebuild (D-085); its first time writes its steps here.

**Look at it before anyone relies on it.** Wait until it says `available`, and then on the web server, as the app's own user with the app's settings:

```bash
sudo systemd-run --pipe --wait --uid=recordant --property=EnvironmentFile=/etc/recordant/settings --working-directory=/opt/recordant/current /opt/recordant/current/recordant restore:check <its address> --any-age
```

It changes nothing in the copy, and writes down in the database the app has now what it found. `--any-age` is for a moment that you chose: without it, a copy older than 36 hours does not pass. What it finds has to be explained first. When the old database is gone, it has nothing to compare with: leave this out, and `restore:finish` checks the Activity logs.

**Put it in the old one's place.** With the name goes the address, so no setting changes:

```bash
aws rds modify-db-instance --db-instance-identifier recordant-production --new-db-instance-identifier recordant-production-old --apply-immediately
```

```bash
aws rds modify-db-instance --db-instance-identifier recordant-production-restored --new-db-instance-identifier recordant-production --apply-immediately
```

OpenTofu still knows the old one. Have it know the new one before the next `apply`: `tofu state rm aws_db_instance.here`, then `tofu import aws_db_instance.here recordant-production`, then read `plan` until it changes nothing.

## The steps

The restored database has the old one's name and address by now, so the app reaches it with the settings it has. Leave the app closed. The commands run on the web server, as [ON-CALL.md](ON-CALL.md#a-command-of-ours-on-a-server) says; the first two steps need the database owner's login instead, from the computer that releases ([infrastructure/README.md](../../infrastructure/README.md)).

1. Have the database measure itself (`ANALYZE`), from our own computer, as `migrate` does. Without it, a large company's pages are very slow (D-174):

   ```bash
   scripts/infrastructure.py analyze production
   ```

2. Run the migrations, when the app is newer than the backup. From the folder of the release that is current:

   ```bash
   scripts/infrastructure.py migrate production
   ```

3. Finish the restore. The reason is read by each company's admins, so write it for them:

   ```bash
   recordant restore:finish 2026-12-27T10:00:00+08:00 "A disk failed on December 27"
   ```

   For each company it checks the Activity log against its digests, says in that log that there was a restore and what it lost, ends the share links, the upload links and the access of people outside from before the backup, turns AI help off, and deletes again what was deleted since the backup. If a fault of ours deleted something, leave that out with `--leave=` and its id. Running the command again does no harm.

   It ends with an error when something needs a person:
   - **"was deleted and is there again"**: it cannot be deleted as it is at that moment, such as a Version that was the Official one then. Decide with the company, by hand, before they sign in.
   - **"its Activity log is not as it was, apart from the restore"**: treat it as an incident (W8.4). Keep both databases as they are.

4. Start the scan worker, which removes the files of what was deleted again, and ask it to read every file:

   ```bash
   recordant fixity:check --all
   ```

   When it is done, which `server:status` shows by an empty queue `scan`, `fixity:report` says whether a file is missing. [FIXITY-PROCEDURE.md](FIXITY-PROCEDURE.md) says how one is put back.
5. Open the app.

## Whether a backup would come back

On the 3rd of each month at 03:00 in Manila, AWS restores the newest copy of the database and of the Original files beside the real ones. Within the hour or so after each is there, the web server looks at it (`recordant-restore-check`), and AWS deletes both again.

- **The database** (`restore:check`): it is no older than 36 hours; the app's login has no more rights than it should; every table still keeps companies apart; every company is there; and each Activity log is as it was written, up to at least the last fingerprint kept outside the database on the day before.
- **The files** (`restore:sample`): five of each company, chosen anew each time, have the fingerprint the database has of them.

We are told when a copy is not whole, when AWS could not make one, and when none was found whole for 40 days. To have it done again after a repair, start a restore as in B under a name of its own and look at it with `restore:check`. For the files, `restore:note files whole` writes down what a person found.

What was found is in the web server's log (`journalctl -u recordant-restore-check`) and in AWS Backup, under Restore testing. The table `restore_checks` has every check: it is the record that a drill or an auditor asks for.

This does not take the place of the drill of half a day each quarter, which also tries the people, this page and the time it takes (D-085). Write each down below.

| Date | Who | From what moment | How long | What went wrong |
|---|---|---|---|---|
| | | | | |

## After

- **Tell each company** the moment of the backup and what to enter again. Losing data may be a personal data breach with 72 hours to report it: the incident procedure decides (W8.4).
- **Ask about the last minutes.** A permanent delete reaches the ledger within a minute. One made in the minute before the database was lost may be missing, so ask an admin who deleted something then to look.
- **Legal holds** (W11.2). Run `holds:lock --again` with the web app's database login, so that storage holds what the database now says. Ask each company's admins whether they placed or released a hold after the backup: one placed since then has to be placed again. What was deleted before is deleted again, whatever a hold says.
- **Share links** (W12.1). The command ends every link made before the backup, because one that was ended since would open its Document again. Tell each company that shares: its people make new ones, and the Activity log says for whom each was.
- **AI help** (W14.1). The command turns it off in every company, because an admin may have turned it off since the backup. Tell each company that used it: an admin turns it on again.
- **Upload links** (W12.3). The command ends every one made before the backup, because one that was used since would take files again. Whoever made one makes another.
- **Scan to email** (W10.4). An address that was replaced or stopped after the backup works again, and a sender that was removed is approved again. Ask each company's admins to look at the page Scan to email. Emails that arrived since the backup and were still held are in their bucket and are held again. Those whose files were taken since are lost like every other upload: they have to be sent again.
- **People outside the company** (W12.2). The command ends the access of everyone who had the client portal at the time of the backup, because one who was shut out since would be let in again. Each company's admins invite them again, and open the Folders to them again.
- **Connections** (W15.1). One that was ended after the backup works again. Ask each company's admins to look at their Connections page before anything else and to end what they do not know.
- **Files without a row** are uploads that were lost with the restore. The nightly sweep removes files older than 7 days, so look at `storage:sweep --report-only` within that time if a company asks for one.
- Write down what happened, and how long each step took.
