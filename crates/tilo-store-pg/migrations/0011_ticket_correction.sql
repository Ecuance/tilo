-- Migration 0011 : projection indexée des tickets de correction (F-DOC-01, F-COR-01, F-COR-02).
--
-- Un ticket annulé ou retourné n'est plus facturable. La recherche décodait tous les tickets
-- depuis la date de la vente, sous le verrou de la tête `SRV-<etab>` ; elle devient une lecture
-- d'index. Cette table n'est qu'une PROJECTION du canon scellé (`type_correction`, `ref`), qui
-- seul fait foi : elle est tenue par un trigger dans la transaction qui insère l'enregistrement,
-- quel que soit le chemin d'écriture, et reste en AJOUT SEUL (LEG-INALT-01).

CREATE TABLE fiscal.ticket_correction (
  source_id          TEXT NOT NULL,
  seq                BIGINT NOT NULL,
  origine_source_id  TEXT NOT NULL,
  origine_seq        BIGINT NOT NULL,
  PRIMARY KEY (source_id, seq),
  FOREIGN KEY (source_id, seq) REFERENCES fiscal.chaine_index (source_id, seq)
);
CREATE INDEX ticket_correction_origine
  ON fiscal.ticket_correction (origine_source_id, origine_seq);

-- Un canon sans référence lisible n'est pas projeté : l'ingestion d'un enregistrement signé n'est
-- jamais refusée par une projection (l'anomalie relève de la vérification du canon).
CREATE FUNCTION fiscal.projeter_ticket_correction() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = fiscal, pg_temp AS $f$
DECLARE c JSONB := convert_from(NEW.canon, 'UTF8')::jsonb;
BEGIN
  IF c ? 'type_correction'
     AND jsonb_typeof(c #> '{ref,source_id}') = 'string'
     AND jsonb_typeof(c #> '{ref,seq}') = 'number' THEN
    INSERT INTO fiscal.ticket_correction (source_id, seq, origine_source_id, origine_seq)
         VALUES (NEW.source_id, NEW.seq, c #>> '{ref,source_id}', (c #>> '{ref,seq}')::bigint);
  END IF;
  RETURN NULL;
END $f$;
CREATE TRIGGER t_projeter_correction AFTER INSERT ON fiscal.enregistrement
  FOR EACH ROW WHEN (NEW.type_enr = 'TICKET')
  EXECUTE FUNCTION fiscal.projeter_ticket_correction();

-- Reprise des tickets déjà reçus.
INSERT INTO fiscal.ticket_correction (source_id, seq, origine_source_id, origine_seq)
SELECT source_id, seq, c #>> '{ref,source_id}', (c #>> '{ref,seq}')::bigint
  FROM (SELECT source_id, seq, convert_from(canon, 'UTF8')::jsonb AS c
          FROM fiscal.enregistrement WHERE type_enr = 'TICKET') t
 WHERE c ? 'type_correction'
   AND jsonb_typeof(c #> '{ref,source_id}') = 'string'
   AND jsonb_typeof(c #> '{ref,seq}') = 'number';

CREATE TRIGGER t_no_upd_del BEFORE UPDATE OR DELETE ON fiscal.ticket_correction
  FOR EACH ROW EXECUTE FUNCTION fiscal.interdit();
CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON fiscal.ticket_correction
  FOR EACH STATEMENT EXECUTE FUNCTION fiscal.interdit();

REVOKE ALL ON fiscal.ticket_correction FROM PUBLIC;
REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON fiscal.ticket_correction FROM caisse_app;
GRANT SELECT ON fiscal.ticket_correction TO caisse_app, caisse_lecture;
