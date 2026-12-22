-- Migration 0007 : restauration (F-RES-01, F-RES-02, F-RES-07 ; lot M).
--
-- Données NON fiscales (INA § 2.4, modele-donnees-metier § 2.12) tenues en AJOUT SEUL (triggers) :
--
-- * restauration.plan_salle : plan de salle d'un établissement (zones, tables, couverts, postes
--   de préparation et routage par catégorie), référentiel non fiscal VERSIONNÉ : chaque
--   modification est une nouvelle version contiguë (version = précédente + 1), jamais une
--   réécriture ; la version courante est la plus haute. Chaque version est inscrite au JET de la
--   chaîne serveur (PARAM_MODIFIE, auteur MCP:<compte> ou back-office, TECH-JET-01) dans la même
--   transaction ; jet_seq cite l'événement.
-- * restauration.bon_preparation / bon_etat : bons de préparation (cuisine, bar) émis par les
--   postes et affichés par l'écran de cuisine (KDS). Un bon N'EST PAS un justificatif (aucun prix,
--   mention « NE VAUT PAS JUSTIFICATIF ») ; son état (PRET, SERVI) est une suite d'événements de
--   rang contigu.
-- * restauration.ecran / ecran_revocation : écrans de cuisine autorisés, authentifiés par un
--   jeton opaque dont seule l'empreinte SHA-512 est conservée (ADR 0001), comme les bornes
--   (ADR 0005) ; enregistrement et révocation inscrits au JET (PARAM_MODIFIE).

CREATE SCHEMA restauration;

CREATE FUNCTION restauration.interdit() RETURNS trigger LANGUAGE plpgsql AS $f$
BEGIN
  RAISE EXCEPTION 'Table append-only %.% : % interdit (F-RES, ajout seul)',
    TG_TABLE_SCHEMA, TG_TABLE_NAME, TG_OP;
END $f$;

CREATE TABLE restauration.plan_salle (
  etablissement TEXT NOT NULL CHECK (length(etablissement) BETWEEN 1 AND 16),
  version       INTEGER NOT NULL CHECK (version >= 1),
  contenu       JSONB NOT NULL,
  hash_contenu  TEXT NOT NULL CHECK (length(hash_contenu) = 128),
  cree_le       TIMESTAMPTZ NOT NULL,
  auteur        TEXT NOT NULL,
  jet_seq       BIGINT NOT NULL,
  PRIMARY KEY (etablissement, version)
);

CREATE TABLE restauration.bon_preparation (
  bon_id            TEXT PRIMARY KEY CHECK (length(bon_id) BETWEEN 1 AND 200),
  etablissement     TEXT NOT NULL,
  source_id         TEXT NOT NULL,
  commande          TEXT NOT NULL,
  table_code        TEXT,
  couverts          SMALLINT,
  poste_preparation TEXT NOT NULL,
  libelle_poste     TEXT NOT NULL,
  nature            TEXT NOT NULL CHECK (nature IN ('ENVOI','ANNULATION')),
  rang              INTEGER NOT NULL CHECK (rang >= 1),
  lignes            JSONB NOT NULL,
  serveur           TEXT,
  emis_le           TIMESTAMPTZ NOT NULL,
  recu_le           TIMESTAMPTZ NOT NULL
);
CREATE INDEX bon_preparation_etablissement
  ON restauration.bon_preparation (etablissement, poste_preparation, emis_le);

CREATE TABLE restauration.bon_etat (
  bon_id     TEXT NOT NULL REFERENCES restauration.bon_preparation (bon_id),
  rang       INTEGER NOT NULL CHECK (rang >= 1),
  etat       TEXT NOT NULL CHECK (etat IN ('PRET','SERVI')),
  horodatage TIMESTAMPTZ NOT NULL,
  acteur     TEXT NOT NULL,
  PRIMARY KEY (bon_id, rang)
);

CREATE TABLE restauration.ecran (
  ecran_id        UUID PRIMARY KEY,
  etablissement   TEXT NOT NULL CHECK (length(etablissement) BETWEEN 1 AND 16),
  poste_preparation TEXT,
  libelle         TEXT NOT NULL CHECK (length(libelle) BETWEEN 1 AND 80),
  jeton_prefixe   TEXT NOT NULL UNIQUE,
  jeton_empreinte BYTEA NOT NULL CHECK (octet_length(jeton_empreinte) = 64),
  enregistre_le   TIMESTAMPTZ NOT NULL,
  auteur          TEXT NOT NULL,
  jet_seq         BIGINT NOT NULL
);

CREATE TABLE restauration.ecran_revocation (
  ecran_id    UUID PRIMARY KEY REFERENCES restauration.ecran (ecran_id),
  revoque_le  TIMESTAMPTZ NOT NULL,
  motif       TEXT NOT NULL CHECK (length(motif) BETWEEN 1 AND 200),
  auteur      TEXT NOT NULL,
  jet_seq     BIGINT NOT NULL
);

DO $d$
DECLARE t TEXT;
BEGIN
  FOREACH t IN ARRAY ARRAY['plan_salle','bon_preparation','bon_etat','ecran',
                           'ecran_revocation'] LOOP
    EXECUTE format('CREATE TRIGGER t_no_upd_del BEFORE UPDATE OR DELETE ON restauration.%I
                    FOR EACH ROW EXECUTE FUNCTION restauration.interdit()', t);
    EXECUTE format('CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON restauration.%I
                    FOR EACH STATEMENT EXECUTE FUNCTION restauration.interdit()', t);
  END LOOP;
END $d$;

GRANT USAGE ON SCHEMA restauration TO caisse_app, caisse_lecture;
GRANT SELECT, INSERT ON ALL TABLES IN SCHEMA restauration TO caisse_app;
GRANT SELECT ON ALL TABLES IN SCHEMA restauration TO caisse_lecture;
