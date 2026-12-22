# CLAUDE.md — Tilo, caisse enregistreuse (Rust)

**Tilo** est un logiciel de caisse **complet** écrit entièrement en **Rust**, conforme à la réglementation fiscale française sur les logiciels et systèmes de caisse. Il comprend :
- un **serveur de stockage** : source de vérité fiscale, en ajout seul (append-only) ;
- des **clients de saisie** : postes de caisse capables de fonctionner hors ligne ;
- des **modules web** : back-office, reporting, sites web et vente en ligne.

Langue du projet : **français** (docs, commentaires métier, messages de commit). Identifiants de code en anglais ou en français, mais de façon cohérente dans chaque crate.

## Documents de référence (à lire avant toute modification touchant au fiscal)

| Document | Contenu |
|---|---|
| [docs/legal/obligations-caisse.md](docs/legal/obligations-caisse.md) | **Formalisation sourcée des lois et de la doctrine** (CGI art. 286 I 3° bis, CIBS L. 216-40, BOI-TVA-DECLA-30-10-30, LPF L. 102 B / L. 80 O, sanctions, référentiels LNE/NF525). Exigences numérotées `LEG-*` et leur traduction technique `TECH-*` |
| [docs/etudes/etude-stockage.md](docs/etudes/etude-stockage.md) | Étude des solutions de stockage, architecture recommandée, schéma de données, chaînage, signature, synchronisation, archivage |
| [docs/etudes/etude-stack-ihm.md](docs/etudes/etude-stack-ihm.md) | Étude des stacks IHM Rust (poste de caisse, back-office, sites web, périphériques) ; couches de présentation révisées par l'ADR 0004 |
| [docs/etudes/contraintes-catalogue-prix.md](docs/etudes/contraintes-catalogue-prix.md) | Contraintes réglementaires sur les produits et les prix (TVA par territoire, information sur les prix, métrologie, éco-contributions, alcool, allergènes, e-reporting) ; exigences candidates `LEG-CAT-*` / `TECH-CAT-*` |
| [docs/adr/README.md](docs/adr/README.md) | Index des ADR (statut, date, décisions du registre) |
| [docs/adr/0001-cryptographie-post-quantique.md](docs/adr/0001-cryptographie-post-quantique.md) | ADR 0001 (accepté) : cryptographie au plus haut niveau, post-quantique |
| [docs/adr/0001-addendum-1-second-facteur-webauthn.md](docs/adr/0001-addendum-1-second-facteur-webauthn.md) | ADR 0001, addendum 1 (accepté le 2026-12-19) : second facteur WebAuthn du back-office (ES384 préféré, ES256 toléré pour la seule ouverture de session, aucune valeur probante ; D-REF-06) |
| [docs/adr/0002-allocation-sequences-et-verrous.md](docs/adr/0002-allocation-sequences-et-verrous.md) | ADR 0002 (accepté) : numérotation sans trou, registre monotone et verrous de tête de chaîne |
| [docs/adr/0003-diffusion-justification-licences.md](docs/adr/0003-diffusion-justification-licences.md) | ADR 0003 (accepté) : logiciel édité et vendu, certification LNE visée, licences (`tilo-fiscal` et `tilo-verify` sous Apache-2.0 OR MIT, reste propriétaire) |
| [docs/adr/0004-stack-ihm-et-acces-donnees.md](docs/adr/0004-stack-ihm-et-acces-donnees.md) | ADR 0004 (accepté le 2026-12-19) : IHM (Laravel Rust + React + Astryx, poste Tauri 2 + React), accès aux données (SQL explicite pour le fiscal), PostgreSQL 18, Valkey |
| [docs/adr/0005-borne-commande-table.md](docs/adr/0005-borne-commande-table.md) | ADR 0005 (accepté le 2026-12-21, par délégation) : borne de commande à table (`apps/tilo-borne`, PWA React + backend axum, commande non fiscale encaissée par un poste ; F-RES-12, TECH-RES-01 à 03) |
| [docs/adr/0006-site-poste-virtuel.md](docs/adr/0006-site-poste-virtuel.md) | ADR 0006 (**proposé** le 2026-12-22, à accepter par l'utilisateur) : site de vente en ligne = poste virtuel `WEB-<site>` tenu par le serveur, commandes et planning de cuisine non fiscaux |
| [docs/conception/modele-stockage.md](docs/conception/modele-stockage.md) | Conception détaillée du stockage (schémas, chaînage, clés, synchronisation) |
| [docs/conception/clotures-grands-totaux.md](docs/conception/clotures-grands-totaux.md) | Conception des clôtures Z (J/M/exercice), grands totaux, mode formation |
| [docs/conception/inalterabilite-jet.md](docs/conception/inalterabilite-jet.md) | Conception de l'inaltérabilité (ajout seul, contre-passations, compteurs sans trou) et catalogue normatif du JET |
| [docs/conception/archivage.md](docs/conception/archivage.md) | Conception de l'archivage scellé, des exports de contrôle et de `tilo-verify` |
| [docs/conception/schema-referentiel.md](docs/conception/schema-referentiel.md) | Schéma des données de référence et de paramétrage (organisation, utilisateurs et droits, paiements, clients, périphériques, paramètres), DDL PostgreSQL et SQLite, décisions D-REF |
| [docs/conception/schema-catalogue-prix.md](docs/conception/schema-catalogue-prix.md) | Schéma du catalogue, des prix et des taxes (séries datées, résolution normative du prix et du taux, synchronisation descendante), écarts E-01 à E-10, décisions D-CAT |
| [docs/conception/modele-donnees-metier.md](docs/conception/modele-donnees-metier.md) | Modèle de données métier (catalogue, vente, paiements, sessions, restauration, stocks, e-commerce…) et calculs normatifs (TVA, remises, rendu) |
| [docs/specifications/fonctionnalites.md](docs/specifications/fonctionnalites.md) | Catalogue des fonctionnalités F-<DOM>-nn priorisées MVP / V1 / V2, exigences non fonctionnelles |
| [docs/decisions-ouvertes.md](docs/decisions-ouvertes.md) | Registre unique des décisions ouvertes (lots 1 à 3) et points à vérifier ; compteurs générés par `bun scripts/compter-decisions.mjs --ecrire` |
| [docs/certification/tracabilite.md](docs/certification/tracabilite.md) | Matrice de traçabilité générée (exigence → fichiers → tests), `bun scripts/tracabilite.mjs` |
| [docs/deploiement/docker.md](docs/deploiement/docker.md) | Images Docker, démonstration `docker compose` et passage en production |
| [docs/etudes/analyse-sources/](docs/etudes/analyse-sources/) | Analyses du code des projets de référence (clean room) |
| [docs/etudes/solutions-existantes/](docs/etudes/solutions-existantes/) | Études fonctionnelles de logiciels de caisse libres existants (Dolibarr TakePOS, Pastèque, TiBillet, Odoo POS, autres) : périmètre fonctionnel à couvrir |

Dans le code, les tests et les commits, **citer l'identifiant d'exigence** concerné (ex. `// LEG-INALT-02`, `TECH-JET-01`). Toute nouvelle règle fiscale va d'abord dans `docs/legal/obligations-caisse.md`, avec sa source.

## Règles non négociables (conformité fiscale)

Résumé seulement : la référence est `docs/legal/obligations-caisse.md`.

1. **Inaltérabilité.** Aucune donnée fiscale validée n'est jamais modifiée ni supprimée : ni `UPDATE`, ni `DELETE`, ni `TRUNCATE`, ni réécriture de fichier. Une correction est une **nouvelle écriture** (annulation, avoir, écriture inverse) qui référence l'originale.
2. **Sécurisation par l'application.** Chaque enregistrement fiscal (ticket, règlement, événement du JET, clôture, archive) est **chaîné** (SHA-512 de l'enregistrement précédent, sérialisation canonique) et **doublement signé** : ML-DSA-87 (post-quantique) + ECDSA P-384 (compatibilité certification), avec des clés distinctes. La base de données n'est qu'une protection supplémentaire : la preuve doit résister à un administrateur. Voir le critère cryptographique ci-dessous.
3. **JET** (journal des événements techniques) en ajout seul et chaîné : connexions, ouvertures et clôtures, annulations, duplicatas, ouverture du tiroir sans vente, changement de paramètres, **changement de version logicielle**, erreurs d'intégrité, synchronisations.
4. **Mode école / formation** strictement isolé : stockage séparé, marquage « FORMATION » à l'écran et sur les tickets, aucun effet sur les totaux réels.
5. **Clôtures** journalières, mensuelles et annuelles (exercice) signées, avec **grand total perpétuel** cumulé. Les totaux restent consultables en ligne après une purge partielle.
6. **Conservation de 10 ans minimum** : la loi n° 2026-534 porte la durée de 6 à 10 ans pour les délais qui expirent après le 01/01/2027. Aucune purge sans archive vérifiée au préalable.
7. **Archivage** au moins annuel : archive figée, doublement signée, horodatée (RFC 3161, puis ré-horodatage périodique selon RFC 4998), en format ouvert avec une notice en français, **vérifiable dans le temps** par un outil open source fourni (`tilo-verify`).
8. **Numérotation sans trou** par poste (`<etablissement>-<poste>-<sequence>`). Hors ligne, chaque poste tient sa propre chaîne. La synchronisation **ajoute** les enregistrements et ne les réécrit jamais. Le serveur rejette tout trou ou toute divergence et l'inscrit au JET.
9. **Montants** en `rust_decimal`, **jamais de flottants**. Les règles d'arrondi de la TVA sont centralisées et figées.
10. **La version logicielle** (semver + hash de build) est inscrite dans chaque événement du JET et dans chaque clôture et archive. Une modification touchant les 4 critères (inaltérabilité, sécurisation, conservation, archivage) peut exiger une **nouvelle justification** (certificat ou attestation) : la signaler explicitement dans la PR.

Interdits : proposer une fonctionnalité de suppression ou d'édition d'une vente validée, ou un « mode maintenance » qui contourne le chaînage. Désactiver la vérification d'intégrité, même en dev, sur des données réelles.

## Critère de conception : cryptographie au plus haut niveau, cible post-quantique

Référence : [docs/adr/0001-cryptographie-post-quantique.md](docs/adr/0001-cryptographie-post-quantique.md). Sources : NSA CNSA 2.0 FAQ v2.2 (oct. 2026) et avis ANSSI du 04/12/2026.

- **Toujours le jeu de paramètres le plus élevé.** La **résistance au quantique est obligatoire** pour l'intégrité et l'authenticité dans la durée : les données restent probantes 10 ans et plus.
- Hash : **SHA-512**. Signatures : **ML-DSA-87** (FIPS 204, mode pur) **en parallèle** d'**ECDSA P-384**, avec des clés et certificats distincts (PKI parallèles, pas de certificat composite). Échange de clés : **ML-KEM-1024** (TLS 1.3). Symétrique : **AES-256-GCM**. KDF : HKDF-SHA-512.
- **Interdits** : SHA-1, SHA-256 (hors paramètres internes LMS), MD5, CRC pour l'intégrité, ECDSA P-256, Ed25519, RSA < 3072, HashML-DSA, SLH-DSA, implémentations « Kyber/Dilithium » d'avant la normalisation.
- **Crypto-agilité** : `hash_alg`, `alg_id` et `key_id` sur chaque empreinte et chaque signature ; N signatures possibles par enregistrement ; politiques de vérification versionnées. Un algorithme classique n'est jamais utilisé seul.
- Tout changement cryptographique = ADR + événement JET `CRYPTO_POLITIQUE` + évaluation de la nécessité d'une nouvelle justification fiscale.

## Indépendance et licences

- La solution est **totalement indépendante** : **aucune licence commerciale**, et aucun logiciel, SDK ou middleware déjà conçu pour les caisses (SDK TPE propriétaires, logiciels de caisse existants).
- On n'utilise que des **briques open source génériques**, de préférence permissives (MIT, Apache-2.0, BSD, MPL-2.0, ISC, Zlib, Unicode). Toute dépendance copyleft (GPL, AGPL, LGPL) doit être signalée et validée. Politique imposée par `cargo-deny`.
- **Démarche « clean room »** vis-à-vis des solutions existantes (souvent GPL ou AGPL) : on étudie les fonctionnalités et la documentation, **on ne recopie jamais de code**.
- Le dossier `references/` contient les sources de projets tiers (Dolibarr, Pastèque, TiBillet, Odoo…) en **lecture seule** : on peut les consulter pour comprendre une fonctionnalité, mais **ne jamais copier** de code, de schéma SQL ou de texte dans le projet. Rien n'y est exécuté ni compilé, et le dossier n'est jamais versionné ni inclus dans le workspace Cargo.
- Les périphériques (imprimante ESC/POS, tiroir, afficheur, balance, scanner) et le TPE sont **implémentés en interne** sur des protocoles documentés.
- **Licences du projet** ([LICENSING.md](LICENSING.md), ADR 0003) : `tilo-fiscal` et `tools/tilo-verify` sous Apache-2.0 OR MIT (textes `LICENSE-APACHE` et `LICENSE-MIT` dans chacun de ces dossiers, en-tête `// SPDX-License-Identifier: Apache-2.0 OR MIT`) ; tout le reste est propriétaire (`LICENSE` à la racine, en-tête `// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire` en ligne 1 de chaque `.rs`). Contributions extérieures acceptées sur ces deux composants seulement ([CONTRIBUTING.md](CONTRIBUTING.md)) ; vulnérabilités : [SECURITY.md](SECURITY.md). Une crate open source ne dépend **jamais** d'une crate propriétaire. Les dépendances npm suivent la même politique que `cargo-deny` (ADR 0004).
- **Fronts JavaScript** (`apps/tilo-poste/ui`, `apps/tilo-backoffice`, `apps/tilo-borne/ui`, `apps/tilo-borne/ui-cuisine`, `apps/tilo-site`) : gestionnaire et runtime **bun**, en **workspace bun à la racine** (`package.json` racine, un seul `bun.lock` versionné, versions communes au catalogue `catalog:`, script de licences partagé `@tilo/outils-front` dans `packages/outils-front`) ; `bun install --frozen-lockfile` à la racine, `bun run build|test|licences` dans chaque front ; jamais npm ni pnpm.

## Architecture cible (études et ADR)

- **Serveur** : axum + PostgreSQL en ajout seul (`sqlx`). Rôles séparés, `REVOKE UPDATE/DELETE/TRUNCATE`, triggers de blocage, partitions par exercice.
- **Poste de caisse** : SQLite local (`rusqlite`, WAL, triggers qui interdisent `UPDATE`/`DELETE` sur les tables fiscales) qui sert aussi de file d'envoi (outbox) pour la synchronisation. IHM : **Tauri 2 + React 19 + Astryx**, backend Rust local, choix tranché par l'[ADR 0004](docs/adr/0004-stack-ihm-et-acces-donnees.md) (**accepté** le 2026-12-19 ; D-IHM-01, D-IHM-02 : WebView2 / WebKitGTK acceptés comme composants du système). Un PoC de qualification reste à faire sur le matériel cible ; signature des mises à jour : D-IHM-06 ouverte.
- **Web** : back-office et sites en **Laravel Rust** (axum / Tokio) + Inertia + React 19 + Astryx (ADR 0004, accepté) ; sites : vues Jinja / htmx ou Inertia React selon les pages (D-IHM-04). Les ventes en ligne sont dans le périmètre fiscal : chaque site est traité comme un « poste virtuel » signé par le serveur.
- **Règle IHM** : tout calcul fiscal (prix, TVA, remises, totaux, numérotation, signatures) reste en Rust ; React n'affiche que. Persistance fiscale en SQL explicite (`sqlx`, `rusqlite`), jamais par un ORM ; référentiel et gestion par l'ORM de Laravel Rust ou `sqlx`. PostgreSQL 18 (+ JSONB pour les données souples, `btree_gist`) ; Valkey pour cache, sessions et files, sans donnée fiscale.
- **Crates communes sans I/O** : `tilo-domain` (modèles, montants, TVA) et `tilo-fiscal` (JET, chaînage, signature, totaux, clôtures). Elles **ne dépendent d'aucune crate d'IHM, de réseau ou de base de données**. Tout le code fiscal y vit, partagé par le poste et le serveur.
- **Membres du workspace** (29, `cargo metadata` ; contrôlé par `bun scripts/verifier-docs.mjs`) :
  - bibliothèques `crates/` : `tilo-domain` (modèles, montants, TVA, panier ; sans I/O), `tilo-fiscal` (canon, chaînage, signatures, JET, clôtures ; sans I/O, Apache-2.0 OR MIT), `tilo-scellement` (pont métier → fiscal, moteur de clôtures ; sans I/O), `tilo-referentiel` (jeu de catalogue versionné et signé ; sans I/O), `tilo-api-types` (types d'échange poste ↔ serveur, DTO seuls), `tilo-tls` (configuration rustls TLS 1.3 / mTLS, ML-KEM-1024), `tilo-enrolement` (enrôlement des postes : autorité, clés, certificats ; PKI de démonstration derrière la feature `pki-dev`, jamais livrée), `tilo-version` (version du noyau fiscal et empreinte SHA-512 du périmètre, `CHANGELOG-FISCAL.md`), `tilo-store-pg` (registre serveur PostgreSQL en ajout seul, `sqlx`, migrations), `tilo-facturation` (factures sur demande liées aux tickets, avoirs, XML CII EN 16931 et PDF, préparation de l'e-reporting B2C ; sans I/O), `tilo-store-local` (SQLite du poste en ajout seul, outbox), `tilo-sync` (synchronisation poste → serveur, mTLS), `tilo-archivage` (archive annuelle : ZIP scellé, RFC 3161, dépôt WORM S3), `tilo-poste-noyau` (service du poste, sans IHM), `tilo-carte` (carte, panier et ticket depuis un jeu publié, partagés par la borne et le site ; sans I/O), `tilo-poste-virtuel` (poste virtuel `WEB-<site>` : ventes en ligne scellées par le serveur, clôtures, annulations ; LEG-CHAMP-04), `tilo-preparation` (planning de préparation : temps, capacités, états des tâches, calcul à rebours ; sans I/O, non fiscal), `tilo-peripheriques` (ESC/POS, tiroir, implémentés en interne), `tilo-tpe` (paiement par carte au TPE intégré : interface commune, reprise sans double débit, TPE simulé ; D-INT-01, TECH-PAI-01), `tilo-essais-pg` (outils des tests PostgreSQL : verrou de cluster entre processus, bases neuves, nettoyage ; dev-dependency seulement) ;
  - applications `apps/` : `tilo-serveur` (serveur fiscal axum, mTLS), `tilo-backoffice` (Laravel Rust + Inertia + React), `tilo-mcp` (serveur MCP d'administration par l'IA), `tilo-site` (site de vente en ligne, Laravel Rust + Inertia + React, bibliothèque `tilo_site`, sans base ni clé fiscale ; F-WEB-01 à 04), `tilo-borne` (borne de commande à table, ADR 0005 ; front `apps/tilo-borne/ui`) et écrans de cuisine (KDS, planning de préparation ; front `apps/tilo-borne/ui-cuisine`), `tilo-poste` (poste Tauri 2 + React 19 + Astryx, crate `apps/tilo-poste/src-tauri`, front `apps/tilo-poste/ui` ; clés et référentiel de développement en attendant TPM / HSM, PoC matériel à faire) ;
  - outils `tools/` : `tilo-verify` (vérificateur d'intégrité remis à l'administration, Apache-2.0 OR MIT), `tilo-simulateur` (service de restaurant simulé de bout en bout) ;
  - tests `tests/` : `tilo-e2e` (tests de bout en bout poste + serveur + borne + `tilo-verify` ; les bibliothèques ne dépendent jamais d'une application, même en dev-dependency).
- **Base de développement** : PostgreSQL de dev **pgrust** sur le homelab (pas de Docker sur le poste de développement) ; accès par la variable `TILO_TEST_DATABASE_URL` (voir la mémoire projet ; jamais d'URL ni de secret dans le dépôt). pgrust ne sert qu'au développement : la cible reste PostgreSQL 18 (ADR 0004, point 8).
- **Archives** : ZIP (CSV/JSONL) + manifeste doublement signé + jeton d'horodatage, déposés sur stockage objet WORM (S3 Object Lock en mode compliance, hébergeur français), rétention ≥ 10 ans.
- Conception détaillée du modèle de stockage : [docs/conception/modele-stockage.md](docs/conception/modele-stockage.md) (remplace l'étude stockage sur les points en conflit).

## Conventions de développement

- Workspace Cargo : `crates/` (bibliothèques), `apps/` (binaires : serveur, poste, back-office, site), `tools/` (vérificateur d'intégrité, simulateurs). Versions des dépendances centralisées dans `[workspace.dependencies]`, toolchain figée dans `rust-toolchain.toml`.
- Qualité exigée avant tout commit : `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (ou `cargo nextest run`), `cargo deny check`, et `bun scripts/verifier-docs.mjs` (identifiants d'exigence, liens, membres du workspace) si la documentation ou les citations changent.
- Le code fiscal est testé par **tests de propriétés** (`proptest`) et **snapshots** (`insta`). Une suite de **scénarios fiscaux** doit passer : vente, annulation, avoir, clôtures J/M/A, coupure réseau et reprise, falsification détectée, isolation du mode école.
- Pas de `unwrap()`/`expect()` dans le code fiscal en production : erreurs typées (`thiserror`).
- Journalisation technique (`tracing`) **≠ JET** : ne jamais confondre les deux.
- Toute décision d'architecture importante fait l'objet d'un ADR dans `docs/adr/`.

## Veille réglementaire

Avant tout audit ou évolution fiscale, vérifier la version en vigueur sur bofip.impots.gouv.fr et Légifrance. Points ouverts au 18/12/2026 (détail en § 11 du document légal) :
- décret d'application du CIBS L. 216-40 ;
- normes de restitution des archives fixées par l'administration ;
- sort de l'attestation éditeur après 2027 ;
- calendrier de l'e-reporting B2C (01/09/2027 pour les PME).

## Git et sauvegarde

- Dépôt : github.com/Ecuance/tilo (public), branche `main`. Les agents sont autorisés à créer des dépôts sous l'organisation **Ecuance** pour les projets distincts, et à commiter et pousser pour la sauvegarde et la traçabilité.
- On ne commite qu'un état vérifié (`cargo fmt --check`, `clippy -D warnings`, `cargo test`). Messages en français, avec les identifiants d'exigence.
- Avant tout push : aucun secret, aucune donnée personnelle, jamais `references/` ni les outils locaux (`.claude/`, `.mcp.json`, `.ignore`).
- Quand plusieurs agents travaillent en parallèle dans le dépôt, un seul (l'agent principal) commite, après vérification de l'ensemble.

## Boucle de développement rapide pour les agents

Mesures et raisons : [docs/dev/productivite.md](docs/dev/productivite.md).

- Pendant le travail : `scripts/verifier-rapide.sh` (fmt + clippy + tests des seuls paquets modifiés depuis `main`) ; `--dependants` pour inclure les paquets qui en dépendent, `-p <paquet>` pour en imposer un. Ou directement `cargo test -p <paquet>` : garder la même forme de commande (`-p` ou `--workspace`) dans un worktree, sinon cargo recompile une partie des dépendances.
- Avant de commiter : la vérification complète de « Conventions de développement » reste exigée.
- Tests PostgreSQL : toujours sous `tilo_essais_pg::verrou_cluster()` pour `CREATE DATABASE` (`creer_base_neuve`), les migrations et tout `ALTER ROLE` (plusieurs agents partagent la base pgrust). Bases orphelines : `cargo run -p tilo-essais-pg --bin tilo-nettoyer-bases-test -- --supprimer`, hors exécution de tests.
- Un test instable est un défaut à corriger, jamais à relancer (`retries = 0` dans `.config/nextest.toml`).
