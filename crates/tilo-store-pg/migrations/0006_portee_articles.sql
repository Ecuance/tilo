-- Migration 0006 : portée d'établissements des articles (D-CAT-31, schema-catalogue-prix § 2.6
-- et § 5.3 bis). Un article peut être réservé à certains établissements ; une portée vide vise
-- tous les établissements. La portée fait partie du CANON de la version d'article (champ
-- `etablissements`, omis quand il est vide) : elle est couverte par `hash_contenu`, par la racine
-- du jeu et par la publication doublement signée (REFERENTIEL_PUBLIE) ; la table ci-dessous n'en
-- est qu'une colonne DÉRIVÉE, insérée par tilo-store-pg dans la transaction de sa version.
--
-- AJOUT SEUL (LEG-INALT-01) : une réservation ou une levée de réservation est une nouvelle
-- version d'article ; aucune ligne n'est jamais modifiée ni supprimée.

CREATE TABLE referentiel.article_etablissement (
  article_id    UUID NOT NULL,
  version       INTEGER NOT NULL,
  etablissement TEXT NOT NULL CHECK (etablissement ~ '^[A-Z0-9]{1,16}$'),
  PRIMARY KEY (article_id, version, etablissement),
  FOREIGN KEY (article_id, version) REFERENCES referentiel.article_version (id, version)
);

-- Une ligne fille n'est insérable que dans la transaction de sa version (I-CAT-02).
CREATE TRIGGER t_meme_tx BEFORE INSERT ON referentiel.article_etablissement
  FOR EACH ROW EXECUTE FUNCTION referentiel.enfant_meme_tx('article_version', 'article_id');
CREATE TRIGGER t_no_upd_del BEFORE UPDATE OR DELETE ON referentiel.article_etablissement
  FOR EACH ROW EXECUTE FUNCTION fiscal.interdit();
CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON referentiel.article_etablissement
  FOR EACH STATEMENT EXECUTE FUNCTION fiscal.interdit();

REVOKE ALL ON referentiel.article_etablissement FROM PUBLIC;
GRANT SELECT, INSERT ON referentiel.article_etablissement TO caisse_app;
REVOKE UPDATE, DELETE, TRUNCATE ON referentiel.article_etablissement FROM caisse_app;
GRANT SELECT ON referentiel.article_etablissement TO caisse_lecture;
