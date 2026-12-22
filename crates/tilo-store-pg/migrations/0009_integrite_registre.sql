-- Tilo — intégrité du registre fiscal : défense en profondeur complétée (audit du 2026-12-22).
-- Source : docs/conception/inalterabilite-jet.md § 3.3 (triggers de chaque partition, I-INA-03),
-- docs/conception/modele-stockage.md § 7.2 et § 7.3 (refus, quarantaine).
-- Exigences : LEG-INALT-01 (ajout seul), INV-INALT-01, INV-INALT-02, TECH-JET-01.
-- Aucune donnée existante n'est modifiée.

-- ============ TRUNCATE direct d'une partition (LEG-INALT-01) ============
-- PostgreSQL clone sur les partitions les triggers de ligne, pas les triggers d'instruction :
-- « TRUNCATE fiscal.enregistrement_transaction_defaut » échappait à t_no_trunc de la table mère.
-- Toute future partition doit appeler cette fonction à sa création.
CREATE FUNCTION fiscal.proteger_partition(p_partition REGCLASS) RETURNS void
LANGUAGE plpgsql SET search_path = fiscal, pg_temp AS $f$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_trigger WHERE tgrelid = p_partition AND tgname = 't_no_trunc') THEN
    EXECUTE format('CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON %s
                    FOR EACH STATEMENT EXECUTE FUNCTION fiscal.interdit()', p_partition);
  END IF;
END $f$;
REVOKE ALL ON FUNCTION fiscal.proteger_partition(REGCLASS) FROM PUBLIC;

SELECT fiscal.proteger_partition(p)
  FROM unnest(ARRAY['fiscal.enregistrement_trace', 'fiscal.enregistrement_transaction',
                    'fiscal.enregistrement_trace_defaut',
                    'fiscal.enregistrement_transaction_defaut']::regclass[]) AS p;

-- ============ Un enregistrement scellé ne reçoit plus rien après coup ============
-- Vrai si la position (source, seq) a été ajoutée à la chaîne par la transaction courante.
CREATE FUNCTION fiscal.position_de_cette_transaction(p_source TEXT, p_seq BIGINT) RETURNS BOOLEAN
LANGUAGE sql STABLE SET search_path = fiscal, pg_temp AS $f$
  SELECT EXISTS (SELECT 1 FROM fiscal.chaine_index c
                  WHERE c.source_id = p_source AND c.seq = p_seq
                    AND c.xmin = pg_current_xact_id()::xid);
$f$;

-- La ligne complète reprend exactement l'index de chaîne, une seule fois (la clé primaire, qui
-- contient classe et mois, admettait une seconde ligne pour un même (source, seq)).
CREATE FUNCTION fiscal.controler_enregistrement() RETURNS trigger
LANGUAGE plpgsql SET search_path = fiscal, pg_temp AS $f$
BEGIN
  IF NOT fiscal.position_de_cette_transaction(NEW.source_id, NEW.seq) THEN
    RAISE EXCEPTION 'INV-INALT-01 : ajout tardif à % / %', NEW.source_id, NEW.seq;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM fiscal.chaine_index c
                  WHERE c.source_id = NEW.source_id AND c.seq = NEW.seq AND c.hash = NEW.hash
                    AND c.type_enr = NEW.type_enr AND c.num_doc = NEW.num_doc
                    AND c.prev_hash = NEW.prev_hash
                    AND c.prev_type_hash IS NOT DISTINCT FROM NEW.prev_type_hash) THEN
    RAISE EXCEPTION 'INV-INALT-01 : % / % différent de l''index de chaîne', NEW.source_id, NEW.seq;
  END IF;
  IF EXISTS (SELECT 1 FROM fiscal.enregistrement e
              WHERE e.source_id = NEW.source_id AND e.seq = NEW.seq) THEN
    RAISE EXCEPTION 'INV-INALT-02 : % / % déjà enregistré', NEW.source_id, NEW.seq;
  END IF;
  RETURN NEW;
END $f$;
CREATE TRIGGER t_conforme BEFORE INSERT ON fiscal.enregistrement
  FOR EACH ROW EXECUTE FUNCTION fiscal.controler_enregistrement();

-- Signatures d'émetteur : seulement avec l'enregistrement. Une sur-signature (migration
-- d'algorithme, MS § 4.5) ou un témoin peut venir plus tard, mais d'une clé de serveur.
CREATE FUNCTION fiscal.controler_signature() RETURNS trigger
LANGUAGE plpgsql SET search_path = fiscal, pg_temp AS $f$
BEGIN
  IF fiscal.position_de_cette_transaction(NEW.source_id, NEW.seq) THEN
    RETURN NEW;
  END IF;
  IF NEW.role = 'EMETTEUR' OR NOT EXISTS (
       SELECT 1 FROM fiscal.cle_source k JOIN fiscal.source s USING (source_id)
        WHERE k.key_id = NEW.key_id AND s.nature IN ('SRV_ETAB','SRV_ASSUJETTI')) THEN
    RAISE EXCEPTION 'INV-INALT-01 : signature % ajoutée après coup à % / %',
      NEW.role, NEW.source_id, NEW.seq;
  END IF;
  RETURN NEW;
END $f$;
CREATE TRIGGER t_conforme BEFORE INSERT ON fiscal.signature
  FOR EACH ROW EXECUTE FUNCTION fiscal.controler_signature();

REVOKE ALL ON FUNCTION fiscal.position_de_cette_transaction(TEXT, BIGINT),
  fiscal.controler_enregistrement(), fiscal.controler_signature() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION fiscal.position_de_cette_transaction(TEXT, BIGINT) TO caisse_app;

-- ============ Refus répétés : une pièce et un événement par anomalie ============
-- empreinte = SHA-512 de l'enregistrement en cause (en-tête, canon, hash, signatures), ou du lot
-- reçu si aucun n'est désigné : un poste qui renvoie le même refus n'ajoute plus rien. NULL pour
-- les pièces antérieures à cette migration.
ALTER TABLE fiscal.quarantaine
  ADD COLUMN empreinte BYTEA CHECK (empreinte IS NULL OR octet_length(empreinte) = 64);
CREATE UNIQUE INDEX quarantaine_unique ON fiscal.quarantaine (source_id, motif_code, empreinte);

-- NON_PRIS_EN_CHARGE : type, code JET ou version que ce serveur ne connaît pas encore, dans un
-- enregistrement bien signé (poste mis à jour avant le serveur). Ce n'est pas une altération.
ALTER TABLE fiscal.quarantaine DROP CONSTRAINT quarantaine_motif_code_check;
ALTER TABLE fiscal.quarantaine ADD CONSTRAINT quarantaine_motif_code_check
  CHECK (motif_code IN ('FORK','INVALIDE','NON_PRIS_EN_CHARGE'));

-- Trous signalés au JET serveur (TROU_DETECTE) : un seul événement tant que la position attendue
-- n'a pas été reçue.
CREATE TABLE fiscal.trou_signale (
  source_id      TEXT   NOT NULL REFERENCES fiscal.source,
  attendu        BIGINT NOT NULL CHECK (attendu >= 1),
  jet_source_id  TEXT   NOT NULL,
  jet_seq        BIGINT NOT NULL,
  PRIMARY KEY (source_id, attendu),
  FOREIGN KEY (jet_source_id, jet_seq) REFERENCES fiscal.chaine_index (source_id, seq)
);
CREATE TRIGGER t_no_upd_del BEFORE UPDATE OR DELETE ON fiscal.trou_signale
  FOR EACH ROW EXECUTE FUNCTION fiscal.interdit();
CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON fiscal.trou_signale
  FOR EACH STATEMENT EXECUTE FUNCTION fiscal.interdit();
REVOKE ALL ON fiscal.trou_signale FROM PUBLIC;
GRANT SELECT, INSERT ON fiscal.trou_signale TO caisse_app;
GRANT SELECT ON fiscal.trou_signale TO caisse_lecture;
