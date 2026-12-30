# When a stored file is not what was stored

**For:** W5.3 in [ROADMAP.md](ROADMAP.md), decision D-196. **Who:** whoever operates the servers.

Recordant reads every Original file again and compares it with the fingerprint (SHA-256) taken when it arrived. Nothing in Recordant changes an Original file. So one that changed or is gone means a mistake with our storage keys, a fault at the storage provider, or someone who should not be there. **Treat it as a security incident until you know which.**

## What happens by itself

- The file is not given out, and no new Version is made of it. Its Document's page says so, and so does its Activity log.
- The company's admins get one email, without the file's name. We get one too, without the company's.
- It is checked again every night. When it is right again, all of this ends by itself, with a second email.

## What to do

The commands run on the web server, as [ON-CALL.md](ON-CALL.md#a-command-of-ours-on-a-server) says. For the files themselves sign in to AWS as one of us: none of the app's own keys can read an earlier version of a file.

Write down each step with its time and your name, in the incident's record and not in a public place.

1. **Find it.** `fixity:report` says which companies have such a file. The scan worker's log has a line "A stored file is not what was stored" with the company, the file's name in storage, and `changed` or `missing`. Several files, or several companies, on one day: stop here and do step 2 for all of them first.
2. **Find out who or what did it, before you change anything.** The bucket keeps every earlier version of a file for 35 days. List the versions of this one and note when each was written and its size. Look in the storage provider's access log for who wrote or deleted it.
   - Someone who should not be there, or nobody can say who: replace the storage keys, and follow the incident plan (W8.4), with its deadlines for telling the National Privacy Commission and the client.
   - Our own mistake: stop what does it.
3. **Get the right file back.** Take the first of these that has it (the copies are made from W7.5 on):
   1. an earlier version in the bucket (35 days);
   2. a daily copy (35 days);
   3. a monthly copy (120 days). Every file is checked within 90 days, so the last good copy is still there when the damage is found.

   Compute the copy's SHA-256 yourself and compare it with `sha256` in the file's row in `original_files`. **Use no other file**, also when it looks the same or the client sends it again.
4. **Put it back** under the same name in storage. Never delete the damaged version by hand: it is evidence, and the bucket removes it after 35 days. Copy it to the incident's record if the incident takes longer.
5. **Check it:** `fixity:check <company>`, then `fixity:report <company>` once the worker has run. It must say that 0 are not as they were stored.
   If its Document is on legal hold, also run `holds:lock --again <company>`: the file you put back is a new one to storage, which does not hold it yet (W11.2).
6. **Tell the company** what happened, which Documents it was about, and that they are as they were. Name a Document in a Confidential folder only to the people who can open it.

**No good copy anywhere:** the file stays as it is and is not given out. Tell the company at once. If they have the document themselves, they upload it as a new Version, which says who added it and when. Nothing is put in the old one's place, and its row and log entries stay.

## After a restore of the storage

Run `fixity:check --all`, which checks every file and not only those that are due. Then run `fixity:report`. Do this before people work in Recordant again.

## When checks are late

The email "Stored files are not being checked" means that at least one file had no check for more than 90 days. Look at the scan worker, at its failed jobs (`storage.check`), and at whether it can read the originals bucket. A night's run stops after 20 hours, and the next one goes on with the files that waited longest.
