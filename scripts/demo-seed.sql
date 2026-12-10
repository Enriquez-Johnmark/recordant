-- Demo data for the browser check: one company and one member whose password
-- is "correct horse battery" (bcrypt, cost 10). Run after migrate:fresh.
-- The member enrols an authenticator app on first sign-in.
INSERT INTO users (name, email, password, created_at, updated_at)
VALUES ('Demo User', 'demo@acme.test', :'password_hash', now(), now());
INSERT INTO companies (id, name, slug) VALUES ('01KC0000000000000000DEM001', 'Dela Cruz Trading Corp.', 'dela-cruz');
INSERT INTO memberships (company_id, user_id, role)
SELECT c.id, u.id, 'owner' FROM companies c, users u WHERE c.slug = 'dela-cruz' AND u.email = 'demo@acme.test';
