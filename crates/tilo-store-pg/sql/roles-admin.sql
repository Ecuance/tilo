-- À exécuter par l'administrateur (superutilisateur), hors migration, une fois par cluster.
-- Les migrations créent les rôles caisse_app et caisse_lecture en NOLOGIN ; ce script leur donne
-- LOGIN. Ne jamais versionner de mot de passe : utiliser \password ou un gestionnaire de secrets.
-- Aucun rôle applicatif n'est SUPERUSER, propriétaire, BYPASSRLS, CREATEROLE ni REPLICATION
-- (MS § 3.6, I-INA-02).
ALTER ROLE caisse_app LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;
ALTER ROLE caisse_lecture LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;
-- \password caisse_app
-- \password caisse_lecture
-- Paramètres à ne pas laisser modifier par les rôles applicatifs (PG >= 15) :
REVOKE SET ON PARAMETER session_replication_role FROM PUBLIC;
