-- Migration 0020 : décision d'une proposition de paramètres fiscaux (TECH-CAT-04, F-SEC-06).
--
-- Une proposition n'est décidée qu'une fois : la clé primaire départage deux décisions
-- simultanées. L'acceptation est inscrite dans la transaction qui écrit les versions et leur JET :
-- un refus ne peut plus s'intercaler entre l'écriture et la décision. Ajout seul.
--
-- reference : désignation choisie par le back-office (identifiant et empreinte du contenu, pour
-- qu'un identifiant réutilisé après une réinstallation ne passe pas pour déjà décidé).
CREATE TABLE referentiel.decision_proposition (
  reference     TEXT PRIMARY KEY CHECK (length(reference) BETWEEN 1 AND 200),
  decision      TEXT NOT NULL CHECK (decision IN ('VALIDEE','REFUSEE')),
  auteur        TEXT NOT NULL CHECK (length(auteur) BETWEEN 1 AND 200),
  decidee_le    TIMESTAMPTZ NOT NULL,
  -- JET des versions inscrites ; NULL : refus, ou versions toutes déjà présentes.
  jet_source_id TEXT,
  jet_premier   BIGINT,
  jet_dernier   BIGINT,
  CHECK ((jet_source_id IS NULL) = (jet_premier IS NULL)
     AND (jet_premier IS NULL) = (jet_dernier IS NULL)),
  CHECK (decision = 'VALIDEE' OR jet_premier IS NULL)
);
CREATE TRIGGER t_no_upd_del BEFORE UPDATE OR DELETE ON referentiel.decision_proposition
  FOR EACH ROW EXECUTE FUNCTION fiscal.interdit();
CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON referentiel.decision_proposition
  FOR EACH STATEMENT EXECUTE FUNCTION fiscal.interdit();
REVOKE ALL ON referentiel.decision_proposition FROM PUBLIC;
GRANT SELECT, INSERT ON referentiel.decision_proposition TO caisse_app;
GRANT SELECT ON referentiel.decision_proposition TO caisse_lecture;
