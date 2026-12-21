# Contribuer à Tilo

Merci de votre intérêt. Avant toute contribution, lire [CLAUDE.md](CLAUDE.md) (règles du projet),
[LICENSING.md](LICENSING.md) (licences) et, pour tout ce qui touche au fiscal,
[docs/legal/obligations-caisse.md](docs/legal/obligations-caisse.md).

## Ce qui est accepté

Le dépôt est public **pour consultation**. Seuls deux composants sont open source
(Apache-2.0 OR MIT, [ADR 0003](docs/adr/0003-diffusion-justification-licences.md)) et acceptent
des contributions extérieures :

| Composant | Contributions |
|---|---|
| `crates/tilo-fiscal` | acceptées |
| `tools/tilo-verify` | acceptées |
| tout le reste (autres crates, `apps/`, `tools/tilo-simulateur`, `docs/`) | **non acceptées** (code propriétaire) ; les signalements de bogues et de vulnérabilités restent bienvenus |

**Inbound = outbound** : sauf mention contraire explicite, toute contribution soumise pour
inclusion dans `tilo-fiscal` ou `tilo-verify` est distribuée sous la même double licence
Apache-2.0 OR MIT, sans condition supplémentaire. Une crate open source ne dépend **jamais** d'une
crate propriétaire.

Les vulnérabilités se signalent en privé : voir [SECURITY.md](SECURITY.md).

## Règles non négociables

- **Clean room** : ne jamais copier de code, de schéma SQL ni de texte d'un logiciel de caisse
  existant (souvent GPL ou AGPL). Le dossier `references/` n'est jamais versionné.
- **Inaltérabilité** : aucune fonctionnalité de suppression ou d'édition d'une donnée fiscale
  validée, aucun « mode maintenance » qui contourne le chaînage (LEG-INALT-01, LEG-SECU-01).
- **Cryptographie** : ADR 0001 (SHA-512, ML-DSA-87 + ECDSA P-384, ML-KEM-1024) ; jamais
  d'algorithme interdit, jamais de signature classique seule.
- **Montants** en `rust_decimal` ou en centimes entiers, jamais de flottants.
- **Dépendances** permissives uniquement (`cargo deny check`) ; pas de `unwrap()` / `expect()`
  dans le code fiscal de production (erreurs typées `thiserror`).

## Qualité exigée

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p tilo-fiscal -p tilo-verify
cargo deny check
bun scripts/verifier-docs.mjs
```

Le code fiscal est couvert par des tests de propriétés (`proptest`) et des snapshots (`insta`).
Une contribution fiscale ajoute le test du scénario qu'elle couvre (vente, annulation, avoir,
clôtures, coupure réseau, falsification détectée, isolation du mode école).

## Citer les exigences

Dans le code, les tests, les commits et les PR, **citer l'identifiant d'exigence** concerné
(`// LEG-INALT-02`, `TECH-JET-01`). Les identifiants valides sont ceux de
[docs/legal/obligations-caisse.md](docs/legal/obligations-caisse.md) ; `bun scripts/verifier-docs.mjs`
signale tout identifiant inexistant. Toute nouvelle règle fiscale y est d'abord ajoutée, avec sa
source. Messages de commit en français.

## Règle 10 : nouvelle justification fiscale

Une modification qui touche l'un des **quatre critères** (inaltérabilité, sécurisation,
conservation, archivage) peut exiger une **nouvelle justification** (certificat ou attestation,
LEG-VERS-01, LEG-JUST-*). Elle doit être **signalée explicitement** dans le message de commit et
dans la PR (case dédiée du modèle de PR), avec l'évaluation de la nécessité d'une nouvelle
justification. Un changement cryptographique exige en outre un ADR et l'événement JET
`CRYPTO_POLITIQUE`.
