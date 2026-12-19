# tilo-poste

Application du **poste de caisse** Tilo : **Tauri 2** + **React 19** + **Astryx** (bêta), selon
l'[ADR 0004](../../docs/adr/0004-stack-ihm-et-acces-donnees.md). Propriétaire
(`LicenseRef-Tilo-Proprietaire`, ADR 0003).

> **État : PoC.** Les écrans tournent sur un **adaptateur provisoire en mémoire** : rien n'est
> persisté, chaîné ni signé. Il sera remplacé par la crate `tilo-poste-noyau`.

## Lancement

Prérequis : toolchain Rust du dépôt, Node ≥ 22 et npm, WebView2 (Windows 11 : présent).

```sh
cd apps/tilo-poste/ui
npm ci                      # dépendances figées par package-lock.json
npm run tauri -- dev        # lance Vite (port 5173) puis l'application Tauri
npm run tauri -- build      # binaire + installateur MSI (frontendDist = ui/dist)
```

Opérateurs de démonstration (adaptateur provisoire) : **1234** (caissière) et **9876**
(responsable : clôture Z, mode formation).

Autres commandes du front (`apps/tilo-poste/ui`) :

| Commande | Rôle |
|---|---|
| `npm run build` | vérification TypeScript (`tsc`) puis construction Vite dans `ui/dist` |
| `npm test` | tests Vitest (happy-dom) : formatage des montants, écrans clés |
| `npm run licences` | contrôle des licences npm (développement compris) contre la liste blanche de `deny.toml` |
| `npm run licences:production` | même contrôle limité aux dépendances livrées |
| `npm run audit` | `npm audit` des dépendances livrées |

Côté Rust : `cargo build -p tilo-poste`, `cargo test -p tilo-poste`. En mode développement
(sans la fonctionnalité `custom-protocol`), la crate compile même si `ui/dist` n'existe pas.

## Architecture

```text
apps/tilo-poste/
├── src-tauri/                crate Rust « tilo-poste » (membre du workspace)
│   ├── build.rs              manifeste d'application : une permission allow-<commande> par commande
│   ├── capabilities/poste.json  capacité unique : les 21 commandes du contrat, rien d'autre
│   ├── tauri.conf.json       fenêtre, CSP, bundle MSI
│   └── src/
│       ├── contrat.rs        contrat IPC : modèles d'affichage, demandes, erreurs, trait ServicePoste, commandes
│       ├── provisoire.rs     adaptateur PROVISOIRE en mémoire (à remplacer par tilo-poste-noyau)
│       ├── lib.rs            construction de l'application Tauri
│       └── main.rs
└── ui/                       front React 19 + Astryx + Vite + TypeScript
    ├── src/ipc/              contrat.ts (miroir des types Rust), client.ts (une fonction par commande)
    ├── src/format/montant.ts formatage d'affichage (centimes → texte), analyse de saisie
    ├── src/ecrans/           Connexion, OuvertureSession, Vente, Paiement, Tickets, Especes, Fermeture, ClotureZ
    ├── src/composants/       BandeauFormation, IndicateurSynchro, PaveNumerique, TicketImprime…
    └── scripts/              tauri.mjs (lanceur CLI), verifier-licences.mjs
```

Règle centrale (ADR 0004, décision 1) : **tout calcul fiscal est fait en Rust**. Le front
transmet des intentions et affiche ce que Rust renvoie. Même le reste dû et le rendu
(`evaluer_reglements`) et le total d'un comptage de tiroir (`evaluer_comptage`) sont calculés
par Rust. Les montants circulent en **centimes entiers** (`i64` ≤ 2^53 − 1), les quantités en
millièmes, les taux en points de base. Le formatage (`formaterCentimes`…) ne manipule que des
chaînes : ni division ni nombre flottant.

## Contrat IPC (`VERSION_CONTRAT = 1`)

Champs JSON en `camelCase`, énumérations en `snake_case`, arguments de commande en
`camelCase`. Erreurs : `{ code, message }` (`CodeErreur` stable, message en français).

| Commande | Arguments | Retour | Trace (JET simulé) |
|---|---|---|---|
| `etat_poste` | – | `EtatPosteVue` (mode, opérateur, session, panier, synchro, `provisoire`) | |
| `lister_articles` | – | `ArticleVue[]` | |
| `connexion_pin` | `pin` | `OperateurVue` | CONNEXION / CONNEXION_ECHEC |
| `deconnexion` | – | – | DECONNEXION |
| `ouvrir_session` | `fondCentimes` | `SessionVue` | OUVERTURE_SESSION |
| `ajouter_ligne` | `articleId`, `quantiteMilliemes` | `PanierVue` | |
| `retirer_ligne` | `ligneId` | `PanierVue` | |
| `appliquer_remise` | `demande` (ligne ou ticket ; %, montant ou aucune) | `PanierVue` | |
| `vider_panier` | – | `PanierVue` | PANIER_ABANDONNE |
| `evaluer_reglements` | `reglements` | `EvaluationReglementsVue` (reste dû, rendu, validable) | |
| `valider_vente` | `reglements` | `TicketVue` numéroté `<étab>-<poste>-<séquence>` | |
| `corriger_ticket` | `demande` (annulation ou retour de lignes, motif, moyen) | nouveau `TicketVue` négatif | ANNULATION / RETOUR |
| `lister_tickets` | – | `TicketResumeVue[]` | |
| `consulter_ticket` | `numero` | `TicketVue` | |
| `duplicata` | `numero` | `TicketVue` avec « DUPLICATA n° k » | DUPLICATA |
| `mouvement_especes` | `demande` (apport, retrait, ouverture du tiroir sans vente) | `MouvementVue` | MOUVEMENT_ESPECES / OUVERTURE_TIROIR |
| `evaluer_comptage` | `lignes` (valeur faciale × nombre) | total en centimes | |
| `fermer_session` | `comptage` | `RapportFermetureVue` (attendu, compté, écart) | FERMETURE_SESSION |
| `cloture_z` | – | `ClotureZVue` (totaux, TVA, moyens, grand total perpétuel) | CLOTURE_Z |
| `definir_mode_formation` | `actif` | `EtatPosteVue` | MODE_FORMATION_ACTIVE / _DESACTIVE |
| `etat_synchronisation` | – | `SynchroVue` | |

Une correction n'est **jamais** une modification : elle émet un nouveau ticket négatif qui
référence l'original (CLAUDE.md règle 1, LEG-INALT-02). Le mode formation a un espace séparé
(numérotation `F01`, sessions, grand total), le bandeau permanent « FORMATION - NE PAS
ENCAISSER » et la mention sur les tickets (CLAUDE.md règle 4).

## Sécurité Tauri

- **Capacité unique** `poste` limitée aux 21 commandes du contrat (ACL générée par `build.rs`) ;
  aucune permission `core:*`, **aucun plugin** (ni shell, ni fs, ni http, ni updater).
- **CSP stricte** : `default-src 'self'`, `script-src 'self'`, `connect-src ipc:
  http://ipc.localhost`, `object-src` / `frame-src` / `base-uri` / `form-action` à `'none'`,
  `freezePrototype`. Écart : `style-src 'self' 'unsafe-inline'`, car Astryx injecte des feuilles
  `<style>` à l'exécution (animations des calques, ancrage du défilement) ; Tauri ne modifie pas
  `style-src` (`dangerousDisableAssetCspModification`). Aucun script en ligne n'est permis.
- **Pas de `tauri-plugin-updater`** : sa signature Ed25519 seule est interdite (ADR 0001),
  décision D-IHM-06 ouverte.
- Thème Astryx pré-construit (`theme-neutral/built`) : pas d'injection de thème à l'exécution.
  La police Figtree du thème (OFL-1.1, hors liste blanche) n'est pas embarquée : police système.

## Licences npm

`scripts/verifier-licences.mjs` inventorie le graphe avec `npm query` (intégré à npm, aucune
dépendance ajoutée), lit la liste `allow` de `deny.toml` (source unique, même politique que
`cargo-deny`), évalue les expressions SPDX (`OR` / `AND`) et échoue sur toute dépendance hors
liste ou sans licence. Dérogations nominatives : `licences-exceptions.json` (vide). À brancher
en CI (bloquant).

## Ce qui reste provisoire

- **Adaptateur `provisoire.rs`** : remplacé par `tilo-poste-noyau` (SQLite en ajout seul,
  scellement, JET chaîné, outbox). Le catalogue, les opérateurs et les PIN sont codés en dur
  (PIN en clair : démonstration seulement) ; les événements JET sont seulement simulés ;
  empreintes `None` ; synchronisation toujours « hors ligne ».
- **Types TypeScript** écrits à la main (`ui/src/ipc/contrat.ts`) : à générer depuis Rust.
- Hypothèses de l'adaptateur à confirmer : retour par lignes entières seulement, Z refusée
  tant qu'une session est ouverte, clôture Z et mode formation réservés au responsable.
- Impression ESC/POS, tiroir, afficheur client : à faire côté Rust (PoC ADR 0004).
- Accessibilité RGAA / EAA à vérifier (D-FON-10) ; Astryx en bêta (versions figées).
