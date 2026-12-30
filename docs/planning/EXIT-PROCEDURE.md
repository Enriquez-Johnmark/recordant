# When a company leaves

What we do from the day a contract ends until the certificate is sent (W7.3, D-083, D-200). Three moments matter: the end of the contract, 30 days later, and 7 days after that.

| When | What | Who |
|---|---|---|
| The contract ends | "End contract" in the staff console | Our staff |
| In the next days | The export, handed over to the company | Whoever operates the servers |
| 30 days after the end | The company's people can no longer read | |
| Within 7 days after that | `company:delete`, and the certificate sent | Whoever operates the servers |

## The contract ends

1. Agree the day with the company in writing, and who gets the export and the certificate. After the delete we have no address of theirs left.
2. On that day, press **End contract** beside the company in the staff console. It asks for your password. From then on its people sign in, read and download, every page says until when, and nothing can be changed. An admin of the company can still deactivate people.
3. If it was a mistake, or they stay after all, press **Continue contract**. That works until the records are deleted.

## The export

On the worker, with the worker's settings but the web app's database login ([README.md](../../README.md#run-it) says why). On a server the app is `/opt/recordant/current/recordant`. First find the company's id, which no page shows, with the web app's login:

```bash
psql "$DATABASE_URL" -c "SELECT id, name FROM console_companies()"
```

The admin named is the one who asked:

```bash
./target/release/recordant company:export 01JX... /mnt/exports/reyes-law admin@example.com "Leaving on 31 January"
```

An admin of the company whose role exports can also make it without us, on the Export page of the Company settings, until the last of the 30 days (W9.6, D-212). Once they have downloaded it, it counts as the export. For a very large company, make it with the command.

Hand it over, and ask the company to open it and say that it is complete, before the 30 days are over. An export made before the contract ended does not count, because something may have changed after it. How it is handed over is settled with the hosting (CT-08).

## The delete

Nothing deletes a company by itself. If nobody has done it 5 days after the 30, we get an email, which leaves 2 days.

1. Check that the company has its export, and that no law, dispute or authority asks us to keep the records. If one does, stop and ask the owner.
2. On the worker, with the same settings as the export. The name is typed exactly as the console shows it:

   ```bash
   ./target/release/recordant company:delete 01JX... "Reyes Law Office" /mnt/exports/reyes-law-certificate.txt
   ```

   It refuses before the 30 days are over, and when no export was made since the contract ended. When the company does not want one, and said so in writing, add `--without-export`.

   It also refuses while a legal hold is in force, and names it. A hold says that someone needs these records kept: ask the company. When it says in writing that they may go all the same, add `--despite-holds`.

   It deletes the rows first, then every copy of every file, looks for what is left, and writes the certificate only when nothing is. If it stops halfway, such as when the storage does not answer, run it again: it goes on where it stopped.
3. Delete our own copy of the export.
4. Read the certificate, sign it and send it. It names the day the last backup with these records expires, 120 days after the delete.
5. Look in the console: the company says **Deleted**, with the day.

## After

- **A restore from backup** within those 120 days brings the company back for a moment. `restore:finish` deletes it again, because the ledger has it ([RESTORE-PROCEDURE.md](RESTORE-PROCEDURE.md)), and says so beside its name. Then run `company:delete` once more, with a new file for the certificate: it removes any file that came back too.
- **What we keep**: its name and these dates, our Security log for 2 years, and the fingerprints of its Activity log for 10 years. The certificate says so.
- **People who belonged to no other company**, the clients who had only its client portal among them, cannot sign in any more. Their accounts are emptied (D-261).
