-- Migration 0021 : alerte d'un paiement resté sans issue (LEG-CHAMP-04, F-WEB-04).
--
-- Un paiement INCONNUE que le prestataire ne sait pas expliquer n'est plus abandonné en silence :
-- sa relecture ne s'arrête qu'une fois cette alerte levée.
ALTER TABLE web.alerte DROP CONSTRAINT alerte_nature_check;
ALTER TABLE web.alerte ADD CONSTRAINT alerte_nature_check
  CHECK (nature IN ('MONTANT_DIFFERENT','PAIEMENT_EN_DOUBLE','PAIEMENT_APRES_EXPIRATION',
                    'DOUBLE_ENCAISSEMENT','TICKET_SANS_COMMANDE','PAIEMENT_SANS_ISSUE'));
