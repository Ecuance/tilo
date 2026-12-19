-- Tilo — socle du registre fiscal serveur (PostgreSQL, une base par assujetti).
-- Source : docs/conception/modele-stockage.md § 3.6 (DDL r2), ADR 0002 (registre monotone,
-- décision D-INA-01 a), docs/conception/inalterabilite-jet.md § 3.9 (I-INA-01 à 10).
-- Périmètre de ce premier jalon serveur : registres (source, clés, chaîne, enregistrement,
-- signature), têtes monotones, quarantaine. Les projections (ticket, clôture, archive…) et le
-- référentiel versionné viennent ensuite.
-- Exigences : LEG-INALT-01 (aucune modification), LEG-INALT-02/03 (numérotation sans trou,
-- chaînage), CLAUDE.md règles 1, 2 et 8.

-- ============ Rôles (I-INA-02) ============
-- Rôles de cluster : créés seulement s'ils manquent, sans LOGIN ni mot de passe. L'administrateur
-- leur donne LOGIN et un secret hors migration (voir sql/roles-admin.sql).
DO $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'caisse_app') THEN
    CREATE ROLE caisse_app NOLOGIN;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'caisse_lecture') THEN
    CREATE ROLE caisse_lecture NOLOGIN;
  END IF;
END $$;

CREATE SCHEMA fiscal;
CREATE SCHEMA technique;   -- seul schéma avec des tables mutables (catégorie C)

-- Garde-fou générique des tables en ajout seul (LEG-INALT-01).
CREATE FUNCTION fiscal.interdit() RETURNS trigger LANGUAGE plpgsql AS $f$
BEGIN
  RAISE EXCEPTION 'Table append-only %.% : % interdit (LEG-INALT-01)',
    TG_TABLE_SCHEMA, TG_TABLE_NAME, TG_OP;
END $f$;

-- ============ Sources et clés ============
CREATE TABLE fiscal.source (
  source_id      TEXT PRIMARY KEY,
  nature         TEXT NOT NULL CHECK (nature IN ('POSTE','WEB','SRV_ETAB','SRV_ASSUJETTI','FORMATION')),
  siren          TEXT NOT NULL CHECK (siren ~ '^[0-9]{9}$'),
  libelle        TEXT NOT NULL,
  genese_hash    BYTEA NOT NULL CHECK (octet_length(genese_hash) = 64),
  enrole_le      TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
  source_precedente TEXT REFERENCES fiscal.source
);  -- retrait, compromission : événements JET, jamais d'UPDATE

-- Clés publiques de vérification par source. PROVISOIRE : remplacée par fiscal.certificat
-- (PKI parallèles X.509, MS § 5) quand la PKI sera en place (D-STO-02, lot 2).
CREATE TABLE fiscal.cle_source (
  key_id         BYTEA PRIMARY KEY CHECK (octet_length(key_id) = 64),   -- SHA-512(SPKI DER)
  source_id      TEXT NOT NULL REFERENCES fiscal.source,
  alg_id         INTEGER NOT NULL,                                      -- 257 ML-DSA-87, 513 ECDSA P-384
  spki_der       BYTEA NOT NULL,
  ajoutee_le     TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
  CHECK (sha512(spki_der) = key_id)
);

-- ============ Squelette de chaîne : jamais purgé (LEG-ARCH-07) ============
CREATE TABLE fiscal.chaine_index (
  source_id      TEXT NOT NULL REFERENCES fiscal.source,
  seq            BIGINT NOT NULL CHECK (seq >= 1),
  type_enr       TEXT NOT NULL,
  num_doc        BIGINT NOT NULL CHECK (num_doc >= 1),
  prev_hash      BYTEA NOT NULL CHECK (octet_length(prev_hash) = 64),
  prev_type_hash BYTEA CHECK (prev_type_hash IS NULL OR octet_length(prev_type_hash) = 64),
  hash           BYTEA NOT NULL CHECK (octet_length(hash) = 64),
  PRIMARY KEY (source_id, seq),
  UNIQUE (source_id, type_enr, num_doc),
  UNIQUE (hash)
);

-- ============ Registre complet ============
-- Partitionné par classe (TRANSACTION purgeable / TRACE jamais purgée), puis par mois (purge par
-- DETACH, MS § 10.4). Sous-partitions mensuelles : job à venir ; d'ici là, partitions DEFAULT.
CREATE TABLE fiscal.enregistrement (
  source_id      TEXT NOT NULL,
  seq            BIGINT NOT NULL,
  classe         TEXT NOT NULL CHECK (classe IN ('TRANSACTION','TRACE')),
  mois           DATE NOT NULL,
  type_enr       TEXT NOT NULL,
  num_doc        BIGINT NOT NULL,
  hash_alg       SMALLINT NOT NULL CHECK (hash_alg = 1),          -- 1 = SHA-512
  canon_v        SMALLINT NOT NULL CHECK (canon_v >= 1),
  politique_id   TEXT NOT NULL,
  prev_hash      BYTEA NOT NULL CHECK (octet_length(prev_hash) = 64),
  prev_type_hash BYTEA CHECK (prev_type_hash IS NULL OR octet_length(prev_type_hash) = 64),
  hash           BYTEA NOT NULL CHECK (octet_length(hash) = 64),
  canon          BYTEA NOT NULL,
  date_metier    DATE,                             -- extraite du canon quand il la porte
  horodatage     TIMESTAMPTZ,                      -- idem
  recu_le        TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),  -- hors hash
  PRIMARY KEY (source_id, seq, classe, mois),
  FOREIGN KEY (source_id, seq) REFERENCES fiscal.chaine_index (source_id, seq)
) PARTITION BY LIST (classe);
CREATE TABLE fiscal.enregistrement_trace PARTITION OF fiscal.enregistrement
  FOR VALUES IN ('TRACE') PARTITION BY RANGE (mois);
CREATE TABLE fiscal.enregistrement_transaction PARTITION OF fiscal.enregistrement
  FOR VALUES IN ('TRANSACTION') PARTITION BY RANGE (mois);
CREATE TABLE fiscal.enregistrement_trace_defaut PARTITION OF fiscal.enregistrement_trace DEFAULT;
CREATE TABLE fiscal.enregistrement_transaction_defaut
  PARTITION OF fiscal.enregistrement_transaction DEFAULT;

CREATE TABLE fiscal.signature (
  source_id      TEXT NOT NULL,
  seq            BIGINT NOT NULL,
  idx            SMALLINT NOT NULL CHECK (idx >= 0),
  role           TEXT NOT NULL CHECK (role IN ('EMETTEUR','SURSIGNATURE','TEMOIN')),
  alg_id         INTEGER NOT NULL,
  key_id         BYTEA NOT NULL REFERENCES fiscal.cle_source,
  valeur         BYTEA NOT NULL,
  PRIMARY KEY (source_id, seq, idx),
  FOREIGN KEY (source_id, seq) REFERENCES fiscal.chaine_index (source_id, seq),
  CHECK ((alg_id = 257 AND octet_length(valeur) = 4627)      -- 0x0101 ML-DSA-87
      OR (alg_id = 513 AND octet_length(valeur) = 96)        -- 0x0201 ECDSA P-384 r||s
      OR (alg_id NOT IN (257, 513)))                         -- algorithmes futurs
);

-- Enregistrements refusés (fork, signature invalide, invariant) : conservés tels quels.
CREATE TABLE fiscal.quarantaine (
  id             BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  source_id      TEXT NOT NULL,
  seq            BIGINT,
  motif_code     TEXT NOT NULL CHECK (motif_code IN ('FORK','INVALIDE')),
  motif          TEXT NOT NULL,
  contenu        BYTEA NOT NULL,                   -- lot reçu (JSON), tel quel
  recu_le        TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp()
);

-- ============ Registres monotones (ADR 0002, I-INA-01) ============
-- Dérivés (= max(chaine_index)) : ils ne font pas preuve, ils sérialisent l'allocation.
CREATE TABLE fiscal.tete_chaine (
  source_id     TEXT PRIMARY KEY REFERENCES fiscal.source,
  dernier_seq   BIGINT NOT NULL CHECK (dernier_seq >= 0),
  dernier_hash  BYTEA  NOT NULL CHECK (octet_length(dernier_hash) = 64),
  bloquee       BOOLEAN NOT NULL DEFAULT false
);
CREATE TABLE fiscal.tete_compteur (
  source_id       TEXT   NOT NULL REFERENCES fiscal.tete_chaine,
  type_enr        TEXT   NOT NULL,
  dernier_num_doc BIGINT NOT NULL CHECK (dernier_num_doc >= 0),
  dernier_hash    BYTEA  CHECK (dernier_hash IS NULL OR octet_length(dernier_hash) = 64),
  PRIMARY KEY (source_id, type_enr)
);

-- Création de la tête à l'enrôlement (même transaction que l'INSERT de la source).
CREATE FUNCTION fiscal.initialiser_tete() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = fiscal, pg_temp AS $f$
BEGIN
  INSERT INTO fiscal.tete_chaine (source_id, dernier_seq, dernier_hash)
       VALUES (NEW.source_id, 0, NEW.genese_hash);
  RETURN NULL;
END $f$;
CREATE TRIGGER t_initialiser_tete AFTER INSERT ON fiscal.source
  FOR EACH ROW EXECUTE FUNCTION fiscal.initialiser_tete();

-- Verrou exclusif de la tête (allocation sans trou). Le verrou de ligne dure jusqu'à la fin de la
-- transaction de l'appelant.
CREATE FUNCTION fiscal.verrouiller_tete(p_source TEXT)
RETURNS TABLE (dernier_seq BIGINT, dernier_hash BYTEA, bloquee BOOLEAN)
LANGUAGE sql SECURITY DEFINER SET search_path = fiscal, pg_temp AS $f$
  SELECT t.dernier_seq, t.dernier_hash, t.bloquee FROM fiscal.tete_chaine t
   WHERE t.source_id = p_source FOR UPDATE;
$f$;

-- Contiguïté : refuse tout trou, doublon, saut ou mauvais chaînage, même si l'application se trompe.
CREATE FUNCTION fiscal.controler_contiguite() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = fiscal, pg_temp AS $f$
DECLARE t fiscal.tete_chaine%ROWTYPE; c_num BIGINT; c_hash BYTEA;
BEGIN
  SELECT * INTO t FROM fiscal.tete_chaine WHERE source_id = NEW.source_id FOR UPDATE;
  IF NOT FOUND THEN RAISE EXCEPTION 'INV-INALT-02 : source % sans tête', NEW.source_id; END IF;
  IF t.bloquee AND NEW.type_enr <> 'JET' THEN
    RAISE EXCEPTION 'source % bloquée (seul le JET est admis)', NEW.source_id;
  END IF;
  IF NEW.seq <> t.dernier_seq + 1 OR NEW.prev_hash <> t.dernier_hash THEN
    RAISE EXCEPTION 'INV-01 : seq % / prev_hash inattendus pour % (attendu %)',
                    NEW.seq, NEW.source_id, t.dernier_seq + 1;
  END IF;
  SELECT coalesce(max(dernier_num_doc), 0), max(dernier_hash) INTO c_num, c_hash
    FROM fiscal.tete_compteur WHERE source_id = NEW.source_id AND type_enr = NEW.type_enr;
  IF NEW.num_doc <> c_num + 1 OR NEW.prev_type_hash IS DISTINCT FROM c_hash THEN
    RAISE EXCEPTION 'INV-02 : num_doc % inattendu pour %/% (attendu %)',
                    NEW.num_doc, NEW.source_id, NEW.type_enr, c_num + 1;
  END IF;
  RETURN NEW;
END $f$;
CREATE TRIGGER t_contiguite BEFORE INSERT ON fiscal.chaine_index
  FOR EACH ROW EXECUTE FUNCTION fiscal.controler_contiguite();

CREATE FUNCTION fiscal.avancer_tete() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = fiscal, pg_temp AS $f$
BEGIN
  PERFORM set_config('caisse.avance_tete', NEW.source_id || ':' || NEW.seq, true);
  UPDATE fiscal.tete_chaine SET dernier_seq = NEW.seq, dernier_hash = NEW.hash
   WHERE source_id = NEW.source_id;
  INSERT INTO fiscal.tete_compteur AS c (source_id, type_enr, dernier_num_doc, dernier_hash)
       VALUES (NEW.source_id, NEW.type_enr, NEW.num_doc, NEW.hash)
  ON CONFLICT (source_id, type_enr)
  DO UPDATE SET dernier_num_doc = EXCLUDED.dernier_num_doc, dernier_hash = EXCLUDED.dernier_hash;
  PERFORM set_config('caisse.avance_tete', '', true);
  RETURN NULL;
END $f$;
CREATE TRIGGER t_avancer_tete AFTER INSERT ON fiscal.chaine_index
  FOR EACH ROW EXECUTE FUNCTION fiscal.avancer_tete();

-- Monotonie : un seul pas en avant, depuis avancer_tete() uniquement.
CREATE FUNCTION fiscal.tete_monotone() RETURNS trigger
LANGUAGE plpgsql SET search_path = fiscal, pg_temp AS $f$
BEGIN
  IF TG_OP <> 'UPDATE' THEN
    RAISE EXCEPTION 'registre monotone % : % interdit', TG_TABLE_NAME, TG_OP;
  END IF;
  IF current_setting('caisse.avance_tete', true) IS DISTINCT FROM
     (NEW.source_id || ':' || (SELECT max(seq) FROM fiscal.chaine_index
                               WHERE source_id = NEW.source_id)) THEN
    RAISE EXCEPTION 'registre monotone % : mise à jour hors avancement de chaîne', TG_TABLE_NAME;
  END IF;
  -- IF imbriqués : PL/pgSQL résout tous les champs de NEW d'une expression, même après un AND
  -- faux (le DDL de MS § 3.6 r2 échoue sur ce point : « record new has no field »).
  IF TG_TABLE_NAME = 'tete_chaine' THEN
    IF NEW.dernier_seq <> OLD.dernier_seq + 1 OR NEW.bloquee <> OLD.bloquee THEN
      RAISE EXCEPTION 'tete_chaine : avance d''un pas seulement';
    END IF;
  ELSIF NEW.dernier_num_doc <> OLD.dernier_num_doc + 1 THEN
    RAISE EXCEPTION 'tete_compteur : avance d''un pas seulement';
  END IF;
  RETURN NEW;
END $f$;
CREATE TRIGGER t_monotone BEFORE UPDATE OR DELETE ON fiscal.tete_chaine
  FOR EACH ROW EXECUTE FUNCTION fiscal.tete_monotone();
CREATE TRIGGER t_monotone BEFORE UPDATE OR DELETE ON fiscal.tete_compteur
  FOR EACH ROW EXECUTE FUNCTION fiscal.tete_monotone();

-- Double signature présente à la validation (ADR 0001 règle 1 ; contrôle de défense en
-- profondeur, la vérification cryptographique est faite par l'application avant l'INSERT).
CREATE FUNCTION fiscal.verifier_presence_signatures() RETURNS trigger
LANGUAGE plpgsql SET search_path = fiscal, pg_temp AS $f$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM fiscal.signature s WHERE s.source_id = NEW.source_id
                   AND s.seq = NEW.seq AND s.role = 'EMETTEUR' AND s.alg_id = 257)
  OR NOT EXISTS (SELECT 1 FROM fiscal.signature s WHERE s.source_id = NEW.source_id
                   AND s.seq = NEW.seq AND s.role = 'EMETTEUR' AND s.alg_id = 513) THEN
    RAISE EXCEPTION 'ADR 0001 : % / % sans double signature ML-DSA-87 + ECDSA P-384',
      NEW.source_id, NEW.seq;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM fiscal.enregistrement e
                  WHERE e.source_id = NEW.source_id AND e.seq = NEW.seq) THEN
    RAISE EXCEPTION 'INV-INALT-01 : % / % sans enregistrement complet', NEW.source_id, NEW.seq;
  END IF;
  RETURN NULL;
END $f$;
CREATE CONSTRAINT TRIGGER t_signatures AFTER INSERT ON fiscal.chaine_index
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION fiscal.verifier_presence_signatures();

-- ============ Ajout seul : aucun UPDATE / DELETE / TRUNCATE (LEG-INALT-01) ============
DO $$
DECLARE t TEXT;
BEGIN
  FOREACH t IN ARRAY ARRAY['source','cle_source','chaine_index','enregistrement','signature',
                           'quarantaine'] LOOP
    EXECUTE format('CREATE TRIGGER t_no_upd_del BEFORE UPDATE OR DELETE ON fiscal.%I
                    FOR EACH ROW EXECUTE FUNCTION fiscal.interdit()', t);
    EXECUTE format('CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON fiscal.%I
                    FOR EACH STATEMENT EXECUTE FUNCTION fiscal.interdit()', t);
  END LOOP;
  FOREACH t IN ARRAY ARRAY['tete_chaine','tete_compteur'] LOOP
    EXECUTE format('CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON fiscal.%I
                    FOR EACH STATEMENT EXECUTE FUNCTION fiscal.interdit()', t);
  END LOOP;
END $$;

-- ============ Droits ============
REVOKE ALL ON SCHEMA fiscal, technique FROM PUBLIC;
REVOKE ALL ON ALL TABLES IN SCHEMA fiscal FROM PUBLIC;
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA fiscal FROM PUBLIC;
GRANT USAGE ON SCHEMA fiscal TO caisse_app, caisse_lecture;
GRANT SELECT, INSERT ON fiscal.source, fiscal.cle_source, fiscal.chaine_index,
  fiscal.enregistrement, fiscal.signature, fiscal.quarantaine TO caisse_app;
GRANT SELECT ON ALL TABLES IN SCHEMA fiscal TO caisse_app, caisse_lecture;  -- dont tete_* en lecture
GRANT EXECUTE ON FUNCTION fiscal.verrouiller_tete(TEXT) TO caisse_app;
GRANT USAGE ON SCHEMA technique TO caisse_app;
