# tilo-poste-noyau

Service applicatif du poste de caisse Tilo, **sans IHM** : il orchestre `tilo-domain`,
`tilo-scellement`, `tilo-fiscal`, `tilo-store-local` et `tilo-sync`. C'est l'API que
l'application Tauri (`apps/tilo-poste`) appelle ; React n'affiche que des vues calculées par Rust
(ADR 0004 point 1). Crate propriétaire (`LicenseRef-Tilo-Proprietaire`, ADR 0003).

## Couverture des fonctionnalités MVP (poste)

Référence : [docs/specifications/fonctionnalites.md](../../docs/specifications/fonctionnalites.md)
(101 fonctionnalités MVP). Statut côté poste au 2026-12-19 : **fait**, **partiel**, **manquant**,
ou **hors poste** (serveur, back-office, outils).

| Fonctionnalité | Intitulé | Statut | Réalisation ou reste à faire |
|---|---|---|---|
| F-ENC-01 | Panier tactile et grille de vente | fait | `ARTICLES`, `AJOUTER_LIGNE`, panier non fiscal |
| F-ENC-02 | Lecture de codes-barres | partiel | ajout par code article ; identifiants GTIN gérés par le référentiel, résolution EAN et clé de contrôle au poste à faire |
| F-ENC-05 | Quantités décimales et unités | fait | millièmes, unité recopiée |
| F-ENC-06 | Ligne libre (article divers) | manquant | articles à prix libre exclus de la grille |
| F-ENC-07 | Prix modifié à la volée | fait | `MODIFIER_PRIX`, accord responsable, `prix_reference` + JET `PRIX_MODIFIE` dans la transaction du ticket |
| F-ENC-08 | Remises de ligne et de ticket | partiel | calcul et ventilation au plus fort reste (`tilo-domain`) ; plafond par rôle et JET `REMISE_SEUIL` à faire |
| F-ENC-09 | Paniers en attente et reprise | fait | `METTRE_EN_ATTENTE`, `REPRENDRE_PANIER`, `ABANDONNER_ATTENTE` ; persistant, rejoué à l'identique |
| F-ENC-10 | Suppression de lignes tracée | fait | JET `LIGNE_SUPPRIMEE` |
| F-ENC-11 | Validation atomique | fait | lot `BEGIN IMMEDIATE` |
| F-ENC-12 | Justificatif à la demande | partiel | impression à la demande ; dématérialisation à faire |
| F-ENC-14 | QR code de vérification | fait | gabarit ESC/POS |
| F-ENC-16 | Idempotence de la validation | fait | `VALIDER.commande` ; lien écrit dans la transaction du ticket, conservé au redémarrage |
| F-PAI-01 | Espèces et rendu | fait | `calculer_rendu` |
| F-PAI-02 | Paiement fractionné | fait |  |
| F-PAI-03 | CB par TPE autonome | fait | moyen `CB` + référence d'autorisation |
| F-PAI-05 | Chèque | fait | moyen `CHEQUE` |
| F-PAI-07 | Moyens paramétrables | partiel | configuration du poste ; paramétrage par le référentiel à faire |
| F-PAI-08 | Bons d'avoir en paiement | fait | `AVOIR_UTILISE` contrôlé contre le solde déduit de la chaîne, `SOLDE_AVOIR` ; bon d'une autre source refusé (D-FON-12 a) |
| F-COR-01 | Annulation totale | fait |  |
| F-COR-02 | Retour partiel | fait | `EVALUER_RETOUR`, cumul contrôlé |
| F-COR-03 | Avoir (bon d'achat) | partiel | retour remboursé par `AVOIR_EMIS` ; mentions imprimées du bon à vérifier (V-06) |
| F-COR-04 | Échange | manquant | deux tickets liés dans une transaction |
| F-COR-05 | Correction de moyen de paiement | manquant | `CORRECTION_REGLEMENT` + `REEMISSION` |
| F-COR-08 | Délai commercial de retour | manquant |  |
| F-COR-09 | Cumul des retours entre postes | partiel | cumul local ; contrôle serveur |
| F-COR-10 | Correction d'un mouvement d'espèces | manquant | `correction_de` non exposé |
| F-COR-11 | Correction sur période close | fait | `origine_periode_close`, JET ALERTE |
| F-SES-01 à 04 | Session, mouvements, tiroir, fermeture | fait |  |
| F-SES-05 | Rapport X | fait | JET `RAPPORT_X` |
| F-SES-06, 08 à 13 | Z, M, A, grand total, exercice, Z de secours, restitution, blocage | fait |  |
| F-SES-07 | Clôture d'établissement | hors poste | serveur |
| F-CAT-01 à 04, 12 | Catalogue versionné | partiel | référentiel appliqué et vérifié ; identifiants multiples non résolus au poste |
| F-BO-* | Back-office | hors poste |  |
| F-PER-01, 02, 09 | Imprimante, tiroir, simulateurs | fait |  |
| F-PER-03 | Lecteur de codes-barres | manquant | voir F-ENC-02 |
| F-PER-06 | Terminal de paiement | partiel | autonome, ou intégré (requête `TPE`) ; une tentative sans issue bloque tout nouvel envoi jusqu'à sa réconciliation ou l'accord d'un responsable |
| F-PER-10 | Supervision des périphériques | partiel | JET `PERIPHERIQUE_ERREUR` |
| F-SYN-01, 02, 05, 07 | Hors ligne, synchronisation, référentiel, enrôlement | fait |  |
| F-SYN-03 | Contrôles serveur | hors poste |  |
| F-SYN-04, 06 | État réseau, heure fiable | partiel | seuils hors ligne et NTP à faire |
| F-SYN-08, 09 | Remplacement de poste, rétention locale | partiel | source successeur ouverte localement après une perte de données ; remplacement d'un poste synchronisé et rétention à faire |
| F-SEC-02, 04, 08 | Authentification, accord responsable, mTLS | fait |  |
| F-SEC-01, 03, 07 | Rôles, verrouillage, clés | partiel | deux rôles ; 5 échecs de PIN verrouillent le compte (5 min, doublées à chaque échec, 1 h au plus), accords de responsable compris ; clés matérielles à faire |
| F-SEC-05, 06 | Administration, double validation | hors poste |  |
| F-SEC-09 | Durcissement du poste | manquant |  |
| F-FIS-01 à 03, 05, 07, 14 | Chaînage, numérotation, JET, duplicata, formation, version | fait |  |
| F-FIS-04, 06, 13, 16, 17 | Export JET, vérification périodique, exports, mentions, paramètres figés | partiel |  |
| F-FIS-08 à 10, 12, 15, 20 | Archives, horodatage, WORM, `tilo-verify`, ancrage, dossier | hors poste |  |
| F-INT-04 | API caisse ↔ serveur | fait |  |
| F-ADM-01, 03 | Mise en service, migrations | partiel |  |
| F-ADM-04 | Sauvegardes | fait | après chaque Z et à la demande ; restauration sur accord, plancher lu dans `dernier-accuse-<source>.json`, sinon second accord (`PLANCHER_INCONNU`) ; source restaurée figée si sa tête n'est pas prouvée être la dernière émise |
| F-ADM-02, 06 | Mises à jour signées, interventions | manquant | D-IHM-06 ouverte |
| F-ADM-07 | Parc de postes | hors poste |  |
| F-ACC-05, 06 | Français, formats | fait |  |
| F-ACC-01 | Ergonomie tactile et clavier | partiel |  |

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
| `VALIDER` | `reglements: [{moyen, montant, ref_externe?}]`, `commande?` (`VuePanier.commande`) | `TICKET` | `TICKET` scellé, stocké, en file d'envoi ; relance de la même `commande` : même ticket, rien de scellé (F-ENC-16) ; `AVOIR_UTILISE` contrôlé contre le solde du bon (F-PAI-08) |
| `ANNULER` | `numero`, `motif_code`, `motif?` | `TICKET` | contre-passation totale + JET `CONTRE_PASSATION` |
| `RETOURNER` | `numero`, `lignes: [{num, quantite_milli}]`, `remboursements`, `motif_code`, `motif?` | `TICKET` | retour partiel, cumul contrôlé + JET `CONTRE_PASSATION` |
| `MOUVEMENT_ESPECES` | `nature: APPORT\|PRELEVEMENT\|DEPENSE`, `montant`, `motif_code`, `motif?`, `justificatif?` | `SESSION` | `MOUVEMENT_ESPECES` + JET miroir `MOUVEMENT_ESPECES` |
| `FERMER_SESSION` | `comptage`, `motif_ecart?` | `FERMETURE` | `SESSION_FERMETURE` + JET `SESSION_FERMEE` (motif exigé au-delà du seuil) |
| `CLOTURE_Z` | `cascade_mensuelle?` (facultatif, compatibilité) | `CLOTURES` | un lot : fermeture d'office + `SESSION_FERMEE {forcee_par_z}`, Z (journée en retard le cas échéant), M / A en cascade, JET `CLOTURE_EFFECTUEE` ; puis M / A différées dues |
| `DUPLICATA` | `numero`, `motif`, `responsable?: {responsable_id, pin}` (exigé dès le 2e, D-INA-06 ; sinon `HABILITATION`) | `TICKET` (marquage `DUPLICATA n`) | un lot : `IMPRESSION {DUPLICATA, rang, motif, gabarit}` + JET `DUPLICATA` (miroir), puis impression ; échec → `IMPRESSION {ECHEC_IMPRESSION}` + JET, erreur `PERIPHERIQUE` |
| `IMPRIMER` | `numero` | `IMPRESSION` (`VueImpression` : identifiant, nature, aperçu) | original rendu depuis le canon scellé puis `IMPRESSION {ORIGINAL}` ; refusé (`INTERDIT`) si déjà remis |
| `ARTICLES` | `categorie?`, `recherche?` | `ARTICLES` (`VueGrille` : catégories, articles, régime) | — (grille du référentiel appliqué, prix et taux résolus par `tilo-domain` dans le régime du ticket ; recherche sans casse ni accents) |
| `CHOISIR_REGIME` | `regime` (`SUR_PLACE`, `A_EMPORTER`…) | `PANIER` | — (régime du ticket parmi `regimes_proposes`, avant la première ligne seulement) |
| `RAPPORT_X` | `imprimer` | `RAPPORT_X` (`VueRapportX`) | JET `RAPPORT_X {seq_fin_couvert, ca_ttc, sha512_contenu}` ; même moteur que le Z (INV-CLO-16), aucune écriture fiscale ni remise à zéro ; panne d'imprimante → JET `PERIPHERIQUE_ERREUR` + `erreur_impression` |
| `LISTE_CLOTURES` | `limite?` (20 par défaut, 200 au plus) | `CLOTURES` (`remise` : déjà imprimée) | — (clôtures scellées du mode courant, les plus récentes d'abord) |
| `IMPRIMER_CLOTURE` | `seq`, `motif?`, `responsable?` | `IMPRESSION` | Z / M / A rendue depuis son canon (gabarit `TILO-CLOTURE-ESCPOS-80/58` versionné, mentions de conformité) : `IMPRESSION {ORIGINAL, type_document CLOTURE}`, puis duplicata (motif exigé, responsable dès le 2e) + JET `DUPLICATA` |
| `ENTRER_FORMATION` | `responsable_id`, `pin` | `ETAT` | JET `ENTREE_ECOLE` (chaîne réelle) |
| `SORTIR_FORMATION` | — | `ETAT` | JET `SORTIE_ECOLE` (chaîne réelle) |
| `ARRET` | — | `OK` | JET `ARRET` |
| `TICKETS` | `filtre: {date_du?, date_au?, session_seq?, avant_seq?, limite?}` | `TICKETS` (`PageTickets`, curseur `suivant`) | — (lecture seule des tickets scellés en base, persistants) |
| `LIRE_TICKET` | `numero` | `TICKET` | — (relu depuis la base) |
| `OUVRIR_TIROIR` | `motif: MONNAIE\|CONTROLE\|FOND\|AUTRE`, `commentaire?`, `responsable?: {responsable_id, pin}` | `TIROIR` | JET `TIROIR_SANS_VENTE` (ALERTE + responsable au-delà de 5 par session, D-INA-06), puis pilote `CommandeTiroir` ; refusé en formation (D-STO-12) |
| `RETIRER_REMISE_LIGNE` / `RETIRER_REMISE_TICKET` | `num` / `indice` | `PANIER` | — (avant validation) |
| `EVALUER_RETOUR` | `numero`, `lignes` | `EVALUATION_RETOUR` | — (quantités retournables, montants au prorata, cumul INV-INALT-06) |
| `MODIFIER_PRIX` | `num`, `pu`, `motif`, `responsable?` (exigé pour un caissier, F-SEC-04) | `PANIER` (`prix_reference` affiché barré) | JET `PRIX_MODIFIE` scellé dans la transaction du ticket à la validation (ALERTE au-delà de 20 % de baisse) |
| `METTRE_EN_ATTENTE` / `PANIERS_ATTENTE` | `nom?` / — | `PANIERS_ATTENTE` | — (fichier non fiscal `attente-<source>.json`, réel et formation séparés) |
| `REPRENDRE_PANIER` | `id` | `PANIER` | — (rejoué par `tilo-domain`, accepté seulement à l'identique) |
| `ABANDONNER_ATTENTE` | `id`, `motif` | `PANIERS_ATTENTE` | JET `VENTE_ABANDONNEE` (nombre de lignes, montant) |
| `SOLDE_AVOIR` | `numero` (ticket de retour) | `SOLDE_AVOIR` | — (émis − utilisé, déduit des enregistrements) |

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
isolation de la formation, IPC JSON. `tests/integration/miroirs.rs` : présence et contenu de chaque miroir,
atomicité (signataire en panne au milieu du lot : rien d'écrit). `tests/integration/clotures_differees.rs` :
M différée sans Z le dernier jour, rattrapage de plusieurs mois et exercice clos au redémarrage,
Z d'une journée en retard, écriture refusée en période close. `tests/synchronisation_pg.rs` : ventes hors ligne puis
reprise avec un `tilo-serveur` réel (PostgreSQL, mTLS), ignoré sans `TILO_TEST_DATABASE_URL`.
`tests/integration/encaissement.rs` : panier en attente retrouvé après redémarrage puis validé avec un prix
modifié (JET `PRIX_MODIFIE` contigu au ticket), idempotence de la validation, abandon tracé,
isolation de la formation, bon d'avoir émis par un retour puis consommé sans dépasser son solde
(annulation qui restitue le solde, ventilation au rapport X et au Z). Propriété (`proptest`,
`attente.rs`) : tout panier mis en attente se rejoue à l'identique après aller-retour JSON.

## Continuité après incident

- **Source figée** (ADR 0002, D-INA-10, TECH-NUM-01 ; `noyau/succession.rs`) : une sauvegarde
  restaurée ne continue la même source que si la base remplacée était lisible, intègre et de même
  tête. Sinon la source est figée (`source-figee-<source>.json`, erreur `SOURCE_FIGEE`), sans
  aucune écriture dans sa chaîne ; ses tickets se lisent par `tickets_figes` et `lire_ticket_fige`.
  Un accusé du serveur ne prouve rien : des ventes hors ligne ont pu le suivre.
- **Source successeur** : `designer_successeur` (responsable) donne `P01B`, puis `P01C`. La genèse
  engage la dernière tête connue ; `RESTAURATION` et `COMPTEURS_REPORT` sont scellés avec
  l'enrôlement. Refusé si la base de la source peut continuer. Reste à faire : poste synchronisé
  (enrôlement au serveur, `SOURCE_REMPLACEE`, `PERTE_DONNEES`), envoi des enregistrements de la
  source figée jamais transmis, perpétuel reporté dans le premier Z (CL § 4.6), reprise des tables
  et des paniers en attente.
- **Base disparue** : une source déjà ouverte (`source-ouverte-<source>.json`, ou une sauvegarde)
  dont la base manque est refusée (`BASE_ALTEREE`), jamais recréée vide. L'effacement de tout le
  répertoire n'est pas détectable sans le serveur ou un TPM.
- **Sauvegardes** : `<base>-n<seq>-<ms>.db`, classées par numéro puis par heure ; la copie qui vient
  d'être vérifiée n'est jamais effacée. Le Z automatique sauvegarde comme le Z manuel.
- **Z différé** : une tentative de carte sans issue connue refuse le Z (JET `CLOTURE_DIFFEREE`, une
  fois par journée). Issue : interroger le TPE, ou `FORCER_INCONNUE` avec un responsable, même sans
  TPE intégré. Un paiement accepté sans ticket ne bloque rien : `EtatPoste.paiements_sans_ticket`.
- **Commandes à table** : une commande prise par un autre poste est refusée en ligne ; hors ligne
  elle se reprend avec `reprise_non_confirmee`, et un conflit constaté ensuite reste dans `avis`
  jusqu'à `MASQUER_AVIS_TABLES`.

## Écarts et reste à faire

- Périphériques (`peripheriques.rs`, `noyau/impression.rs`, crate `tilo-peripheriques`) :
  imprimante simulée par défaut ; `brancher_peripheriques` branche aussi le pilote du tiroir
  (impulsion après un encaissement ou un mouvement d'espèces **réel**, jamais en formation) ;
  impression automatique après vente si `imprimer_apres_vente` (désactivée par défaut,
  LEG-TICKET-01). Échec du pilote du tiroir ou de l'imprimante (rapport X) : JET
  `PERIPHERIQUE_ERREUR` (ALERTE, `bloquant: false`), la vente continue. Non fait : envoi
  électronique des justificatifs.
- `SYNC_OK` agrégé (au plus un par heure + un avant chaque Z, D-INA-09), cumulé à
  l'enregistrement de chaque accusé et repris au redémarrage ; `CLE_ENROLEMENT` sans attestation matérielle
  (`empreinte_attestation = AUCUNE`, clés logicielles).
- `HorlogeSysteme` à fuseau fixe (pas de changement d'heure), `ntp` non vérifié.
- Référentiel du serveur (`referentiel.rs`, `noyau/referentiel.rs`, D-CAT-20) :
  `CatalogueReferentiel` résout prix et taux depuis le jeu appliqué (bascules programmées
  appliquées hors ligne) ; `synchroniser_referentiel` / `appliquer_referentiel` vérifient la
  publication `REFERENTIEL_PUBLIE`, la racine et chaque empreinte, journalisent
  `REFERENTIEL_APPLIQUE` (ou `ANOMALIE_INTEGRITE` sur refus) ; `charger_referentiel` revérifie
  le jeu au démarrage ; grille `ARTICLES` et régime par ticket (`avec_regimes`) depuis le jeu.
  Reste : menus, promotions avancées, territoire par établissement dans le référentiel (lu dans
  la configuration du poste) ; `CatalogueFixe` reste pour les tests et le catalogue de développement.
- Index des tickets en mémoire (toute la chaîne relue au démarrage) ; menus non reconstruits
  pour les corrections ; remises `PRIX_MODIFIE` / `REMISE_SEUIL` non exposées.
- Z automatique (`cloture_automatique`, `demarrer_clotures_automatiques`) : à l'heure de coupure
  si le poste tourne (fermeture forcée, `AUTO_HEURE_FIXE`), SECOURS au démarrage sans session ;
  avec une session ouverte au démarrage, attente de la confirmation de l'opérateur (CLOTURE_Z
  manuel). Reste : verrouillage des comptes après échecs ; espèces du rapport X limitées à la
  session ouverte.
