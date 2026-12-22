-- Migration 0017 : schéma du back-office créé par la migration (ARC-01, I-INA-02).
--
-- Le back-office range ses tables de gestion (comptes, sessions, propositions) dans le schéma
-- `backoffice`. Il le créait lui-même à l'ouverture de ses connexions, ce qui exige CREATE sur la
-- base : caisse_app ne l'a pas, et ne doit pas l'avoir. Le schéma vient donc d'ici, avec les seuls
-- droits dont le back-office a besoin. Ses tables ne sont ni fiscales ni en ajout seul ; il les
-- crée et les fait évoluer par ses propres migrations, d'où CREATE sur ce schéma, et lui seul.
--
-- Aucun droit sur les schémas fiscaux ne change.
CREATE SCHEMA IF NOT EXISTS backoffice;
REVOKE ALL ON SCHEMA backoffice FROM PUBLIC;
GRANT USAGE, CREATE ON SCHEMA backoffice TO caisse_app;

-- Installation existante : tables déjà créées par le rôle de migration.
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA backoffice TO caisse_app;
GRANT USAGE, SELECT, UPDATE ON ALL SEQUENCES IN SCHEMA backoffice TO caisse_app;
ALTER DEFAULT PRIVILEGES IN SCHEMA backoffice
  GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO caisse_app;
ALTER DEFAULT PRIVILEGES IN SCHEMA backoffice
  GRANT USAGE, SELECT, UPDATE ON SEQUENCES TO caisse_app;
