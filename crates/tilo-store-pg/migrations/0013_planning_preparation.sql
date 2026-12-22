-- Migration 0013 : planning de préparation (F-RES-07, F-WEB-03).
--
-- Données NON fiscales tenues en AJOUT SEUL (triggers), comme la restauration (migration 0007).
-- Le planning lui-même n'est pas stocké : il est recalculé à chaque lecture (tilo-preparation).
--
-- * preparation.temps : temps par article, temps et capacité par poste ; versions contiguës d'un
--   établissement, inscrites au JET de la chaîne serveur (PARAM_MODIFIE) ; jet_seq cite
--   l'événement.
-- * preparation.preparateur : actif ou non ; versions contiguës d'un préparateur, inscrites au JET
--   sans son nom.
-- * preparation.preparateur_nom : prénom ou code, à part. SEULE table du schéma qui admet UPDATE et
--   DELETE : c'est une donnée personnelle de salarié, qui doit pouvoir être rectifiée et effacée
--   (RGPD, art. 16 et 17). Les tâches citent l'identifiant ; sans ligne ici, le préparateur est
--   effacé et ses anciennes tâches restent lisibles, sans nom.
-- * preparation.tache_avance / tache_avance_retrait : tâches d'avance. jours : jours de la semaine
--   répétés (bit 0 = lundi … bit 6 = dimanche) ; 0 = le seul jour a_partir_du. echeance_min :
--   heure locale, en minutes depuis minuit. Le retrait vaut à partir de sa date.
-- * preparation.tache_etat : états d'une tâche, de rang contigu ; aucune ligne = A_FAIRE. tache
--   nomme la ligne de bon, la ligne de commande ou l'occurrence d'une tâche d'avance. La clé
--   primaire départage deux prises simultanées : une seule obtient le rang.
--
-- Aucune vue ni fonction ne mesure l'activité d'un préparateur (données de salariés).

CREATE SCHEMA preparation;

CREATE FUNCTION preparation.interdit() RETURNS trigger LANGUAGE plpgsql AS $f$
BEGIN
  RAISE EXCEPTION 'Table append-only %.% : % interdit (F-RES-07, ajout seul)',
    TG_TABLE_SCHEMA, TG_TABLE_NAME, TG_OP;
END $f$;

CREATE TABLE preparation.temps (
  etablissement TEXT NOT NULL CHECK (length(etablissement) BETWEEN 1 AND 16),
  version       INTEGER NOT NULL CHECK (version >= 1),
  contenu       JSONB NOT NULL,
  hash_contenu  TEXT NOT NULL CHECK (length(hash_contenu) = 128),
  cree_le       TIMESTAMPTZ NOT NULL,
  auteur        TEXT NOT NULL,
  jet_seq       BIGINT NOT NULL,
  PRIMARY KEY (etablissement, version)
);

CREATE TABLE preparation.preparateur (
  preparateur_id UUID NOT NULL,
  version        INTEGER NOT NULL CHECK (version >= 1),
  etablissement  TEXT NOT NULL CHECK (length(etablissement) BETWEEN 1 AND 16),
  actif          BOOLEAN NOT NULL,
  cree_le        TIMESTAMPTZ NOT NULL,
  auteur         TEXT NOT NULL,
  jet_seq        BIGINT NOT NULL,
  PRIMARY KEY (preparateur_id, version)
);
CREATE INDEX preparateur_etablissement ON preparation.preparateur (etablissement);

CREATE TABLE preparation.preparateur_nom (
  preparateur_id UUID PRIMARY KEY,
  etablissement  TEXT NOT NULL CHECK (length(etablissement) BETWEEN 1 AND 16),
  nom            TEXT NOT NULL CHECK (length(nom) BETWEEN 1 AND 24)
);

CREATE TABLE preparation.tache_avance (
  tache_avance_id UUID PRIMARY KEY,
  etablissement   TEXT NOT NULL CHECK (length(etablissement) BETWEEN 1 AND 16),
  libelle         TEXT NOT NULL CHECK (length(libelle) BETWEEN 1 AND 80),
  quantite_milli  BIGINT NOT NULL CHECK (quantite_milli > 0),
  poste           TEXT NOT NULL CHECK (length(poste) BETWEEN 1 AND 16),
  duree_s         INTEGER CHECK (duree_s BETWEEN 1 AND 86400),
  echeance_min    SMALLINT NOT NULL CHECK (echeance_min BETWEEN 0 AND 1439),
  a_partir_du     DATE NOT NULL,
  jours           SMALLINT NOT NULL CHECK (jours BETWEEN 0 AND 127),
  creee_le        TIMESTAMPTZ NOT NULL,
  acteur          TEXT NOT NULL
);
CREATE INDEX tache_avance_etablissement ON preparation.tache_avance (etablissement, a_partir_du);

CREATE TABLE preparation.tache_avance_retrait (
  tache_avance_id UUID PRIMARY KEY REFERENCES preparation.tache_avance (tache_avance_id),
  etablissement   TEXT NOT NULL,
  a_partir_du     DATE NOT NULL,
  retiree_le      TIMESTAMPTZ NOT NULL,
  acteur          TEXT NOT NULL
);

CREATE TABLE preparation.tache_etat (
  etablissement  TEXT NOT NULL CHECK (length(etablissement) BETWEEN 1 AND 16),
  tache          TEXT NOT NULL CHECK (length(tache) BETWEEN 1 AND 240),
  rang           INTEGER NOT NULL CHECK (rang >= 1),
  etat           TEXT NOT NULL CHECK (etat IN ('A_FAIRE','EN_COURS','TERMINEE','ANNULEE')),
  preparateur_id UUID,
  horodatage     TIMESTAMPTZ NOT NULL,
  acteur         TEXT NOT NULL,
  PRIMARY KEY (etablissement, tache, rang),
  CHECK (etat <> 'A_FAIRE' OR preparateur_id IS NULL)
);

-- Rang contigu et transition permise (défense en profondeur ; mêmes règles que
-- tilo_preparation::EtatTache). Un rang déjà pris relève de la clé primaire.
CREATE FUNCTION preparation.controler_etat() RETURNS trigger LANGUAGE plpgsql AS $f$
DECLARE precedent TEXT := 'A_FAIRE';
BEGIN
  IF NEW.rang > 1 THEN
    SELECT etat INTO precedent FROM preparation.tache_etat
     WHERE etablissement = NEW.etablissement AND tache = NEW.tache AND rang = NEW.rang - 1;
    IF NOT FOUND THEN
      RAISE EXCEPTION 'tâche % : rang % sans rang précédent', NEW.tache, NEW.rang;
    END IF;
  END IF;
  IF NOT ((precedent = 'A_FAIRE' AND NEW.etat IN ('EN_COURS','ANNULEE'))
       OR (precedent = 'EN_COURS' AND NEW.etat IN ('A_FAIRE','TERMINEE','ANNULEE'))) THEN
    RAISE EXCEPTION 'tâche % : passage de % à % interdit', NEW.tache, precedent, NEW.etat;
  END IF;
  RETURN NEW;
END $f$;
CREATE TRIGGER t_controler_etat BEFORE INSERT ON preparation.tache_etat
  FOR EACH ROW EXECUTE FUNCTION preparation.controler_etat();

DO $d$
DECLARE t TEXT;
BEGIN
  FOREACH t IN ARRAY ARRAY['temps','preparateur','tache_avance','tache_avance_retrait',
                           'tache_etat'] LOOP
    EXECUTE format('CREATE TRIGGER t_no_upd_del BEFORE UPDATE OR DELETE ON preparation.%I
                    FOR EACH ROW EXECUTE FUNCTION preparation.interdit()', t);
    EXECUTE format('CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON preparation.%I
                    FOR EACH STATEMENT EXECUTE FUNCTION preparation.interdit()', t);
  END LOOP;
END $d$;
-- Prénoms : effacement ligne à ligne seulement.
CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON preparation.preparateur_nom
  FOR EACH STATEMENT EXECUTE FUNCTION preparation.interdit();

GRANT USAGE ON SCHEMA preparation TO caisse_app, caisse_lecture;
GRANT SELECT, INSERT ON ALL TABLES IN SCHEMA preparation TO caisse_app;
GRANT UPDATE, DELETE ON preparation.preparateur_nom TO caisse_app;
GRANT SELECT ON ALL TABLES IN SCHEMA preparation TO caisse_lecture;
