-- Migration 0007 : factures sur demande (lot N ; F-DOC-01 à F-DOC-03, F-CLI-02, TECH-EINV-02).
--
-- L'enregistrement fiscal est le `FACTURE` scellé de la chaîne serveur `SRV-<etab>`
-- (fiscal.enregistrement : canon, empreinte, double signature) ; les tables ci-dessous n'en sont
-- que des PROJECTIONS, insérées par tilo-store-pg dans la transaction de scellement, pour la
-- consultation et pour la défense en profondeur (un ticket n'est porté que par une facture non
-- annulée à la fois). AJOUT SEUL (LEG-INALT-01) : une facture ne se corrige que par un avoir,
-- nouvelle écriture qui référence l'originale (LEG-EINV-06) ; aucune ligne n'est modifiée ni
-- supprimée.

CREATE TABLE fiscal.facture (
  source_id          TEXT NOT NULL,
  seq                BIGINT NOT NULL,
  numero             TEXT NOT NULL UNIQUE,
  nature             TEXT NOT NULL CHECK (nature IN ('FACTURE','AVOIR')),
  mode               TEXT NOT NULL CHECK (mode IN ('REEL','FORMATION')),
  date_emission      DATE NOT NULL,
  client_siren       TEXT NOT NULL CHECK (client_siren ~ '^[0-9]{9}$'),
  client_nom         TEXT NOT NULL CHECK (length(client_nom) BETWEEN 1 AND 200),
  total_ht           BIGINT NOT NULL,
  total_tva          BIGINT NOT NULL,
  total_ttc          BIGINT NOT NULL,
  origine_source_id  TEXT,
  origine_seq        BIGINT,
  PRIMARY KEY (source_id, seq),
  FOREIGN KEY (source_id, seq) REFERENCES fiscal.chaine_index (source_id, seq),
  FOREIGN KEY (origine_source_id, origine_seq) REFERENCES fiscal.facture (source_id, seq),
  CHECK ((nature = 'AVOIR') = (origine_seq IS NOT NULL)),
  CHECK ((nature = 'AVOIR') = (total_ttc < 0))
);
-- Avoir total unique par facture (D-FAC-06 : l'avoir partiel n'est pas encore proposé).
CREATE UNIQUE INDEX facture_un_avoir ON fiscal.facture (origine_source_id, origine_seq)
  WHERE origine_seq IS NOT NULL;
CREATE INDEX facture_client ON fiscal.facture (client_siren);

CREATE TABLE fiscal.facture_ticket (
  facture_source_id  TEXT NOT NULL,
  facture_seq        BIGINT NOT NULL,
  ticket_source_id   TEXT NOT NULL,
  ticket_seq         BIGINT NOT NULL,
  nature             TEXT NOT NULL CHECK (nature IN ('FACTURE','AVOIR')),
  PRIMARY KEY (facture_source_id, facture_seq, ticket_source_id, ticket_seq),
  FOREIGN KEY (facture_source_id, facture_seq) REFERENCES fiscal.facture (source_id, seq),
  FOREIGN KEY (ticket_source_id, ticket_seq) REFERENCES fiscal.chaine_index (source_id, seq)
);
CREATE INDEX facture_ticket_ticket ON fiscal.facture_ticket (ticket_source_id, ticket_seq);

-- Un ticket ne figure que sur une facture non annulée à la fois (F-DOC-01) : le solde
-- FACTURE − AVOIR du ticket doit être nul avant une nouvelle facture.
CREATE FUNCTION fiscal.ticket_facturable() RETURNS trigger LANGUAGE plpgsql AS $f$
DECLARE solde BIGINT;
BEGIN
  IF NEW.nature = 'FACTURE' THEN
    SELECT count(*) FILTER (WHERE nature = 'FACTURE') - count(*) FILTER (WHERE nature = 'AVOIR')
      INTO solde FROM fiscal.facture_ticket
     WHERE ticket_source_id = NEW.ticket_source_id AND ticket_seq = NEW.ticket_seq;
    IF solde > 0 THEN
      RAISE EXCEPTION 'F-DOC-01 : ticket % seq % déjà facturé', NEW.ticket_source_id, NEW.ticket_seq;
    END IF;
  END IF;
  RETURN NEW;
END $f$;
CREATE TRIGGER t_facturable BEFORE INSERT ON fiscal.facture_ticket
  FOR EACH ROW EXECUTE FUNCTION fiscal.ticket_facturable();

-- Fiche client professionnel versionnée (F-CLI-02) : identité recopiée dans chaque facture (le
-- canon scellé fait foi) ; la fiche n'évite que la ressaisie. Une version cite la facture qui
-- l'a créée.
CREATE TABLE referentiel.client_pro_version (
  id                 TEXT NOT NULL CHECK (id ~ '^[0-9]{9}$'),
  version            INTEGER NOT NULL CHECK (version >= 1),
  valide_depuis      TIMESTAMPTZ NOT NULL,
  nom                TEXT NOT NULL CHECK (length(nom) BETWEEN 1 AND 200),
  siret              TEXT CHECK (siret ~ '^[0-9]{14}$'),
  tva_intra          TEXT CHECK (tva_intra ~ '^[A-Z]{2}[0-9A-Z]{2,13}$'),
  hash_contenu       BYTEA NOT NULL CHECK (octet_length(hash_contenu) = 64),
  canon              BYTEA NOT NULL,
  facture_source_id  TEXT NOT NULL,
  facture_seq        BIGINT NOT NULL,
  PRIMARY KEY (id, version),
  FOREIGN KEY (facture_source_id, facture_seq) REFERENCES fiscal.facture (source_id, seq)
);

DO $$
DECLARE t TEXT;
BEGIN
  FOREACH t IN ARRAY ARRAY['facture','facture_ticket'] LOOP
    EXECUTE format('CREATE TRIGGER t_no_upd_del BEFORE UPDATE OR DELETE ON fiscal.%I
                    FOR EACH ROW EXECUTE FUNCTION fiscal.interdit()', t);
    EXECUTE format('CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON fiscal.%I
                    FOR EACH STATEMENT EXECUTE FUNCTION fiscal.interdit()', t);
  END LOOP;
END $$;
CREATE TRIGGER t_no_upd_del BEFORE UPDATE OR DELETE ON referentiel.client_pro_version
  FOR EACH ROW EXECUTE FUNCTION fiscal.interdit();
CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON referentiel.client_pro_version
  FOR EACH STATEMENT EXECUTE FUNCTION fiscal.interdit();
CREATE TRIGGER t_version BEFORE INSERT ON referentiel.client_pro_version
  FOR EACH ROW EXECUTE FUNCTION referentiel.version_suivante();

REVOKE ALL ON fiscal.facture, fiscal.facture_ticket, referentiel.client_pro_version FROM PUBLIC;
GRANT SELECT, INSERT ON fiscal.facture, fiscal.facture_ticket, referentiel.client_pro_version
  TO caisse_app;
REVOKE UPDATE, DELETE, TRUNCATE ON fiscal.facture, fiscal.facture_ticket,
  referentiel.client_pro_version FROM caisse_app;
GRANT SELECT ON fiscal.facture, fiscal.facture_ticket, referentiel.client_pro_version
  TO caisse_lecture;
