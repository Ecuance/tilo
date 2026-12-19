# Tilo

Tilo est un logiciel de caisse enregistreuse écrit en **Rust**, conçu pour respecter la réglementation fiscale française sur les logiciels et systèmes de caisse (CGI art. 286 I 3° bis, BOI-TVA-DECLA-30-10-30) : inaltérabilité, sécurisation, conservation et archivage des données.

Il comprend un serveur de stockage en ajout seul (source de vérité fiscale), des postes de caisse capables de fonctionner hors ligne, et des modules web (back-office, sites, vente en ligne). Chaque enregistrement fiscal est chaîné en SHA-512 et doublement signé (ML-DSA-87 et ECDSA P-384).

> **État : en développement. Tilo n'est pas destiné à la production** : il n'est ni certifié ni attesté, et ses formats d'enregistrement ne sont pas encore figés.

## Structure du dépôt

| Dossier | Contenu |
|---|---|
| `crates/` | bibliothèques : `tilo-domain` (montants, TVA), `tilo-fiscal` (chaînage, signatures, JET), `tilo-store-pg` (persistance PostgreSQL), `tilo-api-types` (types d'échange)… |
| `apps/` | binaires : `tilo-serveur` |
| `tools/` | outils : `tilo-verify` (vérification d'intégrité, en cours) |
| `docs/` | exigences légales, études, conception, décisions d'architecture (ADR), registre des décisions |

Point d'entrée de la documentation : [CLAUDE.md](CLAUDE.md) (règles du projet) et [docs/legal/obligations-caisse.md](docs/legal/obligations-caisse.md) (exigences légales).

## Qualité

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

## Licence

`tilo-fiscal` et `tools/tilo-verify` sont sous **Apache-2.0 OR MIT** ([LICENSE-APACHE](LICENSE-APACHE), [LICENSE-MIT](LICENSE-MIT)). Le reste du dépôt, documentation comprise, est **propriétaire** (Copyright © 2026 Ecuance, tous droits réservés) et publié pour consultation uniquement. Détails : [LICENSING.md](LICENSING.md).
