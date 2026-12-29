# After a restore from backup

What we do when the database has to go back to an earlier moment (W7.4, D-084, D-199). How to make the restored database itself comes with the hosting (W7.5); this is what follows, and nobody signs in before it is done.

A restore brings back what was deleted since the backup, and loses what was saved since then. The two things outside the database say what those were: the ledger of permanent deletes, which also has who was erased at their request, and the digests of each Activity log.

## Before

1. **Close the app**: stop the web server, the scheduler and the queue workers, and leave them stopped. Write down the time.
2. **Keep the old database** as it is. Restore into a new one.
3. **Note the moment of the backup** with its time zone, such as `2026-12-27T10:00:00+08:00`.

## The steps

Point the app at the restored database, with the web server's own settings, and leave it closed.

1. Update what the database knows of its own size: `ANALYZE`. Without it, a large company's pages are very slow (D-174).
2. Run the migrations, when the app is newer than the backup:

   ```bash
   ./target/release/recordant migrate
   ```

3. Finish the restore. The reason is read by each company's admins, so write it for them:

   ```bash
   ./target/release/recordant restore:finish 2026-12-27T10:00:00+08:00 "A disk failed on December 27"
   ```

   For each company it checks the Activity log against its digests, says in that log that there was a restore and what it lost, ends the share links, the upload links and the access of people outside from before the backup, and deletes again what was deleted since the backup. If a fault of ours deleted something, leave that out with `--leave=` and its id. Running the command again does no harm.

   It ends with an error when something needs a person:
   - **"was deleted and is there again"**: it cannot be deleted as it is at that moment, such as a Version that was the Official one then. Decide with the company, by hand, before they sign in.
   - **"its Activity log is not as it was, apart from the restore"**: treat it as an incident (W8.4). Keep both databases as they are.

4. Start the scan worker, which removes the files of what was deleted again, and ask it to read every file:

   ```bash
   ./target/release/recordant fixity:check --all
   ```

   When it is done, `fixity:report` says whether a file is missing. [FIXITY-PROCEDURE.md](FIXITY-PROCEDURE.md) says how one is put back.
5. Open the app.

## After

- **Tell each company** the moment of the backup and what to enter again. Losing data may be a personal data breach with 72 hours to report it: the incident procedure decides (W8.4).
- **Ask about the last minutes.** A permanent delete reaches the ledger within a minute. One made in the minute before the database was lost may be missing, so ask an admin who deleted something then to look.
- **Legal holds** (W11.2). Run `holds:lock --again` with the web app's database login, so that storage holds what the database now says. Ask each company's admins whether they placed or released a hold after the backup: one placed since then has to be placed again. What was deleted before is deleted again, whatever a hold says.
- **Share links** (W12.1). The command ends every link made before the backup, because one that was ended since would open its Document again. Tell each company that shares: its people make new ones, and the Activity log says for whom each was.
- **Upload links** (W12.3). The command ends every one made before the backup, because one that was used since would take files again. Whoever made one makes another.
- **People outside the company** (W12.2). The command ends the access of everyone who had the client portal at the time of the backup, because one who was shut out since would be let in again. Each company's admins invite them again, and open the Folders to them again.
- **Connections** (W15.1). One that was ended after the backup works again. Ask each company's admins to look at their Connections page before anything else and to end what they do not know.
- **Files without a row** are uploads that were lost with the restore. The nightly sweep removes files older than 7 days, so look at `storage:sweep --report-only` within that time if a company asks for one.
- Write down what happened, and how long each step took.
