# Productivité des agents et des tests

> **Mesures à jour : § 6** (Linux, 2026-12-22). Les § 1 à 5 décrivent l'état du 2026-12-21 sous Windows.
>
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

1. **sccache partagé** entre worktrees (**appliqué le 2026-12-22**, voir § 7) (`RUSTC_WRAPPER=sccache`, `SCCACHE_DIR` commun,
   `env` de `.claude/settings.local.json`) : chaque nouveau worktree recompile aujourd'hui
   861 unités (13 min sous charge) ; les dépendances (non incrémentales) viendraient du cache. À
   installer à la main (`cargo install sccache --locked` ou winget).
2. **Délai des hooks `PreToolUse`** (**porté à 30 s le 2026-12-22**, voir § 7) (`.claude/settings.json`, `graft-hooks.cjs pre-edit` et
   `pre-bash`) : `timeout` 5 s, trop court quand 4 agents compilent (démarrage de node sous
   charge). Proposé : 20 s (le hook se termine déjà par `|| exit 0`).
3. **Antivirus** (script administrateur au § 7) : exclure `C:\project\caisse-enregistreuse` (et `%USERPROFILE%\.cargo`) de
   l'analyse en temps réel de Defender, ou passer les sources sur un **Dev Drive** (ReFS, mode
   performance) : coût fixe de 1,3 à 6 s par binaire de test, et compilation C d'AWS-LC.
4. **`CARGO_BUILD_JOBS=3`** pour les agents quand plusieurs tournent en parallèle sur 6 cœurs
   (non mesuré : limite la sursouscription et la mémoire).
5. **Nettoyer les worktrees terminés** (`git worktree remove`) : chacun garde son `target/`
   (plusieurs Gio).

Code (autres lots) :

6. **Regrouper les tests d'intégration** en un binaire par crate : **fait le 2026-12-22** (§ 6.3).
7. **Corriger le défaut** de `tilo-poste-noyau::attente` (cas proptest ci-dessus) puis ajouter
   le cas à `proptest-regressions/attente.txt`.
8. **Avoir** : ajouter un scénario d'avoir au niveau `tilo-scellement` (scellement, clôture,
   export vérifié par `tilo-verify`).

CI (**fait le 2026-12-22**, § 6.4) :

9. Remplacer `cargo test --workspace --locked` par `cargo nextest run --workspace --locked -P ci`
   puis `cargo test --workspace --doc --locked` (rapport JUnit, tests lents signalés) ; installer
   nextest par `taiki-e/install-action` épinglée par SHA.
10. Publier `target/cargo-timings/cargo-timing.html` (`--timings`) en artefact du job de test.

## 6. Audit du 2026-12-22 sous Linux (application des optimisations)

**Conditions.** NixOS, 24 cœurs, 93 Go, NVMe, toolchain 1.100.1, éditeur de liens par défaut,
`-j 8` et `nextest --test-threads 8`, charge de fond de 4 à 10. « Avant » = `7a4c84f`
(corrections d'audit fusionnées), « après » = ce lot ; exécutions alternées, médianes. PostgreSQL 18
local et privé sur `127.0.0.1` : ces durées **ne se comparent pas** à celles de la base pgrust
distante du § 2, ni aux durées du poste Windows.

### 6.1 Avant / après

| Mesure | Avant | Après | Écart |
|---|---|---|---|
| Build à froid des cibles de test (2 ×) | 88,6 s ; 653 s CPU | 81,1 s ; 586 s CPU | −8 % ; −10 % CPU |
| Taille de `target/` après ce build | 11 Go | 8,2 Go | −25 % |
| Binaires de test produits (`Executable`) | 111 | 61 | −50 |
| Incrémental `--workspace --no-run` (commentaire ajouté en fin de fichier), `tilo-domain` | 9,9 s ; 77 s CPU | 7,3 s ; 56 s CPU | −26 % |
| Même mesure, `tilo-fiscal` | 10,6 s ; 84 s CPU | 7,9 s ; 60 s CPU | −26 % |
| Même mesure, `tilo-serveur` (feuille) | 2,3 s | 1,8 s | −20 % |
| `cargo nextest run --workspace`, `fsync = off` (3 ×) | 40,5 s ; 172 s CPU | 31,2 s ; 140 s CPU | −23 % |
| `cargo nextest run --workspace`, `fsync = on`, point de contrôle avant chaque lancement (3 × ; effet de la seule priorité, § 6.2) | 61,3 s | 37,2 s | −39 % |
| `cargo test --workspace` (2 ×, `fsync = off`) | 106,6 s | 61,3 s | −43 % |
| Tests exécutés | 680 + 1 ignoré | 680 + 1 ignoré | identique |

Premier `-p` après un `--workspace` (fonctionnalités non unifiées) : `tilo-fiscal` 41 unités et
7,8 s, `tilo-poste-noyau` 103 et 15,7 s, `tilo-backoffice` 177 et 29,3 s.

### 6.2 Réglages appliqués

1. **`tilo-fiscal` en `opt-level = 1`** (dev et test). Le code générique de `ml-dsa` et de `p384` est
   instancié dans `tilo-fiscal` : l'`opt-level 3` de ces dépendances ne s'y appliquait pas. Le test le
   plus lent (780 scellements) passe de 12,7 à 2,8 s, la suite de 173 à 115 s CPU.
   `debug-assertions` et `overflow-checks` restent actifs. Coût : une modification
   réelle de `tilo-fiscal` recompile la crate en 2,7 s au lieu de 1,0 s (12 s CPU au lieu de 1,6).
2. **C d'AWS-LC et de SQLite en `opt-level = 1`** au lieu de 3 : compilation 76 → 44 s CPU et
   48 → 16 s CPU, durée des tests inchangée (46,8 contre 46,6 s).
3. **Priorités nextest** : tests longs d'abord, et `base_neuve_meme_si_orpheline` en tout premier.
   Son `DROP DATABASE` attend un point de contrôle PostgreSQL (`fsync` de tous les fichiers des bases
   créées depuis le précédent) en tenant le verrou de cluster : il bloquait tous les tests
   PostgreSQL pendant 18 à 75 s.
4. **Groupe `postgres`** : `tilo-poste-noyau` et `tilo-poste`, sans test PostgreSQL, ne sont plus
   bornés à 4 en parallèle.
5. **`tilo-store-local`** : le test d'altération scelle une chaîne et la restaure avant chacune des
   trois falsifications, au lieu d'en sceller trois ; le fichier intact est vérifié à chaque fois.
6. **Test instable corrigé** : `ventes_hors_ligne_puis_reprise_et_synchronisation_pg` échouait
   16 fois sur 160 sous charge (Z passé avant la consignation du bilan de synchronisation) ;
   0 sur 160 après correction du test, assertions inchangées.

**PostgreSQL jetable** : `fsync = off` divise encore l'attente. À réserver à un serveur de test
sans donnée à garder, jamais à une base partagée durable ni réelle :
`ALTER SYSTEM SET fsync = off; SELECT pg_reload_conf();`.

**Base absente** : les tests obtiennent leur URL par `tilo_essais_pg::url_de_test()`. Sans base, ils sont
ignorés en local et échouent si `CI` est définie ou si `TILO_EXIGER_PG=1` ; `TILO_EXIGER_PG=0` en
dispense explicitement (tâche Windows).

### 6.3 Tests d'intégration : un binaire par crate

`tests/integration/main.rs` déclare un module par sujet ; cargo le découvre sans toucher au
`Cargo.toml` (donc sans changer l'empreinte du périmètre fiscal). Les bancs communs restent dans
`tests/commun/`. Nouveau test : ajouter `tests/integration/<sujet>.rs` et sa ligne `mod` dans
`main.rs`, **sans quoi il n'est pas compilé**. Lancer un sujet :
`cargo test -p tilo-fiscal --test integration chaine::`.

Restent à part : les 6 binaires de `tilo-backoffice` et `backoffice_edition` (`tilo-e2e`), qui
démarrent des applications Laravel avec des configurations différentes.

### 6.4 CI

Le job de tests compile avec `--timings`, lance `cargo nextest run -P ci`, puis les doctests, et
publie `junit.xml` et `cargo-timing.html`. PostgreSQL de service, jetable, en `fsync = off`.

### 6.5 Essayé puis écarté

- `CHECKPOINT` avant la prise du verrou : suite plus longue (86 à 101 s).
- Groupe `backoffice` à 4 : 30,4 contre 31,2 s, dans le bruit, pour plus de charge sur la base.
- Fichiers temporaires dans `/dev/shm` : aucun gain net sur la suite.
- Unification des fonctionnalités par workspace (`resolver.feature-unification`) : encore instable
  dans cargo 1.100.1, option ignorée.

## 7. Réglages du poste de développement

Réglages **locaux** (hors dépôt, rien n'est versionné ; la CI a ses propres caches). Mesures du
2026-12-22 sur le poste Windows 11 (6 cœurs) **sans autre compilation en cours**, sccache 0.22.0.

### Hooks Claude Code

`.claude/settings.json` (local, ignoré par git) : `timeout` des hooks `PreToolUse` graft
`pre-edit` et `pre-bash` porté de 5 à **30 s** (commandes inchangées, toujours `|| exit 0`).
Les mêmes hooks peuvent être déclarés aussi dans `%USERPROFILE%\.claude\settings.json` : y
porter le délai de la même façon, sinon le délai court s'y applique encore. Redémarrer Claude Code
pour que le réglage soit pris en compte.

### sccache partagé entre worktrees

- Installation : `winget install Mozilla.sccache` (ou `cargo install sccache --locked`), binaire
  copié dans `%USERPROFILE%\.cargo\bin` (déjà dans le `PATH` de cargo).
- `%USERPROFILE%\.cargo\config.toml` : `[build]` `rustc-wrapper = "sccache"`.
- Cache commun à tous les worktrees : variables utilisateur `SCCACHE_DIR=%LOCALAPPDATA%\sccache`
  et `SCCACHE_CACHE_SIZE=30G`, reprises dans `%APPDATA%\Mozilla\sccache\config\config`
  (`[cache.disk]`) pour que le serveur sccache les voie sans redémarrage de session.
- cc-rs détecte sccache dans `RUSTC_WRAPPER` : les **compilations C d'AWS-LC** (`aws-lc-sys`,
  257 fichiers) passent par le cache sans réglage de `CC` / `CXX` (100 % de succès au second
  worktree).
- Limites : les membres du workspace (profil dev incrémental), les `proc-macro`, les binaires et
  l'édition de liens ne sont pas mis en cache. Les crates dont la compilation lit `OUT_DIR` (chemin
  du worktree) manquent le cache d'un worktree à l'autre ; `basedirs` de sccache le corrigerait,
  mais exige la liste des racines, alors que les worktrees des agents ont des noms variables.

| Mesure (worktree neuf, `target/` vide) | Cache vide | Cache rempli par un autre worktree |
|---|---|---|
| `cargo build -p tilo-fiscal` | 119 s | **27 s** (310 succès sur 318, C 100 %, Rust 87 %) |
| `cargo test --workspace --no-run` | ~540 s (442 s après le build précédent) | **330 s** (681 succès sur 839, C 100 %, Rust 73 %) |

Sous la charge habituelle (plusieurs agents), le build froid d'un worktree était de 1 110 à
1 226 s ; le gain relatif attendu est du même ordre (−40 % sur le workspace, −75 % sur
`tilo-fiscal` seul). Le reste du temps tient aux membres du workspace, aux macros procédurales et
aux éditions de liens. `sccache --show-stats` donne le taux de succès, `sccache --zero-stats` le
remet à zéro.

### Exclusions Windows Defender

À lancer une fois dans un PowerShell **administrateur** (l'agent n'a pas les droits) :

```powershell
foreach ($c in 'C:\project\caisse-enregistreuse', "$env:LOCALAPPDATA\sccache",
               "$env:USERPROFILE\.cargo", "$env:USERPROFILE\.rustup") {
  Add-MpPreference -ExclusionPath $c
}
foreach ($p in 'cargo.exe', 'rustc.exe', 'link.exe', 'sccache.exe') {
  Add-MpPreference -ExclusionProcess $p
}
$m = Get-MpPreference; $m.ExclusionPath; $m.ExclusionProcess
```

Gain attendu (non mesuré, faute de droits) : le coût fixe de 1,3 à 6 s au lancement de chaque
binaire de test neuf, et une part de la compilation C et des éditions de liens.

### Dev Drive (option)

Les volumes Dev Drive sont activés sur le poste (`fsutil devdrv query`). Marche à suivre :
Paramètres > Système > Stockage > Paramètres de stockage avancés > Disques et volumes > Créer un
Dev Drive (VHDX dynamique ou partition, 50 Go minimum ; prévoir 150 Go pour les `target/` des
worktrees), y cloner le dépôt, y placer `SCCACHE_DIR` (et éventuellement `CARGO_HOME`).
Defender y analyse en **mode performance** (asynchrone) : l'exclusion de dossier n'est plus
nécessaire pour ce volume. Gain annoncé par Microsoft : jusqu'à 30 % sur les builds ; non mesuré
ici. Il faut une élévation et un redémarrage des outils qui pointent vers l'ancien chemin.
