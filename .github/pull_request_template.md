## Objet

<!-- Quoi et pourquoi, en français. -->

## Exigences concernées

<!-- Identifiants de docs/legal/obligations-caisse.md (LEG-*, TECH-*), fonctionnalités F-*, décisions D-*. -->

## Conformité fiscale (CLAUDE.md règle 10)

- [ ] Cette PR **ne touche pas** aux 4 critères (inaltérabilité, sécurisation, conservation, archivage).
- [ ] Cette PR **touche aux 4 critères** : lesquels, et pourquoi ci-dessous.
  - [ ] Nécessité d'une **nouvelle justification** fiscale (certificat ou attestation, LEG-VERS-01) **évaluée** ; conclusion :
- [ ] Changement cryptographique : ADR rédigé et événement JET `CRYPTO_POLITIQUE` prévu (ADR 0001).
- [ ] Aucune donnée fiscale validée n'est modifiée ni supprimée (pas d'`UPDATE` / `DELETE` / `TRUNCATE`), aucun contournement du chaînage.

## Vérifications

- [ ] `cargo fmt --all --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test` des crates touchées
- [ ] `cargo deny check` (si dépendances modifiées)
- [ ] `bun run build` / `bun run test` / `bun run licences` (si un front est touché)
- [ ] `bun scripts/verifier-docs.mjs` (identifiants d'exigence, liens, membres du workspace)
- [ ] Aucun secret, aucune donnée personnelle, ni `references/`, ni `.claude/`, ni `.mcp.json`
