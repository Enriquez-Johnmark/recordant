-- Why someone can open a Folder, and who can (W2.9, D-154, D-056). Until now
-- folder_access() worked out each person's level and kept the reason to
-- itself. Every way into a Folder is now a row of its own, and the level is
-- the highest of them, so "Why can I open this?" and "Everyone who can open
-- it" read the very rows the check decides by and can never disagree with it.

-- 1. The ways in that a role gives everyone who has it: its grant on the
--    Folder's list, and for a role with `admin`, Manage on every Folder that
--    is not Confidential (D-152), which no list gives (list_id is null).
--    Ranks are folder_access()'s: 1 View, 2 Contribute, 3 Manage. Runs as
--    the caller, like folder_access(), so row-level security keeps it to the
--    company set by the guard.
CREATE FUNCTION folder_role_paths()
    RETURNS TABLE (company_id varchar(26), folder_id varchar(26), role_id varchar(26), via text,
                   list_id varchar(26), level_rank smallint)
    LANGUAGE sql STABLE
    AS $$
    SELECT f.company_id, f.id, g.role_id, 'role', g.folder_id,
           (CASE g.level WHEN 'view' THEN 1 WHEN 'contribute' THEN 2 ELSE 3 END)::smallint
    FROM folders f
    JOIN folder_grants g ON g.company_id = f.company_id AND g.folder_id = f.acl_folder_id
    WHERE g.role_id IS NOT NULL
    UNION ALL
    SELECT f.company_id, f.id, r.id, 'admin', NULL, 3::smallint
    FROM folders f
    JOIN roles r ON r.company_id = f.company_id AND 'admin' = ANY (r.abilities)
    WHERE NOT f.confidential
$$;

-- 2. Every way one person gets into each Folder: their role's, and their own
--    grant on the Folder's list (a grant to a person goes when they leave
--    the company, 0022, so it is always a member's).
CREATE FUNCTION folder_access_paths(p_user bigint)
    RETURNS TABLE (folder_id varchar(26), via text, list_id varchar(26), role_id varchar(26),
                   level_rank smallint)
    LANGUAGE sql STABLE
    AS $$
    SELECT p.folder_id, p.via, p.list_id, p.role_id, p.level_rank
    FROM memberships m
    JOIN folder_role_paths() p ON p.company_id = m.company_id AND p.role_id = m.role_id
    WHERE m.user_id = p_user
    UNION ALL
    SELECT f.id, 'person', g.folder_id, NULL,
           (CASE g.level WHEN 'view' THEN 1 WHEN 'contribute' THEN 2 ELSE 3 END)::smallint
    FROM folder_grants g
    JOIN folders f ON f.company_id = g.company_id AND f.acl_folder_id = g.folder_id
    WHERE g.user_id = p_user
$$;

-- 3. What a person may do in each Folder, as in 0024: the highest way in.
CREATE OR REPLACE FUNCTION folder_access(p_user bigint)
    RETURNS TABLE (folder_id varchar(26), level_rank smallint)
    LANGUAGE sql STABLE
    AS $$
    SELECT p.folder_id, max(p.level_rank)::smallint
    FROM folder_access_paths(p_user) p
    GROUP BY p.folder_id
$$;

REVOKE ALL ON FUNCTION folder_role_paths(), folder_access_paths(bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION folder_role_paths(), folder_access_paths(bigint) TO recordant_app;
