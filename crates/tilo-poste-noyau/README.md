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
| `OUVRIR_SESSION` | `fond: {coupures: [{valeur, nombre}], autres: {moyen: centimes}}` | `SESSION` | `SESSION_OUVERTURE` |
| `PANIER` | — | `PANIER` | — |
| `AJOUTER_LIGNE` | `code_article`, `quantite_milli` | `PANIER` | — (session exigée) |
| `RETIRER_LIGNE` | `num`, `motif?` | `PANIER` | JET `LIGNE_SUPPRIMEE` |
| `REMISE_LIGNE` | `num`, `remise: {type_remise: {type: POURCENT\|MONTANT\|OFFERT, ...}, libelle, motif?}` | `PANIER` | — |
| `REMISE_TICKET` | `remise` (POURCENT ou MONTANT) | `PANIER` | — |
| `ABANDONNER_PANIER` | `motif` | `OK` | JET `VENTE_ABANDONNEE` |
| `VALIDER` | `reglements: [{moyen, montant, ref_externe?}]` | `TICKET` | `TICKET` scellé, stocké, en file d'envoi |
| `ANNULER` | `numero`, `motif_code`, `motif?` | `TICKET` | contre-passation totale |
| `RETOURNER` | `numero`, `lignes: [{num, quantite_milli}]`, `remboursements`, `motif_code`, `motif?` | `TICKET` | retour partiel, cumul contrôlé |
| `MOUVEMENT_ESPECES` | `nature: APPORT\|PRELEVEMENT\|DEPENSE`, `montant`, `motif_code`, `motif?`, `justificatif?` | `SESSION` | `MOUVEMENT_ESPECES` |
| `FERMER_SESSION` | `comptage`, `motif_ecart?` | `FERMETURE` | `SESSION_FERMETURE` (motif exigé au-delà du seuil) |
| `CLOTURE_Z` | `cascade_mensuelle?` | `CLOTURES` | fermeture d'office, Z, M / A en cascade, JET `CLOTURE_EFFECTUEE` |
| `DUPLICATA` | `numero`, `motif` | `TICKET` (marquage `DUPLICATA n`) | JET `DUPLICATA` |
| `ENTRER_FORMATION` | `responsable_id`, `pin` | `ETAT` | JET `ENTREE_ECOLE` (chaîne réelle) |
| `SORTIR_FORMATION` | — | `ETAT` | JET `SORTIE_ECOLE` (chaîne réelle) |
| `ARRET` | — | `OK` | JET `ARRET` |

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
| Écriture | `BEGIN IMMEDIATE`, tête relue sous verrou, scellement SHA-512 + ML-DSA-87 + ECDSA P-384, insertion, puis observation par le moteur ; désynchronisation → noyau bloqué jusqu'au redémarrage | ADR 0001, ADR 0002, règle 8 |
| Corrections | ticket d'origine **recalculé** depuis son canon par `tilo-domain` et accepté seulement si le canon recalculé est identique ; retours antérieurs rejoués (cumul) ; refus fiscal final par le moteur | LEG-INALT-02, INV-INALT-05/06 |
| Clôtures | Z (session fermée d'office avant), M le dernier jour du mois (ou forcée), A en fin d'exercice puis ouverture de l'exercice suivant configuré ; cascade sous le même verrou (aucun enregistrement intercalé) | LEG-CLOT-01 à 05, INV-CLO-* |
| Formation | base et source `F-*` séparées, politique `POL-FR-ECOLE-2027-1`, responsable exigé, marquage, aucun document réel accessible | règle 4, INV-CLO-13 |
| Synchronisation | `FileOutbox` implémente `tilo_sync::FileEnvoi` sur l'outbox SQLite ; accusés vérifiés par `ClientSync` puis enregistrés en ajout seul ; tâche tokio sans verrou pendant le réseau ; JET de transition `HORS_LIGNE` / `EN_LIGNE` / `SYNC_ECHEC` | MS § 7.1-7.3 |

## Tests

`cargo test -p tilo-poste-noyau` : scénario hors ligne complet (connexion, session, ventes,
retrait de ligne, remises, abandon, annulation, retours cumulés, prélèvement, fermeture, Z,
duplicatas, journal vérifié), cascade J → M → A et exercice suivant (y compris après
redémarrage), redémarrage à état identique, changement de version, base altérée refusée,
isolation de la formation, IPC JSON. `tests/synchronisation_pg.rs` : ventes hors ligne puis
reprise avec un `tilo-serveur` réel (PostgreSQL, mTLS), ignoré sans `TILO_TEST_DATABASE_URL`.

## Écarts et reste à faire

- JET miroirs non émis : `SESSION_OUVERTE`, `SESSION_FERMEE`, `MOUVEMENT_ESPECES`,
  `CONTRE_PASSATION` (une transaction = un enregistrement dans `tilo-store-local`) ;
  `DUPLICATA` cite le ticket dupliqué faute d'enregistrement `IMPRESSION` ; pas de
  `CLE_ENROLEMENT` ni de `SYNC_OK` (seules les transitions réseau sont journalisées).
- Hypothèse de `tilo-scellement` : la M doit suivre immédiatement le dernier Z du mois. Si le
  dernier jour du mois n'est pas clôturé, utiliser `cascade_mensuelle: true` au dernier Z ;
  sinon le mois suivant est bloqué (à traiter dans le moteur : clôture différée).
- `HorlogeSysteme` à fuseau fixe (pas de changement d'heure), `ntp` non vérifié.
- `CatalogueFixe` seulement : brancher `InstantaneCatalogue` + `resoudre_ligne` (référentiel local).
- Index des tickets en mémoire (toute la chaîne relue au démarrage) ; menus non reconstruits
  pour les corrections ; remises `PRIX_MODIFIE` / `REMISE_SEUIL` non exposées.
- Impression ESC/POS, tiroir (JET `TIROIR_SANS_VENTE`), rapport X, Z automatique à l'heure de
  coupure, verrouillage des comptes après échecs.
