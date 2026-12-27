# OCR benchmark: how to gather the pages and run it

For whoever gathers the pages (CT-10) and for the owner, who says what is good enough (D-050, D-068, W4.8). The program is ready; it needs the pages.

**What it answers:** when someone scans a paper, does Search find it again by a number, a name or a word on it?

## 1. Gather the pages

About 240, **none of them a client's** (D-009). Made-up or public pages are best; on our own papers, cover personal data first.

| Set | Pages | From |
|---|---:|---|
| Thermal receipts | 30 | Our own, with the consent of whoever is named |
| BIR forms, filled in | 30 | Blank forms from bir.gov.ph, filled in with made-up data, printed and scanned |
| Contracts and letters | 30 | Made up, printed and scanned |
| Filipino and Taglish letters | 30 | Made up, or public notices |
| Cebuano | 10 | Public notices of a city or municipality |
| Court documents | 30 | Public decisions, printed and scanned again |
| Drawing title blocks | 20 | Made up |
| Phone photos | 50 | Pages of the sets above, photographed with two or three ordinary Android phones |
| Signed and digital PDFs | 10 | Our own; only for finding them |

Keep them in one folder **outside this repository**, which is public.

## 2. Write down what each page says

Two lists, which any spreadsheet saves as CSV. `tests/files/benchmark/` is a small example of the whole.

**`pages.csv`**: one row for each file.

| Column | What goes in it |
|---|---|
| `set` | The set it belongs to, always written the same way |
| `file` | The file's name in the folder: a picture, a PDF or a text file |
| `text` | A text file with what the page says, or empty when it is only to be found |

One person types the text, and a second checks it against the page. A text file may start from what a program read, if both people correct it.

**`searches.csv`**: three to ten rows for each file, with what someone who needs that paper would type.

| Column | What goes in it |
|---|---|
| `file` | As in `pages.csv` |
| `kind` | `Number`, `Name`, `Word` or `Typing mistake` |
| `words` | What is typed: a TIN with and without its dashes, a receipt number, a supplier, "kasunduan" |

`Typing mistake` is counted apart: Search doesn't forgive one yet (W9.4).

## 3. Run it

```bash
scripts/benchmark.sh /path/to/the/folder /path/to/report.md
```

Each page takes a few seconds, so 240 take about half an hour. The report gives, for each set:

- **Searches that found it**, on the first page of results. This is the main score.
- **Words kept**: of the different words on the page, how many Search can find.
- **Wrong letters and words**, and **extra text**, such as noise read as letters.
- **Seconds a page**, on the machine it ran on.

It ends with every search that did not find its file.

## 4. Say what is good enough

About an hour with the owner. Open five to ten pages with different scores, search for each in the app, and mark "good enough to find" or not. Write one bar for each set here, with the date. A set below its bar gets a better reader first (D-049, W14.6).

| Set | Bar | Result | Date |
|---|---|---|---|
| (not set yet) | | | |

## Made-up pages, 27 December 2026

Six made-up pages, which every run of the tests reads. They show that the program works, not how well real pages are read.

| Set | Searches that found it | Words kept | Wrong letters |
|---|---:|---:|---:|
| Filipino and Taglish letters, as text | 24 of 24 | 100% | 0% |
| Invoices, scanned | 18 of 18 | 94.5% | 0.7% |
| The same invoice, as a phone photo | 9 of 9 | 98.2% | 0.5% |
