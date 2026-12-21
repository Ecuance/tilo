-- Migration 0004 : organisation du serveur (établissements et postes), sous-ensemble MVP de
-- schema-referentiel § 4.1 et § 5.5, en AJOUT SEUL (LEG-INALT-01) : une modification est une
-- nouvelle version ; aucune version n'est modifiée ni supprimée.
--
-- Chaque version conserve son canon (`hash_contenu = SHA-512(canon)`) et cite le JET de la chaîne
-- serveur écrit dans la même transaction : PARAM_FISCAL_MODIFIE (domaine ETABLISSEMENT ou POSTE),
-- précédé de CLE_ENROLEMENT pour l'enrôlement d'un poste (REF § 13.3 lignes 26-27).
--
-- Écart E-ORG-01 (documenté dans schema-referentiel § 14) : le code d'établissement suit la règle
-- des segments de source (`[A-Z0-9]{1,16}`, MS § 3.2) et non `E[0-9]{2,4}` ; la clé `id` vaut le
-- code de l'établissement, ou la source réelle du poste (`P-<etab>-<poste>`).

CREATE TABLE referentiel.etablissement_version (
  id                  TEXT NOT NULL CHECK (id ~ '^[A-Z0-9]{1,16}$'),
  version             INTEGER NOT NULL CHECK (version >= 1),
  valide_depuis       TIMESTAMPTZ NOT NULL,
  effet_au            DATE NOT NULL CHECK (effet_au >= (valide_depuis AT TIME ZONE 'UTC')::date),
  enseigne            TEXT NOT NULL CHECK (length(enseigne) BETWEEN 1 AND 120),
  adresse             TEXT NOT NULL CHECK (length(adresse) BETWEEN 1 AND 240),
  siret               TEXT CHECK (siret ~ '^[0-9]{14}$'),
  territoire_tva      TEXT NOT NULL CHECK (territoire_tva IN ('METROPOLE','CORSE','DOM_GMR','DOM_GM')),
  regime_conso_defaut TEXT NOT NULL
                      CHECK (regime_conso_defaut IN ('SUR_PLACE','A_EMPORTER','LIVRAISON','SANS_OBJET')),
  fuseau              TEXT NOT NULL CHECK (length(fuseau) BETWEEN 1 AND 64),
  hash_contenu        BYTEA NOT NULL CHECK (octet_length(hash_contenu) = 64),
  canon               BYTEA NOT NULL,
  jet_source_id       TEXT NOT NULL,
  jet_seq             BIGINT NOT NULL,
  PRIMARY KEY (id, version),
  FOREIGN KEY (jet_source_id, jet_seq) REFERENCES fiscal.chaine_index (source_id, seq)
);
CREATE UNIQUE INDEX etablissement_siret_unique ON referentiel.etablissement_version (siret)
  WHERE version = 1 AND siret IS NOT NULL;

CREATE TABLE referentiel.poste_version (
  id                  TEXT NOT NULL REFERENCES fiscal.source (source_id)
                      CHECK (id ~ '^P-[A-Z0-9]{1,16}-P[0-9]{2,3}$'),
  version             INTEGER NOT NULL CHECK (version >= 1),
  valide_depuis       TIMESTAMPTZ NOT NULL,
  effet_au            DATE NOT NULL CHECK (effet_au >= (valide_depuis AT TIME ZONE 'UTC')::date),
  etablissement       TEXT NOT NULL CHECK (etablissement ~ '^[A-Z0-9]{1,16}$'),
  code                TEXT NOT NULL CHECK (code ~ '^P[0-9]{2,3}$'),
  libelle             TEXT NOT NULL CHECK (length(libelle) BETWEEN 1 AND 80),
  profil              TEXT NOT NULL CHECK (profil IN ('SALLE','COMPTOIR','BAR')),
  source_formation    TEXT NOT NULL CHECK (source_formation ~ '^F-'),
  hash_contenu        BYTEA NOT NULL CHECK (octet_length(hash_contenu) = 64),
  canon               BYTEA NOT NULL,
  jet_source_id       TEXT NOT NULL,
  jet_seq             BIGINT NOT NULL,
  jet_enrolement_seq  BIGINT NOT NULL,
  PRIMARY KEY (id, version),
  CHECK (id = 'P-' || etablissement || '-' || code),
  FOREIGN KEY (jet_source_id, jet_seq) REFERENCES fiscal.chaine_index (source_id, seq),
  FOREIGN KEY (jet_source_id, jet_enrolement_seq) REFERENCES fiscal.chaine_index (source_id, seq)
);
CREATE INDEX poste_par_etablissement ON referentiel.poste_version (etablissement);

-- Ajout seul et versions contiguës (fonctions de la migration 0003).
DO $$
DECLARE t TEXT;
BEGIN
  FOREACH t IN ARRAY ARRAY['etablissement_version','poste_version'] LOOP
    EXECUTE format('CREATE TRIGGER t_no_upd_del BEFORE UPDATE OR DELETE ON referentiel.%I
                    FOR EACH ROW EXECUTE FUNCTION fiscal.interdit()', t);
    EXECUTE format('CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON referentiel.%I
                    FOR EACH STATEMENT EXECUTE FUNCTION fiscal.interdit()', t);
    EXECUTE format('CREATE TRIGGER t_version BEFORE INSERT ON referentiel.%I
                    FOR EACH ROW EXECUTE FUNCTION referentiel.version_suivante()', t);
  END LOOP;
END $$;

-- Un poste n'est rattaché qu'à un établissement connu (version 1 présente).
CREATE FUNCTION referentiel.poste_etablissement_connu() RETURNS trigger LANGUAGE plpgsql AS $f$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM referentiel.etablissement_version WHERE id = NEW.etablissement) THEN
    RAISE EXCEPTION 'I-REF-06 : établissement % inconnu pour le poste %', NEW.etablissement, NEW.id;
  END IF;
  RETURN NEW;
END $f$;
CREATE TRIGGER t_etablissement BEFORE INSERT ON referentiel.poste_version
  FOR EACH ROW EXECUTE FUNCTION referentiel.poste_etablissement_connu();

REVOKE ALL ON referentiel.etablissement_version, referentiel.poste_version FROM PUBLIC;
GRANT SELECT, INSERT ON referentiel.etablissement_version, referentiel.poste_version TO caisse_app;
GRANT SELECT ON referentiel.etablissement_version, referentiel.poste_version TO caisse_lecture;
