# tilo-poste

Application du **poste de caisse** Tilo : **Tauri 2** + **React 19** + **Astryx** (bêta), selon
l'[ADR 0004](../../docs/adr/0004-stack-ihm-et-acces-donnees.md). Propriétaire
(`LicenseRef-Tilo-Proprietaire`, ADR 0003).

> **État : branché sur `tilo-poste-noyau`** (SQLite en ajout seul, scellement SHA-512 +
> ML-DSA-87 + ECDSA P-384, JET chaîné, outbox). Clés de signature **logicielles de
> développement** et **référentiel de démonstration** en attendant TPM / HSM (D-STO) et le
> référentiel synchronisé : bandeau « DÉVELOPPEMENT » permanent, aucune valeur probante.

## Lancement

Prérequis : toolchain Rust du dépôt, **bun ≥ 1.4.3** (gestionnaire de paquets et runtime des scripts du front ; Node.js et npm inutiles), WebView2 (Windows 11 : présent).

```sh
cd apps/tilo-poste/ui
bun install --frozen-lockfile   # workspace bun : bun.lock unique à la racine du dépôt
bun run tauri dev               # lance Vite (port 5173) puis l'application Tauri
bun run tauri build             # binaire + installateur MSI (frontendDist = ui/dist)
```

Données (répertoire de données de l'application Tauri, `%APPDATA%\fr.ecuance.tilo.poste` sous
Windows) : `tilo-poste.json` (configuration créée au premier lancement : établissement fictif,
mise en service à la date du jour, synchronisation **désactivée**), `fiscal-P-E01-P01.db` et
`ecole-F-E01-P01.db` (bases réelle et formation séparées), `cles-developpement/` (clés générées,
hors dépôt). Opérateurs de développement : **CAISSE-1 / 1234** (caissier) et **RESP-1 / 9876**
(responsable : autorise le mode formation). Base altérée → écran « Démarrage refusé », aucune
opération possible.

**Exploitation** (`developpement: false`) : démarrage refusé (`COMPOSANTS_DEVELOPPEMENT`) tant que
les opérateurs sont dans le programme, que les clés sont logicielles ou que le TPE est simulé
(LEG-SECU-01). Aujourd'hui, aucun poste ne démarre donc dans ce mode : il faut d'abord le
référentiel d'opérateurs (F-SEC-02) et les clés matérielles (F-SEC-07).

**Après une restauration** : si des tickets ont pu être perdus, la source est figée et consultable
(`SOURCE_FIGEE`). Un poste local ouvre sa source successeur (`P01` → `P01B`, `tilo-poste.json`
réécrit, clés propres `cles-developpement/reel-P01B-*`) sur accord d'un responsable (ADR 0002,
D-INA-10). Poste synchronisé, dans l'ordre :

1. « Transmettre au serveur » : envoie les enregistrements de la source figée qu'il n'a pas reçus ;
   il les refuse une fois la source remplacée ;
2. l'administrateur enrôle le successeur (outil MCP `poste_remplacer`) ;
3. le dossier `P-<etab>-P01B` est copié tel quel **dans** le répertoire de données ;
4. « Ouvrir la nouvelle numérotation » (responsable) : clés du dossier reprises, réglages de la
   caisse conservés. Sur une machine neuve, l'application s'ouvre directement sur ce dossier.

### Ouvrir un dossier de poste enrôlé (développement)

La variable de **développement** `TILO_POSTE_REPERTOIRE` remplace le répertoire de données Tauri
par un dossier de poste enrôlé par l'outil MCP `poste_enroler` ou le simulateur (même
`tilo-poste.json`, mêmes `cles-developpement/`, certificat mTLS `tls/`, clés publiques du serveur
`serveur/`), ouvert **sur place** :

```sh
TILO_POSTE_REPERTOIRE="$HOME/.local/mcp/tilo-postes/P-PIZZ-P01" bun run tauri dev
```

Garde : le dossier doit déjà contenir un `tilo-poste.json` lisible avec `developpement: true` ;
sinon démarrage refusé (`REPERTOIRE`), sans rien créer (un chemin erroné ouvrirait une nouvelle
chaîne). **Ne jamais copier** le dossier dans `%APPDATA%` : une copie de la base fourcherait la
chaîne fiscale (CLAUDE.md règle 8). Serveur de démonstration à lancer pour la synchronisation :
`tilo-simulateur --servir` ([tools/tilo-simulateur/README.md](../../tools/tilo-simulateur/README.md),
« Servir l'application de caisse »). Test : `tests/integration/dossier_enrole.rs`.

Autres commandes du front (`apps/tilo-poste/ui`) :

| Commande | Rôle |
|---|---|
| `bun run build` | vérification TypeScript (`tsc`) puis construction Vite dans `ui/dist` |
| `bun run test` | tests Vitest (happy-dom, lancés par bun ; pas `bun test`) : formatage des montants, écrans clés |
| `bun run licences` | contrôle des licences JS (développement compris) contre la liste blanche de `deny.toml` |
| `bun run licences:production` | même contrôle limité aux dépendances livrées |
| `bun run audit` | `bun audit --prod` (avis de sécurité des dépendances livrées) |

Côté Rust : `cargo test -p tilo-poste` (commandes Tauri réelles sur un runtime simulé et un noyau
réel en répertoire temporaire : session → vente → retour → formation → Z, redémarrage, base
altérée refusée ; types TypeScript à jour). Régénérer les types :
`TILO_REGENERER_TYPES=1 cargo test -p tilo-poste types_typescript_a_jour`.

## Architecture

```text
apps/tilo-poste/
├── src-tauri/                crate Rust « tilo-poste » (membre du workspace)
│   ├── build.rs              manifeste d'application : permissions allow-tilo et allow-poste
│   ├── capabilities/poste.json  capacité unique : les 2 commandes, rien d'autre
│   ├── src/
│   │   ├── service.rs        démarrage du noyau (refus conservé), Z automatiques, évaluations
│   │   ├── contrat.rs        commandes tilo / poste, types de l'application, test des types TS
│   │   ├── config.rs         tilo-poste.json (développement au premier lancement)
│   │   ├── cles.rs           signataires logiciels de DÉVELOPPEMENT (ML-DSA-87 + ECDSA P-384)
│   │   ├── developpement.rs  référentiel de DÉVELOPPEMENT (articles, opérateurs, moyens)
│   │   └── synchro.rs        client tilo-sync (mTLS, trousseau du serveur)
│   └── tests/integration/commandes.rs    commandes réelles sur noyau réel
└── ui/src/ipc/genere/        types TypeScript GÉNÉRÉS depuis Rust (ts-rs) : ne pas modifier
```

Règle centrale (ADR 0004, décision 1) : **tout calcul est fait en Rust**. Le reste dû et le rendu
(`EVALUER_REGLEMENTS`, même fonction `calculer_rendu` que la validation), le total d'un comptage
(`EVALUER_COMPTAGE`, `Comptage` de `tilo-fiscal`) et le remboursement d'un retour
(`EVALUER_RETOUR`) sont calculés par Rust ; le front ne fait que formater des centimes.

## Contrat IPC (`VERSION_CONTRAT = 2`)

- `invoke('tilo', {requete})` : `Requete` → `Reponse` du noyau (voir
  [crates/tilo-poste-noyau/README.md](../../crates/tilo-poste-noyau/README.md)) ; `ARRET` refusé
  (`INTERDIT`) : l'arrêt propre (JET `ARRET`) est fait à la fermeture de l'application.
- `invoke('poste', {requete})` : `DEMARRAGE`, `OPERATEURS`, `ARTICLES` (même `VueGrille` que la
  requête du noyau), `EVALUER_REGLEMENTS`, `EVALUER_COMPTAGE`, `EVALUER_RETOUR`, `TICKETS`,
  `TICKET`, `RESTAURER_SAUVEGARDE` (`accepte_plancher_inconnu`), `RELANCER_SYNCHRONISATION` (aucune
  écriture fiscale). Les deux commandes s'exécutent hors du fil de la fenêtre.
- Section `vente` de `tilo-poste.json` (CAT § 7.1) : `territoire` (`METROPOLE`, `CORSE`,
  `DOM_GMR`, `DOM_GM`), `regime_defaut`, `regimes_proposes` (choix par ticket à l'écran ; vide :
  aucun choix). Le catalogue de développement (`catalogue_developpement`) ne propose pas de
  régimes : ils ne s'appliquent qu'au référentiel du serveur.
- Écrans : grille (onglets de catégories, recherche, régime), ticket (« Imprimer le ticket »,
  « Duplicata » avec accord d'un responsable sur `HABILITATION`), « Rapports » (X affiché et
  imprimable, clôtures imprimées ou dupliquées depuis leur canon).
- Erreurs : `ErreurIpc {code, message}` (codes stables du noyau, plus `CONFIGURATION`, `CLES`,
  `VERSION`, `REPERTOIRE`) ; titre français par code dans `ui/src/ipc/contrat.ts`.
- Synchronisation : section `synchronisation` de `tilo-poste.json` (`active`, `url_serveur`,
  `serveur_id`, certificats PEM, clés publiques SPKI DER du serveur) ; une erreur de configuration
  est affichée et n'empêche pas la vente hors ligne. Un refus définitif du serveur suspend l'envoi
  (6 h, ou « Relancer l'envoi ») ; la vente continue.

## Sécurité Tauri

- **Capacité unique** `poste` limitée aux 2 commandes du contrat (`tilo`, `poste`) (ACL générée par `build.rs`) ;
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

## Licences des dépendances JS

`bun run licences` lance le script partagé des fronts (`packages/outils-front/verifier-licences.mjs`,
paquet interne `@tilo/outils-front` du workspace bun de la racine, aucune dépendance ajoutée) : il
inventorie la fermeture des dépendances installées du front (développement comprises ; seulement
les `dependencies` / `optionalDependencies` / `peerDependencies` avec `--production`), lit la liste `allow` de `deny.toml` (source unique, même politique que
`cargo-deny`), évalue les expressions SPDX (`OR` / `AND`) et échoue sur toute dépendance hors
liste, sans champ licence ou sans `package.json` lisible. Dérogations nominatives :
`licences-exceptions.json` (vide). Bloquant en CI (job « Front »). Les paquets propres à une
autre plateforme (binaires facultatifs) ne sont contrôlés que sur le runner qui les installe.

## Ce qui reste provisoire

- Clés logicielles de développement (graine ML-DSA-87 et PKCS#8 ECDSA P-384 en clair dans le
  répertoire de données) : TPM / HSM à brancher (D-STO).
- Référentiel de développement codé en dur (PIN en clair) : référentiel local synchronisé,
  PIN dérivés et verrouillage à brancher (D-STO-09).
- Consultation des tickets : relue en base par le noyau (`TICKETS` / `LIRE_TICKET` paginés) ;
  les requêtes `poste` `TICKETS` / `TICKET` restent pour compatibilité (adossées au noyau).
- Z automatique (`z_automatique`, à l'heure de coupure, tâche toutes les 60 s) ; afficheur
  client : à faire côté Rust.
- Accessibilité RGAA / EAA à vérifier (D-FON-10) ; Astryx en bêta (versions figées).
