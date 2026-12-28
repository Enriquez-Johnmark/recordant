-- Comments on a Document, with mentions (W10.6, D-230). What someone wrote
-- never changes; it can be deleted, and then only that there was one stays.
-- squawk-ignore-file ban-drop-constraint, constraint-missing-not-valid
-- An entry waits in deletions_due a minute, so that table is small. The checks
-- of notifications are validated in 0087, so that this one holds nobody up.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

CREATE TABLE comments (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    id varchar(26) NOT NULL CHECK (id ~ '^[0-9A-HJKMNP-TV-Z]{26}$'),
    document_id varchar(26) NOT NULL,
    author_id bigint NOT NULL REFERENCES users (id),
    -- What it says; none once it is deleted.
    body text CONSTRAINT comments_body_is_tidy CHECK (text_is_tidy(body, 2000)),
    -- The time itself, not its transaction's: they are read in this order.
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    deleted_at timestamptz,
    -- None when a restore from backup deleted it again.
    deleted_by bigint REFERENCES users (id),
    words tsvector NOT NULL GENERATED ALWAYS AS (words_of(coalesce(body, ''))) STORED,
    PRIMARY KEY (company_id, id),
    CONSTRAINT comments_deleted_say_nothing CHECK (
        (body IS NULL) = (deleted_at IS NOT NULL) AND (deleted_by IS NULL OR deleted_at IS NOT NULL)),
    CONSTRAINT comments_document
        FOREIGN KEY (company_id, document_id) REFERENCES documents (company_id, id) ON DELETE CASCADE
);
CREATE INDEX comments_by_document ON comments (company_id, document_id, created_at, id);

-- Who a comment mentions, whether or not they can read it.
CREATE TABLE comment_mentions (
    company_id varchar(26) NOT NULL REFERENCES companies (id),
    comment_id varchar(26) NOT NULL,
    user_id bigint NOT NULL,
    PRIMARY KEY (company_id, comment_id, user_id),
    CONSTRAINT comment_mentions_comment
        FOREIGN KEY (company_id, comment_id) REFERENCES comments (company_id, id) ON DELETE CASCADE,
    CONSTRAINT comment_mentions_person
        FOREIGN KEY (company_id, user_id) REFERENCES memberships (company_id, user_id) ON DELETE CASCADE
);
CREATE INDEX comment_mentions_by_person ON comment_mentions (company_id, user_id);

ALTER TABLE comments ENABLE ROW LEVEL SECURITY;
ALTER TABLE comments FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON comments TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
ALTER TABLE comment_mentions ENABLE ROW LEVEL SECURITY;
ALTER TABLE comment_mentions FORCE ROW LEVEL SECURITY;
CREATE POLICY company_isolation ON comment_mentions TO recordant_app, recordant_purge
    USING (company_id = app_company_id()) WITH CHECK (company_id = app_company_id());
GRANT SELECT, INSERT (company_id, id, document_id, author_id, body) ON comments TO recordant_app;
GRANT SELECT, INSERT ON comment_mentions TO recordant_app;
GRANT SELECT, DELETE, UPDATE (body, deleted_at, deleted_by) ON comments TO recordant_purge;
GRANT SELECT, DELETE ON comment_mentions TO recordant_purge;
CREATE TRIGGER comments_read_only_while_leaving BEFORE INSERT OR UPDATE OR DELETE ON comments
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();
CREATE TRIGGER comment_mentions_read_only_while_leaving BEFORE INSERT OR UPDATE OR DELETE ON comment_mentions
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_while_leaving();

-- People are told of one, and no longer once it is deleted.
ALTER TABLE notifications
    ADD COLUMN comment_id varchar(26),
    ADD CONSTRAINT notifications_comment
        FOREIGN KEY (company_id, comment_id) REFERENCES comments (company_id, id) ON DELETE CASCADE NOT VALID,
    DROP CONSTRAINT notifications_kind_is_known,
    ADD CONSTRAINT notifications_kind_is_known CHECK (
        kind IN ('filed', 'version_added', 'version_official', 'version_withdrawn', 'expiry', 'review',
                 'commented', 'mentioned')) NOT VALID,
    ADD CONSTRAINT notifications_name_the_comment CHECK (
        (comment_id IS NOT NULL) = (kind IN ('commented', 'mentioned'))) NOT VALID;
-- squawk-ignore require-concurrent-index-creation
CREATE INDEX notifications_by_comment ON notifications (company_id, comment_id) WHERE comment_id IS NOT NULL;
GRANT INSERT (comment_id) ON notifications TO recordant_app;

-- A restore from backup deletes it again (D-199).
ALTER TABLE deletions_due DROP CONSTRAINT deletions_due_kind_check;
ALTER TABLE deletions_due ADD CONSTRAINT deletions_due_kind_check
    CHECK (kind IN ('document', 'version', 'company', 'contact', 'entry', 'fact', 'comment'));

GRANT CREATE ON SCHEMA public TO recordant_purge;
SET LOCAL ROLE recordant_purge;

-- Delete what a comment of the current company says, and whom it mentions;
-- false when someone else did.
CREATE FUNCTION delete_comment(p_comment varchar(26), p_by bigint) RETURNS boolean
    LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
BEGIN
    PERFORM erasure_is_kept('comment', ARRAY[p_comment]);
    UPDATE comments c SET body = NULL, deleted_at = now(), deleted_by = p_by
    WHERE c.company_id = app_company_id() AND c.id = p_comment AND c.deleted_at IS NULL;
    IF NOT FOUND THEN
        RETURN false;
    END IF;
    DELETE FROM comment_mentions m WHERE m.company_id = app_company_id() AND m.comment_id = p_comment;
    DELETE FROM notifications n WHERE n.company_id = app_company_id() AND n.comment_id = p_comment;
    RETURN true;
END
$$;
REVOKE ALL ON FUNCTION delete_comment(varchar, bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION delete_comment(varchar, bigint) TO recordant_app;

RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_purge;
