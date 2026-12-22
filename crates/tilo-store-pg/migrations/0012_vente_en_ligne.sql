-- Migration 0012 : vente en ligne (F-WEB-01 à F-WEB-04 ; conception du 2026-12-22, partie 1).
--
-- Commandes et créneaux d'un site : données NON fiscales tenues en AJOUT SEUL (triggers). La vente
-- elle-même est le ticket scellé de la chaîne WEB-<site> (schéma fiscal) ; l'état PAYEE le cite et
-- est inscrit dans la même transaction que lui.
--
-- * web.site / creneau_regle : paramètres VERSIONNÉS d'un site (établissement, ouverture, fuseau)
--   et règles de créneaux de retrait ; chaque modification est une version contiguë, inscrite au
--   JET de la chaîne serveur (PARAM_MODIFIE, TECH-JET-01) dans la même transaction (jet_seq).
-- * web.commande / commande_etat : contenu figé (prix, taux, jeu_hash) et suite d'états de rang
--   contigu. cle_client et contenu_hash : renvoi sans doublon, comme la migration 0010.
-- * web.creneau_reservation : une place d'un créneau. Elle est libérée par l'état EXPIREE ou
--   ANNULEE de la commande, jamais par une suppression.
-- * web.paiement : tentatives scellées d'une commande et leurs issues (références des
--   enregistrements PAIEMENT_TENTATIVE de la chaîne WEB-<site>).
-- * web.commande_client : nom et téléphone, SEULE table effaçable (RGPD). Rien de personnel ne
--   figure ailleurs, ni dans un enregistrement scellé, ni dans une empreinte.

CREATE SCHEMA web;

CREATE FUNCTION web.interdit() RETURNS trigger LANGUAGE plpgsql AS $f$
BEGIN
  RAISE EXCEPTION 'Table append-only %.% : % interdit (F-WEB, ajout seul)',
    TG_TABLE_SCHEMA, TG_TABLE_NAME, TG_OP;
END $f$;

CREATE TABLE web.site (
  site          TEXT NOT NULL CHECK (site ~ '^[A-Z0-9]{1,16}$'),
  version       INTEGER NOT NULL CHECK (version >= 1),
  etablissement TEXT NOT NULL CHECK (etablissement ~ '^[A-Z0-9]{1,16}$'),
  libelle       TEXT NOT NULL CHECK (length(libelle) BETWEEN 1 AND 80),
  actif         BOOLEAN NOT NULL,
  fuseau        TEXT NOT NULL CHECK (fuseau = 'Europe/Paris'),
  hash_contenu  TEXT NOT NULL CHECK (length(hash_contenu) = 128),
  cree_le       TIMESTAMPTZ NOT NULL,
  auteur        TEXT NOT NULL,
  jet_seq       BIGINT NOT NULL,
  PRIMARY KEY (site, version)
);

CREATE TABLE web.creneau_regle (
  site         TEXT NOT NULL,
  version      INTEGER NOT NULL,
  rang         INTEGER NOT NULL CHECK (rang >= 1),
  jour_semaine SMALLINT NOT NULL CHECK (jour_semaine BETWEEN 1 AND 7),
  debut_min    INTEGER NOT NULL CHECK (debut_min BETWEEN 0 AND 1439),
  fin_min      INTEGER NOT NULL CHECK (fin_min BETWEEN 1 AND 1440),
  duree_min    INTEGER NOT NULL CHECK (duree_min BETWEEN 5 AND 240),
  capacite     INTEGER NOT NULL CHECK (capacite BETWEEN 1 AND 1000),
  delai_min    INTEGER NOT NULL CHECK (delai_min BETWEEN 0 AND 10080),
  PRIMARY KEY (site, version, rang),
  FOREIGN KEY (site, version) REFERENCES web.site (site, version),
  CHECK (debut_min + duree_min <= fin_min)
);

CREATE TABLE web.commande (
  commande_id   UUID PRIMARY KEY,
  numero        BIGINT GENERATED ALWAYS AS IDENTITY UNIQUE,
  site          TEXT NOT NULL,
  site_version  INTEGER NOT NULL,
  etablissement TEXT NOT NULL,
  mode_paiement TEXT NOT NULL CHECK (mode_paiement IN ('EN_LIGNE','AU_RETRAIT')),
  lignes        JSONB NOT NULL,
  total_ttc     BIGINT NOT NULL CHECK (total_ttc > 0),
  jeu_hash      TEXT NOT NULL CHECK (length(jeu_hash) = 128),
  recue_le      TIMESTAMPTZ NOT NULL,
  tz_min        SMALLINT NOT NULL CHECK (tz_min BETWEEN -720 AND 840),
  cle_client    UUID NOT NULL,
  contenu_hash  BYTEA NOT NULL CHECK (octet_length(contenu_hash) = 64),
  UNIQUE (site, cle_client),
  FOREIGN KEY (site, site_version) REFERENCES web.site (site, version)
);

CREATE TABLE web.commande_etat (
  commande_id UUID NOT NULL REFERENCES web.commande (commande_id),
  rang        INTEGER NOT NULL CHECK (rang >= 1),
  etat        TEXT NOT NULL CHECK (etat IN ('EN_PAIEMENT','PAYEE','PAYEE_A_RETIRER',
                'EN_PREPARATION','PRETE','RETIREE','EXPIREE','ANNULEE')),
  horodatage  TIMESTAMPTZ NOT NULL,
  acteur      TEXT NOT NULL CHECK (length(acteur) BETWEEN 1 AND 200),
  motif       TEXT CHECK (length(motif) BETWEEN 1 AND 200),
  ticket      JSONB,
  PRIMARY KEY (commande_id, rang),
  CONSTRAINT etat_payee_cite_son_ticket CHECK (etat <> 'PAYEE' OR ticket IS NOT NULL),
  CONSTRAINT etat_annulee_motive CHECK (etat <> 'ANNULEE' OR motif IS NOT NULL)
);
-- Une commande n'est payée, et annulée, qu'une fois.
CREATE UNIQUE INDEX commande_etat_payee_unique ON web.commande_etat (commande_id)
  WHERE etat = 'PAYEE';
CREATE UNIQUE INDEX commande_etat_annulee_unique ON web.commande_etat (commande_id)
  WHERE etat = 'ANNULEE';

CREATE TABLE web.creneau_reservation (
  commande_id   UUID PRIMARY KEY REFERENCES web.commande (commande_id),
  etablissement TEXT NOT NULL,
  debut         TIMESTAMPTZ NOT NULL,
  fin           TIMESTAMPTZ NOT NULL,
  CHECK (debut < fin)
);
CREATE INDEX creneau_reservation_etablissement
  ON web.creneau_reservation (etablissement, debut);

CREATE TABLE web.paiement (
  transaction_id TEXT NOT NULL CHECK (length(transaction_id) BETWEEN 1 AND 64),
  phase          TEXT NOT NULL CHECK (phase IN ('INITIEE','ACCEPTEE','REFUSEE','ANNULEE',
                   'ABANDONNEE','INCONNUE')),
  sens           TEXT NOT NULL CHECK (sens IN ('DEBIT','REMBOURSEMENT')),
  commande_id    UUID NOT NULL REFERENCES web.commande (commande_id),
  montant        BIGINT NOT NULL CHECK (montant > 0),
  source_id      TEXT NOT NULL,
  seq            BIGINT NOT NULL,
  horodatage     TIMESTAMPTZ NOT NULL,
  -- Chaque phase une seule fois : un paiement n'est accepté qu'une fois.
  PRIMARY KEY (transaction_id, phase),
  FOREIGN KEY (source_id, seq) REFERENCES fiscal.chaine_index (source_id, seq)
);
CREATE INDEX paiement_commande ON web.paiement (commande_id);

CREATE TABLE web.commande_client (
  commande_id UUID PRIMARY KEY REFERENCES web.commande (commande_id),
  nom         TEXT NOT NULL CHECK (length(nom) BETWEEN 1 AND 80),
  telephone   TEXT NOT NULL CHECK (telephone ~ '^[+]?[0-9]{6,15}$')
);

DO $d$
DECLARE t TEXT;
BEGIN
  FOREACH t IN ARRAY ARRAY['site','creneau_regle','commande','commande_etat',
                           'creneau_reservation','paiement'] LOOP
    EXECUTE format('CREATE TRIGGER t_no_upd_del BEFORE UPDATE OR DELETE ON web.%I
                    FOR EACH ROW EXECUTE FUNCTION web.interdit()', t);
    EXECUTE format('CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON web.%I
                    FOR EACH STATEMENT EXECUTE FUNCTION web.interdit()', t);
  END LOOP;
END $d$;
-- Coordonnées : effaçables une par une, jamais réécrites ni vidées en bloc.
CREATE TRIGGER t_no_upd BEFORE UPDATE ON web.commande_client
  FOR EACH ROW EXECUTE FUNCTION web.interdit();
CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON web.commande_client
  FOR EACH STATEMENT EXECUTE FUNCTION web.interdit();

GRANT USAGE ON SCHEMA web TO caisse_app, caisse_lecture;
GRANT SELECT, INSERT ON ALL TABLES IN SCHEMA web TO caisse_app;
GRANT DELETE ON web.commande_client TO caisse_app;
-- Coordonnées des clients : hors du rôle de lecture (contrôle, statistiques).
GRANT SELECT ON web.site, web.creneau_regle, web.commande, web.commande_etat,
  web.creneau_reservation, web.paiement TO caisse_lecture;
