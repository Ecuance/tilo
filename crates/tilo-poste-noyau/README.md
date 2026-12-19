# tilo-poste-noyau

Service applicatif du poste de caisse Tilo, **sans IHM** : il orchestre `tilo-domain`,
`tilo-scellement`, `tilo-fiscal`, `tilo-store-local` et `tilo-sync`. C'est l'API que
l'application Tauri (`apps/tilo-poste`) appelle ; React n'affiche que des vues calculées par Rust
(ADR 0004 point 1). Crate propriétaire (`LicenseRef-Tilo-Proprietaire`, ADR 0003).

## Branchement (Tauri)

```rust
use std::sync::Arc;
use tilo_poste_noyau::{PosteNoyau, ConfigPoste, Services, HorlogeSysteme, ipc::{Requete, Reponse}};

let noyau = PosteNoyau::demarrer(config, Services {
    horloge: Arc::new(HorlogeSysteme { tz_min: 60, coupure_min: 240 }),
    authentificateur, catalogue,            // traits Authentificateur, Catalogue
    signataires, signataires_formation,     // trait JeuSignataires (TPM/HSM à venir)
})?;                                        // Err(ErreurNoyau::BaseAlteree) : refus de démarrer
let sync = noyau.demarrer_synchronisation(client_sync, Duration::from_secs(30)); // runtime tokio

// Commande Tauri unique (recommandé) : JSON in → JSON out, sans dépendance à Tauri ici.
#[tauri::command]
fn tilo(etat: tauri::State<PosteNoyau>, requete: Requete) -> Result<Reponse, ErreurIpc> {
    etat.traiter(requete)
}
```

`PosteNoyau` est `Clone + Send + Sync` (verrou interne) ; les méthodes sont synchrones et
courtes (SQLite + signature). À l'arrêt : `sync.arreter().await` puis `noyau.arreter()` (JET `ARRET`).

## IPC (`ipc.rs`, serde)

Requête : `{"type": "<OPERATION>", ...champs}`. Réponse : `{"type": "<VUE>", "donnees": ...}`.
Erreur : `ErreurIpc { code, message }` (codes stables : `BASE_ALTEREE`, `NON_CONNECTE`,
`AUTHENTIFICATION_REFUSEE`, `HABILITATION`, `SESSION_REQUISE`, `PANIER_VIDE`, `REFUS_FISCAL`,
`REFUS_METIER`, `DOCUMENT_INCONNU`, `RECONSTRUCTION_IMPOSSIBLE`, `CATALOGUE`, `INTERDIT`,
`BLOQUE`…). Montants en **centimes entiers**, quantités en **millièmes**, jamais de flottant.

| `type` de requête | Champs | Réponse | Effet fiscal |
|---|---|---|---|
| `ETAT` | — | `ETAT` | — |
| `CONNEXION` | `operateur_id`, `pin` | `OPERATEUR` | JET `CONNEXION` / `ECHEC_CONNEXION` (PIN jamais journalisé) |
| `DECONNEXION` | — | `OK` | JET `DECONNEXION` |
| `OUVRIR_SESSION` | `fond: {coupures: [{valeur, nombre}], autres: {moyen: centimes}}` | `SESSION` | M / A différées dues, puis `SESSION_OUVERTURE` + JET `SESSION_OUVERTE` |
| `PANIER` | — | `PANIER` | — |
| `AJOUTER_LIGNE` | `code_article`, `quantite_milli` | `PANIER` | — (session exigée) |
| `RETIRER_LIGNE` | `num`, `motif?` | `PANIER` | JET `LIGNE_SUPPRIMEE` |
| `REMISE_LIGNE` | `num`, `remise: {type_remise: {type: POURCENT\|MONTANT\|OFFERT, ...}, libelle, motif?}` | `PANIER` | — |
| `REMISE_TICKET` | `remise` (POURCENT ou MONTANT) | `PANIER` | — |
| `ABANDONNER_PANIER` | `motif` | `OK` | JET `VENTE_ABANDONNEE` |
| `VALIDER` | `reglements: [{moyen, montant, ref_externe?}]` | `TICKET` | `TICKET` scellé, stocké, en file d'envoi |
| `ANNULER` | `numero`, `motif_code`, `motif?` | `TICKET` | contre-passation totale + JET `CONTRE_PASSATION` |
| `RETOURNER` | `numero`, `lignes: [{num, quantite_milli}]`, `remboursements`, `motif_code`, `motif?` | `TICKET` | retour partiel, cumul contrôlé + JET `CONTRE_PASSATION` |
| `MOUVEMENT_ESPECES` | `nature: APPORT\|PRELEVEMENT\|DEPENSE`, `montant`, `motif_code`, `motif?`, `justificatif?` | `SESSION` | `MOUVEMENT_ESPECES` + JET miroir `MOUVEMENT_ESPECES` |
| `FERMER_SESSION` | `comptage`, `motif_ecart?` | `FERMETURE` | `SESSION_FERMETURE` + JET `SESSION_FERMEE` (motif exigé au-delà du seuil) |
| `CLOTURE_Z` | `cascade_mensuelle?` (facultatif, compatibilité) | `CLOTURES` | un lot : fermeture d'office + `SESSION_FERMEE {forcee_par_z}`, Z (journée en retard le cas échéant), M / A en cascade, JET `CLOTURE_EFFECTUEE` ; puis M / A différées dues |
| `DUPLICATA` | `numero`, `motif` | `TICKET` (marquage `DUPLICATA n`) | un lot : `IMPRESSION {DUPLICATA, rang, motif, gabarit}` + JET `DUPLICATA` (miroir), puis impression ; échec → `IMPRESSION {ECHEC_IMPRESSION}` + JET, erreur `PERIPHERIQUE` |
| `IMPRIMER` | `numero` | `IMPRESSION` (`VueImpression` : identifiant, nature, aperçu) | original rendu depuis le canon scellé puis `IMPRESSION {ORIGINAL}` ; refusé (`INTERDIT`) si déjà remis |
| `ENTRER_FORMATION` | `responsable_id`, `pin` | `ETAT` | JET `ENTREE_ECOLE` (chaîne réelle) |
| `SORTIR_FORMATION` | — | `ETAT` | JET `SORTIE_ECOLE` (chaîne réelle) |
| `ARRET` | — | `OK` | JET `ARRET` |
| `TICKETS` | `filtre: {date_du?, date_au?, session_seq?, avant_seq?, limite?}` | `TICKETS` (`PageTickets`, curseur `suivant`) | — (lecture seule des tickets scellés en base, persistants) |
| `LIRE_TICKET` | `numero` | `TICKET` | — (relu depuis la base) |
| `OUVRIR_TIROIR` | `motif: MONNAIE\|CONTROLE\|FOND\|AUTRE`, `commentaire?`, `responsable?: {responsable_id, pin}` | `TIROIR` | JET `TIROIR_SANS_VENTE` (ALERTE + responsable au-delà de 5 par session, D-INA-06), puis pilote `CommandeTiroir` ; refusé en formation (D-STO-12) |
| `RETIRER_REMISE_LIGNE` / `RETIRER_REMISE_TICKET` | `num` / `indice` | `PANIER` | — (avant validation) |
| `EVALUER_RETOUR` | `numero`, `lignes` | `EVALUATION_RETOUR` | — (quantités retournables, montants au prorata, cumul INV-INALT-06) |

Chaque méthode existe aussi en Rust (`connecter`, `ouvrir_session`, `ajouter_ligne`, `valider`,
`annuler`, `retourner`, `mouvement_especes`, `fermer_session`, `cloture_z`, `duplicata`,
`entrer_formation`, `sortir_formation`, `etat`, `file_envoi`…). Vues : `EtatPoste` (mode,
`marquages` à afficher en permanence — `["FORMATION"]` en formation —, opérateur, état des
chaînes réelle et formation, `en_ligne`, `en_attente_sync`), `VuePanier`, `VueTicket`,
`VueSession`, `VueFermeture`, `VueCloture`.

## Garanties et fonctionnement

| Point | Réalisation | Exigences |
|---|---|---|
| Démarrage | bases réelle (`fiscal-P-….db`) et formation (`ecole-F-….db`) ouvertes et **vérifiées** ; refus si altérée ; enrôlement au premier démarrage ; moteur de clôture, session ouverte et index **reconstruits** depuis les enregistrements ; JET `DEMARRAGE` (arrêt anormal signalé) puis `VERSION_LOGICIEL` si la version change | LEG-INALT-01, INA § 3.13, INV-INALT-14, règle 10 |
| Écriture | lot atomique `BEGIN IMMEDIATE` (`tilo-store-local`) : opération **et** miroirs JET (`SESSION_OUVERTE`, `SESSION_FERMEE`, `MOUVEMENT_ESPECES`, `CONTRE_PASSATION`, `CLOTURE_EFFECTUEE`, `CLE_ENROLEMENT` avec la genèse), chaque étape scellée contre une copie de travail du moteur ; tout ou rien ; observation après validation ; désynchronisation → noyau bloqué jusqu'au redémarrage | ADR 0001, ADR 0002, règle 8, D-INA-02 |
| Corrections | ticket d'origine **recalculé** depuis son canon par `tilo-domain` et accepté seulement si le canon recalculé est identique ; retours antérieurs rejoués (cumul) ; refus fiscal final par le moteur | LEG-INALT-02, INV-INALT-05/06 |
| Clôtures | Z (session fermée d'office avant ; journée en retard datée de sa journée), M en cascade le dernier jour du mois, sinon **différée** : émise à la première action du mois suivant ou au redémarrage (rattrapage de plusieurs mois, M vides), A d'un exercice écoulé puis ouverture de l'exercice suivant configuré | LEG-CLOT-01 à 05, CL § 4.4, § 6.3, INV-CLO-* |
| Formation | base et source `F-*` séparées, politique `POL-FR-ECOLE-2027-1`, responsable exigé, marquage, aucun document réel accessible | règle 4, INV-CLO-13 |
| Synchronisation | `FileOutbox` implémente `tilo_sync::FileEnvoi` sur l'outbox SQLite ; accusés vérifiés par `ClientSync` puis enregistrés en ajout seul ; tâche tokio sans verrou pendant le réseau ; JET de transition `HORS_LIGNE` / `EN_LIGNE` / `SYNC_ECHEC` | MS § 7.1-7.3 |

## Tests

`cargo test -p tilo-poste-noyau` : scénario hors ligne complet (connexion, session, ventes,
retrait de ligne, remises, abandon, annulation, retours cumulés, prélèvement, fermeture, Z,
duplicatas, journal vérifié, miroirs et recalcul des clôtures), cascade J → M → A et exercice suivant (y compris après
redémarrage), redémarrage à état identique, changement de version, base altérée refusée,
isolation de la formation, IPC JSON. `tests/miroirs.rs` : présence et contenu de chaque miroir,
atomicité (signataire en panne au milieu du lot : rien d'écrit). `tests/clotures_differees.rs` :
M différée sans Z le dernier jour, rattrapage de plusieurs mois et exercice clos au redémarrage,
Z d'une journée en retard, écriture refusée en période close. `tests/synchronisation_pg.rs` : ventes hors ligne puis
reprise avec un `tilo-serveur` réel (PostgreSQL, mTLS), ignoré sans `TILO_TEST_DATABASE_URL`.

## Écarts et reste à faire

- Périphériques (`peripheriques.rs`, `noyau/impression.rs`, crate `tilo-peripheriques`) :
  imprimante simulée par défaut ; `brancher_peripheriques` branche aussi le pilote du tiroir
  (impulsion après un encaissement ou un mouvement d'espèces **réel**, jamais en formation) ;
  impression automatique après vente si `imprimer_apres_vente` (désactivée par défaut,
  LEG-TICKET-01). Non faits : responsable exigé dès le 2e duplicata (D-INA-06), impression des
  Z / X, envoi électronique.
- `SYNC_OK` agrégé (au plus un par heure + un avant chaque Z, D-INA-09) : la fenêtre d'une heure
  repart à zéro au redémarrage ; `CLE_ENROLEMENT` sans attestation matérielle
  (`empreinte_attestation = AUCUNE`, clés logicielles).
- `HorlogeSysteme` à fuseau fixe (pas de changement d'heure), `ntp` non vérifié.
- Référentiel du serveur (`referentiel.rs`, `noyau/referentiel.rs`, D-CAT-20) :
  `CatalogueReferentiel` résout prix et taux depuis le jeu appliqué (bascules programmées
  appliquées hors ligne) ; `synchroniser_referentiel` / `appliquer_referentiel` vérifient la
  publication `REFERENTIEL_PUBLIE`, la racine et chaque empreinte, journalisent
  `REFERENTIEL_APPLIQUE` (ou `ANOMALIE_INTEGRITE` sur refus) ; `charger_referentiel` revérifie
  le jeu au démarrage. Reste : vue des articles pour l'IHM depuis le jeu, menus, promotions
  avancées ; `CatalogueFixe` reste pour les tests et le catalogue de développement.
- Index des tickets en mémoire (toute la chaîne relue au démarrage) ; menus non reconstruits
  pour les corrections ; remises `PRIX_MODIFIE` / `REMISE_SEUIL` non exposées.
- Z automatique (`cloture_automatique`, `demarrer_clotures_automatiques`) : à l'heure de coupure
  si le poste tourne (fermeture forcée, `AUTO_HEURE_FIXE`), SECOURS au démarrage sans session ;
  avec une session ouverte au démarrage, attente de la confirmation de l'opérateur (CLOTURE_Z
  manuel). Reste : rapport X, verrouillage des comptes après échecs, JET `PERIPHERIQUE_ERREUR`
  sur échec du pilote du tiroir.
