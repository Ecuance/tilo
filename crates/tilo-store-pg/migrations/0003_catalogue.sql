-- Migration 0003 : catalogue maître (sous-ensemble MVP de schema-catalogue-prix § 5) et jeux
-- publiés (§ 6.3, § 6.4, D-CAT-20). Tout est en AJOUT SEUL (LEG-INALT-01) : une modification est
-- une nouvelle version ; aucune version n'est modifiée ni supprimée.
--
-- Chaque version conserve son canon (octets hachés, `hash_contenu = SHA-512(canon)`, CAT § 6.3)
-- et des colonnes typées DÉRIVÉES de ce canon dans la même instruction (tilo-store-pg), qui portent
-- les contraintes (CHECK, exclusions de périodes). Chaque version cite le JET PARAM_MODIFIE /
-- PARAM_FISCAL_MODIFIE de la chaîne serveur écrit dans la même transaction (CAT § 8.1 règle 1).
--
-- btree_gist (CAT § 5.1, ADR 0004 point 6) : contraintes d'exclusion mêlant égalité (uuid, entier,
-- texte) et chevauchement de périodes (I-CAT-08). Constat du 2026-12-19 : l'extension est
-- disponible et les exclusions sont appliquées sur la base de test pgrust 0.4-beta
-- (PostgreSQL 18.6 compatible) comme sur PostgreSQL 18.
CREATE EXTENSION IF NOT EXISTS btree_gist;

CREATE SCHEMA referentiel;

-- Une ligne fille n'est insérable que dans la transaction de sa version parente (I-CAT-02).
-- TG_ARGV[0] = table parente, TG_ARGV[1] = colonne d'identité de la fille.
CREATE FUNCTION referentiel.enfant_meme_tx() RETURNS trigger LANGUAGE plpgsql AS $f$
DECLARE idval UUID; tx xid8;
BEGIN
  EXECUTE format('SELECT ($1).%I', TG_ARGV[1]) INTO idval USING NEW;
  EXECUTE format('SELECT tx_id FROM referentiel.%I WHERE id = $1 AND version = $2', TG_ARGV[0])
    INTO tx USING idval, NEW.version;
  IF tx IS NULL THEN
    RAISE EXCEPTION 'I-CAT-02 : version parente %.% v% introuvable', TG_ARGV[0], idval, NEW.version;
  END IF;
  IF tx <> pg_current_xact_id() THEN
    RAISE EXCEPTION 'I-CAT-02 : ajout tardif d''une ligne fille à %.% v% interdit', TG_ARGV[0], idval, NEW.version;
  END IF;
  RETURN NEW;
END $f$;

-- Versions d'un objet : numéros contigus à partir de 1, publications non décroissantes (I-CAT-05).
CREATE FUNCTION referentiel.version_suivante() RETURNS trigger LANGUAGE plpgsql AS $f$
DECLARE derniere INTEGER; publiee TIMESTAMPTZ;
BEGIN
  EXECUTE format('SELECT version, valide_depuis FROM referentiel.%I WHERE id = $1
                  ORDER BY version DESC LIMIT 1', TG_TABLE_NAME)
    INTO derniere, publiee USING NEW.id;
  IF NEW.version <> coalesce(derniere, 0) + 1 THEN
    RAISE EXCEPTION 'I-CAT-05 : version % de % inattendue (attendue %)', NEW.version, NEW.id,
      coalesce(derniere, 0) + 1;
  END IF;
  IF publiee IS NOT NULL AND NEW.valide_depuis < publiee THEN
    RAISE EXCEPTION 'I-CAT-05 : publication de % v% antérieure à la version précédente', NEW.id, NEW.version;
  END IF;
  RETURN NEW;
END $f$;

-- ============ Versions (gabarit commun, CAT § 2.2) ============
-- Colonnes communes : id, version, valide_depuis (publication), effet_au (date d'effet, jamais
-- antérieure à la publication : I-CAT-06), hash_contenu, canon, JET cité, transaction.

CREATE TABLE referentiel.categorie_version (
  id            UUID NOT NULL,
  version       INTEGER NOT NULL CHECK (version >= 1),
  valide_depuis TIMESTAMPTZ NOT NULL,
  effet_au      DATE NOT NULL CHECK (effet_au >= (valide_depuis AT TIME ZONE 'UTC')::date),
  hash_contenu  BYTEA NOT NULL CHECK (octet_length(hash_contenu) = 64),
  canon         BYTEA NOT NULL,
  jet_source_id TEXT NOT NULL,
  jet_seq       BIGINT NOT NULL,
  tx_id         xid8 NOT NULL DEFAULT pg_current_xact_id(),
  code          TEXT NOT NULL CHECK (code ~ '^[A-Z0-9_-]{1,40}$'),
  parent_id     UUID,
  PRIMARY KEY (id, version),
  FOREIGN KEY (jet_source_id, jet_seq) REFERENCES fiscal.chaine_index (source_id, seq)
);

CREATE TABLE referentiel.classe_fiscale_version (
  id            UUID NOT NULL,
  version       INTEGER NOT NULL CHECK (version >= 1),
  valide_depuis TIMESTAMPTZ NOT NULL,
  effet_au      DATE NOT NULL CHECK (effet_au >= (valide_depuis AT TIME ZONE 'UTC')::date),
  hash_contenu  BYTEA NOT NULL CHECK (octet_length(hash_contenu) = 64),
  canon         BYTEA NOT NULL,
  jet_source_id TEXT NOT NULL,
  jet_seq       BIGINT NOT NULL,
  tx_id         xid8 NOT NULL DEFAULT pg_current_xact_id(),
  code          TEXT NOT NULL CHECK (code ~ '^[A-Z0-9_-]{1,40}$'),
  actif         BOOLEAN NOT NULL,
  PRIMARY KEY (id, version),
  FOREIGN KEY (jet_source_id, jet_seq) REFERENCES fiscal.chaine_index (source_id, seq)
);

CREATE TABLE referentiel.article_version (
  id                UUID NOT NULL,
  version           INTEGER NOT NULL CHECK (version >= 1),
  valide_depuis     TIMESTAMPTZ NOT NULL,
  effet_au          DATE NOT NULL CHECK (effet_au >= (valide_depuis AT TIME ZONE 'UTC')::date),
  hash_contenu      BYTEA NOT NULL CHECK (octet_length(hash_contenu) = 64),
  canon             BYTEA NOT NULL,
  jet_source_id     TEXT NOT NULL,
  jet_seq           BIGINT NOT NULL,
  tx_id             xid8 NOT NULL DEFAULT pg_current_xact_id(),
  code              TEXT NOT NULL CHECK (code ~ '^[A-Z0-9_-]{1,40}$'),
  libelle           TEXT NOT NULL CHECK (length(libelle) BETWEEN 1 AND 120),
  libelle_ticket    TEXT,
  categorie_id      UUID NOT NULL,
  classe_fiscale_id UUID NOT NULL,
  nature            TEXT NOT NULL CHECK (nature IN ('STANDARD','COMPOSITION','OPTION','BON_UNIQUE',
                      'BON_POLYVALENT','RECHARGE','CONSIGNE','DEBOURS')),
  nature_operation  TEXT NOT NULL CHECK (nature_operation IN ('BIEN','SERVICE')),
  unite             TEXT NOT NULL CHECK (unite IN ('PIECE','KG','LITRE','METRE','METRE_CARRE','HEURE')),
  mode_quantite     TEXT NOT NULL CHECK (mode_quantite IN ('ENTIERE','DECIMALE','PESEE','DUREE')),
  prix_libre        BOOLEAN NOT NULL,
  actif             BOOLEAN NOT NULL,
  -- D-CLO-04 a : seules les natures du chiffre d'affaires peuvent être actives.
  CHECK (NOT actif OR nature IN ('STANDARD','COMPOSITION','OPTION','BON_UNIQUE')),
  PRIMARY KEY (id, version),
  FOREIGN KEY (jet_source_id, jet_seq) REFERENCES fiscal.chaine_index (source_id, seq)
);

-- Série datée d'un code de taux dans un territoire (clé figée : code × territoire).
CREATE TABLE referentiel.taux_tva_version (
  id            UUID NOT NULL,
  version       INTEGER NOT NULL CHECK (version >= 1),
  valide_depuis TIMESTAMPTZ NOT NULL,
  effet_au      DATE NOT NULL CHECK (effet_au >= (valide_depuis AT TIME ZONE 'UTC')::date),
  hash_contenu  BYTEA NOT NULL CHECK (octet_length(hash_contenu) = 64),
  canon         BYTEA NOT NULL,
  jet_source_id TEXT NOT NULL,
  jet_seq       BIGINT NOT NULL,
  tx_id         xid8 NOT NULL DEFAULT pg_current_xact_id(),
  code_taux     TEXT NOT NULL CHECK (code_taux IN ('NORMAL','INTERMEDIAIRE','REDUIT','PARTICULIER',
                  'SPECIFIQUE','ZERO','EXONERE','HORS_CHAMP','FRANCHISE','AUTOLIQUIDATION')),
  territoire    TEXT NOT NULL CHECK (territoire IN ('METROPOLE','CORSE','DOM_GMR','DOM_GM')),
  PRIMARY KEY (id, version),
  FOREIGN KEY (jet_source_id, jet_seq) REFERENCES fiscal.chaine_index (source_id, seq)
);

CREATE TABLE referentiel.taux_tva_periode (
  taux_id    UUID NOT NULL,
  version    INTEGER NOT NULL,
  periode    DATERANGE NOT NULL CHECK (NOT isempty(periode) AND NOT lower_inf(periode)
               AND lower_inc(periode) AND (upper_inf(periode) OR NOT upper_inc(periode))),
  taux_bp    INTEGER NOT NULL CHECK (taux_bp BETWEEN 0 AND 10000),
  categorie  TEXT NOT NULL CHECK (categorie IN ('S','Z','E','AE','K','G','O')),
  vatex      TEXT,
  mention    TEXT,
  -- I-CAT-19 : taux > 0 ⇔ catégorie S.
  CHECK ((taux_bp > 0) = (categorie = 'S')),
  FOREIGN KEY (taux_id, version) REFERENCES referentiel.taux_tva_version (id, version),
  -- I-CAT-08 : pas de chevauchement dans une version.
  EXCLUDE USING gist (taux_id WITH =, version WITH =, periode WITH &&)
);

-- Matrice classe × régime × période, par portée et territoire.
CREATE TABLE referentiel.regle_tva_version (
  id            UUID NOT NULL,
  version       INTEGER NOT NULL CHECK (version >= 1),
  valide_depuis TIMESTAMPTZ NOT NULL,
  effet_au      DATE NOT NULL CHECK (effet_au >= (valide_depuis AT TIME ZONE 'UTC')::date),
  hash_contenu  BYTEA NOT NULL CHECK (octet_length(hash_contenu) = 64),
  canon         BYTEA NOT NULL,
  jet_source_id TEXT NOT NULL,
  jet_seq       BIGINT NOT NULL,
  tx_id         xid8 NOT NULL DEFAULT pg_current_xact_id(),
  portee        TEXT NOT NULL CHECK (portee ~ '^[A-Z0-9_-]{1,40}$'),
  territoire    TEXT NOT NULL CHECK (territoire IN ('METROPOLE','CORSE','DOM_GMR','DOM_GM')),
  actif         BOOLEAN NOT NULL,
  PRIMARY KEY (id, version),
  FOREIGN KEY (jet_source_id, jet_seq) REFERENCES fiscal.chaine_index (source_id, seq)
);

CREATE TABLE referentiel.regle_tva_entree (
  regle_id   UUID NOT NULL,
  version    INTEGER NOT NULL,
  classe_id  UUID NOT NULL,
  regime     TEXT NOT NULL CHECK (regime IN ('SUR_PLACE','A_EMPORTER','LIVRAISON','SANS_OBJET')),
  periode    DATERANGE NOT NULL CHECK (NOT isempty(periode) AND NOT lower_inf(periode)
               AND lower_inc(periode) AND (upper_inf(periode) OR NOT upper_inc(periode))),
  code_taux  TEXT NOT NULL CHECK (code_taux IN ('NORMAL','INTERMEDIAIRE','REDUIT','PARTICULIER',
               'SPECIFIQUE','ZERO','EXONERE','HORS_CHAMP','FRANCHISE','AUTOLIQUIDATION')),
  vatex      TEXT,
  mention    TEXT,
  FOREIGN KEY (regle_id, version) REFERENCES referentiel.regle_tva_version (id, version),
  EXCLUDE USING gist (regle_id WITH =, version WITH =, classe_id WITH =, regime WITH =,
                      periode WITH &&)
);

CREATE TABLE referentiel.liste_prix_version (
  id             UUID NOT NULL,
  version        INTEGER NOT NULL CHECK (version >= 1),
  valide_depuis  TIMESTAMPTZ NOT NULL,
  effet_au       DATE NOT NULL CHECK (effet_au >= (valide_depuis AT TIME ZONE 'UTC')::date),
  hash_contenu   BYTEA NOT NULL CHECK (octet_length(hash_contenu) = 64),
  canon          BYTEA NOT NULL,
  jet_source_id  TEXT NOT NULL,
  jet_seq        BIGINT NOT NULL,
  tx_id          xid8 NOT NULL DEFAULT pg_current_xact_id(),
  code           TEXT NOT NULL CHECK (code ~ '^[A-Z0-9_-]{1,40}$'),
  type_liste     TEXT NOT NULL CHECK (type_liste IN ('BASE','ETABLISSEMENT','CANAL','ZONE','PRESET',
                   'GROUPE_CLIENT','NOMINATIVE')),
  base_prix      TEXT NOT NULL CHECK (base_prix IN ('TTC','HT')),
  priorite       INTEGER NOT NULL,
  actif          BOOLEAN NOT NULL,
  etablissements TEXT[] NOT NULL,
  -- I-CAT-20 / CP-05 : la liste BASE est TTC, de priorité 0, jamais retirée.
  CHECK (type_liste <> 'BASE' OR (base_prix = 'TTC' AND priorite = 0 AND actif)),
  PRIMARY KEY (id, version),
  FOREIGN KEY (jet_source_id, jet_seq) REFERENCES fiscal.chaine_index (source_id, seq)
);

-- Série de prix d'un article dans une liste (clé figée : liste × article).
CREATE TABLE referentiel.prix_version (
  id            UUID NOT NULL,
  version       INTEGER NOT NULL CHECK (version >= 1),
  valide_depuis TIMESTAMPTZ NOT NULL,
  effet_au      DATE NOT NULL CHECK (effet_au >= (valide_depuis AT TIME ZONE 'UTC')::date),
  hash_contenu  BYTEA NOT NULL CHECK (octet_length(hash_contenu) = 64),
  canon         BYTEA NOT NULL,
  jet_source_id TEXT NOT NULL,
  jet_seq       BIGINT NOT NULL,
  tx_id         xid8 NOT NULL DEFAULT pg_current_xact_id(),
  liste_id      UUID NOT NULL,
  article_id    UUID NOT NULL,
  actif         BOOLEAN NOT NULL,
  PRIMARY KEY (id, version),
  FOREIGN KEY (jet_source_id, jet_seq) REFERENCES fiscal.chaine_index (source_id, seq)
);

CREATE TABLE referentiel.prix_periode (
  prix_id  UUID NOT NULL,
  version  INTEGER NOT NULL,
  palier   BIGINT NOT NULL CHECK (palier BETWEEN 0 AND 9007199254740991),
  periode  TSTZRANGE NOT NULL CHECK (NOT isempty(periode) AND NOT lower_inf(periode)
             AND lower_inc(periode) AND (upper_inf(periode) OR NOT upper_inc(periode))),
  montant  BIGINT NOT NULL CHECK (montant BETWEEN 0 AND 9007199254740991),
  FOREIGN KEY (prix_id, version) REFERENCES referentiel.prix_version (id, version),
  -- I-CAT-08 : un palier n'a qu'un prix à un instant donné, dans une version.
  EXCLUDE USING gist (prix_id WITH =, version WITH =, palier WITH =, periode WITH &&)
);

-- Promotion simple (règle de prix).
CREATE TABLE referentiel.regle_prix_version (
  id             UUID NOT NULL,
  version        INTEGER NOT NULL CHECK (version >= 1),
  valide_depuis  TIMESTAMPTZ NOT NULL,
  effet_au       DATE NOT NULL CHECK (effet_au >= (valide_depuis AT TIME ZONE 'UTC')::date),
  hash_contenu   BYTEA NOT NULL CHECK (octet_length(hash_contenu) = 64),
  canon          BYTEA NOT NULL,
  jet_source_id  TEXT NOT NULL,
  jet_seq        BIGINT NOT NULL,
  tx_id          xid8 NOT NULL DEFAULT pg_current_xact_id(),
  code           TEXT NOT NULL CHECK (code ~ '^[A-Z0-9_-]{1,40}$'),
  libelle        TEXT NOT NULL CHECK (length(libelle) BETWEEN 1 AND 120),
  valeur_type    TEXT NOT NULL CHECK (valeur_type IN ('PRIX_FIXE','REMISE_POURCENT','REMISE_MONTANT')),
  valeur         BIGINT NOT NULL CHECK (valeur >= 0),
  periode        TSTZRANGE NOT NULL CHECK (NOT isempty(periode) AND NOT lower_inf(periode)
                   AND lower_inc(periode) AND (upper_inf(periode) OR NOT upper_inc(periode))),
  etablissements TEXT[] NOT NULL,
  quantite_min   BIGINT NOT NULL CHECK (quantite_min >= 0),
  cumulable      BOOLEAN NOT NULL,
  priorite       INTEGER NOT NULL,
  actif          BOOLEAN NOT NULL,
  CHECK (valeur_type <> 'REMISE_POURCENT' OR valeur <= 10000),
  PRIMARY KEY (id, version),
  FOREIGN KEY (jet_source_id, jet_seq) REFERENCES fiscal.chaine_index (source_id, seq)
);

CREATE TABLE referentiel.regle_prix_cible (
  regle_id  UUID NOT NULL,
  version   INTEGER NOT NULL,
  nature    TEXT NOT NULL CHECK (nature IN ('ARTICLE','CATEGORIE')),
  cible_id  UUID NOT NULL,
  exclusion BOOLEAN NOT NULL,
  PRIMARY KEY (regle_id, version, nature, cible_id, exclusion),
  FOREIGN KEY (regle_id, version) REFERENCES referentiel.regle_prix_version (id, version)
);

-- ============ Vue unique des versions (publication et service des jeux) ============
CREATE VIEW referentiel.version_canon AS
            SELECT 'CATEGORIE'::text AS domaine, id::text AS objet_id, version, canon, hash_contenu FROM referentiel.categorie_version
  UNION ALL SELECT 'CLASSE_FISCALE', id::text, version, canon, hash_contenu FROM referentiel.classe_fiscale_version
  UNION ALL SELECT 'ARTICLE', id::text, version, canon, hash_contenu FROM referentiel.article_version
  UNION ALL SELECT 'TAUX_TVA', id::text, version, canon, hash_contenu FROM referentiel.taux_tva_version
  UNION ALL SELECT 'REGLE_TVA', id::text, version, canon, hash_contenu FROM referentiel.regle_tva_version
  UNION ALL SELECT 'LISTE_PRIX', id::text, version, canon, hash_contenu FROM referentiel.liste_prix_version
  UNION ALL SELECT 'PRIX', id::text, version, canon, hash_contenu FROM referentiel.prix_version
  UNION ALL SELECT 'REGLE_PRIX', id::text, version, canon, hash_contenu FROM referentiel.regle_prix_version;

-- ============ Jeux publiés (CAT § 6.4 étape 1, D-CAT-20) ============
-- Un jeu par publication : la tête d'un établissement est sa dernière publication. Le JET
-- REFERENTIEL_PUBLIE (chaîne SRV-<etab>) qui authentifie le jeu est écrit dans la même transaction.
CREATE TABLE referentiel.jeu (
  jet_source_id          TEXT NOT NULL,
  jet_seq                BIGINT NOT NULL,
  jeu_hash               BYTEA NOT NULL CHECK (octet_length(jeu_hash) = 64),
  perimetre              TEXT NOT NULL CHECK (perimetre IN ('POSTE','SITE')),
  etablissement          TEXT NOT NULL CHECK (etablissement ~ '^[A-Z0-9]{1,16}$'),
  manifeste              BYTEA NOT NULL,
  nb_versions            INTEGER NOT NULL CHECK (nb_versions >= 0),
  jeu_precedent          BYTEA CHECK (jeu_precedent IS NULL OR octet_length(jeu_precedent) = 64),
  version_logicielle_min TEXT,
  publie_le              TIMESTAMPTZ NOT NULL,
  PRIMARY KEY (jet_source_id, jet_seq),
  FOREIGN KEY (jet_source_id, jet_seq) REFERENCES fiscal.chaine_index (source_id, seq)
);
CREATE INDEX jeu_tete ON referentiel.jeu (etablissement, perimetre, jet_seq DESC);
CREATE INDEX jeu_par_hash ON referentiel.jeu (jeu_hash);

-- ============ Triggers : ajout seul, versions contiguës, filles dans la transaction ============
DO $$
DECLARE t TEXT;
BEGIN
  FOREACH t IN ARRAY ARRAY['categorie_version','classe_fiscale_version','article_version',
                           'taux_tva_version','regle_tva_version','liste_prix_version',
                           'prix_version','regle_prix_version','taux_tva_periode',
                           'regle_tva_entree','prix_periode','regle_prix_cible','jeu'] LOOP
    EXECUTE format('CREATE TRIGGER t_no_upd_del BEFORE UPDATE OR DELETE ON referentiel.%I
                    FOR EACH ROW EXECUTE FUNCTION fiscal.interdit()', t);
    EXECUTE format('CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON referentiel.%I
                    FOR EACH STATEMENT EXECUTE FUNCTION fiscal.interdit()', t);
  END LOOP;
  FOREACH t IN ARRAY ARRAY['categorie_version','classe_fiscale_version','article_version',
                           'taux_tva_version','regle_tva_version','liste_prix_version',
                           'prix_version','regle_prix_version'] LOOP
    EXECUTE format('CREATE TRIGGER t_version BEFORE INSERT ON referentiel.%I
                    FOR EACH ROW EXECUTE FUNCTION referentiel.version_suivante()', t);
  END LOOP;
END $$;

CREATE TRIGGER t_meme_tx BEFORE INSERT ON referentiel.taux_tva_periode
  FOR EACH ROW EXECUTE FUNCTION referentiel.enfant_meme_tx('taux_tva_version', 'taux_id');
CREATE TRIGGER t_meme_tx BEFORE INSERT ON referentiel.regle_tva_entree
  FOR EACH ROW EXECUTE FUNCTION referentiel.enfant_meme_tx('regle_tva_version', 'regle_id');
CREATE TRIGGER t_meme_tx BEFORE INSERT ON referentiel.prix_periode
  FOR EACH ROW EXECUTE FUNCTION referentiel.enfant_meme_tx('prix_version', 'prix_id');
CREATE TRIGGER t_meme_tx BEFORE INSERT ON referentiel.regle_prix_cible
  FOR EACH ROW EXECUTE FUNCTION referentiel.enfant_meme_tx('regle_prix_version', 'regle_id');

-- ============ Droits ============
REVOKE ALL ON SCHEMA referentiel FROM PUBLIC;
REVOKE ALL ON ALL TABLES IN SCHEMA referentiel FROM PUBLIC;
GRANT USAGE ON SCHEMA referentiel TO caisse_app, caisse_lecture;
GRANT SELECT, INSERT ON ALL TABLES IN SCHEMA referentiel TO caisse_app;
REVOKE UPDATE, DELETE, TRUNCATE ON ALL TABLES IN SCHEMA referentiel FROM caisse_app;
GRANT SELECT ON ALL TABLES IN SCHEMA referentiel TO caisse_lecture;
