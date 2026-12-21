# Politique de sécurité de Tilo

Tilo est un logiciel de caisse soumis à l'article 286 I 3° bis du CGI : une faille de sécurité peut
aussi être une **faille de conformité fiscale** (données altérables, chaîne contournable, archive
non vérifiable). Les signalements sont donc traités en priorité.

> **État : en développement.** Tilo n'est ni certifié ni attesté, et n'est pas destiné à la
> production. Les signalements restent bienvenus : ils orientent la conception avant le gel des
> formats (`canon_v = 1`, `code_v = 1`, `FR-TILO-ARCHIVE/1`).

## Signaler une vulnérabilité

- Utiliser le **signalement privé de vulnérabilité** de GitHub (onglet *Security* du dépôt, bouton
  *Report a vulnerability*). Ce canal est confidentiel entre le signalant et les mainteneurs.
- **Ne pas** ouvrir d'issue publique, de discussion ni de pull request qui décrit la faille avant
  sa correction.
- Décrire : composant et version (semver + hash de build si connu), scénario, impact, preuve de
  concept minimale. **Ne jamais joindre de données réelles** (tickets de clients, clés, secrets,
  données personnelles) : des données de démonstration ou de formation suffisent.

## Délais

| Étape | Délai cible |
|---|---|
| Accusé de réception | 3 jours ouvrés |
| Première évaluation (recevabilité, gravité, périmètre fiscal ou non) | 10 jours ouvrés |
| Correctif ou mesure de contournement, faille critique ou fiscale | 30 jours |
| Correctif, autres failles | 90 jours |
| Publication coordonnée (avis de sécurité GitHub) | après correctif, d'un commun accord |

## Périmètre prioritaire

1. **Inaltérabilité et sécurisation** (LEG-INALT-*, LEG-SECU-*, TECH-STO-*) : tout moyen de
   modifier ou de supprimer un enregistrement fiscal validé sans que la vérification le détecte,
   de créer un trou ou une divergence de numérotation non rejetée, de contourner le JET
   (TECH-JET-01, TECH-JET-02) ou le mode formation (LEG-SECU-04, TECH-ECOLE-01).
2. **Cryptographie** ([ADR 0001](docs/adr/0001-cryptographie-post-quantique.md)) : chaînage
   SHA-512, sérialisation canonique, double signature ML-DSA-87 + ECDSA P-384, politiques de
   vérification, TLS 1.3 avec ML-KEM-1024, gestion des clés ; toute acceptation d'un algorithme
   interdit ou d'une signature classique seule.
3. **Conservation et archivage** (LEG-CONS-*, LEG-ARCH-*) : archive scellée, horodatage RFC 3161,
   dépôt WORM, faux positif ou faux négatif de `tools/tilo-verify`.
4. **Applications** : serveur fiscal (mTLS, ingestion), back-office (authentification, WebAuthn,
   droits), serveur MCP (jetons de service, mandats), borne de table, poste de caisse.

Hors périmètre : les sources tierces du dossier `references/` (non versionné), les déploiements de
démonstration (`docker-compose.yml`, clés jetables par construction) et les dépendances tierces,
à signaler d'abord à leur projet (Tilo suit les avis RustSec par `cargo deny check`).

## Après correction

Une correction qui touche l'un des quatre critères (inaltérabilité, sécurisation, conservation,
archivage) est signalée comme telle dans la PR et peut exiger une **nouvelle justification**
fiscale (CLAUDE.md règle 10, LEG-VERS-01) ; un changement cryptographique donne lieu à un ADR et à
l'événement JET `CRYPTO_POLITIQUE` (ADR 0001).
