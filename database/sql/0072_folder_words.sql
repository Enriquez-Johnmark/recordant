-- The words of a Folder's own name are kept, as those of Contacts and Projects
-- are (0069): a report on one person asks for all of them, and working them
-- out took a third of a second for a company with 1,000 Folders (W11.4).

-- squawk-ignore-file adding-field-with-default
-- No company works on the app yet, so the column, which rewrites the table,
-- keeps nobody waiting.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

ALTER TABLE folders ADD COLUMN words tsvector NOT NULL GENERATED ALWAYS AS (words_of(name)) STORED;
