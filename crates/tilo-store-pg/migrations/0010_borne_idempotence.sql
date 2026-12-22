-- Migration 0010 : renvoi sans doublon des commandes à table (F-RES-12, ADR 0005, TECH-RES-01).
--
-- cle_client : UUID tiré par la borne pour un panier et conservé jusqu'à la réponse ; un renvoi
-- après une réponse perdue porte la même clé et ne crée pas de seconde commande.
-- contenu_hash : SHA-512 des lignes demandées ; la même clé avec un autre contenu est refusée.
--
-- Colonnes facultatives : les commandes déjà reçues n'en ont pas, et ne sont pas réécrites
-- (table en ajout seul). La clé n'a de sens que pour la borne qui l'a tirée.
ALTER TABLE borne.commande
  ADD COLUMN cle_client   UUID,
  ADD COLUMN contenu_hash BYTEA,
  ADD CONSTRAINT commande_cle_et_contenu CHECK ((cle_client IS NULL) = (contenu_hash IS NULL)),
  ADD CONSTRAINT commande_contenu_sha512
    CHECK (contenu_hash IS NULL OR octet_length(contenu_hash) = 64);

CREATE UNIQUE INDEX commande_cle_client ON borne.commande (borne_id, cle_client)
  WHERE cle_client IS NOT NULL;
