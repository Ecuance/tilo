-- Migration 0004 : bornes de commande à table et commandes des clients (F-RES-12, ADR 0005).
--
-- Données de gestion de catégorie C (INA § 2.4, modele-donnees-metier § 2.12) : une commande à
-- table n'est PAS un enregistrement fiscal tant qu'aucun justificatif n'est émis (INA § 4.1,
-- TECH-RES-01). Elles sont néanmoins tenues en AJOUT SEUL (triggers ci-dessous), afin que la
-- commande reste consultable et rattachée au ticket scellé qui l'encaisse (TECH-RES-02) :
-- l'état courant d'une commande est le dernier événement de borne.commande_etat (rang contigu,
-- unique : deux changements concurrents ne peuvent pas prendre le même rang).
--
-- L'enregistrement et la révocation d'une borne sont inscrits au JET de la chaîne serveur
-- (PARAM_MODIFIE, TECH-JET-01) dans la même transaction ; jet_seq cite l'événement.
-- Le jeton de la borne n'est jamais stocké : seule son empreinte SHA-512 l'est (ADR 0001).

CREATE SCHEMA borne;

CREATE FUNCTION borne.interdit() RETURNS trigger LANGUAGE plpgsql AS $f$
BEGIN
  RAISE EXCEPTION 'Table append-only %.% : % interdit (TECH-RES-02)',
    TG_TABLE_SCHEMA, TG_TABLE_NAME, TG_OP;
END $f$;

CREATE TABLE borne.borne (
  borne_id        UUID PRIMARY KEY,
  etablissement   TEXT NOT NULL CHECK (length(etablissement) BETWEEN 1 AND 16),
  table_code      TEXT NOT NULL CHECK (length(table_code) BETWEEN 1 AND 16),
  libelle         TEXT NOT NULL CHECK (length(libelle) BETWEEN 1 AND 80),
  jeton_prefixe   TEXT NOT NULL UNIQUE,
  jeton_empreinte BYTEA NOT NULL CHECK (octet_length(jeton_empreinte) = 64),
  enregistree_le  TIMESTAMPTZ NOT NULL,
  auteur          TEXT NOT NULL,
  jet_seq         BIGINT NOT NULL
);
CREATE INDEX borne_etablissement ON borne.borne (etablissement, table_code);

CREATE TABLE borne.revocation (
  borne_id    UUID PRIMARY KEY REFERENCES borne.borne (borne_id),
  revoquee_le TIMESTAMPTZ NOT NULL,
  motif       TEXT NOT NULL CHECK (length(motif) BETWEEN 1 AND 200),
  auteur      TEXT NOT NULL,
  jet_seq     BIGINT NOT NULL
);

CREATE TABLE borne.commande (
  commande_id   UUID PRIMARY KEY,
  numero        BIGINT GENERATED ALWAYS AS IDENTITY UNIQUE,
  etablissement TEXT NOT NULL,
  borne_id      UUID NOT NULL REFERENCES borne.borne (borne_id),
  table_code    TEXT NOT NULL,
  lignes        JSONB NOT NULL,
  total_ttc     BIGINT NOT NULL CHECK (total_ttc >= 0),
  jeu_hash      TEXT NOT NULL,
  recue_le      TIMESTAMPTZ NOT NULL
);
CREATE INDEX commande_etablissement ON borne.commande (etablissement, numero);
CREATE INDEX commande_borne ON borne.commande (borne_id, numero);

CREATE TABLE borne.commande_etat (
  commande_id UUID NOT NULL REFERENCES borne.commande (commande_id),
  rang        INTEGER NOT NULL CHECK (rang >= 1),
  etat        TEXT NOT NULL CHECK (etat IN
                ('RECUE','PRISE_EN_CHARGE','EN_PREPARATION','SERVIE','ENCAISSEE','ANNULEE')),
  horodatage  TIMESTAMPTZ NOT NULL,
  acteur      TEXT NOT NULL,
  ticket      JSONB,
  PRIMARY KEY (commande_id, rang),
  CHECK ((etat = 'ENCAISSEE') = (ticket IS NOT NULL)),
  CHECK ((rang = 1) = (etat = 'RECUE'))
);

CREATE TABLE borne.demande (
  demande_id    BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  etablissement TEXT NOT NULL,
  borne_id      UUID NOT NULL REFERENCES borne.borne (borne_id),
  table_code    TEXT NOT NULL,
  nature        TEXT NOT NULL CHECK (nature IN ('APPEL_SERVEUR','ADDITION')),
  emise_le      TIMESTAMPTZ NOT NULL
);
CREATE INDEX demande_etablissement ON borne.demande (etablissement, demande_id);

CREATE TABLE borne.demande_traitee (
  demande_id BIGINT PRIMARY KEY REFERENCES borne.demande (demande_id),
  traitee_le TIMESTAMPTZ NOT NULL,
  acteur     TEXT NOT NULL
);

DO $d$
DECLARE t TEXT;
BEGIN
  FOREACH t IN ARRAY ARRAY['borne','revocation','commande','commande_etat','demande',
                           'demande_traitee'] LOOP
    EXECUTE format('CREATE TRIGGER t_no_upd_del BEFORE UPDATE OR DELETE ON borne.%I
                    FOR EACH ROW EXECUTE FUNCTION borne.interdit()', t);
    EXECUTE format('CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON borne.%I
                    FOR EACH STATEMENT EXECUTE FUNCTION borne.interdit()', t);
  END LOOP;
END $d$;

GRANT USAGE ON SCHEMA borne TO caisse_app, caisse_lecture;
GRANT SELECT, INSERT ON ALL TABLES IN SCHEMA borne TO caisse_app;
GRANT SELECT ON ALL TABLES IN SCHEMA borne TO caisse_lecture;
