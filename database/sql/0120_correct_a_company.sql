-- Our staff correct a company's own record on the console (W1.1, D-264): its
-- name, its registered name and its TIN. What the console's role may change
-- is still named column by column.
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '1min';

GRANT UPDATE (name, legal_name, tin, slug) ON companies TO recordant_console;

GRANT CREATE ON SCHEMA public TO recordant_console;
SET LOCAL ROLE recordant_console;

-- "corrected", "taken" when another company has a name like it, or "missing"
-- when there is none, or its records are deleted.
CREATE FUNCTION console_correct_company(p_id varchar(26), p_name text, p_legal_name text, p_tin text, p_slug text)
    RETURNS text
    LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = public
    AS $$
BEGIN
    UPDATE companies c
    SET name = p_name, legal_name = p_legal_name, tin = p_tin, slug = p_slug, updated_at = now()
    WHERE c.id = p_id AND c.deleted_at IS NULL;
    RETURN CASE WHEN FOUND THEN 'corrected' ELSE 'missing' END;
EXCEPTION WHEN unique_violation THEN
    RETURN 'taken';
END
$$;
REVOKE ALL ON FUNCTION console_correct_company(varchar, text, text, text, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION console_correct_company(varchar, text, text, text, text) TO recordant_app;
RESET ROLE;
REVOKE CREATE ON SCHEMA public FROM recordant_console;
