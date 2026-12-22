# Périmètre fiscal de Tilo (exigence LNE 20, TECH-VERS-01)

> Statut : en vigueur depuis le noyau fiscal 1.0.0 (2026-12-21). Source de vérité de la liste :
> `crates/tilo-version/src/perimetre.rs` ; historique des versions : [CHANGELOG-FISCAL.md](../../CHANGELOG-FISCAL.md).

## 1. Objet

Le référentiel LNE (exigences 20 et 21) et le BOFiP (LEG-VERS-01 à 03, BOI-TVA-DECLA-30-10-30 § 340 et
380) demandent que l'éditeur isole le **périmètre fiscal** du logiciel, en donne la **liste exhaustive
des fichiers**, distingue versions majeures et mineures, et publie une **empreinte de build par
version majeure**. Toute modification du périmètre incrémente la version majeure du noyau fiscal et
déclenche l'évaluation d'une nouvelle justification (certificat, ADR 0003, CLAUDE.md règle 10).

## 2. Contenu du périmètre

Pour chacune des crates ci-dessous sont inclus : `Cargo.toml`, `build.rs` s'il existe, et les
répertoires `src/`, `migrations/` et `sql/`. Les tests, exemples, documents (`README.md`) et
régressions `proptest` n'en font pas partie : ils ne sont pas compilés dans les binaires.

| Crate | Rôle fiscal |
|---|---|
| `crates/tilo-fiscal` | canon, chaînage SHA-512, double signature ML-DSA-87 + ECDSA P-384, JET, clôtures, archives, contrôles (Apache-2.0 OR MIT) |
| `crates/tilo-domain` | montants (`rust_decimal`), TVA, remises, arrondis centralisés |
| `crates/tilo-carte` | carte, panier et ticket calculés par `tilo-domain` depuis un jeu publié (borne et site) |
| `crates/tilo-scellement` | pont métier → canon `TICKET`, moteur de clôtures J / M / exercice, grand total perpétuel |
| `crates/tilo-referentiel` | référentiel versionné (catalogue, prix, taux), résolution normative |
| `crates/tilo-store-pg` | persistance serveur en ajout seul (PostgreSQL), **migrations incluses** (rôles, `REVOKE`, triggers de blocage) |
| `crates/tilo-store-local` | persistance du poste (SQLite, triggers d'ajout seul, file d'envoi) |
| `crates/tilo-sync` | synchronisation poste → serveur (ajout seul, accusés signés) |
| `crates/tilo-api-types` | types d'échange signés entre poste et serveur |
| `crates/tilo-tpe` | terminal de paiement : interface commune, reprise sans double débit, simulateur ; résultat inscrit au règlement fiscal (TECH-PAI-01) |
| `crates/tilo-tls` | transport TLS 1.3 / mTLS (ML-KEM-1024, AES-256-GCM ; ADR 0001), extrait de `tilo-api-types` |
| `crates/tilo-enrolement` | enrôlement des postes : autorité, clés ML-DSA-87 + ECDSA P-384, certificats (la PKI de démonstration `pki-dev` n'est jamais livrée) |
| `crates/tilo-archivage` | archive annuelle scellée, RFC 3161, dépôt WORM |
| `crates/tilo-facturation` | canon de l'enregistrement `FACTURE` (facture sur demande et avoir), XML CII EN 16931 et PDF, préparation de l'e-reporting B2C (sans I/O) |
| `crates/tilo-poste-noyau` | noyau du poste (ventes, corrections, clôtures, JET, version) |
| `crates/tilo-preparation` | planning de préparation : aucun rôle fiscal, inclus parce que `tilo-store-pg` en dépend (sans I/O) |
| `crates/tilo-poste-virtuel` | poste virtuel d'un site (`WEB-<site>`) : paiements, ventes en ligne, annulations, clôtures (LEG-CHAMP-04) |
| `crates/tilo-peripheriques` | impression des tickets et duplicatas, tiroir (JET `TIROIR_OUVERT`) |
| `crates/tilo-version` | calcul de l'empreinte du périmètre, version du noyau, détails `VERSION_LOGICIEL` |
| `tools/tilo-verify` | vérificateur d'intégrité open source (Apache-2.0 OR MIT) |

S'y ajoutent :

- `rust-toolchain.toml` (chaîne de compilation figée) ;
- le **`Cargo.toml` de la racine**, en entier : profils de compilation (dont `overflow-checks = true`
  en `release`), lints du workspace, versions et fonctionnalités de `[workspace.dependencies]`. Une
  modification de ces réglages produit un autre binaire fiscal sans changer ni les crates ni
  `Cargo.lock`. Le fichier n'est pas découpé en sections, pour qu'aucun réglage ne puisse être oublié :
  l'ajout d'une crate au workspace, même hors périmètre, change donc aussi l'empreinte ;
- les **entrées de `Cargo.lock`** des crates ci-dessus et de toutes leurs dépendances transitives
  (nom, version, somme de contrôle) : une montée de version d'une dépendance (ex. `aws-lc-rs`,
  `sha2`, `sqlx`) modifie l'empreinte.

Non couverts par l'empreinte : les réglages donnés hors du dépôt au moment de la compilation
(variables `RUSTFLAGS`, `CARGO_PROFILE_*`, fichier `.cargo/config.toml` ; le dépôt n'en contient pas).
La livraison se fait par les scripts et workflows du dépôt, dont le seul `RUSTFLAGS` est
`--remap-path-prefix` (contrôle de reproductibilité, `ci.yml`).

### 2.1 Hors périmètre

- les IHM : front React du poste (`apps/tilo-poste/ui`), `apps/tilo-backoffice`, `apps/tilo-borne`,
  `apps/tilo-site` ;
- le backend Rust du poste (`apps/tilo-poste/src-tauri`) et le serveur (`apps/tilo-serveur`) ;
- le serveur MCP (`apps/tilo-mcp`) et les outils de simulation (`tools/tilo-simulateur`).

Ils ne calculent ni prix, ni TVA, ni total, ni empreinte, ni signature : ils appellent les crates du
périmètre (CLAUDE.md, « Règle IHM »). Un binaire hors périmètre qui écrit dans une chaîne fiscale le
fait exclusivement par `tilo-store-pg`, `tilo-poste-noyau` ou `tilo-poste-virtuel`, qui contrôlent,
scellent et numérotent l'écriture.

### 2.2 Code exclu qui décide pourtant de paramètres ou d'écritures

Deux de ces applications ne sont **pas** de simples assemblages. Les fichiers suivants fournissent
les paramètres du noyau, ou décident de l'écriture à demander et de son moment :

| Fichiers exclus | Ce qu'ils décident |
|---|---|
| `apps/tilo-poste/src-tauri/src/config.rs` | identité de l'établissement et du poste, exercices, heure de coupure, fuseau, terminal de paiement |
| `apps/tilo-poste/src-tauri/src/service.rs` | assemblage et démarrage du noyau, moyens de paiement, tâche du Z automatique, restauration |
| `apps/tilo-poste/src-tauri/src/cles.rs`, `developpement.rs`, `referentiel.rs` | chargement des clés de signature, opérateurs et catalogue de développement, référentiel appliqué |
| `apps/tilo-serveur/src/web/config.rs` | sites servis : identité, clés de signature, mise en service, exercices, délai avant `INCONNUE` |
| `apps/tilo-serveur/src/web/paiement.rs` | traduction de la réponse du prestataire en issue de paiement, moment du ticket et des remboursements |
| `apps/tilo-serveur/src/web/taches.rs` | issue `INCONNUE` scellée après la coupure, déclenchement des clôtures dues, reprise des remboursements et annulations |

**Conséquence, à connaître de l'organisme certificateur** : une modification de ces fichiers ne
change **ni l'empreinte du périmètre (§ 3) ni la version majeure du noyau (§ 4)**. Elle reste
visible autrement : le SHA-512 du binaire change, et il est inscrit au JET `VERSION_LOGICIEL`
(`build_hash_sha512`) lorsqu'un changement de version est constaté (§ 5). Côté serveur, la version
de livraison est faite du semver et de l'empreinte du périmètre : une telle modification livrée
**sans changer le semver** n'y produit aucun événement. Le semver doit donc être incrémenté.

Les règles qui bornent ces décisions sont, elles, dans le périmètre : ordre et contenu des clôtures
(`tilo-scellement`), refus d'une écriture dans une période close, chaînage et double signature
(`tilo-fiscal`), règles des paiements en ligne (`tilo-poste-virtuel`).

L'exclusion est un état de fait documenté, pas une position arrêtée : inclure ces fichiers dans
l'empreinte, ou déplacer leur logique dans `tilo-poste-noyau` et `tilo-poste-virtuel`, reste une
**décision ouverte** de l'éditeur (LEG-VERS-01, TECH-VERS-01, exigence LNE 20). D'ici là, toute
modification de ces fichiers est évaluée comme une modification du périmètre dans la PR (CLAUDE.md
règle 10).

## 3. Empreinte du périmètre

`crates/tilo-version/build.rs` calcule à chaque compilation un **SHA-512** (ADR 0001) :

1. fichiers du § 2 triés par chemin relatif à la racine du dépôt (séparateur `/`) ;
2. contenu normalisé : fins de ligne CRLF → LF, pour que Windows et Linux donnent la **même**
   empreinte (reproductibilité, exigence LNE 21) ;
3. pour chaque fichier : `"F" 0x00 chemin 0x00 longueur(u64 gros-boutiste) contenu` ;
4. puis chaque entrée de `Cargo.lock` retenue, triée par (nom, version) : `"L" 0x00 longueur texte`.

L'empreinte est exposée par `tilo_version::EMPREINTE_PERIMETRE_FISCAL`. La liste détaillée (SHA-512
de chaque fichier) s'obtient par :

```sh
cargo run -p tilo-version --bin tilo-perimetre
```

## 4. Version du noyau fiscal

- `NOYAU_FISCAL_VERSION` (semver) est la première entrée de [CHANGELOG-FISCAL.md](../../CHANGELOG-FISCAL.md),
  qui porte aussi l'**empreinte de référence** de la version.
- **Toute modification du périmètre incrémente la majeure** (TECH-VERS-01) ; la mineure et le
  correctif sont réservés aux livraisons sans modification du périmètre (le périmètre étant défini par
  son empreinte, une version mineure du noyau ne peut changer que des éléments hors périmètre).
- Tant que l'empreinte compilée diffère de la référence, la version effective est
  `<version>+non-publie` : un binaire construit depuis un périmètre modifié mais non publié ne peut
  pas se présenter comme une version justifiée.
- Contrôle de livraison : `cargo test -p tilo-version -- --ignored` échoue si l'empreinte n'est pas
  publiée dans le journal. Il est **bloquant** avant la publication des images et la construction
  du MSI, avec la réussite de la CI sur le même commit
  (`.github/workflows/controles-livraison.yml`).

## 5. Inscription dans les enregistrements fiscaux

| Élément | Contenu |
|---|---|
| `version_logicielle` (chaque JET, clôture, archive) | poste : `<semver>+<SHA-512 du binaire>` ; chaînes serveur `SRV-*` : version de livraison `<semver>+<empreinte du périmètre>`, commune à tous les binaires serveur (D-STO-18) |
| JET `VERSION_LOGICIEL` : `build_hash_sha512` | SHA-512 du binaire qui constate le changement |
| JET `VERSION_LOGICIEL` : `empreinte_version_majeure` | empreinte du périmètre fiscal (§ 3) |
| JET `VERSION_LOGICIEL` : `perimetre_fiscal_modifie` | empreinte différente de celle de la dernière `VERSION_LOGICIEL` de la chaîne (`true` si aucune n'est connue) |
| JET `VERSION_LOGICIEL` : `version_noyau_fiscal` | version effective du noyau (§ 4) |
| JET `VERSION_LOGICIEL` : `majeure` | périmètre modifié, ou majeure du noyau ou de la version logicielle changée ; gravité ALERTE |
| JET `VERSION_LOGICIEL` : `justification_ref` | référence du certificat de la version : variable de compilation `TILO_JUSTIFICATION_REF` (ou configuration du poste) ; `A_ETABLIR` tant que la version n'est pas certifiée |

## 6. Procédure de modification du périmètre

1. Modifier le code ; signaler dans la PR l'impact sur les 4 critères (CLAUDE.md règle 10).
2. Ajouter une entrée **majeure** en tête de [CHANGELOG-FISCAL.md](../../CHANGELOG-FISCAL.md) : version,
   date, empreinte donnée par `tilo-perimetre`, résumé des changements, exigences touchées, évaluation
   de la nécessité d'une nouvelle justification.
3. Si la liste des crates change, mettre à jour `crates/tilo-version/src/perimetre.rs` et ce document
   (le fichier `perimetre.rs` est lui-même dans le périmètre).
4. Avant livraison : `cargo test -p tilo-version -- --ignored` (relancé par la livraison, § 4).
