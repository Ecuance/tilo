# Tilo

[![CI](https://github.com/Ecuance/tilo/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Ecuance/tilo/actions/workflows/ci.yml)
[![Docker](https://github.com/Ecuance/tilo/actions/workflows/docker.yml/badge.svg?branch=main)](https://github.com/Ecuance/tilo/actions/workflows/docker.yml)
[![Images GHCR](https://img.shields.io/badge/images-ghcr.io%2Fecuance-blue?logo=docker)](https://github.com/orgs/Ecuance/packages?repo_name=tilo)
[![Licences : cargo-deny](https://img.shields.io/badge/licences-cargo--deny-blue?logo=rust)](deny.toml)
[![Dependabot](https://img.shields.io/badge/Dependabot-actif-brightgreen?logo=dependabot)](.github/dependabot.yml)
[![Licence tilo-fiscal / tilo-verify : Apache-2.0 OR MIT](https://img.shields.io/badge/tilo--fiscal%20%2F%20tilo--verify-Apache--2.0%20OR%20MIT-blue)](LICENSING.md)
[![Licence du reste : propriétaire](https://img.shields.io/badge/reste%20du%20d%C3%A9p%C3%B4t-propri%C3%A9taire-lightgrey)](LICENSING.md)
[![Rust (MSRV)](https://img.shields.io/badge/dynamic/toml?url=https%3A%2F%2Fraw.githubusercontent.com%2FEcuance%2Ftilo%2Fmain%2FCargo.toml&query=%24.workspace.package%5B%27rust-version%27%5D&label=Rust%20(MSRV)&logo=rust&color=orange)](Cargo.toml)

Tilo est un logiciel de caisse enregistreuse écrit en **Rust**, conçu pour respecter la réglementation fiscale française sur les logiciels et systèmes de caisse (CGI art. 286 I 3° bis, BOI-TVA-DECLA-30-10-30) : inaltérabilité, sécurisation, conservation et archivage des données.

Il comprend un serveur de stockage en ajout seul (source de vérité fiscale), des postes de caisse capables de fonctionner hors ligne, et des modules web (back-office, sites, vente en ligne). Chaque enregistrement fiscal est chaîné en SHA-512 et doublement signé (ML-DSA-87 et ECDSA P-384).

> **État : en développement. Tilo n'est pas destiné à la production** : il n'est ni certifié ni attesté, et ses formats d'enregistrement ne sont pas encore figés.

## Structure du dépôt

| Dossier | Contenu |
|---|---|
| `crates/` | 11 bibliothèques : `tilo-domain` (montants, TVA), `tilo-fiscal` (chaînage, signatures, JET), `tilo-scellement` (pont métier → fiscal, clôtures), `tilo-referentiel` (catalogue versionné), `tilo-api-types` (types d'échange), `tilo-store-pg` (registre PostgreSQL), `tilo-store-local` (SQLite du poste), `tilo-sync` (synchronisation), `tilo-archivage` (archive annuelle scellée), `tilo-poste-noyau` (service du poste), `tilo-peripheriques` (ESC/POS, tiroir) |
| `apps/` | applications : `tilo-serveur` (serveur fiscal), `tilo-backoffice` (back-office web), `tilo-mcp` (administration par l'IA), `tilo-borne` (borne de commande à table, PWA `ui/` ; planning de préparation, `ui-cuisine/`), `tilo-site` (vente en ligne), `tilo-poste` (poste de caisse Tauri 2, `src-tauri/` + `ui/`) |
| `docker/` | images de conteneur (`Dockerfile` multi-cibles) ; lancement rapide : `docker-compose.yml` |
| `tools/` | outils : `tilo-verify` (vérification d'intégrité remise à l'administration), `tilo-simulateur` (service de restaurant simulé de bout en bout) |
| `docs/` | exigences légales, études, conception, décisions d'architecture ([index des ADR](docs/adr/README.md)), registre des décisions, [matrice de traçabilité](docs/certification/tracabilite.md) ; site mdBook (`book.toml`, `mdbook build`) |
| `scripts/` | scripts bun : cohérence documentaire, matrice de traçabilité, compteurs du registre des décisions |

Le workspace Cargo compte 25 membres (`cargo metadata`). Point d'entrée de la documentation : [CLAUDE.md](CLAUDE.md) (règles du projet) et [docs/legal/obligations-caisse.md](docs/legal/obligations-caisse.md) (exigences légales). Schémas d'architecture : [docs/architecture.md](docs/architecture.md) (diagrammes Mermaid). Contribuer : [CONTRIBUTING.md](CONTRIBUTING.md) ; signaler une vulnérabilité : [SECURITY.md](SECURITY.md).

## Démarrage rapide (Docker, démonstration)

```sh
git clone https://github.com/Ecuance/tilo.git && cd tilo
cp .env.exemple .env && echo "TILO_PG_MOT_DE_PASSE=$(openssl rand -hex 24)" >> .env
docker compose up -d
```

Back-office sur <http://localhost:8000> (premier compte : `docker compose exec backoffice tilo-backoffice compte:creer admin "Administrateur" --role ADMIN`), serveur fiscal mTLS sur `localhost:8443`. Images publiées sur `ghcr.io/ecuance` : `tilo-serveur`, `tilo-backoffice`, `tilo-mcp`, `tilo-site`, `tilo-verify` (Apache-2.0 OR MIT), `tilo-outils` (certificats et archivage) et `tilo-demo-amorcage`.

> **Démonstration ≠ production fiscale** : clés et certificats jetables générés dans un volume, ni horodatage, ni stockage WORM, ni sauvegarde. Détails et passage en production : [docs/deploiement/docker.md](docs/deploiement/docker.md).

## Qualité

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
bun scripts/verifier-docs.mjs   # cohérence documentaire
```

Ces contrôles, les tests PostgreSQL 18, les fronts JavaScript (gérés par **bun** : `bun install --frozen-lockfile`, build, Vitest, licences) et une compilation Windows sont exécutés par la CI GitHub Actions ([.github/workflows/ci.yml](.github/workflows/ci.yml)) à chaque push sur `main` et sur chaque PR. Les images Docker sont construites et essayées (compose de bout en bout) sur chaque PR, puis publiées sur ghcr.io depuis `main` et les tags `v*` ([.github/workflows/docker.yml](.github/workflows/docker.yml)), seulement si la CI a réussi sur le même commit et si l'empreinte du périmètre fiscal est publiée. `cargo-deny` est aussi relancé chaque semaine. Dependabot propose chaque semaine les mises à jour (Cargo, bun, actions, images Docker) ; les correctifs et versions mineures dont la CI est verte sont fusionnés automatiquement, les versions majeures restent à revue humaine.

## Licence

`tilo-fiscal` et `tools/tilo-verify` sont sous **Apache-2.0 OR MIT** (textes dans [crates/tilo-fiscal](crates/tilo-fiscal/LICENSE-APACHE) et [tools/tilo-verify](tools/tilo-verify/LICENSE-APACHE)). Le reste du dépôt, documentation comprise, est **propriétaire** (Copyright © 2026 Ecuance, tous droits réservés) et publié pour consultation uniquement. Détails : [LICENSING.md](LICENSING.md).
