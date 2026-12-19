# Licences de Tilo

Ce dépôt est **public pour consultation uniquement**. Sa publication ne vaut pas concession de licence, sauf pour les composants listés ci-dessous comme open source. Décision de référence : [ADR 0003 — Diffusion du logiciel, justification fiscale et licences](docs/adr/0003-diffusion-justification-licences.md) (D-STO-13).

## Composants open source : Apache-2.0 OR MIT

| Composant | Rôle | Licence |
|---|---|---|
| `crates/tilo-fiscal` | noyau fiscal : canon, chaînage, signatures, politiques de vérification, JET | Apache-2.0 OR MIT |
| `tools/tilo-verify` | outil de vérification d'intégrité remis au contrôleur et inclus en source dans les archives | Apache-2.0 OR MIT |

Ces composants sont distribués, au choix de l'utilisateur, sous la licence Apache, version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)) **ou** sous la licence MIT ([LICENSE-MIT](LICENSE-MIT)). Leur champ `license` dans `Cargo.toml` vaut `Apache-2.0 OR MIT`.

Sauf mention contraire explicite, toute contribution soumise pour inclusion dans ces composants est distribuée sous la même double licence, sans condition supplémentaire.

Une crate open source ne dépend **jamais** d'une crate propriétaire du projet : l'outil remis à l'administration fiscale doit pouvoir être compilé et audité librement.

## Tout le reste : propriétaire

Toutes les autres crates (`tilo-domain`, `tilo-store-pg`, `tilo-api-types`, `tilo-scellement` et les suivantes), les applications (`apps/`, dont `tilo-serveur`), les autres outils, les interfaces, ainsi que **la documentation** (`docs/`, `CLAUDE.md`, `README.md`) sont propriétaires :

> Copyright © 2026 Ecuance. Tous droits réservés.

Aucune licence d'utilisation, de copie, de modification ou de redistribution n'est accordée sur ces éléments. Leur champ `license` dans `Cargo.toml` vaut `LicenseRef-Tilo-Proprietaire`, avec `publish = false`.

## Dépendances tierces

Les dépendances tierces restent sous leur propre licence. La politique du projet n'admet que des licences permissives (MIT, Apache-2.0, BSD, ISC, Zlib, Unicode, MPL-2.0…) ; elle est contrôlée par `cargo-deny` ([deny.toml](deny.toml)) pour Rust et par un contrôle équivalent, bloquant en CI, pour les dépendances JavaScript du registre npm, installées par bun (`bun run licences`, [ADR 0004](docs/adr/0004-stack-ihm-et-acces-donnees.md)).

Le dossier `references/` (sources de projets tiers, consultées en lecture seule selon une démarche « clean room ») n'est pas versionné et ne fait pas partie du projet.
