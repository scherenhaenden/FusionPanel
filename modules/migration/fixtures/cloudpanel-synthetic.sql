-- Synthetic CloudPanel-shaped data for parser and planning tests only.
-- This is not a CloudPanel export.
CREATE TABLE setting (name TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE site (id INTEGER PRIMARY KEY, domain_name TEXT NOT NULL, php_version TEXT);
CREATE TABLE database (id INTEGER PRIMARY KEY, database_name TEXT NOT NULL, site_id INTEGER REFERENCES site(id));
CREATE TABLE user (id INTEGER PRIMARY KEY, user_name TEXT NOT NULL, role TEXT);
INSERT INTO setting VALUES ('version', '2.4.1');
INSERT INTO site VALUES (1, 'alpha.example.test', '8.2'), (2, 'beta.example.test', '8.3');
INSERT INTO database VALUES (10, 'alpha_app', 1), (11, 'alpha_reports', 1), (12, 'beta_app', 2);
INSERT INTO user VALUES (100, 'fixture_admin', 'admin'), (101, 'fixture_operator', 'user');
