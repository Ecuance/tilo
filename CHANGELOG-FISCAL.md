# Journal des versions du noyau fiscal Tilo

Ce journal est **indexé sur la version du noyau fiscal** (TECH-VERS-01, LEG-VERS-01 à 03, exigences
LNE 20 et 21), distincte de la version des applications. Le périmètre fiscal et la méthode de calcul de
son empreinte sont décrits dans [docs/certification/perimetre-fiscal.md](docs/certification/perimetre-fiscal.md).

Règles :

- **toute modification du périmètre fiscal incrémente la version majeure** ; chaque entrée porte
  l'empreinte SHA-512 du périmètre de la version (`cargo run -p tilo-version --bin tilo-perimetre`) ;
- la **première entrée** fait foi : `crates/tilo-version/build.rs` y lit `NOYAU_FISCAL_VERSION` et
  l'empreinte de référence ; un binaire dont le périmètre diffère se présente en `<version>+non-publie` ;
- chaque entrée indique les exigences touchées, l'impact sur les 4 critères (inaltérabilité,
  sécurisation, conservation, archivage) et l'évaluation de la nécessité d'une nouvelle justification
  (CLAUDE.md règle 10) ;
- contrôle avant livraison : `cargo test -p tilo-version -- --ignored`.

## [1.0.0] — 2026-12-21

Empreinte du périmètre (SHA-512) : `95fea43b51fb0f2e5f7005f864e1c40a4c821374872cc8f12a66dca7c3c9be76338c81a97d6d1a7d21b210fcc7c7c68653220e5033e3e82db38d7581959d0963`

Justification : `A_ETABLIR` (certificat visé : LNE, ADR 0003, D-CERT-01 et D-CERT-02 ; aucune version
n'est encore certifiée).

Première version identifiée du noyau fiscal (`canon_v = 1` non figé, `CANON_V_FIGE = false`).

- Périmètre fiscal isolé et listé (TECH-VERS-01, LNE 20) : crates `tilo-fiscal`, `tilo-domain`,
  `tilo-scellement`, `tilo-referentiel`, `tilo-store-pg` (migrations incluses), `tilo-store-local`,
  `tilo-sync`, `tilo-api-types`, `tilo-tls`, `tilo-enrolement`, `tilo-archivage`, `tilo-poste-noyau`, `tilo-peripheriques`,
  `tilo-version`, `tools/tilo-verify`, `rust-toolchain.toml` et entrées de `Cargo.lock`.
- Frontières des crates assainies : transport TLS extrait dans `tilo-tls`, enrôlement des postes dans
  `tilo-enrolement` (PKI de démonstration `pki-dev` hors des binaires livrés), `aws-lc-rs` optionnel dans
  `tilo-fiscal` (`tilo-verify` vérifie avec RustCrypto seul, implémentation indépendante de la production),
  `Cargo.lock` propre au sous-workspace `tilo-fiscal` + `tilo-verify` embarqué dans l'archive (D-A09),
  en-têtes SPDX sur chaque fichier source.
- Paniers toujours calculables : toute opération qui rendrait la remise de ticket incalculable est
  refusée et annulée (rejeu fidèle des paniers en attente, F-ENC-09, TECH-STO-05) ; calcul des
  totaux inchangé.
- Empreinte SHA-512 reproductible du périmètre calculée à la compilation (`tilo-version`, LNE 21).
- JET `VERSION_LOGICIEL` (INV-INALT-14) : `empreinte_version_majeure` = empreinte du périmètre,
  `perimetre_fiscal_modifie` calculé par comparaison avec la dernière `VERSION_LOGICIEL` de la chaîne,
  nouveau détail facultatif `version_noyau_fiscal`, `justification_ref` lu de la compilation
  (`TILO_JUSTIFICATION_REF`) ou de la configuration du poste ; code autorisé dans la chaîne `SRV-A`.
- Version logicielle des chaînes serveur : version de livraison commune à tous les binaires serveur
  (D-STO-18), qui supprime l'alternance de `VERSION_LOGICIEL` entre serveur, back-office et MCP.
- Paiement par carte intégré (D-INT-01, TECH-PAI-01) : type scellé `PAIEMENT_TENTATIVE` (tentative
  scellée avant l'envoi au TPE, issue ensuite), reprise sans double débit, contrôle
  `PAIEMENT_INCOHERENT` de `tilo-verify`, crate `tilo-tpe` au périmètre ; aucune donnée de carte
  sensible conservée. Critères touchés : **inaltérabilité** et **sécurisation**.
- Restauration (F-RES-01 à 07) : plan de salle, bons de préparation différentiels, partage
  d'addition au centime, migration `0007_restauration` en ajout seul ; aucun critère touché.
- Exploitation du poste : sauvegardes vérifiées et restauration bornée par le dernier accusé
  serveur (JET `RESTAURATION`), `HEURE_CORRIGEE`, vérification d'intégrité périodique,
  ancrage externe des têtes de chaîne (RFC 3161, WORM) et `tilo-verify export --ancrage`,
  heure d'été UE pour la coupure journalière. Critères touchés : **inaltérabilité** et **archivage**.
- Chronologie des chaînes (TECH-HORO-01, INV-INALT-09) : toute écriture antidatée au-delà de la
  tolérance de la politique est refusée au poste (`HORLOGE_RECULEE`, JET `HORLOGE_ANOMALIE`,
  blocage jusqu'au retour de l'horloge, aucune date corrigée), rejetée et mise en quarantaine à
  l'ingestion serveur, signalée par `tilo-verify` sur tous les types d'enregistrement. Critères
  touchés : **inaltérabilité** et **sécurisation**.
- Portée d'établissements des articles (D-CAT-31) : champ `etablissements` de la version d'article
  dans le canon `REF_VERSION` (omis quand il est vide : canons existants inchangés), règle normative
  unique `tilo_referentiel::modele::portee_vise`, jeu publié d'un établissement sans les articles
  réservés ailleurs, migration `0006_portee_articles.sql` (table dérivée en ajout seul). Critère
  touché : **sécurisation** (contenu du référentiel signé par `REFERENTIEL_PUBLIE`) ; aucun changement
  de chaînage, de signature, de canon des tickets ni de format d'archive.

Critères touchés : **sécurisation** (contenu de l'événement JET `VERSION_LOGICIEL`, version inscrite
dans chaque enregistrement des chaînes serveur) et **archivage** (ces enregistrements figurent dans les
archives et les exports). Aucun changement de chaînage, de signature ni de format d'archive.
