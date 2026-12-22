-- Migration 0026 : fiche d'un poste successeur (ADR 0002, D-INA-10).
--
-- Un poste remplacé reprend sous un nouvel identifiant, suffixé d'une lettre de génération
-- (P01 → P01B). La fiche de poste (0004) n'admettait que P et 2 ou 3 chiffres. Seul le contrôle de
-- forme est élargi : aucune ligne n'est touchée, l'ajout seul et les droits ne changent pas.
ALTER TABLE referentiel.poste_version
  DROP CONSTRAINT poste_version_id_check,
  DROP CONSTRAINT poste_version_code_check,
  ADD CONSTRAINT poste_version_id_check CHECK (id ~ '^P-[A-Z0-9]{1,16}-P[0-9]{2,3}[B-Z]?$'),
  ADD CONSTRAINT poste_version_code_check CHECK (code ~ '^P[0-9]{2,3}[B-Z]?$');
