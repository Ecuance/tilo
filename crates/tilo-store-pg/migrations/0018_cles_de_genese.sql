-- Migration 0018 : les clés d'une source sont celles de sa genèse (TECH-STO-03 ; menace M8 de
-- docs/conception/modele-stockage.md).
--
-- La genèse d'une chaîne lie son SIREN, sa source et ses deux clés. Une clé ajoutée ensuite n'a
-- donc aucune légitimité : elle permettait à qui tient le compte applicatif de prolonger la chaîne
-- d'un poste sans ses clés. L'application recalcule la genèse à chaque lecture du trousseau ; ce
-- trigger refuse l'ajout lui-même.
--
-- La rotation de clé (JET CLE_ROTATION) n'existe pas encore. Elle devra étendre cette règle : une
-- nouvelle clé n'y sera légitime que par un enregistrement signé des clés précédentes.

-- Tête de la source précédente au moment de l'enrôlement (MS § 5.5) : elle entre dans la genèse et
-- n'était pas conservée. NULL : pas de source précédente, ou enrôlement antérieur à cette
-- migration (la tête est alors recherchée dans la chaîne précédente).
ALTER TABLE fiscal.source
  ADD COLUMN tete_precedente BYTEA
    CHECK (tete_precedente IS NULL
           OR (octet_length(tete_precedente) = 64 AND source_precedente IS NOT NULL));

CREATE FUNCTION fiscal.controler_cle() RETURNS trigger
LANGUAGE plpgsql SET search_path = fiscal, pg_temp AS $f$
BEGIN
  IF NEW.alg_id NOT IN (257, 513) THEN
    RAISE EXCEPTION 'TECH-STO-03 : algorithme % non lié par la genèse de %',
      NEW.alg_id, NEW.source_id;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM fiscal.source s
                  WHERE s.source_id = NEW.source_id AND s.xmin = pg_current_xact_id()::xid) THEN
    RAISE EXCEPTION 'TECH-STO-03 : clé ajoutée à % après son enrôlement', NEW.source_id;
  END IF;
  IF EXISTS (SELECT 1 FROM fiscal.cle_source k
              WHERE k.source_id = NEW.source_id AND k.alg_id = NEW.alg_id) THEN
    RAISE EXCEPTION 'TECH-STO-03 : % a déjà sa clé d''algorithme %', NEW.source_id, NEW.alg_id;
  END IF;
  RETURN NEW;
END $f$;
REVOKE ALL ON FUNCTION fiscal.controler_cle() FROM PUBLIC;
CREATE TRIGGER t_conforme BEFORE INSERT ON fiscal.cle_source
  FOR EACH ROW EXECUTE FUNCTION fiscal.controler_cle();
