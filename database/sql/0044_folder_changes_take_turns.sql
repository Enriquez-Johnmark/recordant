-- Changes to where Folders sit take turns (Q5, D-176).
--
-- A Folder keeps two things worked out from the one above it: whose list it
-- follows and whether it is Confidential. Moves took turns already (0022).
-- A Folder created inside another at the moment that one was marked
-- Restricted or Confidential read it as it was before, and the mark did not
-- see the new Folder: it stayed on the old list, open to people the mark
-- was to keep out. Now a new subfolder, a move and both marks take turns in
-- one company, each reading the Folder above after the one before is saved.
-- The rest of the function is as in 0024.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '10min';

CREATE OR REPLACE FUNCTION place_the_folder() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
    above varchar(26);
    above_confidential boolean := false;
BEGIN
    IF TG_OP = 'UPDATE' AND (NEW.id <> OLD.id OR NEW.company_id <> OLD.company_id) THEN
        RAISE EXCEPTION 'a Folder keeps its id' USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF (TG_OP = 'INSERT' AND NEW.parent_id IS NOT NULL)
       OR (TG_OP = 'UPDATE'
           AND (NEW.parent_id, NEW.restricted, NEW.marked_confidential)
               IS DISTINCT FROM (OLD.parent_id, OLD.restricted, OLD.marked_confidential)) THEN
        PERFORM pg_advisory_xact_lock(hashtextextended('recordant.folders:' || NEW.company_id, 0));
    END IF;
    IF TG_OP = 'UPDATE' AND NEW.parent_id IS DISTINCT FROM OLD.parent_id THEN
        IF EXISTS (
            WITH RECURSIVE up(id, parent_id) AS (
                SELECT f.id, f.parent_id FROM folders f
                WHERE f.company_id = NEW.company_id AND f.id = NEW.parent_id
                UNION
                SELECT f.id, f.parent_id FROM folders f
                JOIN up ON f.company_id = NEW.company_id AND f.id = up.parent_id
            )
            SELECT 1 FROM up WHERE up.id = NEW.id
        ) THEN
            RAISE EXCEPTION 'a Folder cannot go inside itself'
                USING ERRCODE = 'integrity_constraint_violation';
        END IF;
    END IF;
    IF NEW.parent_id IS NOT NULL THEN
        SELECT p.acl_folder_id, p.confidential INTO above, above_confidential
        FROM folders p
        WHERE p.company_id = NEW.company_id AND p.id = NEW.parent_id;
        IF NOT FOUND THEN
            RAISE EXCEPTION 'no Folder % in this company', NEW.parent_id
                USING ERRCODE = 'foreign_key_violation';
        END IF;
    END IF;
    IF NEW.parent_id IS NULL OR NEW.restricted THEN
        NEW.acl_folder_id := NEW.id;
    ELSE
        NEW.acl_folder_id := above;
    END IF;
    NEW.confidential := NEW.marked_confidential OR above_confidential;
    RETURN NEW;
END
$$;
