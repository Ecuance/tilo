-- Migration 0025 : tables du back-office remises au rôle applicatif (ARC-01, I-INA-02).
--
-- Le back-office crée et fait évoluer ses tables par ses propres migrations, sous caisse_app (0017).
-- Sur une installation plus ancienne, elles appartiennent au rôle qui les a créées, et PostgreSQL
-- réserve ALTER TABLE au propriétaire : la mise à jour suivante du back-office échouerait. Elles
-- passent donc à caisse_app. Aucune n'est fiscale ; aucun droit sur un schéma fiscal ne change.
DO $$
DECLARE
  objet RECORD;
  accorde BOOLEAN := FALSE;
BEGIN
  IF NOT EXISTS (
    SELECT 1 FROM pg_class c WHERE c.relnamespace = 'backoffice'::regnamespace
      AND c.relkind IN ('r', 'p', 'S', 'v') AND c.relowner <> 'caisse_app'::regrole
  ) THEN
    RETURN;
  END IF;
  -- Donner un objet à un rôle exige de pouvoir l'endosser ; un rôle de migration qui n'est pas
  -- superutilisateur ne le reçoit que le temps de cette migration.
  IF NOT pg_has_role(current_user, 'caisse_app', 'SET') THEN
    EXECUTE format('GRANT caisse_app TO %I', current_user);
    accorde := TRUE;
  END IF;
  FOR objet IN
    SELECT c.relname, c.relkind FROM pg_class c
    WHERE c.relnamespace = 'backoffice'::regnamespace AND c.relkind IN ('r', 'p', 'S', 'v')
      AND c.relowner <> 'caisse_app'::regrole
      -- La séquence d'une colonne suit sa table.
      AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = 'pg_class'::regclass
                        AND d.objid = c.oid AND d.deptype IN ('a', 'i') AND c.relkind = 'S')
  LOOP
    EXECUTE format('ALTER %s backoffice.%I OWNER TO caisse_app',
      CASE objet.relkind WHEN 'S' THEN 'SEQUENCE' WHEN 'v' THEN 'VIEW' ELSE 'TABLE' END,
      objet.relname);
  END LOOP;
  IF accorde THEN
    EXECUTE format('REVOKE caisse_app FROM %I', current_user);
  END IF;
END $$;
