-- Demo data for the browser check: one company and one member whose password
-- is "correct horse battery" (bcrypt, cost 10). Run after migrate:fresh.
-- The member enrols an authenticator app on first sign-in. Their address is
-- already verified (W1.3), as if they had opened the emailed link.
INSERT INTO users (name, email, password, email_verified_at, created_at, updated_at)
VALUES ('Demo User', 'demo@acme.test', :'password_hash', now(), now(), now());
INSERT INTO companies (id, name, slug) VALUES ('01KC0000000000000000DEM001', 'Dela Cruz Trading Corp.', 'dela-cruz');
SELECT add_preset_roles(id) FROM companies WHERE slug = 'dela-cruz';
INSERT INTO memberships (company_id, user_id, role_id)
SELECT c.id, u.id, r.id FROM companies c JOIN roles r ON r.company_id = c.id AND r.name = 'Admin', users u
WHERE c.slug = 'dela-cruz' AND u.email = 'demo@acme.test';
