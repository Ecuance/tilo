-- Migration 0015 : rôle d'un écran de cuisine (F-RES-07, planning de préparation).
--
-- PREPARATEUR : prendre, terminer et rendre les tâches affichées. RESPONSABLE : en plus,
-- réaffecter, saisir et retirer des tâches d'avance. Le rôle est porté par le jeton de l'écran,
-- jamais demandé par le navigateur.
--
-- Valeur par défaut : les écrans déjà enregistrés deviennent PREPARATEUR, sans réécriture
-- (table en ajout seul), et le rôle le plus restreint s'applique à qui ne précise rien.
ALTER TABLE restauration.ecran
  ADD COLUMN role TEXT NOT NULL DEFAULT 'PREPARATEUR'
    CHECK (role IN ('PREPARATEUR','RESPONSABLE'));
