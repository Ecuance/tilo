# Audit de productivité du 22/12/2026 (tests, couverture, organisation, compilation)

Cinq audits parallèles, mesurés sous charge réelle (jusqu'à 12 `rustc` sur 6 cœurs) : les durées
valent par ordre de grandeur. Point de départ : [productivite.md](productivite.md) (lot F).

## 1. Répartition du temps des agents (journaux de session, 18 au 22/12)

| Poste | Heures-agent | Part |
|---|---|---|
| `cargo test` (compilation + exécution) | 14,9 h | 31 % |
| `cargo build` / `clippy` / `check` / `run` | 8,2 h | 17 % |
| Fronts (`bun run build` / `test`) | 1,0 h | 2 % |
| Modèle (raisonnement, rédaction) | 11,3 h | 23 % |
| Autres outils (lecture, recherche, édition, git, base) | 13,0 h | 27 % |

## 2. Constats chiffrés

| Domaine | Constat |
|---|---|
| Recompilation à vide | `tilo-version/build.rs` déclarait `rerun-if-changed` sur des chemins absents : tilo-version et ses 9 dépendants recompilés à **chaque** commande (61 à 226 s par `cargo test --workspace --no-run` sans modification). **Corrigé** : 1,9 s pour `test -p tilo-store-pg --no-run` à vide. |
| Hooks | Délai de 5 s des hooks `PreToolUse` (graft `pre-bash`, `pre-edit`) : des dizaines d'appels refusés et jusqu'à 12 s par commande sous charge ; premier frein des agents parallèles. Réglage utilisateur. |
| nextest | `.config/nextest.toml` citait 4 binaires disparus : nextest refusait de démarrer. **Corrigé** (`rdeps(tilo-essais-pg)`). |
| Build froid | 1 110 à 1 226 s ; le script `aws-lc-sys` (606 à 644 s) est 55 % du chemin critique. |
| `-p` contre `--workspace` | Le premier `-p` après un `--workspace` recompile 45 à 284 unités (features non unifiées). |
| Édition de liens | 3 à 11 s par binaire de test d'intégration ; 58 binaires, dont 17 sans test. |
| Exécution des tests | 500 à 553 tests ; exécution 141 s (nextest) à 289 s (`cargo test`). Les 95 tests PostgreSQL pèsent 63 % du temps cumulé (création et migration d'une base par test sous verrou global). Clés et proptest : négligeables. |
| Couverture | 84,3 % des lignes (tilo-fiscal 89 %, tilo-verify 76 %, tilo-serveur 48 %) ; fronts : poste 61 %, borne 79 %, back-office 17 %. Trou systématique : **branches de refus et de détection** (accusés, gardes de tête de chaîne, clôtures M/A falsifiées, continuité d'archives, politique d'école sur chaîne réelle, refus de contre-passation). |
| Qualité des tests | Les 7 scénarios fiscaux de CLAUDE.md existent. 31 tests PostgreSQL « passent » sans rien vérifier si la variable de base manque ; 211 `assert!(…is_err())` sans variante ; 24 tests sur 538 citent une exigence ; banc MCP dépendant de l'ordre ; dossiers temporaires de clés jamais supprimés. |
| Organisation | Points de conflit entre lots : `ipc.rs` (enum de 650 lignes) et types TS générés, `decisions-ouvertes.md`, `tracabilite.md`, numéros de migration de `tilo-store-pg`, `Cargo.lock`. Doublons syn 2/3, der, x509-cert. 220 Go de `target/` dans les worktrees (nettoyés). |

## 3. Plan d'action

| Prio. | Action | Gain | État |
|---|---|---|---|
| P0 | `rerun-if-changed` sur chemins existants (tilo-version) | 1 à 4 min par commande | fait |
| P0 | Filtre nextest robuste | nextest utilisable | fait |
| P0 | Test borne instable (`findByText`), délais vitest du poste | fin des échecs sous charge | fait |
| P0 | Délai des hooks `PreToolUse` à 20-30 s | fin des refus d'appels | fait (30 s, réglage local) |
| P0 | Tests PostgreSQL : échec si la base manque en CI (`TILO_EXIGER_PG`), helper unique | plus de faux « ok » | à faire |
| P0 | Scénarios de falsification manquants dans `tilo-fiscal` et `tilo-verify` | preuve de détection (LNE) | à faire |
| P1 | Bases PostgreSQL modèles (`CREATE DATABASE … TEMPLATE`, si pgrust l'accepte) | part PG ÷ 2 à 4 | à faire |
| P1 | Séparer tilo-version (types / empreinte feuille dépendue par les seuls binaires) | une modification du périmètre ne recompile plus 10 paquets | à faire |
| P1 | Crate workspace-hack (`cargo hakari`, hors tilo-fiscal et tilo-verify) | 35 à 350 s par changement de forme de commande | à faire |
| P1 | `.gitattributes` (fichiers générés), journal des décisions éclaté par lot | conflits réglés par régénération | à faire |
| P1 | sccache partagé, exclusion Defender / Dev Drive | mesuré à vide : `-p tilo-fiscal` 119 → 27 s, workspace ~540 → 330 s ([productivite.md § 7](productivite.md#7-réglages-du-poste-de-développement)) | sccache fait ; Defender : script administrateur à lancer ; Dev Drive : option |
| P1 | Variantes d'erreur précises, citations d'exigences dans les tests, couverture hebdomadaire en CI avec planchers | refus prouvés, traçabilité | à faire |
| P2 | Un binaire d'intégration par crate, `test = false` sur les cibles sans test | −50 binaires (mesuré sous Linux) | binaires regroupés ([productivite.md](productivite.md) § 6.3) ; `test = false` à faire |
| P2 | Découper l'IPC du poste par domaine, `store-pg/lib.rs`, `mcp/tests/outils.rs` | moins de conflits | à faire |
| P2 | Exclure `sources_outil_reconstruit_tilo_verify` (71 s) du profil par défaut | −1 min | à faire |
| P3 | Migrations `tilo-store-pg` horodatées ; `CARGO_BUILD_JOBS` par agent ; `--timings` en artefact CI | conflits, charge | `--timings` fait, reste à faire |
