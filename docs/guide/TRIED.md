# What was tried for the guide

Every page was done once in the running app, in Chrome on Linux, with a made-up company and made-up people.

| Pages | When | App at |
|---|---|---|
| First steps, all eleven | 2026-12-31 (Manila) | `f7fc1f6` |
| When someone leaves or loses their phone, the answer that only our support can reset it | 2026-12-31 (Manila) | `a2fd0c5` |
| Daily work, all seven | 2026-12-31 (Manila) | `f7fc1f6` |
| Approval, dates and reports, all nine | 2026-12-31 (Manila) | `f7fc1f6` |
| People outside your company, all eight | 2026-12-31 (Manila) | `f7fc1f6` |
| Keeping and deleting records, all seven | 2026-12-31 (Manila) | `f7fc1f6` |
| Short answers, all four | 2026-12-31 (Manila) | `f7fc1f6` |

What was not the real thing:

- **The virus scanner** was the stand-in of `scripts/scanner-stand-in.py`. The file tools and the reader of text were the real ones.
- **The passkey** was made by a device Chrome makes up. The authenticator app's codes were worked out by a script.
- **The phone** was a window of a phone's size, given a picture instead of using a camera. A real iPhone and a real Android phone are still to be tried, as in the [scanner test record](../planning/SCANNER-TEST-RECORD.md).
- **Emails** were read in the log of our mail worker, not in a mailbox.
- **The reminders** of the morning were sent by hand, with the command our server runs every day.
- **The separator sheets** were in a made-up scan of ours (`tests/files/splitting/batch.pdf`); nobody printed one for this.
- **The client’s invitation** was opened by its address with a token we put in the database, because we keep only a hash of the real one; the people outside were other windows of the same Chrome.
- **The practice database** had been loaded from a copy, which gave some of its functions another owner. That was put right before anything was deleted for good.
- **Being signed out** after a while or after 12 hours was not waited for; our tests hold both.
