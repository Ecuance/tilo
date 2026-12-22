# Site de vente en ligne et planning de préparation : plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task.

**Goal:** vendre en ligne sur une chaîne fiscale `WEB-<site>` et planifier la préparation de toutes les commandes.

**Architecture:** le serveur fiscal calcule, réserve, encaisse et scelle ; le site public n'est qu'un client mTLS sans clé fiscale ni base. Le planning est un calcul pur, exposé par le service de l'écran de cuisine.

**Tech Stack:** Rust, axum, sqlx / PostgreSQL 18, Laravel Rust + Inertia + React 19, bun.

**Spec:** `docs/superpowers/specs/2026-12-22-site-et-planning-cuisine-design.md`

## Global Constraints

- Règles de `CLAUDE.md` : ajout seul, `rust_decimal` ou centimes entiers, pas de `unwrap` en production, exigences citées, français, en-tête SPDX propriétaire.
- Test d'abord, vu en échec, puis code. Tests d'intégration dans `tests/integration/<sujet>.rs`, déclarés par `mod` dans `main.rs`.
- Migrations : `0012_vente_en_ligne.sql` (partie 1), `0013_planning_preparation.sql` (partie 2) ; triggers d'ajout seul et droits comme en 0007.
- Fin de tâche : fmt, clippy `-D warnings`, tests des paquets touchés et dépendants. L'agent principal seul commite.

## Review Focus

- Notification de paiement reçue deux fois, ou en même temps que la lecture directe : un seul ticket (tâche 3).
- Paiement accepté après expiration : scellé et honoré, avec alerte (tâche 4).
- Dernière place d'un créneau demandée par deux clients : un seul l'obtient (tâche 2).
- Vente à 23:59 confirmée à 00:01, ou site sans vente pendant deux mois : clôtures dues faites avant (tâche 3).
- Deux préparateurs prennent la même tâche : le second reçoit un refus clair (tâche 7).

## Partie 1 : site

### Task 1 : carte et panier partagés
**Files:** Create `crates/tilo-carte/` (déplacer `apps/tilo-borne/src/calcul.rs` et `fuseau.rs`) ; Modify `apps/tilo-borne`.
**Produces:** `CatalogueVente::nouveau(JeuCatalogue, ParametresVente)`, `carte(InstantVente)`, `calculer(&[LigneDemandeeDto], InstantVente)`, et `ticket(&[LigneDemandeeDto], &[Reglement], InstantVente) -> Result<TicketValide, ErreurCalcul>` ; canal et régime viennent de `ParametresVente`.
- [ ] Tests de la borne inchangés et verts après déplacement.
- [ ] `canal_web_applique_sa_liste_de_prix`, `total_du_ticket_egal_total_du_panier`, `article_alcoolise_absent_du_canal_web`.

### Task 2 : commandes et créneaux
**Files:** Create migration 0012, `crates/tilo-store-pg/src/vente_en_ligne.rs`, tests `integration/vente_en_ligne.rs`.
**Produces:** schéma `web` (`site`, `creneau_regle`, `commande`, `commande_etat`, `creneau_reservation`, `commande_client` seule table effaçable) ; `DepotPg::{definir_site, creneaux_libres, creer_commande_web, changer_etat_commande_web, commande_web, commandes_web_a_expirer, effacer_client_web}`.
- [ ] `derniere_place_prise_une_seule_fois` (deux connexions concurrentes), `meme_cle_rend_la_meme_commande`, `meme_cle_contenu_different_refuse`, `etat_en_arriere_refuse`, `expiration_libere_le_creneau`, `update_delete_truncate_interdits`, `effacement_client_garde_la_commande`.

### Task 3 : poste virtuel (fiscal)
**Files:** Create `crates/tilo-poste-virtuel/` ; Modify `tilo-store-pg` (écriture d'une source tenue par le serveur sous verrou de tête), `tilo-version/src/perimetre.rs`, `CHANGELOG-FISCAL.md` (3.0.0).
**Produces:** `PosteVirtuel::ouvrir(ClesPosteVirtuel, ParametresMoteur)` ; `initier_paiement`, `sceller_vente_payee(commande_id, TicketValide, IssuePaiement) -> RefDocument`, `annuler_vente`, `cloturer_echeances(maintenant)`. Le ticket et l'état `PAYEE` sont dans la même transaction ; une commande déjà scellée rend sa référence d'origine.
- [ ] `vente_en_ligne_scellee_dans_la_chaine_web`, `double_confirmation_un_seul_ticket` (concurrence réelle), `montant_different_rien_scelle`, `z_automatique_a_la_coupure`, `clotures_dues_rattrapees_avant_la_vente`, `annulation_inverse_exacte`, `referentiel_applique_avant_usage`, `coupure_entre_scellement_et_commit_sans_trou`, `export_accepte_par_tilo_verify`, `falsification_detectee_par_tilo_verify`.

### Task 4 : API du site et paiement
**Files:** Create `apps/tilo-serveur/src/web/{mod,paiement,taches}.rs` ; Modify `lib.rs`, `main.rs`.
**Produces:** `/v1/web/{site}/…` : `carte`, `panier`, `creneaux`, `commandes`, `commandes/{id}`, `paiements/notification` ; identité mTLS `WEB-<site>` exigée ; trait `PrestatairePaiement { ouvrir, etat, rembourser, verifier_notification }`, `PrestataireSimule`. Tâche périodique : expiration, issues sans réponse, clôtures.
- [ ] `site_ne_lit_pas_un_autre_site`, `notification_non_authentifiee_refusee`, `paiement_apres_expiration_honore_avec_alerte`, `issue_perdue_retrouvee_par_lecture`, `prestataire_simule_refuse_en_production`, `site_sans_mentions_ferme`, `montants_du_client_ignores`.

### Task 5 : retrait payé au poste
**Files:** Modify `tilo-api-types`, `apps/tilo-serveur/src/commandes_table.rs`, `tilo-poste-noyau/src/noyau/table.rs`, `apps/tilo-poste/ui`.
- [ ] `commande_a_retirer_visible_au_poste`, `encaissement_au_retrait_scelle_par_le_poste_seulement`, `commande_deja_payee_non_encaissable`, `double_encaissement_refuse`.

### Task 6 : site public
**Files:** Create `apps/tilo-site/` (Laravel Rust, port et configuration comme `tilo-backoffice`). D'abord vérifier que deux applications Laravel (bibliothèque `app`) cohabitent dans le workspace ; sinon s'arrêter et le signaler.
- [ ] Pages carte, panier, créneau, coordonnées, paiement, suivi. Utilisable au clavier et sur téléphone ; aucun prix calculé dans le navigateur ; `serveur_fiscal_indisponible_message_clair`, `lien_de_suivi_inconnu_404`, `double_clic_une_commande`.

## Partie 2 : planning

### Task 7 : calcul et stockage
**Files:** Create `crates/tilo-preparation/` (pure, sans I/O), migration 0013, `crates/tilo-store-pg/src/preparation.rs`.
**Produces:** `planifier(&[Tache], &Capacites, maintenant_ms: i64) -> Planning` ; `Tache { id, commande, poste, libelle, quantite_milli, duree_s, promise_ms: Option<i64>, recue_ms, etat, preparateur }` ; `DepotPg::{definir_temps_preparation, temps_preparation, ajouter_tache_avance, taches_avance, changer_tache, preparateurs}`.
- [ ] `debut_au_plus_tard_depuis_l_heure_promise`, `capacite_du_poste_respectee`, `urgence_puis_anciennete`, `lignes_d_une_commande_finissent_ensemble`, `retard_signale`, `sans_duree_connue_temps_du_poste` ; propriétés : déterminisme, aucune tâche perdue ni doublée, capacité jamais dépassée.
- [ ] `prise_concurrente_un_seul_gagnant`, `tache_repetee_un_jour_sur_deux`, `ajout_seul`.

### Task 8 : API et écrans
**Files:** Create `apps/tilo-borne/src/planning.rs`, `apps/tilo-borne/ui-cuisine/` ; Modify `cuisine.rs`.
**Produces:** `/cuisine/planning`, `/api/cuisine/planning`, `/api/cuisine/taches…` ; jeton d'écran existant, rôle `RESPONSABLE` ou `PREPARATEUR` sur le jeton.
- [ ] `ecran_d_un_poste_ne_voit_que_le_sien`, `toutes_taches_terminees_bon_pret`, `bon_pret_depuis_le_kds_termine_les_taches`, `preparateur_ne_reaffecte_pas`, `commande_du_site_dans_le_planning`, `annulation_retire_les_taches`.

### Task 9 : capacité vers le site
**Files:** Modify `vente_en_ligne.rs`, `apps/tilo-serveur/src/web/mod.rs`.
- [ ] `creneau_plein_en_cuisine_non_propose`, `commande_en_cours_non_refusee_si_le_planning_change`.

## Clôture

### Task 10 : administration, bout en bout, documentation
- [ ] MCP et back-office : créer un site, règles de créneaux, temps de préparation, préparateurs, annulation motivée.
- [ ] `tests/tilo-e2e` : commande payée en ligne, préparée, retirée, Z du site, export accepté par `tilo-verify`.
- [ ] `obligations-caisse.md` (vente à distance, sources vérifiées), décisions, ADR 0006, couverture, traçabilité, Docker, `CLAUDE.md` (liste des membres).
