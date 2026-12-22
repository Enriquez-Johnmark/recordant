-- A Document's page reads the entries about it and its Versions (W2.13,
-- D-158), newest first. The log only grows, and every company's rows are in
-- it, so without this index each opening of a page would read all of it.
CREATE INDEX activity_log_by_subject
    ON activity_log (company_id, subject_id, occurred_at DESC, id DESC);
