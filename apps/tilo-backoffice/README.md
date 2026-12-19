# tilo-backoffice

Back-office web de Tilo : **Laravel Rust 0.4** (bêta, MIT) + Inertia + React 19 + Astryx
([ADR 0004](../../docs/adr/0004-stack-ihm-et-acces-donnees.md)). Licence : `LicenseRef-Tilo-Proprietaire`.

## Périmètre (MVP)

- Comptes back-office (schéma PostgreSQL `backoffice`, ORM Laravel) : mots de passe **Argon2id**
  (64 Mio, 3 passes, 4 voies ; jamais le bcrypt par défaut de Laravel), 5 tentatives par minute,
  rôles `ADMIN` / `GESTIONNAIRE` / `LECTEUR`. 2FA WebAuthn : D-REF-06.
- Catalogue : articles et prix datés relus par `tilo-store-pg` ; import d'un fichier
  (`importer_catalogue` : JET `PARAM_*`, double validation des données fiscales par un second
  gestionnaire authentifié) ; publication d'un jeu (`publier_catalogue` : JET
  `REFERENTIEL_PUBLIE` doublement signé).
- Consultation **en lecture seule** des tickets, clôtures Z/M/A et du JET synchronisés
  (`tilo_store_pg::consultation`, empreinte recalculée à chaque lecture).
- Tableau de bord : CA par journée et par taux, agrégé en Rust par `tilo_fiscal::cloture::Agregats`
  (formation exclue). React n'affiche que des chaînes formatées par Rust.

Aucune route ne modifie ni ne supprime une donnée fiscale ; aucun SQL fiscal n'est écrit ici.

## Toolchain et workspace

Laravel Rust 0.4 exige **Rust ≥ 1.99** alors que le workspace racine est figé en 1.98.1 :
l'application est **exclue du workspace** (`exclude` du `Cargo.toml` racine), avec son propre
`Cargo.lock`, son `rust-toolchain.toml` (1.100.1) et sa cible `target/`. Les commandes se
lancent depuis ce dossier :

```sh
cargo fmt --check && cargo clippy --all-targets -- -D warnings
TILO_TEST_DATABASE_URL=… cargo test       # bases tilo_backoffice_test* et tilo_backoffice_fiscal_test
cargo deny --manifest-path Cargo.toml check   # deny.toml de la racine
npm ci && npm run build && npm test && npm run licences
cargo run -- migrate                      # tables du schéma backoffice
cargo run -- compte:creer <identifiant> "<nom>" --role ADMIN
cargo run                                 # http://127.0.0.1:8000
```

Réintégration dans le workspace dès que la toolchain racine passe en 1.99 ou plus.
