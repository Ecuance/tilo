-- Tilo — synchronisation poste → serveur : accusés de réception et blocage de source.
-- Source : docs/conception/modele-stockage.md § 7.2 (étapes 5-6), § 7.3 (idempotence, fork,
-- blocage 423), ADR 0002 (registre monotone). Exigences : LEG-INALT-01 (ajout seul),
-- INV-INALT-02/10, CLAUDE.md règles 1 et 8.

-- Index des accusés de réception (projection, hors preuve) : l'accusé lui-même est un
-- enregistrement ACCUSE_RECEPTION de la chaîne serveur (fiscal.enregistrement, classe TRACE).
-- Un renvoi idempotent de même a_seq renvoie l'accusé d'origine (MS § 7.3).
CREATE TABLE fiscal.accuse_lot (
  source_id      TEXT   NOT NULL REFERENCES fiscal.source,
  de_seq         BIGINT NOT NULL CHECK (de_seq >= 1),
  a_seq          BIGINT NOT NULL CHECK (a_seq >= de_seq),
  serveur_id     TEXT   NOT NULL,
  serveur_seq    BIGINT NOT NULL,
  PRIMARY KEY (source_id, a_seq),
  FOREIGN KEY (source_id, a_seq) REFERENCES fiscal.chaine_index (source_id, seq),
  FOREIGN KEY (serveur_id, serveur_seq) REFERENCES fiscal.chaine_index (source_id, seq)
);

-- Blocages de source (fork, rollback, révocation) : chaque blocage cite l'événement JET serveur
-- SOURCE_BLOQUEE qui le décide. Le déblocage (SOURCE_DEBLOQUEE, intervention humaine) viendra
-- par ajout, jamais par modification.
CREATE TABLE fiscal.blocage_source (
  id             BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  source_id      TEXT   NOT NULL REFERENCES fiscal.source,
  motif          TEXT   NOT NULL,
  jet_source_id  TEXT   NOT NULL,
  jet_seq        BIGINT NOT NULL,
  bloque_le      TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
  FOREIGN KEY (jet_source_id, jet_seq) REFERENCES fiscal.chaine_index (source_id, seq)
);

DO $$
DECLARE t TEXT;
BEGIN
  FOREACH t IN ARRAY ARRAY['accuse_lot','blocage_source'] LOOP
    EXECUTE format('CREATE TRIGGER t_no_upd_del BEFORE UPDATE OR DELETE ON fiscal.%I
                    FOR EACH ROW EXECUTE FUNCTION fiscal.interdit()', t);
    EXECUTE format('CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON fiscal.%I
                    FOR EACH STATEMENT EXECUTE FUNCTION fiscal.interdit()', t);
  END LOOP;
END $$;

-- Monotonie des têtes, complétée : le seul autre changement admis est le passage de
-- bloquee = false à true, depuis fiscal.bloquer_source() uniquement (variable de transaction
-- caisse.blocage), sans toucher à la position ni au hash de tête.
CREATE OR REPLACE FUNCTION fiscal.tete_monotone() RETURNS trigger
LANGUAGE plpgsql SET search_path = fiscal, pg_temp AS $f$
BEGIN
  IF TG_OP <> 'UPDATE' THEN
    RAISE EXCEPTION 'registre monotone % : % interdit', TG_TABLE_NAME, TG_OP;
  END IF;
  IF TG_TABLE_NAME = 'tete_chaine' THEN
    IF current_setting('caisse.blocage', true) IS NOT DISTINCT FROM NEW.source_id THEN
      IF NOT OLD.bloquee AND NEW.bloquee AND NEW.dernier_seq = OLD.dernier_seq
         AND NEW.dernier_hash = OLD.dernier_hash THEN
        RETURN NEW;
      END IF;
      RAISE EXCEPTION 'tete_chaine : blocage seulement (bloquee false → true)';
    END IF;
  END IF;
  IF current_setting('caisse.avance_tete', true) IS DISTINCT FROM
     (NEW.source_id || ':' || (SELECT max(seq) FROM fiscal.chaine_index
                               WHERE source_id = NEW.source_id)) THEN
    RAISE EXCEPTION 'registre monotone % : mise à jour hors avancement de chaîne', TG_TABLE_NAME;
  END IF;
  -- IF imbriqués : PL/pgSQL résout tous les champs de NEW d'une expression (voir 0001).
  IF TG_TABLE_NAME = 'tete_chaine' THEN
    IF NEW.dernier_seq <> OLD.dernier_seq + 1 OR NEW.bloquee <> OLD.bloquee THEN
      RAISE EXCEPTION 'tete_chaine : avance d''un pas seulement';
    END IF;
  ELSIF NEW.dernier_num_doc <> OLD.dernier_num_doc + 1 THEN
    RAISE EXCEPTION 'tete_compteur : avance d''un pas seulement';
  END IF;
  RETURN NEW;
END $f$;

-- Bloque une source (MS § 7.3) : inscrit le blocage, qui cite le JET serveur SOURCE_BLOQUEE déjà
-- inséré dans la même transaction, puis passe la tête en bloquee = true. Idempotent sur la tête.
CREATE FUNCTION fiscal.bloquer_source(p_source TEXT, p_motif TEXT, p_jet_source TEXT,
                                      p_jet_seq BIGINT)
RETURNS BIGINT
LANGUAGE plpgsql SECURITY DEFINER SET search_path = fiscal, pg_temp AS $f$
DECLARE v_id BIGINT;
BEGIN
  IF NOT EXISTS (SELECT 1 FROM fiscal.chaine_index c JOIN fiscal.source s USING (source_id)
                  WHERE c.source_id = p_jet_source AND c.seq = p_jet_seq AND c.type_enr = 'JET'
                    AND s.nature IN ('SRV_ETAB','SRV_ASSUJETTI')) THEN
    RAISE EXCEPTION 'blocage de % sans événement JET serveur %/%', p_source, p_jet_source,
                    p_jet_seq;
  END IF;
  INSERT INTO fiscal.blocage_source (source_id, motif, jet_source_id, jet_seq)
       VALUES (p_source, p_motif, p_jet_source, p_jet_seq) RETURNING id INTO v_id;
  PERFORM 1 FROM fiscal.tete_chaine WHERE source_id = p_source AND NOT bloquee FOR UPDATE;
  IF FOUND THEN
    PERFORM set_config('caisse.blocage', p_source, true);
    UPDATE fiscal.tete_chaine SET bloquee = true WHERE source_id = p_source;
    PERFORM set_config('caisse.blocage', '', true);
  END IF;
  RETURN v_id;
END $f$;

REVOKE ALL ON fiscal.accuse_lot, fiscal.blocage_source FROM PUBLIC;
REVOKE ALL ON FUNCTION fiscal.bloquer_source(TEXT, TEXT, TEXT, BIGINT) FROM PUBLIC;
GRANT SELECT, INSERT ON fiscal.accuse_lot TO caisse_app;
GRANT SELECT ON fiscal.blocage_source TO caisse_app;
GRANT SELECT ON fiscal.accuse_lot, fiscal.blocage_source TO caisse_lecture;
GRANT EXECUTE ON FUNCTION fiscal.bloquer_source(TEXT, TEXT, TEXT, BIGINT) TO caisse_app;
