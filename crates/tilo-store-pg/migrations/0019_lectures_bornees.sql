-- Migration 0019 : lectures dont le coût ne croît plus avec l'historique, et facturation d'un
-- ticket sérialisée. Aucune donnée n'est modifiée.
--
-- Mise à jour d'une base remplie : la création des index du registre bloque les écritures le temps
-- de le parcourir. À jouer hors service (docs/conception/modele-stockage.md, « Index »).

-- ============ Registre (F-FIS-04, F-BO-03, F-BO-07) ============
CREATE INDEX enregistrement_type_date ON fiscal.enregistrement (type_enr, date_metier);

-- Code d'un événement du JET, pour l'index ci-dessous. Présélection seulement : l'application
-- redécode le canon (TECH-JET-01). NULL si le canon est illisible : ni l'index ni la migration ne
-- doivent échouer sur un enregistrement altéré.
CREATE FUNCTION fiscal.code_jet(p_canon BYTEA) RETURNS TEXT
LANGUAGE plpgsql IMMUTABLE STRICT SET search_path = pg_catalog, pg_temp AS $f$
BEGIN
  RETURN convert_from(p_canon, 'UTF8')::jsonb ->> 'code';
EXCEPTION WHEN OTHERS THEN
  RETURN NULL;
END $f$;
REVOKE ALL ON FUNCTION fiscal.code_jet(BYTEA) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION fiscal.code_jet(BYTEA) TO caisse_app, caisse_lecture;
CREATE INDEX enregistrement_code_jet ON fiscal.enregistrement (fiscal.code_jet(canon), recu_le)
  WHERE type_enr = 'JET';

-- ============ Vente en ligne (F-WEB-01 à 04) ============
CREATE INDEX creneau_reservation_debut ON web.creneau_reservation (debut);
-- Commandes encore à leur premier état, et commandes remises ou annulées : lues sans parcourir tous
-- les états.
CREATE INDEX commande_etat_second ON web.commande_etat (commande_id) WHERE rang = 2;
CREATE INDEX commande_etat_finale ON web.commande_etat (commande_id)
  WHERE etat IN ('RETIREE','ANNULEE');
CREATE INDEX paiement_accepte ON web.paiement (commande_id)
  WHERE phase = 'ACCEPTEE' AND sens = 'DEBIT';
CREATE INDEX paiement_inconnu ON web.paiement (commande_id) WHERE phase = 'INCONNUE';

-- ============ Un ticket, une facture non annulée (F-DOC-01) ============
-- Deux chaînes émettrices ne partagent pas de verrou de tête : sans celui-ci, leurs transactions
-- simultanées ne voient pas la facture l'une de l'autre.
CREATE OR REPLACE FUNCTION fiscal.ticket_facturable() RETURNS trigger LANGUAGE plpgsql AS $f$
DECLARE solde BIGINT;
BEGIN
  IF NEW.nature = 'FACTURE' THEN
    PERFORM pg_advisory_xact_lock(hashtextextended(
      'fiscal.facture_ticket:' || NEW.ticket_source_id || ':' || NEW.ticket_seq, 0));
    SELECT count(*) FILTER (WHERE nature = 'FACTURE') - count(*) FILTER (WHERE nature = 'AVOIR')
      INTO solde FROM fiscal.facture_ticket
     WHERE ticket_source_id = NEW.ticket_source_id AND ticket_seq = NEW.ticket_seq;
    IF solde > 0 THEN
      RAISE EXCEPTION 'F-DOC-01 : ticket % seq % déjà facturé', NEW.ticket_source_id, NEW.ticket_seq;
    END IF;
  END IF;
  RETURN NEW;
END $f$;
