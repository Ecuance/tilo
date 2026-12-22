# Productivité des agents et des tests

> Suite : [audit de productivité du 22/12/2026](audit-productivite-2026-12-22.md) (tests, couverture, organisation, compilation ; plan d'action priorisé).

Audit du 2026-12-21 (lot F), à refaire quand la machine ou le workspace change. Les mesures
viennent d'un poste Windows 11 (6 cœurs, MSVC, toolchain 1.100.1) **pendant que 4 autres agents
compilaient** : elles sont bruitées (±30 %) et ne valent que par ordre de grandeur. Les comparaisons
avant / après ont été faites dans le même worktree, à quelques minutes d'écart.

## 1. Inventaire des tests

78 binaires de test, 438 tests, tous verts au 2026-12-21 (sans compter les doctests).

| Paquet | Fichiers de test | Fonctions de test | proptest | insta | PostgreSQL |
|---|---|---|---|---|---|
| tilo-fiscal | 24 | 112 | 10 | 15 | non |
| tilo-poste-noyau | 14 | 43 | 1 | – | 3 binaires |
| tilo-domain | 3 | 34 | 3 | 2 | non |
| tilo-peripheriques | 8 | 30 | – | 6 | non |
| tilo-verify | 6 | 26 | – | – | non |
| tilo-store-local | 4 | 23 | – | – | non (SQLite) |
| tilo-store-pg | 5 | 16 | – | – | 3 binaires |
| tilo-backoffice | 9 | 16 | – | – | tous (Laravel + registre) |
| tilo-archivage | 8 | 15 | – | – | 1 binaire |
| tilo-scellement | 4 | 14 | 1 | 2 | non |
| tilo-referentiel | 2 | 14 | 1 | – | non |
| tilo-sync | 2 | 8 | – | – | 1 binaire |
| tilo-api-types, tilo-borne, tilo-mcp, tilo-serveur, tilo-simulateur | 1 à 4 | 1 à 7 | – | – | 1 binaire chacun |

Nombre de cas proptest : 192 (`tilo-fiscal::chaine`), 128 (`tilo-domain::vente`), 64
(`ticket_cloture`, `poste-noyau::attente`), 48 (`tilo-scellement::proprietes`). Après
optimisation des dépendances (§ 3), le plus lent (`tilo-fiscal::chaine`) prend 8,6 s : **aucune
réduction de cas n'est justifiée**.

### Couverture des scénarios fiscaux exigés (CLAUDE.md)

| Scénario | Couvert par (exemples) |
|---|---|
| Vente | `de_la_vente_a_la_cloture_d_exercice`, `commandes_session_vente_retour_z`, `tilo-domain::vente` |
| Annulation | `annulation_inverse_exact`, `double_annulation_refusee`, `annulation_mentions` |
| Avoir | `bon_d_avoir_emis_par_un_retour_puis_consomme_sans_depasser_son_solde` (poste-noyau) : **un seul test dédié**, rien au niveau `tilo-fiscal` / `tilo-scellement` (trou à combler) |
| Clôtures J / M / A | `session_complete_jusqu_au_z_et_a_la_m`, `cascade_mensuelle_puis_exercice_et_exercice_suivant`, `perpetuel_monotone_et_egal_a_la_somme_des_z`, `m_differee_…` |
| Coupure réseau et reprise | `coupure_reseau_et_reprise_avec_backoff`, `ventes_hors_ligne_puis_reprise_et_synchronisation_pg`, `scenario_complet_hors_ligne_jusqu_au_z` |
| Falsification détectée | 37 tests (`enregistrement_supprime_detecte`, `base_alteree_refus_de_demarrer`, `export_du_poste_verifie_puis_falsifications_detectees`…) |
| Isolation du mode école | `formation_strictement_isolee`, `isolation_du_mode_formation`, `mention_certification_jamais_en_formation` |

## 2. Mesures avant optimisation

### Compilation

| Mesure | Durée |
|---|---|
| Build propre de toutes les cibles de test (`cargo test --workspace --no-run`, 861 unités) | **823 s** (13 min 43 s) |
| dont script de build `aws-lc-sys` (C d'AWS-LC compilé par `cl.exe`) | 330 s |
| autres unités les plus longues | `windows` 89 s, `laravel-rust-http` 68 s, `tilo-poste-noyau` 68 s, `tilo-backoffice` 66 s, `tilo-fiscal` 60 s |
| Incrémental chaud : `touch` tilo-fiscal puis `cargo test -p tilo-fiscal --no-run` | 9,2 s |
| Incrémental chaud : `touch` tilo-backoffice puis `cargo test -p tilo-backoffice --no-run` | 28,9 s |
| Incrémental chaud : `touch` tilo-store-pg puis `-p tilo-store-pg -p tilo-backoffice` | 22,6 s |
| Rien à faire (`cargo test -p tilo-fiscal --no-run`) | 1,8 s |
| **Premier** `cargo test -p X` après un build `--workspace` | 111 s (tilo-fiscal), **350 s** (tilo-backoffice) |
| Front du poste : `bun install --frozen-lockfile` (cache chaud) + `bun run build` | 17 s + 91 s |

La dernière ligne de compilation est le piège principal de la boucle des agents : `-p X` et
`--workspace` n'unifient pas les mêmes fonctionnalités (resolver 3), cargo recompile donc une
partie des dépendances la première fois qu'on change de forme de commande. Les deux jeux
d'artefacts coexistent ensuite. Conseil : dans un worktree, garder la même forme de commande
(`scripts/verifier-rapide.sh` utilise toujours `-p` ; la vérification complète, `--workspace`).

### Exécution des tests (78 binaires lancés en série, comme `cargo test`)

Total **587 s**. Les plus lents : `tilo-simulateur::journee_pg` 63 s, `tilo-fiscal::chaine`
38,7 s, `tilo-archivage::archivage` 35 s, `tilo-mcp::outils` 23,4 s, `tilo-store-local::chaine`
18,6 s, `tilo-poste-noyau::export_verify` 17,9 s, `tilo-store-local::lot` 15,7 s,
`tilo-store-pg::export` 15,3 s. Cause commune : signatures ML-DSA-87 / ECDSA P-384, SHA-512,
SQLite et compression exécutés **sans optimisation** (opt-level 0, y compris le C d'AWS-LC et de
SQLite).

Coût fixe : un binaire **sans aucun test** met 1,3 à 6 s à démarrer (lancement d'un `.exe` neuf
sous Windows, analyse antivirus probable). Sur 78 binaires, cela fait plusieurs minutes par
`cargo test --workspace`.

### Stabilité et isolation PostgreSQL

Les bancs d'essai créent une base par test ou par processus (nom à base de pid), sauf le
back-office (`tilo_backoffice_fiscal_test`, nom fixe). Deux lancements en série de chaque binaire
PostgreSQL : aucun échec. **Deux processus simultanés** du même binaire (deux agents, ou nextest
qui lance un processus par test) : échecs reproduits.

| Échec observé | Cause | Correction |
|---|---|---|
| `tuple concurrently updated` (`tilo-store-pg::ingestion`) | `ALTER ROLE caisse_app` et migrations (rôles de cluster) simultanés ; les `Mutex` statiques ne protègent qu'un processus | verrou consultatif de cluster (`tilo-essais-pg`) |
| `database "tilo_t_<pid>_0" already exists` | pid réutilisé par Windows + bases jamais supprimées (**1 725 bases orphelines** sur pgrust) | `VerrouCluster::creer_base_neuve` (suppression de l'orpheline sous verrou) ; outil de nettoyage |
| `VersionMismatch` sur `tilo_backoffice_fiscal_test` (signalé) | une seule base pour tous les worktrees, dont les migrations diffèrent | nom suffixé par l'empreinte des migrations de `tilo-store-pg` |
| `tilo-mcp::outils` : contrôle d'intégrité INCOMPLET (intermittent) | ordre d'exécution : la caisse enrôlée par `etablissements_et_caisses_par_mandat` n'a aucun enregistrement | seule l'anomalie `SOURCE_SANS_ENREGISTREMENT` est tolérée, toute autre fait échouer |
| `tilo-verify::cli` `genese_declaree_incoherente_detectee` (1 fois sur 16) | genèse aléatoire déjà préfixée par « 0 » : la falsification ne changeait rien | premier chiffre forcé à une autre valeur |
| `tilo-poste-noyau` `attente::tests::tout_panier_en_attente_se_rejoue_a_l_identique` | **défaut réel trouvé par proptest** : `Metier("remise de ticket impossible")` au rejeu de `ops = [Ajouter(0, 93, 4264), RemiseTicket(18), RemiseLigne(1, 8285), Prix(1, 0)]` | **non corrigé** (hors lot) : à traiter par le propriétaire de `tilo-poste-noyau` |

## 3. Optimisations appliquées

1. **Dépendances de calcul optimisées en dev et en test** (`Cargo.toml`,
   `[profile.dev.package.<dep>] opt-level = 3`) : aws-lc-sys, aws-lc-rs, ml-dsa, module-lattice,
   hybrid-array, keccak, sha2, p384, primeorder, elliptic-curve, crypto-bigint, ecdsa,
   libsqlite3-sys, miniz_oxide, zlib-rs. Nos crates gardent opt-level 0, `debug-assertions` et
   `overflow-checks` ; le profil release ne change pas ; aucun comportement fiscal ne change.
   Résultat : exécution des 78 binaires **587 s → 409 s (−30 %)** ; `journee_pg` 63 → 15 s,
   `tilo-fiscal::chaine` 38,7 → 8,6 s, `archivage` 35 → 11,5 s, `store-local::lot` 15,7 → 2,3 s,
   `mcp::outils` 23,4 → 12,8 s. Coût : nul en compilation mesurable (le script `aws-lc-sys` a
   pris 218 s au lieu de 330 s au build suivant, dans le bruit de la charge).
2. **Isolation PostgreSQL entre processus** : nouvelle crate de test `crates/tilo-essais-pg`
   (dev-dependency seulement) : `verrou_cluster()` (`pg_advisory_lock` sur la base
   d'administration commune) autour de `CREATE DATABASE`, des migrations et des `ALTER ROLE` ;
   `creer_base_neuve` (refuse tout nom hors préfixes de test). Appliqué aux 13 bancs d'essai
   PostgreSQL. Après correction : **83 lancements simultanés (2 ou 3 processus) des 20 binaires
   PostgreSQL, 0 échec** (contre 3 binaires en échec avant).
3. **Nettoyage des bases orphelines** : `cargo run -p tilo-essais-pg --bin
   tilo-nettoyer-bases-test [-- --supprimer]`. Exécuté le 2026-12-21 : 1 725 bases supprimées en
   224 s. Effet sur la durée des tests faible (création d'une base inchangée à ±0,3 s), mais
   disque et catalogue de pgrust allégés. À relancer de temps en temps, hors exécution de tests
   (une base créée mais pas encore ouverte par un test en cours serait supprimée).
4. **`.config/nextest.toml`** (nextest facultatif, non installé sur le poste : le mode auto refuse
   le téléchargement d'outils) : `retries = 0` (un test fiscal instable est un défaut), délai
   lent 60 s et arrêt à 5 min, groupes `postgres` (4 en parallèle) et `backoffice` (2), profil
   `ci` avec JUnit. Les doctests restent sous `cargo test --doc`.
5. **`scripts/verifier-rapide.sh`** : fmt + clippy + tests des seuls paquets modifiés depuis la
   base de fusion avec `main` (`cargo metadata`), `--dependants` pour ajouter les dépendants
   inverses, `cargo deny` si un manifeste change, `bun` pour un front touché. Mesuré : sélection
   des paquets et `cargo fmt --check` en 12 à 13 s.

## 4. Pistes mesurées puis écartées

- **rust-lld sur Windows MSVC** (`linker = "rust-lld.exe"`) : incrémental chaud 9,7 / 24,2 /
  28,5 s contre 9,2 / 28,9 / 22,6 s avec `link.exe`, soit aucun gain hors bruit ; et changer
  d'éditeur de liens recompile tout le worktree (254 s). Pas de `.cargo/config.toml`.
- **`build.build-dir` partagé entre worktrees** : cargo 1.100 prend un verrou **exclusif** sur le
  dossier de build (le verrouillage fin, `-Zfine-grain-locking`, est instable). Les agents se
  bloqueraient les uns les autres pendant tout un build.
- **Réduire les cas proptest** : inutile après le point 1 (le plus lent tombe à 8,6 s).

## 5. Recommandations restantes (hors périmètre du lot, à appliquer par l'utilisateur)

Configuration de Claude Code et du poste (non modifiées par l'agent) :

1. **sccache partagé** entre worktrees (`RUSTC_WRAPPER=sccache`, `SCCACHE_DIR` commun,
   `env` de `.claude/settings.local.json`) : chaque nouveau worktree recompile aujourd'hui
   861 unités (13 min sous charge) ; les dépendances (non incrémentales) viendraient du cache. À
   installer à la main (`cargo install sccache --locked` ou winget).
2. **Délai des hooks `PreToolUse`** (`.claude/settings.json`, `graft-hooks.cjs pre-edit` et
   `pre-bash`) : `timeout` 5 s, trop court quand 4 agents compilent (démarrage de node sous
   charge). Proposé : 20 s (le hook se termine déjà par `|| exit 0`).
3. **Antivirus** : exclure `C:\project\caisse-enregistreuse` (et `%USERPROFILE%\.cargo`) de
   l'analyse en temps réel de Defender, ou passer les sources sur un **Dev Drive** (ReFS, mode
   performance) : coût fixe de 1,3 à 6 s par binaire de test, et compilation C d'AWS-LC.
4. **`CARGO_BUILD_JOBS=3`** pour les agents quand plusieurs tournent en parallèle sur 6 cœurs
   (non mesuré : limite la sursouscription et la mémoire).
5. **Nettoyer les worktrees terminés** (`git worktree remove`) : chacun garde son `target/`
   (plusieurs Gio).

Code (autres lots) :

6. **Regrouper les tests d'intégration** en un binaire par crate (`tests/main.rs` + modules) :
   78 binaires → une vingtaine, moins d'éditions de liens et de démarrages.
7. **Corriger le défaut** de `tilo-poste-noyau::attente` (cas proptest ci-dessus) puis ajouter
   le cas à `proptest-regressions/attente.txt`.
8. **Avoir** : ajouter un scénario d'avoir au niveau `tilo-scellement` (scellement, clôture,
   export vérifié par `tilo-verify`).

CI (`.github/` non modifié, un autre lot l'a changé) :

9. Remplacer `cargo test --workspace --locked` par `cargo nextest run --workspace --locked -P ci`
   puis `cargo test --workspace --doc --locked` (rapport JUnit, tests lents signalés) ; installer
   nextest par `taiki-e/install-action` épinglée par SHA.
10. Publier `target/cargo-timings/cargo-timing.html` (`--timings`) en artefact du job de test.
