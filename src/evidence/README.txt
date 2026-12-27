EVIDENCE PACK
{title}, Version {number}
{company}, made {made} by {by}

This pack helps you show where a file came from and that it has not changed
since it was put in Recordant. What it is worth is for a court or an office to
decide, and it says nothing about whether what the file states is true. It is
no certified copy, and it is not legal advice.

original/               The file, exactly as it was stored.
about.txt               What Recordant knows of the file, with its SHA-256.
checks.csv              Each time the stored file was compared with that
                        SHA-256, and what came of it.
activity.csv            What happened to the Document, oldest first, as far as
                        the person who made this pack may read it. It says who
                        opened the file, and from where, so share it with care.
how-files-are-kept.txt  How Recordant receives, keeps and checks files.
affidavit-draft.rtf     A draft for your lawyer to change and finish. Nobody
                        should sign it as it is.
SHA256SUMS              The SHA-256 of everything here.

CHECK THE FILE YOURSELF

A SHA-256 is a number worked out from every byte of a file. Two files with the
same one are the same file. Work it out again from the file in original/, and
compare it with the one in about.txt:

  Windows   certutil -hashfile "the file" SHA256
  Mac       shasum -a 256 "the file"
  Linux     sha256sum "the file"

Times are Philippine time.
