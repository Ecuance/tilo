-- Migration 0016 : demandes d'annulation d'une vente en ligne (F-WEB-04, LEG-INALT-02).
--
-- Le back-office n'a pas les clés du site : il demande, le serveur rembourse puis scelle le ticket
-- d'annulation. L'issue n'est pas recopiée ici : elle se lit dans web.paiement et
-- web.commande_etat, écrits avec leur scellement. Ajout seul (web.interdit).
CREATE TABLE web.annulation_demande (
  commande_id    UUID NOT NULL REFERENCES web.commande (commande_id),
  -- Une nouvelle demande seulement après un remboursement refusé ; le rang est aussi celui du
  -- remboursement (<paiement>-R<rang>).
  rang           INTEGER NOT NULL CHECK (rang >= 1),
  motif_code     TEXT NOT NULL CHECK (motif_code ~ '^[A-Z_]{1,40}$'),
  motif          TEXT NOT NULL CHECK (motif ~ '\S' AND length(motif) <= 200),
  auteur         TEXT NOT NULL CHECK (length(auteur) BETWEEN 1 AND 64),
  auteur_libelle TEXT NOT NULL CHECK (length(auteur_libelle) BETWEEN 1 AND 200),
  horodatage     TIMESTAMPTZ NOT NULL,
  PRIMARY KEY (commande_id, rang)
);

CREATE TRIGGER t_no_upd_del BEFORE UPDATE OR DELETE ON web.annulation_demande
  FOR EACH ROW EXECUTE FUNCTION web.interdit();
CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON web.annulation_demande
  FOR EACH STATEMENT EXECUTE FUNCTION web.interdit();
GRANT SELECT, INSERT ON web.annulation_demande TO caisse_app;
GRANT SELECT ON web.annulation_demande TO caisse_lecture;
