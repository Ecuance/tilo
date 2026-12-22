# Conception détaillée — Modèle de stockage fiscal (révision complète)

> **Date** : 2026-12-18. **Révision** : r2 du 2026-12-18 (intégration des reports de `clotures-grands-totaux.md` § 16, `archivage.md` § 22 et `inalterabilite-jet.md` § 11 ; détail en fin de document, « Historique des révisions »). **Statut** : conception proposée, à valider par l'utilisateur (voir § 14) puis à décliner en ADR.
> **Remplace** : sur tous les points en conflit, l'étude `docs/etudes/etude-stockage.md` (v1 : SHA-256 / ECDSA P-256, rétention 6 ans + 1, plusieurs chaînes par poste).
> **Documents qui font foi** : `CLAUDE.md`, `docs/adr/0001-cryptographie-post-quantique.md` (ADR 0001), `docs/legal/obligations-caisse.md` (exigences `LEG-*` / `TECH-*`). **ADR lié (proposé)** : `docs/adr/0002-allocation-sequences-et-verrous.md` (ADR 0002 : allocation des numéros fiscaux et verrous).
> **Documents de conception complémentaires** (abréviations utilisées ci-dessous) : CL = `clotures-grands-totaux.md`, AR = `archivage.md`, INA = `inalterabilite-jet.md`. Ce document reste la référence du **schéma de stockage** (DDL consolidée) ; les documents complémentaires restent la référence de leurs règles métier détaillées.
> **Règle de conflit appliquée en r2** : en cas de divergence entre documents, la règle la plus récente ou la plus stricte, cohérente avec l'ADR 0001, est retenue et signalée « **[conflit résolu]** ». Les décisions ouvertes (`D-*`) ne sont **pas** tranchées : l'option par défaut proposée est appliquée dans le texte et marquée **[défaut D-…]**.
> **Conventions** : **[à vérifier]** = non confirmé sur source primaire ; **[à mesurer]** = valeur à établir par banc d'essai ; **[décision]** = choix à trancher par l'utilisateur (§ 14). Versions de crates relevées sur l'API crates.io le 2026-12-18. Aucun code n'est repris de projets GPL/AGPL (démarche « clean room ») : les pseudo-codes et esquisses de traits ci-dessous sont originaux.

> **Encadré de mise en cohérence (2026-12-19).** Ce document n'a pas été réécrit ; les points ci-dessous **prévalent** sur le texte qui suit en cas d'écart.
>
> **1. Écarts volontaires introduits par [schema-catalogue-prix.md](schema-catalogue-prix.md) § 1 (CAT), soumis aux décisions D-CAT du registre** :
>
> | # | Point de ce document ou de MS / MET | Écart retenu par CAT | Décision |
> |---|---|---|---|
> | E-01 | `article_version` porte `prix_ttc`, `taux_tva_bp`, `categorie TEXT` (MS § 3.6, MET § 2.3.2) | `prix_ttc` et `taux_tva_bp` retirés : prix de base = ligne de la liste `BASE` (`prix_version`), taux toujours résolu ; `categorie_id` | D-CAT-15 |
> | E-02 | `article_version.contenu JSONB` (MS § 3.6) | colonnes typées + `extensions JSONB`, comme REF | D-CAT-15 |
> | E-03 | `taux_tva_version` = une ligne par période (MET § 2.4.1) | une série par (code de taux, territoire) avec chronologie `taux_tva_periode` | D-CAT-16 |
> | E-04 | résolution du taux « à la date métier » (MET § 2.4.1, § 2.4.4) | version choisie selon REF § 1.4 ; **période fiscale lue à la date civile locale** de l'ajout de la ligne | D-CAT-17 |
> | E-05 | `options[].prix_ttc` dans le groupe d'options (MET § 2.3.6) | prix de l'option = article `OPTION` résolu par les listes de prix | D-CAT-23 |
> | E-06 | `cout_achat` dans `article_version` (MET § 2.3.2) | coût d'achat dans `metier.article_fournisseur` (catégorie C) | D-CAT-24 |
> | E-07 | catégorie UNTDID 5305 / VATEX sur la classe fiscale (étude B § 9.2) | portées par la période de taux (code × territoire), surchargeables | D-CAT-26 |
> | E-08 | authentification du jeu de référentiel non décrite (MS § 3.5 règle 3, IN § 2.3) | JET `REFERENTIEL_PUBLIE` scellé dans `SRV-<etab>` portant la racine du jeu ; colonne `ref_jeu.publication` | D-CAT-20 |
> | E-09 | unicité des codes-barres « parmi les versions actives » (MET § 2.3.4) | l'objet code-barres **est** la valeur du code (figée, unique en version 1) | D-CAT-27 |
> | E-10 | paramètre `balance.prefixes_prix_integre` (REF § 8) | entité `regle_balance_version` (retirée de REF en révision 2) | D-CAT-13 |
>
> **2. Décisions du lot 1 tranchées le 2026-12-18** (détail : [decisions-ouvertes.md](../decisions-ouvertes.md) § 6 ; les mentions **[défaut D-…]** ou **[décision]** de ce document sur ces points sont donc des règles) : D-CERT-01 à 04 et D-STO-13 ([ADR 0003](../adr/0003-diffusion-justification-licences.md) : certification LNE, `tilo-fiscal` et `tilo-verify` sous Apache-2.0 OR MIT, reste propriétaire) ; D-INA-01 et D-ARB-02 ([ADR 0002](../adr/0002-allocation-sequences-et-verrous.md) accepté : registre monotone + `SELECT … FOR UPDATE`, plus de verrou consultatif) ; D-STO-06 (`aws-lc-rs` + vérification différentielle RustCrypto) ; D-MET-02 (crate du référentiel dans le périmètre fiscal) ; D-INA-10 (8 chiffres minimum, suffixe de génération `P03B`) ; D-CLO-10 (préfixe `F-` des sources formation) ; D-ARB-01 et D-CLO-05 (`CORRECTION_REGLEMENT` conservé, pas de nature dédiée au MVP) ; D-INA-04 (pas de retour sans ticket d'origine au MVP) ; D-CLO-06 (pas d'arrondi de caisse) ; D-MET-21 (demi-unité en s'éloignant de zéro) ; D-MET-03, 04, 05, 09, 10, 06, D-STO-09, D-CLO-04, D-MET-14 (format du canon `TICKET` / `IMPRESSION`) ; D-INA-12, D-INA-02 (JET) ; D-CLO-08 (exercices). Plusieurs sont tranchées par délégation et **à confirmer** par l'expert-comptable ou le certificateur. D-CAT-22 (lot 1, ouverte) rouvre partiellement D-MET-05.

---

## Table des matières

1. [Objectifs et exigences couvertes](#1-objectifs-et-exigences-couvertes)
2. [Vue d'ensemble et modèle de menaces](#2-vue-densemble-et-modèle-de-menaces)
3. [Modèle de données](#3-modèle-de-données)
4. [Canonicalisation, chaînage, Merkle, politiques de vérification](#4-canonicalisation-chaînage-merkle-politiques-de-vérification)
5. [Gestion des clés et PKI parallèles](#5-gestion-des-clés-et-pki-parallèles)
6. [Transactions, invariants et pannes](#6-transactions-invariants-et-pannes)
7. [Synchronisation poste → serveur, postes virtuels web](#7-synchronisation-poste--serveur-postes-virtuels-web)
8. [Sessions de caisse, clôtures, grands totaux, Z](#8-sessions-de-caisse-clôtures-grands-totaux-z)
9. [Mode formation (mode école)](#9-mode-formation-mode-école)
10. [Archivage, purge, restitution, tilo-verify](#10-archivage-purge-restitution-tilo-verify)
11. [Volumétrie, performances, index, partitionnement](#11-volumétrie-performances-index-partitionnement)
12. [Organisation en crates Rust](#12-organisation-en-crates-rust)
13. [Stratégie de tests](#13-stratégie-de-tests)
14. [Risques, points à vérifier, décisions](#14-risques-points-à-vérifier-décisions)
15. [Sources](#15-sources)
16. [Historique des révisions](#historique-des-révisions)

---

## 1. Objectifs et exigences couvertes

### 1.1 Objectifs

1. **Preuve applicative, pas confiance dans le stockage.** Toute altération des données fiscales (ajout, suppression, modification, réordonnancement, retour arrière, substitution de clé, rétrogradation d'algorithme) est **détectable par un tiers** (administration, certificateur) avec un outil open source, sans secret, **pendant au moins 10 ans et au-delà de l'arrivée d'un ordinateur quantique** (ADR 0001).
2. **Plus haut niveau cryptographique, cible post-quantique** : SHA-512 ; double signature parallèle **ML-DSA-87 (pur) + ECDSA P-384** sur **chaque** enregistrement fiscal ; ML-KEM-1024 ; AES-256-GCM ; HKDF-SHA-512 ; crypto-agilité (`hash_alg`, `alg_id`, `key_id`, N signatures, politiques versionnées).
3. **Hors-ligne natif** : un poste vend, chaîne, signe, clôture et imprime sans réseau. La synchronisation **ajoute** et ne réécrit jamais.
4. **Journal fiscal autoportant** : chaque enregistrement recopie tout ce qui est nécessaire à sa lecture (libellés, prix, taux, opérateur, version logicielle). Il reste lisible et vérifiable sans le référentiel courant ni le logiciel.
5. **Un seul moteur de calcul** des totaux (Z, clôtures, rapports, e-reporting, vérificateur).
6. **Conservation ≥ 10 ans** (LPF L. 102 B modifié par la loi n° 2026-534), archives WORM, **restitution au format de l'administration** dès sa publication (exporteur versionné).
7. **Indépendance** : uniquement des briques open source permissives ; aucune licence commerciale logicielle, aucun SDK ou middleware de caisse.

### 1.2 Matrice exigences → éléments de conception

| Exigence | Élément(s) de conception | § |
|---|---|---|
| LEG-DATA-01 (données de transaction) | Charge utile canonique `TICKET` : n° de justificatif, horodatage (ms, UTC + fuseau), n° de caisse, lignes (libellé, quantité, PU, HT, taux), TVA ventilée, règlements, références de correction | 3.4, 4.1 |
| LEG-DATA-02 (traçabilité, intégrité, mode école) | En-tête de scellement, table `signature`, JET (catalogue normatif, miroirs), base formation séparée, données formation conservées comme les réelles **[défaut D-CLO-09]** | 3.3, 3.4.6, 9 |
| LEG-DATA-03 (dès émission d'un justificatif, même provisoire) | Types `JUSTIFICATIF_PROVISOIRE`, `TICKET`, `IMPRESSION` (duplicata) ; commit durable **avant** impression | 3.4, 6.2 |
| LEG-DATA-04, TECH-ACCES-01 (accès administration) | Rôle PostgreSQL `caisse_lecture`, vues SQL documentées, export intégral, `tilo-verify`, notice FR | 3.6, 10.6 |
| LEG-INALT-01/03, TECH-STO-01 (pas de modification) | Tables fiscales append-only : API sans UPDATE/DELETE (transaction explicite `FiscalTx`), `REVOKE` explicites par table **et par partition**, triggers d'interdiction et de contiguïté, event triggers DDL (`ddl_command_start`, `sql_drop`), empreinte du schéma ; SQLite : triggers `RAISE(ABORT)`, authorizer, `SQLITE_DBCONFIG_DEFENSIVE` | 3.6, 3.7 |
| LEG-INALT-02, TECH-STO-02 (corrections « plus/moins ») | Natures de ticket `ANNULATION` / `RETOUR` + `type_correction` (`ANNULATION_TOTALE`, `RETOUR_PARTIEL`, `RETOUR_ECHANGE`, `CORRECTION_REGLEMENT`, `REEMISSION`), référence `ref {source_id, seq, numero, hash}` vers l'original ; l'avoir est un `RETOUR` réglé par `AVOIR_EMIS` (pas de nature `AVOIR`) ; miroir JET `CONTRE_PASSATION` | 3.4.1 |
| LEG-INALT-04, LEG-SECU-03, TECH-STO-03 (chaînage, empreinte à clé) | Chaîne SHA-512 par source + double signature ML-DSA-87 / ECDSA P-384 (remplace P-256/Ed25519/HMAC de TECH-STO-03) | 4.3, 5 |
| LEG-INALT-05 (accès aux originaux et corrections) | Enregistrements jamais supprimés en ligne avant archive vérifiée ; squelette de chaîne conservé à vie | 3.5, 10.4 |
| LEG-INALT-06, LEG-ARCH-04 (intégrité dans le temps) | ML-DSA-87 (résistance quantique), RFC 3161 + Evidence Records RFC 4998, politiques versionnées, `tilo-verify` autonome | 4.5, 10.2 |
| LEG-SECU-01 (y compris administrateur) | Clés hors base (TPM / HSM), contre-signature serveur, ancrage horodaté, WORM chez deux tiers, détection de rollback (compteur TPM NV, ACK serveur) | 2.3, 5, 7 |
| LEG-SECU-02 (données servant aux justificatifs) | Le justificatif imprimé est généré depuis la charge canonique signée ; QR de vérification | 4.1, 8.5 |
| LEG-SECU-04, TECH-ECOLE-01 (mode école) | Base/fichier physiquement séparé, sources `F-*` **[défaut D-CLO-10]**, clés et AC distinctes, séparation de domaine `FR-TILO-ECOLE`, mentions « FORMATION - NE PAS ENCAISSER » | 9 |
| LEG-CONS-01/02, TECH-CONS-01 (10 ans) | `retain_until` = fin d'exercice + 10 ans + 1 an de marge ; politique de rétention paramétrable **à la hausse seulement** | 10.3 |
| LEG-CONS-03 (ligne à ligne) | Lignes dans la charge canonique et en projection relationnelle | 3.4 |
| LEG-CONS-04, TECH-STO-06, LNE 18 (centralisation, transfert fiable) | Protocole de synchronisation idempotent, contrôle de continuité, ACK signé, contre-signature de lot | 7 |
| LEG-CONS-05 (forme informatique) | Archives électroniques (JSONL/CSV), pas d'impression comme support de conservation | 10.1 |
| LEG-CLOT-01..05, TECH-CLOT-01/02 (clôtures, totaux perpétuels) | Z journalier par poste, clôtures M et exercice cumulatives, totaux perpétuels jamais remis à zéro, verrou de période par intervalle de séquences | 8 |
| LEG-ARCH-01..03, TECH-ARCH-01 (archive annuelle, format ouvert, notice) | ZIP déterministe **STORED** (`FR-TILO-ZIP/1`) JSONL + CSV + Data Package, manifeste doublement signé, sceau externe du ZIP complet (`.sha512`, `.sig`, `.tsr`), RFC 3161, notice FR | 10.1 |
| LEG-ARCH-05 (traçabilité génération et purge) | Événements JET `ARCHIVE_DEMANDEE`, `ARCHIVE` (miroir), `ARCHIVE_DEPOSEE`, `ARCHIVE_VERIFIEE`, `ARCHIVE_ECHEC`, `ARCHIVE_RETENTION`, `PURGE_DEMANDEE`, `PURGE` ; tables `fiscal.archive*` | 3.4.6, 10 |
| LEG-ARCH-06/07, TECH-ARCH-02 (purge après archive externe ; cumuls en ligne) | Purge par `DETACH PARTITION` après double vérification sur deux fournisseurs ; clôtures, totaux, JET, squelette de chaîne jamais purgés | 10.4 |
| LEG-ARCH-08, TECH-ARCH-03 (format de restitution administration) | Trait `Restituteur` versionné ; format natif `FR-TILO-NATIF/1` en attendant les normes | 10.5 |
| LEG-ARCH-09 (archive ≠ sauvegarde) | Sauvegardes pgBackRest séparées, jamais présentées comme archive | 10.7 |
| LEG-VERS-01..03, TECH-VERS-01/02 | `version_logicielle` (semver + hash de build) dans chaque enregistrement ; périmètre fiscal = crates listées § 12 ; paramètres fiscaux versionnés et tracés | 3.5, 12 |
| LEG-TICKET-04, TECH-TICKET-01 (duplicata, impressions) | Type `IMPRESSION` (original, duplicata n, envoi électronique, échec) | 3.4 |
| LEG-EINV-01..03, TECH-EINV-01 | Points d'extension `EReporting` / `FacturationElectronique` ; entité `FACTURE` distincte du ticket ; agrégats issus du moteur unique | 3.4, 12.4 |
| TECH-STO-04 (ancrage externe) | Ancrage quotidien horodaté (Merkle des têtes), contre-signature serveur, archives WORM | 4.4, 7.4 |
| TECH-STO-05 (données élémentaires, entiers) | Centimes `i64`, quantités en millièmes, taux en points de base ; aucun champ dérivé dans le hash | 3.2, 4.1 |
| TECH-JET-01 | JET dans la même chaîne que les ventes (ordre total), catalogue normatif fermé de 79 codes (`code_v = 1`) § 3.4.6, miroirs obligatoires | 3.4.6 |
| TECH-JET-02 (proposée, INA § 11.4) « l'échec d'écriture du JET bloque l'opération » | Même transaction pour l'opération et sa trace ; état `BLOQUE` ; fichier d'incidents | 6.3 |
| TECH-NUM-01 (proposée, INA § 11.4) numérotation fiscale sans séquence de base de données | Allocation dans la transaction sous verrou de la tête de chaîne (`BEGIN IMMEDIATE` / `SELECT … FOR UPDATE`), aucune réutilisation d'une source ayant reculé (ADR 0002) | 3.6, 6.2, 7.2 |
| TECH-MULTI-01 | Une base PostgreSQL par assujetti, AC intermédiaires par assujetti, archives séparées | 2.1, 5.1 |
| CHAMP-04/06/08 (SaaS, logiciel interne, discothèques/billetterie) | Postes virtuels web ; module de sécurisation interchangeable (adaptations billetterie) | 7.6, 12.3 |
| ADR 0001 règle 1 (double signature parallèle) | Politique `POL-FR-2027-1` : ML-DSA-87 **et** ECDSA P-384 obligatoires, clés et certificats distincts | 4.5, 5 |
| ADR 0001 règle 2 (crypto-agilité) | `hash_alg` dans l'en-tête, table `signature` (N par enregistrement), `politique` versionnée | 3.3, 4.5 |
| ADR 0001 règle 3 (clés PQ dans un conteneur) | Serveur : HSM PKCS#11 3.2 ; poste : graine ML-DSA chiffrée AES-256-GCM, KEK scellée TPM, processus signataire isolé | 5.4 |
| ADR 0001 règle 4 (bibliothèques, ACVP) | aws-lc-rs + vérification différentielle RustCrypto ; vecteurs ACVP en CI | 12.5, 13.2 |
| ADR 0001 règle 5 (changement crypto = périmètre fiscal) | Événement JET `CRYPTO_POLITIQUE`, ADR, nouvelle justification évaluée | 4.5 |
| ADR 0002 (proposé) : allocation des numéros et verrous | Registres monotones `fiscal.tete_chaine` / `tete_compteur`, `fiscal.verrouiller_tete`, trigger de contiguïté, interdiction de `SERIAL` / `SEQUENCE` pour les numéros fiscaux, re-signature d'une position après panne, source successeur après recul | 3.6, 5.4.3, 6.5, 7 |

### 1.3 Principales décisions par rapport à l'étude v1

| Sujet | Étude v1 | Cette conception | Raison |
|---|---|---|---|
| Hash | SHA-256 | **SHA-512** | ADR 0001 |
| Signature | ECDSA P-256 seule | **ML-DSA-87 + ECDSA P-384**, deux PKI | ADR 0001 |
| Stockage des signatures | colonnes `sig`/`key_id` | **table `signature` séparée** (N par enregistrement) | crypto-agilité, ajout sans UPDATE (§ 3.3) |
| Chaînes | une par (source, type) : TICKET/JET/CLOTURE/ARCHIVE | **une chaîne par source** (ordre total) + compteurs de documents sans trou par type + lien vers le précédent du même type | ordre prouvable entre JET et ventes ; un seul point d'ancrage (§ 4.3) |
| Preuve | recalcul depuis les lignes relationnelles | **octets canoniques stockés** (`canon`) + projection relationnelle recoupée | autoportance, résistance aux migrations de schéma sur 10 ans (§ 3.1) |
| Rétention | exercice + 6 + 1 ans | **exercice + 10 + 1 ans** | loi n° 2026-534 art. 36 |
| TLS | non précisé | **TLS 1.3, SECP384R1MLKEM1024** (hybride) puis **MLKEM1024** pur | disponibles dans rustls 0.23.49 + aws-lc-rs (§ 7.1) |
| Contre-signature serveur | non | **oui, par lot**, sur la racine Merkle du lot et l'heure de réception | borne la fenêtre de risque de la clé poste (§ 5.4) |
| Mode école | schéma `ecole.*` | **base distincte** (fichier SQLite / base PG) + AC distincte ; appelé « mode formation », sources `F-*` (r2) | isolation physique (TiBillet, Odoo) |
| Allocation des numéros (serveur) | non précisé | r1 : verrou consultatif `pg_advisory_xact_lock` ou `SERIALIZABLE` ; **r2 : verrou de ligne `SELECT … FOR UPDATE` sur la tête de chaîne**, `READ COMMITTED` | verrou explicite vérifié par la base, pas de collision de clé de hachage (ADR 0002 proposé, D-INA-01) |
| Conteneur d'archive | ZIP | r1 : ZIP DEFLATE (crate `zip`) ; **r2 : ZIP STORED + ZIP64, écrivain interne** | reproductibilité sur 10 ans, gain de compression faible (AR § 7.2, D-A01/D-A02) |

---

## 2. Vue d'ensemble et modèle de menaces

### 2.1 Composants

```
                       ┌────────────────────────── Assujetti (1 base PostgreSQL par assujetti) ─────────────────────┐
 ┌──────────────────┐  │  ┌────────────────────────────────────────────────────────────────────────────────────┐  │
 │ Poste de caisse  │  │  │ Serveur de stockage (axum, Rust)                                                   │  │
 │ (Tauri/egui)     │  │  │  ingestion : vérif. chaîne + 2 signatures + invariants → INSERT (1 transaction)    │  │
 │  tilo-fiscal   │──┼──┼▶ contre-signature de lot (ML-DSA-87 + P-384, HSM)                                  │  │
 │  SQLite WAL FULL │◀─┼──┼─ ACK signé {seq, hash, lot}                                                        │  │
 │  segments/mois   │  │  │  clôtures d'établissement, JET serveur (source SRV-*), postes virtuels WEB-*       │  │
 │  caisse-signer   │  │  │  PostgreSQL 18 : schémas fiscal / referentiel / technique, partitions par mois     │  │
 │  (TPM 2.0)       │  │  │  HSM PKCS#11 3.2 (clés serveur, AC intermédiaires en ligne)                        │  │
 └──────────────────┘  │  └───────────────┬───────────────────────────────┬────────────────────────────────────┘  │
  TLS 1.3 mTLS         │                  │ archiveur (job)               │ ancrage quotidien                      │
  SECP384R1MLKEM1024   │                  ▼                               ▼                                        │
                       │   ZIP déterministe + manifeste       TSA qualifiée eIDAS (RFC 3161, SHA-512)              │
 ┌──────────────────┐  │   + 2 signatures + RFC 3161          (+ Evidence Records RFC 4998)                        │
 │ Modules web      │──┼─▶ S3 Object Lock COMPLIANCE ×2 (FR) : Scaleway fr-par + OVHcloud                         │
 │ (back-office,    │  │                                                                                           │
 │  e-commerce)     │  │   Base « caisse_ecole » séparée (mode école), AC École distincte                         │
 └──────────────────┘  └───────────────────────────────────────────────────────────────────────────────────────────┘
        ▲ tilo-verify (CLI autonome, sans réseau ni base) fourni à l'administration avec chaque archive
```

- **Poste** : SQLite local qui est à la fois source de vérité locale tant que non synchronisé **et** file d'envoi (outbox). Le processus `caisse-signer` (compte système dédié) détient les clés ; l'application de caisse ne voit jamais de clé privée.
- **Serveur** : source de vérité fiscale centralisée (LEG-CONS-04). Il **vérifie** et **contre-signe** ; il ne re-signe jamais à la place d'un poste.
- **Web** : n'écrit jamais en base. Appelle l'API fiscale du serveur, qui tient une chaîne `WEB-<site>` signée par une clé de service (HSM) : « poste virtuel ».
- **Isolation multi-assujetti (TECH-MULTI-01)** : **une base PostgreSQL par assujetti** (même en SaaS), une AC intermédiaire par assujetti dans chaque PKI, des préfixes d'archive distincts. Cela simplifie la purge (partitions propres à l'assujetti) et limite l'impact d'une erreur d'autorisation. **[décision D-01]**

### 2.2 Flux principaux

| Flux | Étapes | Garanties |
|---|---|---|
| Vente | panier (non fiscal) → paiement initié (enregistrement `PAIEMENT_INITIE` si TPE) → validation : 1 transaction SQLite (en-tête + canon + 2 signatures + projections) → fsync → impression / affichage / tiroir | rien n'est remis au client avant commit durable ; échec = blocage (§ 6.3) |
| Synchronisation | lot ordonné → vérification serveur → INSERT transactionnel → contre-signature de lot → ACK signé | idempotence, refus des trous et forks (§ 7) |
| Clôture J (Z) | moteur unique de totaux → enregistrement `CLOTURE` signé (intervalle de séquences, racine Merkle, totaux perpétuels) → impression | période verrouillée, non réouvrable (§ 8) |
| Ancrage | serveur : racine Merkle quotidienne des têtes de chaîne et des clôtures → jeton RFC 3161 | date certaine, détection de réécriture totale (§ 4.4) |
| Archive | export période ≤ 1 exercice → ZIP + manifeste signé + RFC 3161 → 2 dépôts WORM → relecture et vérification | figée, datée, vérifiable hors système (§ 10) |

### 2.3 Modèle de menaces (mis à jour)

Acteurs : caissier, responsable (back-office), **administrateur de l'assujetti** (root du poste, DBA d'une installation sur site), opérateur d'hébergement, initié chez l'éditeur, attaquant externe ou maliciel, voleur de poste, **adversaire quantique futur (CRQC)** capable de casser ECDSA/RSA a posteriori.

| # | Menace | Exemple | Contre-mesures | Résiduel |
|---|---|---|---|---|
| M1 | Modification / suppression en base | `UPDATE` par DBA ou éditeur SQLite | chaîne SHA-512 + 2 signatures ; recoupement canon ↔ projection ; contre-signature serveur ; WORM | détecté, non empêché (attendu par la loi) |
| M2 | Réécriture complète d'une chaîne (clé volée) | re-signer toute une période falsifiée | contre-signatures serveur de lots déjà émises, ancrage quotidien RFC 3161, Z imprimés, archives WORM chez deux tiers | fenêtre limitée aux enregistrements **non synchronisés** (§ 5.4.4) |
| M3 | Retour arrière (rollback) du fichier SQLite | restauration d'une copie de la veille | compteur monotone TPM NV, ACK serveur (tête connue), `caisse-signer` refuse tout `seq` inférieur au dernier signé ; pour la position du dernier signé, il n'accepte que le même hash (idempotence) ou la divulgation `SIGNATURE_ORPHELINE` (§ 5.4.3) | rollback hors ligne avant toute sync et sans TPM : détecté à la sync suivante |
| M4 | Fork (deux versions d'un même `seq`) | rejouer une vente différente | `caisse-signer` ne signe qu'un `seq` strictement croissant, sauf re-signature de la position orpheline **avec publication du hash abandonné** (`SIGNATURE_ORPHELINE`, § 5.4.3) ; serveur : unicité (source, seq), refus de tout hash orphelin publié (INV-INALT-13), quarantaine, JET `FORK_DETECTE` | un seul contenu orphelin par position, aussitôt divulgué |
| M5 | Exfiltration de la clé poste | root lit la mémoire du signataire | ECDSA P-384 non extractible (TPM) **et** ML-DSA scellée ; il faut les **deux** clés (politique) ; révocation ; contre-signature | ML-DSA en logiciel tant que les TPM v185 ne sont pas disponibles (§ 5.4) |
| M6 | Rétrogradation / retrait d'une signature | supprimer la signature ML-DSA pour ne garder qu'ECDSA (cassé par CRQC) | la politique déclarée **dans l'en-tête haché** exige les deux ; une politique ne peut pas être plus ancienne que celle en vigueur pour la source | — |
| M7 | Adversaire quantique (forge a posteriori) | forger des enregistrements 2027 en 2038 | ML-DSA-87 sur chaque enregistrement, contre-signature et manifeste ML-DSA, ré-horodatage RFC 4998 | dépend de la robustesse de ML-DSA |
| M8 | Substitution de clé / fausse AC | enrôler un faux poste | PKI par assujetti, racines épinglées dans la politique, journal d'émission des certificats (JET serveur) archivé ; clé ajoutée à une source enrôlée : refusée, sa genèse ne la lie pas (trigger de la migration 0018 et contrôle à chaque lecture, `trousseau.rs`) | initié éditeur avec accès aux deux racines : cérémonie M-de-N (§ 5.2) |
| M9 | Données hors clôture | ticket antidaté après un Z | clôture par **intervalle de séquences** ; refus de tout enregistrement de date métier ≤ dernière date close | — |
| M10 | Mélange formation / réel | test comptabilisé | base, sources, clés, AC, domaine distincts ; le vérificateur rejette une clé école dans une chaîne réelle | — |
| M11 | Horloge falsifiée | antidater | heure locale + monotonie + heure serveur signée par la contre-signature + ancrage TSA | écart borné par la fréquence de sync |
| M12 | Perte du poste avant synchronisation | vol, disque mort | sync continue, alerte de retard, Z imprimé, procédure `PERTE_DONNEES` | perte des ventes non synchronisées (déclarée, tracée) |
| M13 | Chaîne d'approvisionnement | crate malveillante | `cargo-deny`, `cargo-audit`, SBOM CycloneDX, versions figées, builds reproductibles, mises à jour signées ML-DSA-87 | — |
| M14 | Bogue d'implémentation crypto | signature ML-DSA invalide acceptée | vérification différentielle par deux implémentations indépendantes (aws-lc-rs / RustCrypto), ACVP, Wycheproof | — |
| M15 | Opérateur d'hébergement / cloud | suppression d'archive | Object Lock COMPLIANCE, deux fournisseurs, vérification périodique | défaillance simultanée des deux |
| M16 | Compromission de la TSA | jeton antidaté | deux TSA qualifiées **[décision D-07]**, ancrage croisé dans les archives, ré-horodatage | — |

Hors périmètre : déni de service volontaire (pas une exigence fiscale), confidentialité des ventes vis-à-vis de l'assujetti lui-même.

---

## 3. Modèle de données

### 3.1 Principe : un registre unique, des projections immuables

Chaque fait fiscal est un **enregistrement** (`enregistrement`) composé de :
1. un **en-tête de scellement** (source, séquence, type, compteur de document, algorithme de hash, version de canonicalisation, politique, hash précédent, hash) ;
2. la **charge utile canonique** `canon` : les **octets exacts** qui ont été hachés (JSON canonique, § 4.1). Ils sont stockés tels quels ;
3. **N signatures** dans la table `signature`.

Les tables relationnelles (`ticket`, `ticket_ligne`, `reglement`, `cloture`…) sont des **projections** insérées **dans la même transaction**, elles aussi append-only, pour les requêtes, les rapports et l'accès de l'administration.

Pourquoi stocker les octets canoniques plutôt que les recalculer depuis les lignes :
- la preuve ne dépend pas du schéma relationnel, qui évoluera en 10 ans (leçon Odoo : hash sur champs dérivés corrompu par une évolution du calcul) ;
- l'archive et `tilo-verify` travaillent sur un seul format, autoportant ;
- le vérificateur fait un **recoupement bidirectionnel** : `canonicalise(projection) == canon` octet pour octet et `SHA-512(cadre ‖ canon) == hash`. Toute divergence projection/canon est une anomalie d'intégrité (JET `ANOMALIE_INTEGRITE`).
- Coût : environ 1 à 3 Ko par ticket, négligeable devant la signature ML-DSA-87 (4 627 octets).

### 3.2 Types et conventions

| Donnée | Type logique | PostgreSQL | SQLite (STRICT) | Règle |
|---|---|---|---|---|
| Montant | centimes `i64` | `BIGINT` | `INTEGER` | jamais de flottant ; `rust_decimal` seulement en calcul intermédiaire de TVA, arrondi figé (demi supérieur, à la ligne puis ventilation, règle unique dans `tilo-domain`) |
| Quantité | millièmes `i64` | `BIGINT` | `INTEGER` | 1,5 kg = 1500 |
| Taux de TVA | points de base `i32` | `INTEGER` | `INTEGER` | 20,00 % = 2000 ; 5,5 % = 550 |
| Hash | 64 octets | `BYTEA` + `CHECK (octet_length = 64)` | `BLOB` + `CHECK (length = 64)` | SHA-512 tant que `hash_alg = 1` |
| Horodatage | UTC, ms + décalage local | `TIMESTAMPTZ` + `SMALLINT` (minutes) | `INTEGER` (ms Unix) + `INTEGER` | dans le canon : RFC 3339 `YYYY-MM-DDTHH:MM:SS.mmmZ` + `tz_min` |
| Date métier | journée commerciale | `DATE` | `TEXT` `YYYY-MM-DD` | coupure paramétrable (ex. 04:00), § 8.1 |
| Ordre | `(source_id, seq)` | `TEXT, BIGINT` | `TEXT, INTEGER` | **jamais** une date ni un UUID pour l'ordre (leçon TiBillet) |
| Identifiant de clé | SHA-512 du SubjectPublicKeyInfo DER | `BYTEA` (64) | `BLOB` | affichage : 16 premiers caractères hexadécimaux |
| Identifiants techniques | UUIDv7 seulement pour les objets non ordonnés (référentiel) | `UUID` | `BLOB` (16) | jamais pour l'ordre fiscal |

Identifiants de source : `P-<etab>-<poste>` (poste physique), `WEB-<site>` (poste virtuel ; `WEB-<site>-<n>` si le débit impose plusieurs séries), `SRV-<etab>` (serveur pour un établissement), `SRV-A` (serveur, niveau assujetti : archives, ancrages, politiques), `F-<etab>-<poste>` (formation, base séparée ; **[défaut D-CLO-10]** : remplace le préfixe `E-` de la r1, CL I-01). Une **source successeur** (poste remplacé ou réinstallé, source serveur ou web dont la tête a reculé après restauration, § 6.5) reçoit un nouvel identifiant avec un suffixe de génération (`P-E01-P03` → `P-E01-P03B`) **[défaut D-INA-10]** ; un identifiant de source n'est jamais réattribué.

**Écrivains d'une chaîne serveur [D-STO-18].** Une source a une paire de clés propre (`fiscal.cle_source`, `key_id` clé primaire) et les postes ne font confiance qu'à `SRV-<etab>` (accusés, publications du référentiel). Plusieurs binaires serveur (serveur de synchronisation, back-office, serveur MCP, `tilo-catalogue`, `tilo-archivage`) écrivent donc dans la **même** chaîne `SRV-<etab>` ou `SRV-A`, avec ses clés ; ils y inscrivent la même **version de livraison** `<semver>+<empreinte du périmètre fiscal>` (`tilo_version::version_livraison`), si bien qu'un `VERSION_LOGICIEL` n'apparaît qu'au déploiement d'une autre livraison (et non à chaque alternance d'écrivain). Le SHA-512 du binaire qui constate le changement est inscrit dans `build_hash_sha512`. Les postes, seuls écrivains de leur chaîne, gardent `<semver>+<SHA-512 du binaire>`.

**Format affiché des numéros** (INA § 5.3, I-INA-18). Le numéro imprimé est **dérivé** de `(source_id, num_doc)` ; la colonne `numero` des projections est recoupée avec le canon (INV-09) et n'est jamais une valeur autonome. `num_doc` sur 8 chiffres minimum **[défaut D-INA-10]**.

| Objet | Format imprimé | Exemple |
|---|---|---|
| Ticket (toutes natures) | `<etab>-<poste>-<num_doc>` | `E01-P03-00012345` |
| Facture | `<etab>-<poste>-FAC-<num_doc>` | `E01-P03-FAC-00000412` |
| Justificatif provisoire | `<etab>-<poste>-PRO-<num_doc>` | `E01-P03-PRO-00000077` |
| Clôture | `<etab>-<poste>-Z<numero_niveau>` / `M…` / `A…` ; établissement : `<etab>-SRV-Z…` | `E01-P03-Z000187` |
| Session de caisse | `<etab>-<poste>-S<num_doc>` | |
| Impression / duplicata | « DUPLICATA n° `<rang>` » + `<etab>-<poste>-I<num_doc>` | `DUPLICATA n° 2 — E01-P03-I00034567` |
| Événement JET | `<source_id>#J<num_doc>` | `P-E01-P03#J0000815` |
| Formation | préfixe **`F-`** devant tout numéro **[défaut D-CLO-10]** | `F-E01-P03-00000042` |
| Poste virtuel web | `<etab>-W<site>-<num_doc>` | `E01-WBOUTIQUE-00009876` |

### 3.3 Bloc de scellement crypto-agile

**En-tête** (colonnes de `enregistrement`, toutes couvertes par le hash sauf mention) :

| Champ | Type | Rôle |
|---|---|---|
| `source_id` | texte | flux de numérotation |
| `seq` | entier ≥ 1 | séquence stricte, sans trou, **une chaîne par source** (tous types confondus) |
| `type_enr` | texte court | `TICKET`, `JET`, `CLOTURE`… (§ 3.4) |
| `num_doc` | entier ≥ 1 | compteur sans trou **par (source, type_enr)** : n° de ticket, de Z, de facture… |
| `hash_alg` | petit entier | registre : `1` = SHA-512 (seul admis). Valeurs futures réservées |
| `canon_v` | petit entier | version du canonicaliseur (`1` au démarrage) |
| `politique_id` | texte | politique de scellement et de vérification en vigueur à la création (ex. `POL-FR-2027-1`) |
| `prev_hash` | 64 octets | hash de `(source, seq-1)`, ou genèse |
| `prev_type_hash` | 64 octets ou nul | hash du précédent **du même type** dans la source (chaîne secondaire par type, utile si le référentiel exige des chaînes distinctes **[à vérifier NF525/LNE]**) |
| `hash` | 64 octets | § 4.3 |
| `canon` | octets | charge canonique |
| `date_metier`, `horodatage`, `version_logicielle` | extraits du canon | colonnes d'index ; le vérificateur contrôle leur égalité avec le canon |
| `recu_le`, `lot_id` | serveur uniquement, **hors hash** | heure de réception et lot d'ingestion ; prouvés par la contre-signature du lot (§ 7.4) |

**Signatures : table séparée `signature`** (une ligne par signature) :

| Champ | Rôle |
|---|---|
| `source_id, seq` | enregistrement signé |
| `idx` | rang (0, 1, … N-1) |
| `role` | `EMETTEUR` (obligatoire) ; réservés : `SURSIGNATURE` (migration d'algorithme future), `TEMOIN` |
| `alg_id` | registre : `0x0101` ML-DSA-87 pur, contexte vide ; `0x0201` ECDSA P-384 / SHA-384, encodage fixe r‖s (96 octets). Réservés : `0x0301` LMS-SHA256/192 (logiciel uniquement) |
| `key_id` | SHA-512 du SPKI du certificat signataire |
| `valeur` | octets de signature (4 627 pour ML-DSA-87, 96 pour P-384) |

Justification du choix « table séparée » plutôt que des colonnes `sig_pq`, `sig_cl` :
1. **N signatures** sans migration de schéma : abandon d'ECDSA vers 2031, ajout d'un algorithme futur, sur-signature d'anciens enregistrements si ML-DSA faiblit, **sans UPDATE** : on **ajoute** des lignes.
2. Les signatures **ne sont pas dans le hash** : en ajouter ne casse pas la chaîne. Chaque signature couvre le hash, qui couvre `prev_hash` (exigence LNE 8 : la signature inclut des éléments de la transaction précédente et un compteur).
3. **Localité** : 4,7 Ko de données incompressibles par enregistrement restent hors des pages chaudes d'`enregistrement` (meilleures performances des requêtes et des index).
4. Contrepartie : la présence des signatures obligatoires n'est pas garantie par la structure. Elle est imposée par (a) l'API de stockage (un `SealedRecord` ne se construit qu'avec les signatures exigées par la politique), (b) un **trigger de contrainte différé** PostgreSQL qui vérifie leur **présence** au commit, (c) le contrôle d'ingestion et le vérificateur, qui vérifient leur **validité**.

### 3.4 Entités fiscales (types d'enregistrement)

Toutes append-only. Le contenu ci-dessous est celui de la **charge canonique** ; la projection relationnelle reprend les mêmes champs.

#### 3.4.1 `TICKET` (justificatif de vente, distinct de la facture)

Leçon Dolibarr : ne jamais assimiler le ticket à une facture brouillon. Le ticket est une entité propre, créée validée.

| Champ | Type | Contrainte |
|---|---|---|
| `nature` | `VENTE` / `ANNULATION` / `RETOUR` | **signes imposés** (CL I-04) : `VENTE` ≥ 0, `ANNULATION` et `RETOUR` ≤ 0 ; jamais de ticket mixte ; `ANNULATION` = inverse **exact** d'un ticket (même journée ou non) ; `RETOUR` = correction partielle (quantités négatives, PU positifs). L'« avoir » n'est pas une nature : c'est un `RETOUR` réglé par `AVOIR_EMIS` (CL I-18, I-INA-17). Un **échange** = deux tickets liés (`RETOUR` puis `VENTE`) |
| `type_correction` | `ANNULATION_TOTALE` / `RETOUR_PARTIEL` / `RETOUR_ECHANGE` / `CORRECTION_REGLEMENT` / `REEMISSION` | obligatoire si `nature ≠ VENTE` ; `REEMISSION` possible sur une `VENTE` (INA § 4.2, I-INA-06) |
| `forme` | `TICKET` / `NOTE` | note de prestation ≥ 25 € TTC (LEG-TICKET-02) |
| `ref` | `{source_id, seq, numero, hash}` ou absent | obligatoire si `ANNULATION`/`RETOUR` ou `REEMISSION` ; le `hash` fige le contenu de l'original (I-INA-06) ; l'original doit exister, être antérieur, de nature `VENTE` (ou viser une annulation pour une `REEMISSION`), réel ; pas de correction de correction (INV-INALT-05/06) |
| `lien` | `{source_id, seq, numero, hash}` | échange : la `VENTE` cite le `RETOUR` scellé juste avant dans la même transaction |
| `motif_code`, `motif` | énumération fermée versionnée + texte (≤ 200 car., NFC) | `motif_code` obligatoire si correction ; texte obligatoire si `AUTRE` |
| `responsable` | `{id, nom_affiche}` | obligatoire pour une correction hors journée de l'original, sur période close, de moyen de paiement ou au-delà du seuil **[défaut D-INA-06]** |
| `origine_periode_close` | booléen | vrai si l'original appartient à une période close (rubrique du Z) |
| `etablissement` | `{siren, siret, nom, adresse}` recopiés | autoportance (LNE 3) |
| `poste` | `{source_id, libelle}` | |
| `operateur` | `{id, nom_affiche}` | **[décision D-09]** minimisation RGPD |
| `session` | `{source_id, seq}` de l'ouverture de session | |
| `horodatage`, `tz_min`, `date_metier` | | horodatage à la ms |
| `lignes[]` | `num, article_ref, libelle, quantite_milli, pu_ttc, pu_ht, remise_ttc, taux_tva_bp, total_ht, total_tva, total_ttc, unite, categorie`, `ref_num?`, `prix_reference?`, `regime` | libellé **obligatoire** et recopié ; prix et taux recopiés du référentiel **au moment de la vente** (d'une correction : **du canon de l'original**) ; `article_version` référencée ; `ref_num` = n° de ligne de l'original (obligatoire si correction) ; `prix_reference` = PU du référentiel si le prix a été modifié à la volée (JET `PRIX_MODIFIE`) ; `regime` présent dès `canon_v = 1`, seule valeur admise `CA` tant que les lignes hors chiffre d'affaires ne sont pas validées **[défaut D-CLO-04]** |
| `remises_globales[]` | `libelle, montant_ttc, ventilation par taux` | |
| `tva[]` | `taux_tva_bp, base_ht, tva, ttc` | une entrée par taux |
| `totaux` | `ht, tva, ttc` | `ttc = Σ lignes − remises` ; `Σ tva[] = totaux` |
| `reglements[]` | `moyen, montant, rendu, ref_externe (n° autorisation TPE, n° chèque), tentative_ref` | `Σ montant − rendu = ttc` ; montants négatifs pour un remboursement ; moyens `AVOIR_EMIS` (bon d'avoir remis sur un `RETOUR`, négatif) et `AVOIR_UTILISE` (bon utilisé sur une `VENTE`, identifié par le n° du ticket de retour) (CL I-04) |
| `client_ref` | pseudonyme ou absent | pas de données personnelles en clair |
| `mode` | `REEL` | constante dans la base réelle ; la valeur `FORMATION` (r1 : `ECOLE`, renommée, CL I-01) n'existe que dans la base formation |
| `version_logicielle` | `semver+build_hash` | |
| `hors_ligne` | booléen | poste hors ligne au moment de la vente (LNE 9) |

Montants signés : une annulation porte des montants négatifs (CHECK de signe en base, § 3.6). Typologie complète des documents correctifs, règles de recopie, de cumul et de droits : INA § 4.2-4.4. Les **totaux sont stockés** (données élémentaires, LNE 3) **et** recalculés par le vérificateur (moteur unique) : stocker n'est pas « hacher un champ dérivé », car le hash porte sur la valeur stockée, figée à l'émission.

#### 3.4.2 `JUSTIFICATIF_PROVISOIRE`

Addition ou pré-note remise avant paiement (restauration). LEG-DATA-03 : enregistré dès qu'il est émis. Contient les lignes et totaux, sans règlement. Le ticket final référence le(s) provisoire(s) ; une modification de la commande après remise produit un nouveau provisoire qui référence le précédent. Projection `justificatif_provisoire` (PostgreSQL et SQLite, mêmes conventions que `ticket`, I-INA-06).

#### 3.4.3 `FACTURE`

Entité distincte, à numérotation propre (série chronologique continue, compteur `num_doc` du type `FACTURE`). Elle référence un ou plusieurs tickets (`tickets[]`) **sans les modifier**. Données client B2B (SIREN, adresse), mentions légales de facture. Point d'extension facturation électronique (§ 12.4) : l'état de transmission à la plateforme agréée est tracé par des enregistrements `EINV_TRANSMISSION`, jamais par mise à jour.

#### 3.4.4 `PAIEMENT_TENTATIVE` (enregistrement des échecs)

`phase` ∈ `INITIEE` (avant envoi au TPE), `REFUSEE`, `ANNULEE`, `ABANDONNEE`, `INCONNUE` (après panne, à réconcilier) ; `moyen`, `montant`, `terminal_ref`, `code_reponse`. Une tentative acceptée est référencée par le règlement du ticket. Toute tentative `INITIEE` sans issue au redémarrage déclenche une réconciliation obligatoire (§ 6.4).

#### 3.4.5 `IMPRESSION` (journal des impressions et duplicatas)

`document_ref` (source, seq, **hash**), `nature` ∈ `ORIGINAL` / `DUPLICATA` / `ENVOI_ELECTRONIQUE` / `ECHEC_IMPRESSION` / `ECHEC_ENVOI`, `rang_duplicata`, `canal` (imprimante, courriel, QR), `motif` (liste fermée + texte, obligatoire pour un duplicata), `operateur`, `responsable` (à partir du 2ᵉ duplicata d'un même document par une même source **[défaut D-INA-06]**). La mention « DUPLICATA n° k » est imprimée (LEG-TICKET-04).

Précisions (INA § 8, I-INA-08) :
- **Original** = première remise **réussie** d'un document (impression, envoi électronique, affichage du QR) ; une première remise après un échec d'impression reste un original. **Duplicata** = toute remise suivante d'un document déjà remis, quel que soit le canal.
- `rang_duplicata` est contigu par **(document, source émettrice)**, calculé sous le verrou de la source émettrice ; un duplicata peut être émis par une autre source que l'originale (back-office), qui tient son propre rang ; une nouvelle tentative après échec physique est un nouveau rang **[défaut D-INA-07]**.
- Un `DUPLICATA` est suivi, dans la même transaction, de son **miroir JET** `DUPLICATA` ; un `ECHEC_IMPRESSION` / `ECHEC_ENVOI`, du miroir `ECHEC_IMPRESSION` (§ 3.4.6). Le rendu se fait **après** le commit, exclusivement depuis le canon scellé du document.

#### 3.4.6 `JET` (journal des événements techniques)

Même chaîne que les ventes : l'ordre entre un changement de paramètre et une vente est prouvé. Le JET est l'ensemble des enregistrements `JET` de toutes les sources, classe `TRACE` (jamais purgé). **Aucune** table ni vue nommée `audit_events` n'est créée (le nom suggérerait un journal non scellé) **[défaut D-INA-14]** ; la consultation passe par la vue `fiscal.v_jet` (§ 3.6). Le JET n'est **pas** la journalisation technique `tracing` (non chaînée, non signée, sans valeur probante) : un événement du catalogue passe toujours par `Journal::record` (§ 12.2).

**Canon `JetCanonV1`** (I-INA-07 ; détail : INA § 6.2) : `t = "JET"`, `v = 1`, `code` (catalogue fermé), `code_v` (version du catalogue, `1` au démarrage : un code ajouté incrémente `code_v` sans changer `canon_v`), `gravite` (`INFO` / `ALERTE` / `CRITIQUE`, conforme à la règle du catalogue, INV-INALT-08), `horodatage`, `tz_min`, `date_metier`, `source {source_id, libelle}`, `operateur?`, `responsable?`, `session? {source_id, seq}`, `refs [{source_id, seq, hash, role}]` (`role` : `MIROIR_DE`, `ORIGINE`, `CORRECTION`, `DOCUMENT`, `CAUSE`…), `details` (schéma fermé propre au code, aucun secret ni donnée client nominative), `version_logicielle`, `mode` (`REEL`, ou `FORMATION` dans la base formation).

**Règles d'émission** (INA § 6.3) :
1. Un événement lié à une opération est scellé **dans la transaction de cette opération** ; si le JET ne peut pas être écrit, l'opération échoue (§ 6.3).
2. **Miroirs obligatoires** (D-INA-02, proposition **oui**, appliquée **[défaut D-INA-02]**) : lorsqu'une action sensible est déjà représentée par un enregistrement métier, un JET miroir est scellé **juste après lui**, dans la même transaction, avec `refs[{role: MIROIR_DE}]` ; contrôlé par le trigger différé `t_miroir` (§ 3.6) et par INV-INALT-04. Ainsi la purge des enregistrements de classe `TRANSACTION` ne fait disparaître aucune trace.

| Enregistrement métier | Miroir JET | Classe de l'original |
|---|---|---|
| `SESSION_OUVERTURE` / `SESSION_FERMETURE` | `SESSION_OUVERTE` / `SESSION_FERMEE` | TRANSACTION |
| `MOUVEMENT_ESPECES` | `MOUVEMENT_ESPECES` | TRANSACTION |
| `TICKET` `ANNULATION` / `RETOUR` ; `FACTURE` d'avoir | `CONTRE_PASSATION` | TRANSACTION |
| `IMPRESSION` `DUPLICATA` | `DUPLICATA` | TRANSACTION |
| `IMPRESSION` `ECHEC_IMPRESSION` / `ECHEC_ENVOI` | `ECHEC_IMPRESSION` | TRANSACTION |
| `CLOTURE` (une ou plusieurs, cascade) | `CLOTURE_EFFECTUEE` (un seul, après la cascade) | TRACE |
| `ARCHIVE` / `EXPORT` / `POLITIQUE` | `ARCHIVE` / `EXPORT` / `CRYPTO_POLITIQUE` | TRACE |

3. Les miroirs n'entrent dans **aucun** total (l'action est comptée une fois, via l'enregistrement métier).
4. Ordre au démarrage d'un processus fiscal : `SIGNATURE_ORPHELINE` s'il y a lieu (il occupe la position orpheline, § 5.4.3), puis `DEMARRAGE`, `VERSION_LOGICIEL` si la version a changé, `VERIFICATION_INTEGRITE`, recopie du fichier d'incidents (`ECHEC_ECRITURE_JOURNAL`).
5. Les événements serveur concernant un poste (trou, fork, rollback, retour excédentaire, blocage) sont scellés dans `SRV-<etab>` avec `refs` vers la source concernée, jamais dans la chaîne du poste. Le JET de formation est dans la base formation, sauf `ENTREE_ECOLE` / `SORTIE_ECOLE` (chaîne réelle).

**Catalogue normatif fusionné (`code_v = 1`, 79 codes)**. La r1 donnait un « extrait » de 41 codes ; il est **remplacé** par le catalogue normatif d'INA § 6.4 (I-INA-07), qui intègre les codes de clôture de CL § 13 (I-05) et les codes d'archivage d'AR § 11.3 (`ARCHIVE_DEMANDEE`, `ARCHIVE_RETENTION`, `ARCHIVE_MIGREE`, `CLE_RESTITUTION_REMISE`, et `PURGE_DEMANDEE` utilisé au § 10.4 mais absent de la liste r1). Les **détails obligatoires** de chaque code (schéma de `details`) font foi dans INA § 6.4 et dans `schemas/jet-codes-v1.json` de chaque archive ; la liste ci-dessous fait foi pour le **schéma de stockage** (contrôle `ck_code`, colonnes, chaînes autorisées). Toute divergence entre les deux est une anomalie de documentation à corriger dans les deux fichiers. Légende — Chaînes : `P` poste, `W` poste virtuel web, `S` = `SRV-<etab>`, `A` = `SRV-A` ; Grav. : `I` INFO, `A` ALERTE, `C` CRITIQUE ; Origine : MS (r1), CL, AR, INA (nouveau).

**Cycle de vie du logiciel et du poste**

| Code | Déclencheur | Grav. | Chaînes | Origine |
|---|---|---|---|---|
| `DEMARRAGE` | premier enregistrement après lancement du processus fiscal | I/A (arrêt anormal) | P, S, A | MS |
| `ARRET` | arrêt propre | I | P, S | MS |
| `VERSION_LOGICIEL` | premier démarrage d'une version différente de celle du dernier enregistrement de la source (y compris remplacement manuel du binaire) ; chaînes serveur : nouvelle livraison (D-STO-18) | I/A (majeure) | P, S, W, A | MS (précisé) |
| `MISE_A_JOUR` | processus de mise à jour | I/C (`ECHEC`) | P, S | MS (précisé) |
| `MIGRATION_SCHEMA` | migration de schéma (SQLite ou PostgreSQL) | A | P, S | INA |
| `INTERVENTION_TECHNIQUE` | début et fin d'une intervention (maintenance, dépannage, accès distant) | A | P, S | INA |
| `PERIPHERIQUE_ERREUR` | erreur d'un périphérique ou du signataire | A/C (bloquant) | P, S | MS |
| `ERREUR_CRITIQUE` | erreur non récupérable de la couche fiscale (panique interceptée, état incohérent, erreur interne du moteur) | C | P, S, W, A | INA |

**Authentification et habilitations**

| Code | Déclencheur | Grav. | Chaînes | Origine |
|---|---|---|---|---|
| `CONNEXION` | ouverture d'une session utilisateur (poste ou back-office) | I | P, S | MS |
| `DECONNEXION` | fin de session utilisateur | I | P, S | MS |
| `ECHEC_CONNEXION` | échec d'authentification | I/A (≥ seuil) | P, S | MS |
| `COMPTE_VERROUILLE` | verrouillage après N échecs ou décision d'un responsable ; déverrouillage | A | P, S | INA |
| `SECRET_UTILISATEUR_MODIFIE` | changement de PIN, mot de passe ou badge | I | S | INA |

**Sessions de caisse, fond, espèces, tiroir**

| Code | Déclencheur | Grav. | Chaînes | Origine |
|---|---|---|---|---|
| `SESSION_OUVERTE` | miroir de `SESSION_OUVERTURE` | I/A (écart de fond) | P | INA (miroir) |
| `SESSION_FERMEE` | miroir de `SESSION_FERMETURE` | I/A (écart > seuil ou fermeture forcée) | P | INA (miroir) |
| `MOUVEMENT_ESPECES` | miroir de `MOUVEMENT_ESPECES` (apport, prélèvement, dépense, transfert, correction) | I/A (> seuil) | P | INA (miroir) |
| `TIROIR_SANS_VENTE` | ouverture du tiroir hors encaissement | I/A (> N par jour [D-INA-06]) | P | MS |

**Vente, panier, prix, remises, contre-passations**

| Code | Déclencheur | Grav. | Chaînes | Origine |
|---|---|---|---|---|
| `LIGNE_SUPPRIMEE` | suppression ou diminution de lignes d'un panier ou d'une commande non validée (INA § 4.1) | I | P, W | MS (précisé) |
| `VENTE_ABANDONNEE` | abandon d'un panier ou d'une commande non validée | I | P, W | MS |
| `PRIX_MODIFIE` | prix unitaire saisi différent du référentiel (même transaction que le ticket) | I/A (écart > seuil) | P, W | INA |
| `REMISE_SEUIL` | remise (ligne ou globale) au-delà du seuil paramétré (même transaction que le ticket) | A | P, W | INA |
| `CONTRE_PASSATION` | miroir d'une `ANNULATION`, d'un `RETOUR` ou d'une facture d'avoir | I/A (> seuil ou période close) | P, W, S | INA (miroir) |
| `RETOUR_EXCEDENTAIRE` | cumul inter-sources des corrections > quantité vendue (INA § 4.4) | A | S | INA |
| `RECONCILIATION_PAIEMENT` | issue donnée à une `PAIEMENT_TENTATIVE` `INITIEE` restée sans issue (§ 6.4) | A | P, W | INA |

**Impressions et justificatifs**

| Code | Déclencheur | Grav. | Chaînes | Origine |
|---|---|---|---|---|
| `DUPLICATA` | miroir d'une `IMPRESSION` `DUPLICATA` (§ 3.4.5) | I | P, W, S | INA (miroir) |
| `ECHEC_IMPRESSION` | miroir d'une `IMPRESSION` `ECHEC_IMPRESSION` / `ECHEC_ENVOI` | A | P, W | INA (miroir) |
| `RAPPORT_X` | impression ou affichage d'un rapport X | I | P, S | CL |

**Paramètres, référentiel, horloge**

| Code | Déclencheur | Grav. | Chaînes | Origine |
|---|---|---|---|---|
| `PARAM_MODIFIE` | nouvelle version d'une donnée de référence non fiscale (§ 3.5) | I | S, A, P (`POSTE_LOCAL`) | MS (précisé) |
| `PARAM_FISCAL_MODIFIE` | nouvelle version d'une donnée de référence fiscale (TVA, arrondi, coupure, exercice, mentions, droits fiscaux, seuils de ce document) | A | S, A | MS (précisé) |
| `REFERENTIEL_APPLIQUE` | application d'un jeu de référentiel sur un poste ou un poste virtuel | I | P, W | MS |
| `EXERCICE_DEFINI` | définition ou modification d'un exercice | I | A | CL |
| `HORLOGE_ANOMALIE` | écart d'horloge poste/serveur > 5 min, recul détecté, NTP indisponible | A | P, S | MS |
| `HEURE_CORRIGEE` | correction de l'heure confirmée par un responsable | A | P, S | MS |

**Mode formation**

| Code | Déclencheur | Grav. | Chaînes | Origine |
|---|---|---|---|---|
| `ENTREE_ECOLE` | entrée en mode formation | I | P (réelle) | MS, CL |
| `SORTIE_ECOLE` | sortie du mode formation | I | P (réelle) | MS, CL |

**Réseau, synchronisation, cohérence des chaînes**

| Code | Déclencheur | Grav. | Chaînes | Origine |
|---|---|---|---|---|
| `HORS_LIGNE` | perte de connexion au serveur au-delà de 60 s | I | P | MS |
| `EN_LIGNE` | retour de la connexion | I/A (> seuil D-05) | P | MS |
| `SYNC_OK` | synchronisation réussie (agrégée : 1 par heure et par source + 1 à chaque Z **[défaut D-INA-09]**) | I | P | MS |
| `SYNC_ECHEC` | échec de synchronisation | A | P | MS |
| `TROU_DETECTE` | lot avec `de_seq > dernier_seq + 1` | A | S | MS |
| `FORK_DETECTE` | deux contenus pour un même `seq` | C | S | MS |
| `ROLLBACK_DETECTE` | tête en recul (poste restauré, serveur restauré, signataire en avance) | C | P, S | MS |
| `PERTE_DONNEES` | constat de perte d'enregistrements (§ 7.5, § 6.5) | C | S | MS |
| `SOURCE_BLOQUEE` | blocage d'une source (fork, révocation, rollback, recul après restauration, anomalie) | C | S, A | INA |
| `SOURCE_DEBLOQUEE` | levée du blocage après résolution | A | S, A | INA |
| `SOURCE_REMPLACEE` | création d'une source successeur | A | S | MS § 5.5 (absent de la liste r1) |

**Intégrité**

| Code | Déclencheur | Grav. | Chaînes | Origine |
|---|---|---|---|---|
| `VERIFICATION_INTEGRITE` | contrôle effectué (démarrage, périodique, avant Z, avant archive, à la demande) | I/C | P, S | INA |
| `ANOMALIE_INTEGRITE` | toute anomalie : hash, signature, rupture de chaîne, contiguïté, projection ≠ canon, invariant, schéma, configuration, certificat | C | P, S, A | MS (précisé) |
| `ECHEC_ECRITURE_JOURNAL` | échec d'écriture d'un enregistrement fiscal (§ 6.3) ; écrit dès que possible | C | P, S, W | MS |
| `DISQUE_SATURE` | seuils d'espace disque | A/C | P, S | MS |
| `SIGNATURE_ORPHELINE` | divulgation d'une signature émise mais non validée (§ 5.4.3) | A | P, S | INA |
| `ACCES_BASE_ANORMAL` | écriture, DDL ou tentative refusée sur un objet fiscal par un rôle autre que `caisse_app` hors migration (pgaudit, § 3.6) ; fichier SQLite ouvert ou modifié hors application (détecté) | C | S, P | INA |

**Clôtures**

| Code | Déclencheur | Grav. | Chaînes | Origine |
|---|---|---|---|---|
| `CLOTURE_EFFECTUEE` | miroir des clôtures scellées dans la transaction | I | P, W, S, A | CL |
| `CLOTURE_DIFFEREE` | prérequis non rempli | A | P, W, S | CL |
| `CLOTURE_ECHEC` | échec de clôture | C | P, W, S | CL |
| `CLOTURE_RAPPEL` | rappel de clôture manuelle | I | P | CL |
| `CLOTURE_ETAB_INCOMPLETE` | clôture d'établissement avec sources manquantes | A | S | CL |
| `CLOTURE_RATTRAPAGE` | Z tardif inclus en rattrapage | A | S | CL |
| `CLOTURE_GROUPEE_DEMANDEE` | clôture groupée demandée | I | S | CL |
| `COMPTEURS_REPORT` | report des perpétuels (remplacement, changement de système) | A | P, S | CL |

**Archivage, export, purge**

| Code | Déclencheur | Grav. | Chaînes | Origine |
|---|---|---|---|---|
| `ARCHIVE_DEMANDEE` | demande d'archive | I | A | AR |
| `ARCHIVE` | miroir de l'enregistrement `ARCHIVE` | I | A | MS, AR |
| `ARCHIVE_DEPOSEE` | dépôt réussi | I | A | MS, AR |
| `ARCHIVE_VERIFIEE` | vérification d'un dépôt | I/C | A | MS, AR |
| `ARCHIVE_ECHEC` | échec à une étape | C | A | MS, AR |
| `ARCHIVE_RETENTION` | prolongation, *legal hold* | A | A | AR |
| `ARCHIVE_MIGREE` | migration de format par ajout | A | A | AR |
| `REHORODATAGE` | renouvellement ERS RFC 4998 | I | A | MS, AR |
| `EXPORT` | miroir de l'enregistrement `EXPORT` | I | P, S, A | MS, AR (précisé : miroir) |
| `PURGE_DEMANDEE` | demande de purge validée | A | A | AR (absent de la liste r1) |
| `PURGE` | purge exécutée (serveur) ou suppression d'un segment de poste | A | A, P | MS, AR |
| `CLE_RESTITUTION_REMISE` | remise d'une clé de restitution (archive chiffrée) | A | A | AR |
| `ANCRAGE_ECHEC` | échec de l'ancrage quotidien (TSA indisponible) | A | A | INA |

**Clés, cryptographie, restauration**

| Code | Déclencheur | Grav. | Chaînes | Origine |
|---|---|---|---|---|
| `CLE_ENROLEMENT` | enrôlement d'une source | I | P, S | MS |
| `CLE_ROTATION` | rotation des clés (4 signatures) | A | P, S, W, A | MS |
| `CLE_REVOQUEE` | révocation | C | S, A | MS |
| `CERTIFICAT_ECHEANCE` | certificat de scellement expirant dans moins de 30 jours | A | P, S, A | INA |
| `CRYPTO_POLITIQUE` | miroir de `POLITIQUE` ; tout changement cryptographique (ADR 0001 règle 5) | A | A | MS |
| `RESTAURATION` | restauration de sauvegarde (serveur) ou d'un segment en lecture seule (poste) | C/I (lecture seule) | A, P | MS (précisé) |

Les codes `ENTREE_ECOLE` / `SORTIE_ECOLE` et les étiquettes `FR-TILO-ECOLE/…` conservent le mot « école » (CL I-01) ; les libellés affichés sont « Entrée / sortie du mode formation ».

#### 3.4.7 Sessions de caisse

| Type | Contenu |
|---|---|
| `SESSION_OUVERTURE` | poste, opérateur, fond de caisse compté par dénomination, état NTP, version du référentiel chargé |
| `MOUVEMENT_ESPECES` | `nature` ∈ `APPORT` / `PRELEVEMENT` / `DEPENSE` / `TRANSFERT`, montant, motif, opérateur, justificatif |
| `COMPTAGE` | comptage intermédiaire ou final, par moyen de paiement et par dénomination |
| `SESSION_FERMETURE` | référence à l'ouverture, attendu (calculé par le moteur unique) vs compté par moyen, écarts, motif, `comptage_effectue` (faux si fermeture forcée par le Z) |

Chaque `SESSION_OUVERTURE`, `SESSION_FERMETURE` (y compris forcée par le Z, motif `Z`) et `MOUVEMENT_ESPECES` est suivi de son miroir JET (`SESSION_OUVERTE`, `SESSION_FERMEE`, `MOUVEMENT_ESPECES`) dans la même transaction (§ 3.4.6). Une erreur sur un mouvement d'espèces se corrige par un `MOUVEMENT_ESPECES` inverse qui la référence ; une session close n'est jamais corrigée (mention au comptage suivant).

#### 3.4.8 `CLOTURE` (Z journalier, mensuel, exercice)

Détail § 8.3 ; canon complet `ClotureCanonV1` : CL § 8.2 (I-06). Champs :

| Groupe | Champs | Niveaux |
|---|---|---|
| Identification | `t = "CLOTURE"`, `v`, `mode` (`REEL` / `FORMATION`), `regime` (`FR-286-3BIS`), `niveau` (`J`/`M`/`A`, = colonne `periode`), `perimetre` (`SOURCE` / `ETABLISSEMENT` / `ASSUJETTI`), `cible`, `etablissement` (recopié), **`numero_niveau`** (n° par niveau, affiché « Z n° 412 » ; `num_doc` de l'en-tête reste le compteur CLOTURE tous niveaux) | tous |
| Période | `date_debut`, `date_fin`, `exercice {id, debut, fin}`, `parametres {fuseau, heure_coupure, version_param}` (J), **`declenchement`** (`MANUEL`, `AUTO_HEURE_FIXE`, `SECOURS`, `CASCADE`, `SERVEUR`, `GROUPEE`), `operateur?`, `horodatage`, `tz_min` | tous |
| Calcul | **`moteur_v`** (version du moteur de totaux ; le vérificateur recalcule avec cette version) | tous |
| Couverture | Z de source : `couverture {seq_debut, seq_fin, prev_hash_debut, hash_fin, nb_enregistrements, plages:[{type_enr, de, a}], merkle_racine}` (tous les types d'enregistrement de l'intervalle) ; M, A et clôtures serveur : **`inclusions`** `[{source_id, seq, niveau, numero_niveau, date_debut, date_fin, hash, rattrapage?}]` + `merkle_racine` ; J-etab : `sources_attendues`, **`sources_manquantes`** `[{source_id, motif}]`, **`rattrapage`** `[{date_origine, nb_z, ttc}]` | selon niveau |
| Agrégats | `sessions`, `compteurs` (tickets par nature, notes, factures, provisoires, duplicatas, envois, échecs d'impression, tiroir sans vente, lignes supprimées, ventes abandonnées, tentatives refusées / annulées, tickets hors ligne, corrections de périodes antérieures, commandes ouvertes reportées ; compléments INA I-INA-22 : `corrections_par_type`, `prix_modifies`, `remises_seuil`, `retours_excedentaires`), `ca {ht, tva, ttc}`, `tva[]` (un élément par taux rencontré, taux 0 compris), `natures[]`, `remises`, `hors_ca[]` (si D-CLO-04), `reglements[] {moyen, nb, encaisse, rendu, net}`, **`especes`** `{fond_ouverture, encaisse_net, apports, prelevements, depenses, transferts, attendu, compte?, ecart?}` | tous |
| Grands totaux | `gt_periode {ht, tva, ttc}`, **`cumuls_a_date`** `{mois, exercice}`, **`perpetuel`** `{ttc, ht, tva, abs_ttc, ventes_ttc, annulations_ttc, retours_ttc, nb_tickets, mise_en_service}` (jamais remis à zéro), `report` (première clôture seulement : `SOURCE_PRECEDENTE` ou `SYSTEME_PRECEDENT`, informatif, hors cumul) | tous |
| Chaînage | `precedente {seq, numero_niveau, hash}` (même niveau, même périmètre), `referentiel_hash` (J), `version_logicielle` | tous |

#### 3.4.9 Types serveur

| Type | Source | Contenu |
|---|---|---|
| `LOT_INGESTION` | `SRV-<etab>` | contre-signature d'un lot : source, `[seq_debut, seq_fin]`, hash de fin, racine Merkle des hashes du lot, `recu_le` par enregistrement (ou min/max), résultat des vérifications |
| `ANCRAGE` | `SRV-A` | racine Merkle quotidienne des têtes de chaîne et des clôtures, jeton RFC 3161 (DER) |
| `ARCHIVE` | `SRV-A` | canon (AR § 9.5) : `nom`, `nature` (`A`, `Mnn`, `Cnn`, `Daaaammjj`), `exercice`, `periode_metier`, **`couverture`** (par source : `seq_debut`, `seq_fin`, `hash_sortie`), **`zip_sha512`**, **`zip_taille`**, `manifeste_sha512`, **`merkle_racine_archive`**, signatures du sceau (`alg_id`, `key_id`, SHA-512 de la valeur), jetons TSA (SHA-512 des DER), `retain_until`, destinations prévues, **`chiffrement`**, `version_archiveur`, **`archive_precedente`** ; suivi de son miroir JET `ARCHIVE` |
| `EXPORT` | source émettrice | journal des exports : demandeur, finalité (contrôle, comptable, restitution), format et version, période, SHA-512 du fichier produit ; **même enveloppe de scellement** que l'archive (sceau externe, AR § 9) ; suivi de son miroir JET `EXPORT` |
| `EREPORTING_LOT` / `EINV_TRANSMISSION` | `SRV-A` | agrégats transmis, plateforme, accusé (§ 12.4) |
| `POLITIQUE` | `SRV-A` | publication d'une politique de vérification signée (§ 4.5) |

### 3.5 Données de référence mutables, versionnées

Catalogue, taux de TVA, moyens de paiement, utilisateurs et rôles, établissements, postes, paramètres. Elles ne sont **pas** des enregistrements fiscaux, mais elles **influencent** les ventes. Règles :

1. **Jamais d'UPDATE en place** : chaque modification insère une **nouvelle version** `(id, version, valide_depuis, contenu, hash_contenu, auteur)`. La « version courante » est une vue (`DISTINCT ON (id) ORDER BY version DESC`).
2. Chaque nouvelle version produit, **dans la même transaction**, un événement JET `PARAM_MODIFIE` (ou `PARAM_FISCAL_MODIFIE` pour taux de TVA, règles d'arrondi, heure de coupure, dates d'exercice, mentions obligatoires) dans la chaîne `SRV-<etab>`, contenant `{table, id, version, hash_contenu SHA-512, résumé de diff, auteur}`.
3. Le poste reçoit un **jeu de référentiel** (ensemble de versions, identifié par son hash) et inscrit au JET `REFERENTIEL_APPLIQUE {hash_jeu}` avant de l'utiliser.
4. Les tickets **recopient** libellé, prix, taux (autoportance) et citent `article_version` : un changement de prix ultérieur ne modifie rien rétroactivement (leçon Pastèque : marges calculées sur données actuelles).
5. Les paramètres fiscaux (TECH-VERS-02) exigent un rôle dédié, une double validation **[décision D-10]**, et sont figés pendant une journée ouverte (effet au prochain jour métier).
6. Suppression logique uniquement (version `actif = false`).
7. **Contiguïté des versions** (I-INA-09) : `version` = précédente + 1, allouée sous `SELECT … FOR UPDATE` de la dernière version de l'objet ; trigger de contiguïté et trigger de contrainte différé `referentiel.exiger_jet()` (une version sans JET `PARAM_*` de même `hash_contenu` est refusée, § 3.6 ; INV-INALT-11).
8. **Tables de versions** : `article_version`, `taux_tva_version`, `moyen_paiement_version`, `utilisateur_version`, `role_version`, `etablissement_version`, `poste_version`, `parametre_version` (r1), plus **`regle_prix_version`** (promotions, listes de prix) et **`attribution_role_version`** (utilisateur ↔ rôle ↔ établissement) (INA § 2.3), et **`exercice_version`** (CL § 14.1, I-07 ; JET `PARAM_FISCAL_MODIFIE` + `EXERCICE_DEFINI`). Domaines du JET et effets (immédiat / jour métier suivant) : INA § 2.3.
9. **Secrets d'authentification** (PIN, empreinte de mot de passe, badge) : **jamais** dans le référentiel ni dans un enregistrement scellé ; table technique mutable `technique.credential` ; chaque changement produit un JET `SECRET_UTILISATEUR_MODIFIE` **sans la valeur**. Dérivation : Argon2id (RFC 9106) **[défaut D-INA-08]**, par addendum à l'ADR 0001 (fonction hors du champ de l'ADR 0001, qui traite l'intégrité et l'authenticité).
10. Sur le poste, le jeu de référentiel reçu est inséré en ajout seul dans `ref_version` / `ref_jeu` (§ 3.7) avant `REFERENTIEL_APPLIQUE`.

### 3.6 DDL PostgreSQL (serveur, une base par assujetti)

Version cible : PostgreSQL 18 (PG 19 publié le 19/11/2026 selon Wikipédia **[à vérifier]** ; pgaudit 19 non trouvé **[à vérifier]**).

DDL consolidée en r2 : elle intègre, **directement dans le DDL initial** (aucune migration : rien n'est encore en production), les compléments de CL § 14.1 (I-07), d'AR § 22 (tables `archive*`) et d'INA § 3.9 (I-INA-01 à 10). Les tables de catégorie A (fiscales), B (référentiel versionné) et C (techniques mutables) sont celles d'INA § 2.1-2.4 ; une table ne change pas de catégorie sans ADR.

```sql
-- ============ Rôles (I-INA-02) ============
CREATE ROLE caisse_owner NOLOGIN;          -- propriétaire des objets ; jamais utilisé directement
CREATE ROLE caisse_migration LOGIN NOINHERIT IN ROLE caisse_owner;  -- outil de migration seul ;
                                           -- NOINHERIT : SET ROLE caisse_owner explicite, journalisé
CREATE ROLE caisse_app LOGIN;              -- serveur applicatif : INSERT + SELECT (aucun droit sur les registres monotones)
CREATE ROLE caisse_lecture LOGIN;          -- back-office, administration fiscale : SELECT
CREATE ROLE caisse_auditeur NOLOGIN;       -- rôle d'audit objet de pgaudit (désigne les objets audités)
-- Aucun rôle applicatif n'est SUPERUSER, propriétaire, BYPASSRLS, CREATEROLE ni REPLICATION.
CREATE SCHEMA fiscal AUTHORIZATION caisse_owner;
CREATE SCHEMA referentiel AUTHORIZATION caisse_owner;
CREATE SCHEMA technique AUTHORIZATION caisse_owner;   -- seul schéma avec des tables mutables (catégorie C)

-- ============ Registres ============
CREATE TABLE fiscal.politique (
  politique_id   TEXT PRIMARY KEY,                 -- 'POL-FR-2027-1'
  valide_depuis  TIMESTAMPTZ NOT NULL,
  document       BYTEA NOT NULL,                   -- JSON canonique de la politique (§ 4.5)
  hash           BYTEA NOT NULL CHECK (octet_length(hash) = 64),
  enr_source_id  TEXT NOT NULL, enr_seq BIGINT NOT NULL  -- enregistrement POLITIQUE qui la publie
);

CREATE TABLE fiscal.source (
  source_id      TEXT PRIMARY KEY,
  nature         TEXT NOT NULL CHECK (nature IN ('POSTE','WEB','SERVEUR')),
  siren          TEXT NOT NULL CHECK (siren ~ '^[0-9]{9}$'),
  etab_id        TEXT NOT NULL,
  libelle        TEXT NOT NULL,
  genese_hash    BYTEA NOT NULL CHECK (octet_length(genese_hash) = 64),
  enrole_le      TIMESTAMPTZ NOT NULL,
  source_precedente TEXT REFERENCES fiscal.source  -- remplacement de poste / reprise après perte
);  -- retrait, compromission : événements JET, jamais d'UPDATE

CREATE TABLE fiscal.certificat (
  key_id         BYTEA PRIMARY KEY CHECK (octet_length(key_id) = 64), -- SHA-512(SPKI DER)
  pki            TEXT NOT NULL CHECK (pki IN ('PQ','CL','ECOLE_PQ','ECOLE_CL')),
  alg_id         INTEGER NOT NULL,                 -- 0x0101 ML-DSA-87, 0x0201 ECDSA P-384
  usage          TEXT NOT NULL CHECK (usage IN ('RACINE','AC_POSTES','AC_SERVICES',
                   'SCELLEMENT_POSTE','SCELLEMENT_SERVICE','ARCHIVE','POLITIQUE','TLS')),
  source_id      TEXT REFERENCES fiscal.source,
  emetteur_key_id BYTEA REFERENCES fiscal.certificat,
  cert_der       BYTEA NOT NULL,
  valide_du      TIMESTAMPTZ NOT NULL,
  valide_au      TIMESTAMPTZ NOT NULL
);
CREATE TABLE fiscal.revocation (
  key_id         BYTEA PRIMARY KEY REFERENCES fiscal.certificat,
  revoque_le     TIMESTAMPTZ NOT NULL,
  motif          TEXT NOT NULL,
  enr_source_id  TEXT NOT NULL, enr_seq BIGINT NOT NULL      -- JET CLE_REVOQUEE
);

-- Squelette de chaîne : non partitionné, JAMAIS purgé (traçabilité, LEG-ARCH-07)
CREATE TABLE fiscal.chaine_index (
  source_id      TEXT NOT NULL REFERENCES fiscal.source,
  seq            BIGINT NOT NULL CHECK (seq >= 1),
  type_enr       TEXT NOT NULL,
  num_doc        BIGINT NOT NULL CHECK (num_doc >= 1),
  date_metier    DATE NOT NULL,
  prev_hash      BYTEA NOT NULL CHECK (octet_length(prev_hash) = 64),
  hash           BYTEA NOT NULL CHECK (octet_length(hash) = 64),
  PRIMARY KEY (source_id, seq),
  UNIQUE (source_id, type_enr, num_doc),
  UNIQUE (hash)
);

-- Registre complet : partitionné par classe (TRANSACTION purgeable / TRACE jamais purgée)
-- puis par mois de date métier (purge par DETACH, § 10.4)
CREATE TABLE fiscal.enregistrement (
  source_id      TEXT NOT NULL,
  seq            BIGINT NOT NULL,
  classe         TEXT NOT NULL CHECK (classe IN ('TRANSACTION','TRACE')),
                 -- TRACE : JET, CLOTURE, LOT_INGESTION, ANCRAGE, ARCHIVE, EXPORT, POLITIQUE,
                 --         EREPORTING_LOT, EINV_TRANSMISSION ; TRANSACTION : tout le reste
  mois           DATE NOT NULL,                    -- date_trunc('month', date_metier)
  type_enr       TEXT NOT NULL CHECK (type_enr IN ('TICKET','JUSTIFICATIF_PROVISOIRE','FACTURE',
                   'PAIEMENT_TENTATIVE','IMPRESSION','JET','SESSION_OUVERTURE','MOUVEMENT_ESPECES',
                   'COMPTAGE','SESSION_FERMETURE','CLOTURE','LOT_INGESTION','ANCRAGE','ARCHIVE',
                   'EXPORT','EREPORTING_LOT','EINV_TRANSMISSION','POLITIQUE')),
  num_doc        BIGINT NOT NULL,
  hash_alg       SMALLINT NOT NULL CHECK (hash_alg = 1),          -- 1 = SHA-512
  canon_v        SMALLINT NOT NULL CHECK (canon_v >= 1),
  politique_id   TEXT NOT NULL REFERENCES fiscal.politique,
  prev_hash      BYTEA NOT NULL CHECK (octet_length(prev_hash) = 64),
  prev_type_hash BYTEA CHECK (prev_type_hash IS NULL OR octet_length(prev_type_hash) = 64),
  hash           BYTEA NOT NULL CHECK (octet_length(hash) = 64),
  canon          BYTEA NOT NULL,
  date_metier    DATE NOT NULL,
  horodatage     TIMESTAMPTZ NOT NULL,
  tz_min         SMALLINT NOT NULL,
  version_logicielle TEXT NOT NULL,
  recu_le        TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),  -- hors hash
  lot_seq        BIGINT,                           -- seq du LOT_INGESTION (source SRV), hors hash
  PRIMARY KEY (source_id, seq, classe, mois),
  FOREIGN KEY (source_id, seq) REFERENCES fiscal.chaine_index (source_id, seq)
) PARTITION BY LIST (classe);
CREATE TABLE fiscal.enregistrement_trace PARTITION OF fiscal.enregistrement
  FOR VALUES IN ('TRACE') PARTITION BY RANGE (mois);
CREATE TABLE fiscal.enregistrement_transaction PARTITION OF fiscal.enregistrement
  FOR VALUES IN ('TRANSACTION') PARTITION BY RANGE (mois);
-- sous-partitions mensuelles créées par avance (job) : fiscal.enregistrement_transaction_2027_01 ...

CREATE TABLE fiscal.signature (
  source_id      TEXT NOT NULL,
  seq            BIGINT NOT NULL,
  classe         TEXT NOT NULL,                    -- recopie de enregistrement.classe
  mois           DATE NOT NULL,
  idx            SMALLINT NOT NULL CHECK (idx >= 0),
  role           TEXT NOT NULL CHECK (role IN ('EMETTEUR','SURSIGNATURE','TEMOIN')),
  alg_id         INTEGER NOT NULL,
  key_id         BYTEA NOT NULL REFERENCES fiscal.certificat,
  valeur         BYTEA NOT NULL,
  PRIMARY KEY (source_id, seq, classe, mois, idx),
  FOREIGN KEY (source_id, seq) REFERENCES fiscal.chaine_index (source_id, seq),
  CHECK ((alg_id = 257 AND octet_length(valeur) = 4627)      -- 0x0101 ML-DSA-87
      OR (alg_id = 513 AND octet_length(valeur) = 96)        -- 0x0201 ECDSA P-384 r||s
      OR (alg_id NOT IN (257, 513)))                         -- algorithmes futurs
) PARTITION BY LIST (classe);   -- mêmes sous-partitions que enregistrement

-- ============ Registres monotones : allocation sans trou sous verrou de ligne (ADR 0002, I-INA-01) ============
-- Rangés en catégorie A pour leur protection ; DÉRIVÉS (= max(chaine_index)) : ils ne font pas preuve.
-- [défaut D-INA-01] : remplacent le verrou consultatif pg_advisory_xact_lock(hashtext(source_id)) de la r1.
CREATE TABLE fiscal.tete_chaine (
  source_id     TEXT PRIMARY KEY REFERENCES fiscal.source,
  dernier_seq   BIGINT NOT NULL CHECK (dernier_seq >= 0),
  dernier_hash  BYTEA  NOT NULL CHECK (octet_length(dernier_hash) = 64),
  bloquee       BOOLEAN NOT NULL DEFAULT false   -- miroir de l'état « source bloquée » ; changé
);                                               -- seulement avec un JET SOURCE_BLOQUEE / SOURCE_DEBLOQUEE
CREATE TABLE fiscal.tete_compteur (
  source_id       TEXT   NOT NULL REFERENCES fiscal.tete_chaine,
  type_enr        TEXT   NOT NULL,
  dernier_num_doc BIGINT NOT NULL CHECK (dernier_num_doc >= 0),
  dernier_hash    BYTEA  CHECK (dernier_hash IS NULL OR octet_length(dernier_hash) = 64),
  PRIMARY KEY (source_id, type_enr)
);
REVOKE ALL ON fiscal.tete_chaine, fiscal.tete_compteur FROM PUBLIC, caisse_app;
GRANT SELECT ON fiscal.tete_chaine, fiscal.tete_compteur TO caisse_app, caisse_lecture;

-- Création à l'enrôlement (appelée par le service d'enrôlement, même transaction que INSERT source)
CREATE FUNCTION fiscal.initialiser_tete(p_source TEXT) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = fiscal, pg_temp AS $$
BEGIN
  INSERT INTO fiscal.tete_chaine (source_id, dernier_seq, dernier_hash)
  SELECT source_id, 0, genese_hash FROM fiscal.source WHERE source_id = p_source;
  IF NOT FOUND THEN RAISE EXCEPTION 'source inconnue %', p_source; END IF;
END $$;

-- Verrou exclusif de la tête (allocation sans trou, § 5.5). Le verrou de ligne dure jusqu'à la fin
-- de la transaction de l'appelant, même si la fonction rend la main.
CREATE FUNCTION fiscal.verrouiller_tete(p_source TEXT)
RETURNS TABLE (dernier_seq BIGINT, dernier_hash BYTEA, bloquee BOOLEAN)
LANGUAGE sql SECURITY DEFINER SET search_path = fiscal, pg_temp AS $$
  SELECT t.dernier_seq, t.dernier_hash, t.bloquee FROM fiscal.tete_chaine t
   WHERE t.source_id = p_source FOR UPDATE;
$$;
CREATE FUNCTION fiscal.lire_compteur(p_source TEXT, p_type TEXT)
RETURNS TABLE (dernier_num_doc BIGINT, dernier_hash BYTEA)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = fiscal, pg_temp AS $$
  SELECT coalesce(c.dernier_num_doc, 0), c.dernier_hash
    FROM (SELECT 1) AS x LEFT JOIN fiscal.tete_compteur c
      ON c.source_id = p_source AND c.type_enr = p_type;
$$;
REVOKE ALL ON FUNCTION fiscal.verrouiller_tete(TEXT), fiscal.lire_compteur(TEXT, TEXT),
                       fiscal.initialiser_tete(TEXT) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION fiscal.verrouiller_tete(TEXT), fiscal.lire_compteur(TEXT, TEXT) TO caisse_app;

-- Contiguïté : refuse tout trou, doublon, saut ou mauvais chaînage, même si l'application se trompe
CREATE FUNCTION fiscal.controler_contiguite() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = fiscal, pg_temp AS $$
DECLARE t fiscal.tete_chaine%ROWTYPE; c_num BIGINT; c_hash BYTEA;
BEGIN
  SELECT * INTO t FROM fiscal.tete_chaine WHERE source_id = NEW.source_id FOR UPDATE;
  IF NOT FOUND THEN RAISE EXCEPTION 'INV-INALT-02 : source % sans tête', NEW.source_id; END IF;
  IF t.bloquee AND NEW.type_enr <> 'JET' THEN
    RAISE EXCEPTION 'source % bloquée (seul le JET est admis)', NEW.source_id;
  END IF;
  IF NEW.seq <> t.dernier_seq + 1 OR NEW.prev_hash <> t.dernier_hash THEN
    RAISE EXCEPTION 'INV-01 : seq % / prev_hash inattendus pour % (attendu %)',
                    NEW.seq, NEW.source_id, t.dernier_seq + 1;
  END IF;
  SELECT coalesce(max(dernier_num_doc), 0), max(dernier_hash) INTO c_num, c_hash
    FROM fiscal.tete_compteur WHERE source_id = NEW.source_id AND type_enr = NEW.type_enr;
  IF NEW.num_doc <> c_num + 1
     OR NEW.prev_type_hash IS DISTINCT FROM c_hash THEN
    RAISE EXCEPTION 'INV-02 : num_doc % inattendu pour %/% (attendu %)',
                    NEW.num_doc, NEW.source_id, NEW.type_enr, c_num + 1;
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER t_contiguite BEFORE INSERT ON fiscal.chaine_index
  FOR EACH ROW EXECUTE FUNCTION fiscal.controler_contiguite();

CREATE FUNCTION fiscal.avancer_tete() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = fiscal, pg_temp AS $$
BEGIN
  PERFORM set_config('caisse.avance_tete', NEW.source_id || ':' || NEW.seq, true); -- local à la tx
  UPDATE fiscal.tete_chaine SET dernier_seq = NEW.seq, dernier_hash = NEW.hash
   WHERE source_id = NEW.source_id;
  INSERT INTO fiscal.tete_compteur AS c (source_id, type_enr, dernier_num_doc, dernier_hash)
       VALUES (NEW.source_id, NEW.type_enr, NEW.num_doc, NEW.hash)
  ON CONFLICT (source_id, type_enr)
  DO UPDATE SET dernier_num_doc = EXCLUDED.dernier_num_doc, dernier_hash = EXCLUDED.dernier_hash;
  PERFORM set_config('caisse.avance_tete', '', true);
  RETURN NULL;
END $$;
CREATE TRIGGER t_avancer_tete AFTER INSERT ON fiscal.chaine_index
  FOR EACH ROW EXECUTE FUNCTION fiscal.avancer_tete();

-- Monotonie : un seul pas en avant, cohérent avec chaine_index, depuis avancer_tete() uniquement
CREATE FUNCTION fiscal.tete_monotone() RETURNS trigger
LANGUAGE plpgsql SET search_path = fiscal, pg_temp AS $$
BEGIN
  IF TG_OP <> 'UPDATE' THEN
    RAISE EXCEPTION 'registre monotone %: % interdit', TG_TABLE_NAME, TG_OP;
  END IF;
  -- IF imbriqués, jamais « TG_TABLE_NAME = … AND NEW.<colonne> … » : PL/pgSQL n'évalue pas
  -- les AND en court-circuit et résout tous les champs de NEW de l'expression ; sur
  -- tete_compteur (sans dernier_seq ni bloquee), l'ancienne forme échouait avec
  -- « record "new" has no field ». Aligné sur crates/tilo-store-pg/migrations/0001_socle.sql.
  IF TG_TABLE_NAME = 'tete_chaine' THEN
    IF current_setting('caisse.blocage', true) = NEW.source_id THEN
      IF NEW.dernier_seq = OLD.dernier_seq AND NEW.dernier_hash = OLD.dernier_hash THEN
        RETURN NEW;                                -- seul changement admis hors avancement : bloquee
      END IF;
    END IF;
  END IF;
  IF current_setting('caisse.avance_tete', true) IS DISTINCT FROM
     (NEW.source_id || ':' || (SELECT max(seq) FROM fiscal.chaine_index
                               WHERE source_id = NEW.source_id)) THEN
    RAISE EXCEPTION 'registre monotone % : mise à jour hors avancement de chaîne', TG_TABLE_NAME;
  END IF;
  IF TG_TABLE_NAME = 'tete_chaine' THEN
    IF NEW.dernier_seq <> OLD.dernier_seq + 1 OR NEW.bloquee <> OLD.bloquee THEN
      RAISE EXCEPTION 'tete_chaine : avance d''un pas seulement';
    END IF;
  ELSIF NEW.dernier_num_doc <> OLD.dernier_num_doc + 1 THEN   -- tete_compteur
    RAISE EXCEPTION 'tete_compteur : avance d''un pas seulement';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER t_monotone BEFORE UPDATE OR DELETE ON fiscal.tete_chaine
  FOR EACH ROW EXECUTE FUNCTION fiscal.tete_monotone();
CREATE TRIGGER t_monotone BEFORE UPDATE OR DELETE ON fiscal.tete_compteur
  FOR EACH ROW EXECUTE FUNCTION fiscal.tete_monotone();
CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON fiscal.tete_chaine
  FOR EACH STATEMENT EXECUTE FUNCTION fiscal.interdit();
CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON fiscal.tete_compteur
  FOR EACH STATEMENT EXECUTE FUNCTION fiscal.interdit();
-- Le blocage / déblocage d'une source (colonne bloquee) passe par une fonction SECURITY DEFINER
-- fiscal.changer_blocage(source, bool) qui exige, dans la même transaction, le JET
-- SOURCE_BLOQUEE / SOURCE_DEBLOQUEE (vérifié par le trigger différé t_miroir), et positionne
-- caisse.blocage = '<source>' (SET LOCAL) ; tete_monotone() admet alors le seul changement de bloquee.


-- ============ Projections (append-only, même transaction) ============
CREATE TABLE fiscal.ticket (
  source_id TEXT NOT NULL, seq BIGINT NOT NULL, mois DATE NOT NULL,
  numero TEXT NOT NULL,                             -- '<etab>-<poste>-<num_doc>', dérivé, recoupé (INV-09)
  nature TEXT NOT NULL CHECK (nature IN ('VENTE','ANNULATION','RETOUR')),
  forme  TEXT NOT NULL CHECK (forme IN ('TICKET','NOTE')),
  type_correction TEXT CHECK (type_correction IN
       ('ANNULATION_TOTALE','RETOUR_PARTIEL','RETOUR_ECHANGE','CORRECTION_REGLEMENT','REEMISSION')),
  ref_source_id TEXT, ref_seq BIGINT,
  ref_hash BYTEA CHECK (ref_hash IS NULL OR octet_length(ref_hash) = 64),
  lien_source_id TEXT, lien_seq BIGINT,             -- échange : la VENTE cite le RETOUR
  motif_code TEXT, motif TEXT,
  operateur_id TEXT NOT NULL, responsable_id TEXT,
  session_source_id TEXT NOT NULL, session_seq BIGINT NOT NULL,
  date_metier DATE NOT NULL, horodatage TIMESTAMPTZ NOT NULL,
  total_ht BIGINT NOT NULL, total_tva BIGINT NOT NULL, total_ttc BIGINT NOT NULL,
  hors_ligne BOOLEAN NOT NULL,
  origine_periode_close BOOLEAN NOT NULL DEFAULT false,
  client_ref TEXT,
  PRIMARY KEY (source_id, seq, mois),
  FOREIGN KEY (source_id, seq) REFERENCES fiscal.chaine_index (source_id, seq),
  FOREIGN KEY (ref_source_id, ref_seq) REFERENCES fiscal.chaine_index (source_id, seq),
  FOREIGN KEY (lien_source_id, lien_seq) REFERENCES fiscal.chaine_index (source_id, seq),
  CHECK (total_ttc = total_ht + total_tva),
  CONSTRAINT ck_signe CHECK ((nature = 'VENTE' AND total_ttc >= 0)                       -- CL I-04
                          OR (nature IN ('ANNULATION','RETOUR') AND total_ttc <= 0)),
  CONSTRAINT ck_correction CHECK ((nature = 'VENTE') = (type_correction IS NULL OR type_correction = 'REEMISSION')),
  -- [conflit résolu] la r1 imposait (nature = 'VENTE') = (ref_seq IS NULL), incompatible avec
  -- la REEMISSION (VENTE qui référence l'annulation, INA § 4.2) : remplacé par la règle suivante.
  CONSTRAINT ck_ref CHECK ((ref_seq IS NULL) = (type_correction IS NULL)),
  CONSTRAINT ck_ref_hash CHECK ((ref_seq IS NULL) = (ref_hash IS NULL)),
  CONSTRAINT ck_motif_code CHECK (type_correction IS NULL OR motif_code IS NOT NULL),
  CONSTRAINT ck_motif_autre CHECK (motif_code IS DISTINCT FROM 'AUTRE' OR motif IS NOT NULL)
) PARTITION BY RANGE (mois);

CREATE TABLE fiscal.ticket_ligne (
  source_id TEXT NOT NULL, seq BIGINT NOT NULL, mois DATE NOT NULL, num INTEGER NOT NULL,
  article_id UUID, article_version INTEGER,
  libelle TEXT NOT NULL CHECK (length(libelle) > 0),
  quantite_milli BIGINT NOT NULL, pu_ttc BIGINT NOT NULL, pu_ht BIGINT NOT NULL,
  remise_ttc BIGINT NOT NULL DEFAULT 0, taux_tva_bp INTEGER NOT NULL CHECK (taux_tva_bp BETWEEN 0 AND 10000),
  total_ht BIGINT NOT NULL, total_tva BIGINT NOT NULL, total_ttc BIGINT NOT NULL,
  ref_num INTEGER,                                  -- n° de ligne de l'original (correction)
  prix_modifie BOOLEAN NOT NULL DEFAULT false,
  prix_reference BIGINT,                            -- PU du référentiel si prix modifié à la volée
  regime TEXT NOT NULL DEFAULT 'CA' CHECK (regime = 'CA'),  -- [défaut D-CLO-04] : champ présent, CA seul
  PRIMARY KEY (source_id, seq, mois, num),
  CHECK (prix_modifie = (prix_reference IS NOT NULL))
) PARTITION BY RANGE (mois);

CREATE TABLE fiscal.ticket_tva (
  source_id TEXT NOT NULL, seq BIGINT NOT NULL, mois DATE NOT NULL,
  taux_tva_bp INTEGER NOT NULL, base_ht BIGINT NOT NULL, tva BIGINT NOT NULL, ttc BIGINT NOT NULL,
  PRIMARY KEY (source_id, seq, mois, taux_tva_bp)
) PARTITION BY RANGE (mois);

CREATE TABLE fiscal.ticket_remise (                -- remises globales (AR : ticket_remises.csv)
  source_id TEXT NOT NULL, seq BIGINT NOT NULL, mois DATE NOT NULL, num SMALLINT NOT NULL,
  libelle TEXT NOT NULL, montant_ttc BIGINT NOT NULL, ventilation JSONB NOT NULL,  -- par taux
  PRIMARY KEY (source_id, seq, mois, num)
) PARTITION BY RANGE (mois);

CREATE TABLE fiscal.reglement (
  source_id TEXT NOT NULL, seq BIGINT NOT NULL, mois DATE NOT NULL, num SMALLINT NOT NULL,
  moyen TEXT NOT NULL,                              -- dont AVOIR_EMIS (négatif) / AVOIR_UTILISE (CL I-04)
  montant BIGINT NOT NULL, rendu BIGINT NOT NULL DEFAULT 0,
  ref_externe TEXT, tentative_source_id TEXT, tentative_seq BIGINT,
  PRIMARY KEY (source_id, seq, mois, num)
) PARTITION BY RANGE (mois);

CREATE TABLE fiscal.justificatif_provisoire (       -- projection du type § 3.4.2 (I-INA-06)
  source_id TEXT NOT NULL, seq BIGINT NOT NULL, mois DATE NOT NULL,
  numero TEXT NOT NULL,                             -- '<etab>-<poste>-PRO-<num_doc>'
  precedent_source_id TEXT, precedent_seq BIGINT,   -- provisoire remplacé (commande modifiée)
  operateur_id TEXT NOT NULL, date_metier DATE NOT NULL, horodatage TIMESTAMPTZ NOT NULL,
  total_ht BIGINT NOT NULL, total_tva BIGINT NOT NULL, total_ttc BIGINT NOT NULL,
  PRIMARY KEY (source_id, seq, mois),
  FOREIGN KEY (source_id, seq) REFERENCES fiscal.chaine_index (source_id, seq),
  CHECK (total_ttc = total_ht + total_tva)
) PARTITION BY RANGE (mois);

CREATE TABLE fiscal.facture (
  source_id TEXT NOT NULL, seq BIGINT NOT NULL, mois DATE NOT NULL,
  numero TEXT NOT NULL, client_siren TEXT, client_nom TEXT NOT NULL,
  total_ht BIGINT NOT NULL, total_tva BIGINT NOT NULL, total_ttc BIGINT NOT NULL,
  PRIMARY KEY (source_id, seq, mois)
) PARTITION BY RANGE (mois);
CREATE TABLE fiscal.facture_ticket (
  facture_source_id TEXT NOT NULL, facture_seq BIGINT NOT NULL,
  ticket_source_id TEXT NOT NULL, ticket_seq BIGINT NOT NULL,
  PRIMARY KEY (facture_source_id, facture_seq, ticket_source_id, ticket_seq),
  FOREIGN KEY (facture_source_id, facture_seq) REFERENCES fiscal.chaine_index (source_id, seq),
  FOREIGN KEY (ticket_source_id, ticket_seq) REFERENCES fiscal.chaine_index (source_id, seq)
);

CREATE TABLE fiscal.paiement_tentative (
  source_id TEXT NOT NULL, seq BIGINT NOT NULL, mois DATE NOT NULL,
  phase TEXT NOT NULL CHECK (phase IN ('INITIEE','REFUSEE','ANNULEE','ABANDONNEE','INCONNUE')),
  initiale_seq BIGINT,                              -- renvoie à la tentative INITIEE
  moyen TEXT NOT NULL, montant BIGINT NOT NULL, terminal_ref TEXT, code_reponse TEXT,
  PRIMARY KEY (source_id, seq, mois)
) PARTITION BY RANGE (mois);

CREATE TABLE fiscal.impression (
  source_id TEXT NOT NULL, seq BIGINT NOT NULL, mois DATE NOT NULL,
  doc_source_id TEXT NOT NULL, doc_seq BIGINT NOT NULL,
  doc_hash BYTEA NOT NULL CHECK (octet_length(doc_hash) = 64),   -- I-INA-08
  nature TEXT NOT NULL CHECK (nature IN ('ORIGINAL','DUPLICATA','ENVOI_ELECTRONIQUE',
                                         'ECHEC_IMPRESSION','ECHEC_ENVOI')),
  rang_duplicata INTEGER,                           -- contigu par (document, source émettrice)
  canal TEXT NOT NULL, motif_code TEXT, motif TEXT, operateur_id TEXT NOT NULL, responsable_id TEXT,
  PRIMARY KEY (source_id, seq, mois),
  FOREIGN KEY (doc_source_id, doc_seq) REFERENCES fiscal.chaine_index (source_id, seq),
  CHECK ((nature = 'DUPLICATA') = (rang_duplicata IS NOT NULL)),
  CHECK (nature <> 'DUPLICATA' OR (rang_duplicata >= 1 AND motif_code IS NOT NULL))
) PARTITION BY RANGE (mois);

CREATE TABLE fiscal.jet (                           -- projection lisible ; la preuve est le canon (I-INA-07)
  source_id TEXT NOT NULL, seq BIGINT NOT NULL, mois DATE NOT NULL,
  code TEXT NOT NULL CONSTRAINT ck_code CHECK (code ~ '^[A-Z][A-Z0-9_]{2,39}$'),  -- catalogue : contrôlé en Rust (INV-INALT-08)
  code_v SMALLINT NOT NULL DEFAULT 1,               -- version du catalogue des codes
  gravite TEXT NOT NULL CHECK (gravite IN ('INFO','ALERTE','CRITIQUE')),
  operateur_id TEXT, responsable_id TEXT,
  session_seq BIGINT,
  refs JSONB NOT NULL DEFAULT '[]',                 -- [{source_id, seq, hash, role}]
  miroir_de_seq BIGINT,                             -- enregistrement métier reflété (§ 3.4.6)
  date_metier DATE NOT NULL, horodatage TIMESTAMPTZ NOT NULL,
  details JSONB NOT NULL,
  PRIMARY KEY (source_id, seq, mois)
) PARTITION BY RANGE (mois);   -- partitions JET jamais détachées (traçabilité)

CREATE TABLE fiscal.session_caisse (               -- projection des 4 types de session
  source_id TEXT NOT NULL, seq BIGINT NOT NULL, mois DATE NOT NULL,
  type_enr TEXT NOT NULL CHECK (type_enr IN ('SESSION_OUVERTURE','MOUVEMENT_ESPECES',
                                             'COMPTAGE','SESSION_FERMETURE')),
  ouverture_seq BIGINT,                             -- NULL pour l'ouverture elle-même
  nature TEXT, montant BIGINT, motif TEXT, operateur_id TEXT NOT NULL,
  detail JSONB NOT NULL,                            -- dénominations, attendu/compté/écart par moyen
  PRIMARY KEY (source_id, seq, mois)
) PARTITION BY RANGE (mois);

-- Clôtures et totaux : NON partitionnés, jamais purgés (LEG-CLOT-04, LEG-ARCH-07) ; colonnes de CL § 14.1 (I-07)
CREATE TABLE fiscal.cloture (
  source_id TEXT NOT NULL, seq BIGINT NOT NULL,
  mode TEXT NOT NULL DEFAULT 'REEL' CHECK (mode IN ('REEL','FORMATION')),  -- base réelle : 'REEL' seul (CHECK propre)
  periode TEXT NOT NULL CHECK (periode IN ('J','M','A')),
  perimetre TEXT NOT NULL CHECK (perimetre IN ('SOURCE','ETABLISSEMENT','ASSUJETTI')),
  numero_niveau BIGINT NOT NULL CHECK (numero_niveau >= 1), -- n° par niveau ; r1 « numero » renommé (CL § 14.1)
  cible TEXT NOT NULL,                              -- source_id, etab_id ou siren clôturé
  declenchement TEXT NOT NULL CHECK (declenchement IN
      ('MANUEL','AUTO_HEURE_FIXE','SECOURS','CASCADE','SERVEUR','GROUPEE')),
  exercice_id TEXT NOT NULL,
  moteur_v SMALLINT NOT NULL CHECK (moteur_v >= 1),
  date_debut DATE NOT NULL, date_fin DATE NOT NULL,
  seq_debut BIGINT, seq_fin BIGINT,                 -- intervalle couvert (Z de source)
  hash_fin BYTEA CHECK (hash_fin IS NULL OR octet_length(hash_fin) = 64),
  merkle_racine BYTEA NOT NULL CHECK (octet_length(merkle_racine) = 64),
  nb_tickets BIGINT NOT NULL,
  total_ttc BIGINT NOT NULL, total_ht BIGINT NOT NULL, total_tva BIGINT NOT NULL,
  total_encaisse_net BIGINT NOT NULL,
  cumul_mois_ht BIGINT, cumul_mois_ttc BIGINT,          -- J seulement
  cumul_exercice_ht BIGINT, cumul_exercice_ttc BIGINT,  -- J et M
  perpetuel_ttc BIGINT NOT NULL, perpetuel_ht BIGINT NOT NULL, perpetuel_tva BIGINT NOT NULL,
  perpetuel_abs_ttc BIGINT NOT NULL,                -- cumul des valeurs absolues (ventes + |corrections|)
  perpetuel_ventes_ttc BIGINT NOT NULL CHECK (perpetuel_ventes_ttc >= 0),
  perpetuel_annulations_ttc BIGINT NOT NULL CHECK (perpetuel_annulations_ttc <= 0),
  perpetuel_retours_ttc BIGINT NOT NULL CHECK (perpetuel_retours_ttc <= 0),
  perpetuel_nb_tickets BIGINT NOT NULL CHECK (perpetuel_nb_tickets >= 0),
  precedente_seq BIGINT,
  precedente_hash BYTEA CHECK (precedente_hash IS NULL OR octet_length(precedente_hash) = 64),
  PRIMARY KEY (source_id, seq),
  UNIQUE (cible, periode, date_debut),              -- une J-etab de rattrapage porte la date de son émission
  FOREIGN KEY (source_id, seq) REFERENCES fiscal.chaine_index (source_id, seq),
  CONSTRAINT ck_cloture_totaux CHECK (total_ttc = total_ht + total_tva),
  CONSTRAINT ck_cloture_perp CHECK (
        perpetuel_abs_ttc >= abs(perpetuel_ttc)
    AND perpetuel_ttc = perpetuel_ventes_ttc + perpetuel_annulations_ttc + perpetuel_retours_ttc
    AND perpetuel_abs_ttc = perpetuel_ventes_ttc - perpetuel_annulations_ttc - perpetuel_retours_ttc),
  CONSTRAINT ck_cloture_couverture CHECK (
        (perimetre = 'SOURCE' AND periode = 'J') = (seq_debut IS NOT NULL AND seq_fin IS NOT NULL AND hash_fin IS NOT NULL))
);
CREATE TABLE fiscal.cloture_ventilation (
  source_id TEXT NOT NULL, seq BIGINT NOT NULL,
  axe TEXT NOT NULL CHECK (axe IN ('TAUX_TVA','MOYEN','NATURE','SESSION','HORS_CA','ESPECES',
                                   'COMPTEUR','RATTRAPAGE','CATEGORIE')),          -- axes étendus (CL I-07)
  cle TEXT NOT NULL, nb BIGINT NOT NULL, ht BIGINT, tva BIGINT, ttc BIGINT NOT NULL,
  encaisse BIGINT, rendu BIGINT,                    -- axe MOYEN
  date_origine DATE,                                -- axe RATTRAPAGE
  PRIMARY KEY (source_id, seq, axe, cle),
  FOREIGN KEY (source_id, seq) REFERENCES fiscal.cloture (source_id, seq)
);
CREATE TABLE fiscal.cloture_inclusion (             -- M, A, J-etab, A-assujetti : clôtures inférieures incluses
  source_id TEXT NOT NULL, seq BIGINT NOT NULL,     -- clôture englobante
  rang INTEGER NOT NULL CHECK (rang >= 1),          -- ordre des feuilles Merkle : (source_id, numero_niveau)
  inc_source_id TEXT NOT NULL, inc_seq BIGINT NOT NULL,
  inc_hash BYTEA NOT NULL CHECK (octet_length(inc_hash) = 64),
  rattrapage BOOLEAN NOT NULL DEFAULT false,
  niveau_englobant TEXT NOT NULL CHECK (niveau_englobant IN
      ('M_SOURCE','A_SOURCE','J_ETAB','M_ETAB','A_ETAB','A_ASSUJETTI')),
  PRIMARY KEY (source_id, seq, rang),
  UNIQUE (source_id, seq, inc_source_id, inc_seq),
  UNIQUE (inc_source_id, inc_seq, niveau_englobant),  -- INV-CLO-08/09 : une seule inclusion par niveau
  FOREIGN KEY (source_id, seq) REFERENCES fiscal.cloture (source_id, seq),
  FOREIGN KEY (inc_source_id, inc_seq) REFERENCES fiscal.cloture (source_id, seq)
);
CREATE TABLE fiscal.cloture_plage (                 -- plages num_doc couvertes par un Z de source
  source_id TEXT NOT NULL, seq BIGINT NOT NULL,
  type_enr TEXT NOT NULL, num_de BIGINT NOT NULL, num_a BIGINT NOT NULL CHECK (num_a >= num_de),
  PRIMARY KEY (source_id, seq, type_enr),
  FOREIGN KEY (source_id, seq) REFERENCES fiscal.cloture (source_id, seq)
);
CREATE TABLE fiscal.cloture_source_manquante (      -- sources manquantes d'une J-etab
  source_id TEXT NOT NULL, seq BIGINT NOT NULL,
  manquante_source_id TEXT NOT NULL REFERENCES fiscal.source,
  motif TEXT NOT NULL CHECK (motif IN ('HORS_LIGNE','ETEINTE','RETIREE','INCONNU')),
  PRIMARY KEY (source_id, seq, manquante_source_id),
  FOREIGN KEY (source_id, seq) REFERENCES fiscal.cloture (source_id, seq)
);

-- Archives (AR § 22 : remplace fiscal.archive / fiscal.archive_depot de la r1 ; la colonne jeton_tsa
-- passe dans fiscal.archive_horodatage : deux TSA, deux cibles). Classe TRACE, jamais purgées.
CREATE TABLE fiscal.archive (
  source_id TEXT NOT NULL, seq BIGINT NOT NULL,              -- enregistrement ARCHIVE (SRV-A)
  nom TEXT NOT NULL UNIQUE,
  nature TEXT NOT NULL CHECK (nature ~ '^(A|M(0[1-9]|1[0-2])|C[0-9]{2,}|D[0-9]{8})$'),
  exercice_debut DATE NOT NULL, exercice_fin DATE NOT NULL,
  periode_debut DATE NOT NULL, periode_fin DATE NOT NULL,
  zip_sha512 BYTEA NOT NULL CHECK (octet_length(zip_sha512) = 64),
  zip_taille BIGINT NOT NULL CHECK (zip_taille > 0),
  manifeste_sha512 BYTEA NOT NULL CHECK (octet_length(manifeste_sha512) = 64),
  merkle_racine BYTEA NOT NULL CHECK (octet_length(merkle_racine) = 64),
  retain_until DATE NOT NULL,
  format_version TEXT NOT NULL,                              -- 'FR-TILO-ARCHIVE/1'
  chiffree BOOLEAN NOT NULL DEFAULT false,
  precedente_seq BIGINT,                                     -- archive précédente de la même série
  PRIMARY KEY (source_id, seq),
  -- [conflit résolu, défaut D-CLO-08] : la borne r1/AR « periode_fin − periode_debut ≤ 371 » empêchait
  -- l'archive d'un premier exercice > 12 mois (CL I-14). Règle LNE exig. 11 : au plus UN exercice.
  CHECK (periode_debut >= exercice_debut AND periode_fin <= exercice_fin),
  CHECK (exercice_fin > exercice_debut AND exercice_fin - exercice_debut <= 731)  -- exercice ≤ 24 mois
  -- si D-CLO-08 n'est pas retenue : remplacer 731 par 371 (archives multiples pour un exercice long)
);
CREATE TABLE fiscal.archive_horodatage (                      -- remplace la colonne jeton_tsa
  archive_seq BIGINT NOT NULL, cible TEXT NOT NULL CHECK (cible IN ('MANIFESTE','ZIP')),
  tsa TEXT NOT NULL, jeton BYTEA NOT NULL,
  PRIMARY KEY (archive_seq, cible, tsa)
);
CREATE TABLE fiscal.archive_couverture (                      -- partition des chaînes (§ 4.2), jamais purgée
  archive_seq BIGINT NOT NULL, source_id TEXT NOT NULL REFERENCES fiscal.source,
  seq_debut BIGINT NOT NULL, seq_fin BIGINT NOT NULL CHECK (seq_fin >= seq_debut),
  prev_hash_entree BYTEA NOT NULL CHECK (octet_length(prev_hash_entree) = 64),
  hash_sortie BYTEA NOT NULL CHECK (octet_length(hash_sortie) = 64),
  merkle_racine BYTEA NOT NULL CHECK (octet_length(merkle_racine) = 64),
  PRIMARY KEY (archive_seq, source_id)
);
CREATE TABLE fiscal.archive_depot (                           -- ajouts seulement
  archive_seq BIGINT NOT NULL, destination TEXT NOT NULL,     -- 'scaleway-fr-par', 'ovh-gra', 'support:<id>'
  type_destination TEXT NOT NULL CHECK (type_destination IN ('S3','SUPPORT')),
  objet TEXT NOT NULL,                                       -- clé d'objet ou fichier (archive, compagnon, ers.<n>)
  evenement TEXT NOT NULL CHECK (evenement IN ('DEPOSEE','VERIFIEE','ECHEC','REHORODATEE',
                                               'RETENTION_PROLONGEE','LEGAL_HOLD','CONTROLE_PERIODIQUE')),
  version_id TEXT, retain_until DATE, mode_verrou TEXT,
  empreinte BYTEA CHECK (empreinte IS NULL OR octet_length(empreinte) = 64),
  jet_source_id TEXT NOT NULL, jet_seq BIGINT NOT NULL,
  PRIMARY KEY (archive_seq, destination, objet, jet_seq)
);
CREATE TABLE fiscal.ancrage (
  source_id TEXT NOT NULL, seq BIGINT NOT NULL,
  jour DATE NOT NULL UNIQUE, merkle_racine BYTEA NOT NULL, jeton_tsa BYTEA NOT NULL,
  PRIMARY KEY (source_id, seq)
);
CREATE TABLE fiscal.quarantaine (                   -- enregistrements refusés (fork, signature invalide)
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  recu_le TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
  source_id TEXT NOT NULL, seq BIGINT NOT NULL, motif TEXT NOT NULL,
  brut BYTEA NOT NULL,                              -- lot tel que reçu, pour expertise
  jet_seq BIGINT NOT NULL
);

-- ============ Référentiel versionné (§ 3.5) ============
CREATE TABLE referentiel.article_version (
  article_id UUID NOT NULL, version INTEGER NOT NULL CHECK (version >= 1),
  valide_depuis TIMESTAMPTZ NOT NULL, actif BOOLEAN NOT NULL,
  libelle TEXT NOT NULL, prix_ttc BIGINT NOT NULL, taux_tva_bp INTEGER NOT NULL,
  categorie TEXT, unite TEXT NOT NULL, contenu JSONB NOT NULL,
  hash_contenu BYTEA NOT NULL CHECK (octet_length(hash_contenu) = 64),
  auteur TEXT NOT NULL, jet_source_id TEXT NOT NULL, jet_seq BIGINT NOT NULL,
  PRIMARY KEY (article_id, version)
);
-- idem : taux_tva_version, moyen_paiement_version, utilisateur_version, role_version,
--        etablissement_version, poste_version, parametre_version (parametre_version.fiscal BOOLEAN),
--        regle_prix_version, attribution_role_version (I-INA-09)
-- parametre_version (fiscal = true) porte aussi : fuseau, heure_coupure, heure_z_auto, delai_report_z_auto,
-- echeance_etab, rappel_z_manuel (CL § 5.1) et les seuils d'INA § 6.4 [défaut D-INA-06]
CREATE TABLE referentiel.exercice_version (         -- CL § 14.1 (I-07)
  siren TEXT NOT NULL, exercice_id TEXT NOT NULL, version INTEGER NOT NULL CHECK (version >= 1),
  date_debut DATE NOT NULL, date_fin DATE NOT NULL CHECK (date_fin > date_debut),
  valide_depuis TIMESTAMPTZ NOT NULL, auteur TEXT NOT NULL, valideur TEXT NOT NULL,   -- D-10
  jet_source_id TEXT NOT NULL, jet_seq BIGINT NOT NULL,
  PRIMARY KEY (siren, exercice_id, version),
  CHECK (date_fin = (date_trunc('month', date_fin) + interval '1 month - 1 day')::date)  -- [défaut D-CLO-08] fin de mois
);
CREATE VIEW referentiel.article AS
  SELECT DISTINCT ON (article_id) * FROM referentiel.article_version
  ORDER BY article_id, version DESC;

-- ============ Technique (catégorie C : mutable, hors périmètre de preuve, I-INA-10) ============
-- Jamais lu par le moteur de totaux, l'ingestion, tilo-verify ni le rendu d'un justificatif.
-- Les identifiants IDENTITY ci-dessous sont techniques : jamais un numéro fiscal (ADR 0002).
CREATE TABLE technique.job_etat (job TEXT PRIMARY KEY, dernier_succes TIMESTAMPTZ, detail JSONB);
CREATE TABLE technique.archive_tache (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  archive_seq BIGINT, destination TEXT,
  action TEXT NOT NULL CHECK (action IN ('GENERATION','DEPOT','VERIF','ERS','CONTROLE','REHORODATAGE')),
  etat TEXT NOT NULL, tentatives INTEGER NOT NULL DEFAULT 0,
  prochaine_tentative TIMESTAMPTZ NOT NULL, derniere_erreur TEXT
);
-- technique.credential   : secrets d'authentification (PIN, empreinte de mot de passe, badge), [défaut D-INA-08]
-- technique.session_http : jetons de session du back-office (éphémères)
-- technique.panier_web   : paniers e-commerce non payés (non fiscaux tant qu'aucun justificatif n'est émis)
-- technique.alerte       : alertes en cours et leur acquittement (état d'IHM, reconstructible depuis le JET)

-- ============ Vues de consultation (rôle caisse_lecture ; en ligne après purge) ============
-- Cumul des corrections par ligne d'origine (contrôle INV-05 et RETOUR_EXCEDENTAIRE, § 4.4)
CREATE VIEW fiscal.v_cumul_corrections AS
  SELECT t.ref_source_id, t.ref_seq, l.ref_num,
         sum(l.quantite_milli) AS quantite_corrigee_milli,      -- négative
         sum(l.total_ttc)      AS ttc_corrige,
         count(DISTINCT (t.source_id, t.seq)) AS nb_corrections
    FROM fiscal.ticket t JOIN fiscal.ticket_ligne l USING (source_id, seq, mois)
   WHERE t.nature IN ('ANNULATION','RETOUR')
   GROUP BY t.ref_source_id, t.ref_seq, l.ref_num;
CREATE VIEW fiscal.v_corrections AS                -- LEG-INALT-05 : original et corrections datées
  SELECT o.numero AS numero_origine, o.horodatage AS date_origine, o.total_ttc AS ttc_origine,
         c.numero AS numero_correction, c.nature, c.type_correction, c.horodatage AS date_correction,
         c.total_ttc AS ttc_correction, c.motif_code, c.motif, c.operateur_id, c.responsable_id
    FROM fiscal.ticket c JOIN fiscal.ticket o
      ON o.source_id = c.ref_source_id AND o.seq = c.ref_seq
   WHERE c.nature IN ('ANNULATION','RETOUR');

CREATE VIEW fiscal.v_jet AS
  SELECT j.source_id, j.seq, ci.num_doc AS numero_jet, j.horodatage, j.date_metier, j.code,
         j.gravite, j.operateur_id, j.responsable_id, j.details, j.refs, ci.hash,
         e.version_logicielle
    FROM fiscal.jet j
    JOIN fiscal.chaine_index ci USING (source_id, seq)
    JOIN fiscal.enregistrement e ON e.source_id = j.source_id AND e.seq = j.seq
                                AND e.classe = 'TRACE' AND e.mois = j.mois;

CREATE VIEW fiscal.v_gt_courant AS                 -- dernier GT perpétuel par cible et niveau (CL I-07)
  SELECT DISTINCT ON (cible, perimetre, periode) cible, perimetre, periode, numero_niveau, date_fin,
         perpetuel_ttc, perpetuel_ht, perpetuel_abs_ttc, source_id, seq
  FROM fiscal.cloture ORDER BY cible, perimetre, periode, date_fin DESC, seq DESC;
CREATE VIEW fiscal.v_controle_z AS                 -- recoupement SQL rapide (le contrôle probant est en Rust)
  SELECT c.source_id, c.seq, c.total_ttc AS z_ttc,
         (SELECT coalesce(sum(t.total_ttc),0) FROM fiscal.ticket t
           WHERE t.source_id = c.source_id AND t.seq BETWEEN c.seq_debut AND c.seq_fin) AS tickets_ttc
  FROM fiscal.cloture c WHERE c.perimetre = 'SOURCE' AND c.periode = 'J';
-- Aucune vue ni table « audit_events » [défaut D-INA-14].

-- ============ Droits (I-INA-02) ============
-- Générés par la migration pour CHAQUE table ET CHAQUE partition des schémas fiscal et referentiel
-- (l'accès direct à une partition contrôle les privilèges de la partition, pas ceux de la table mère) :
--   REVOKE UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER ON <t> FROM PUBLIC, caisse_app, caisse_lecture;
REVOKE ALL ON ALL TABLES IN SCHEMA fiscal, referentiel FROM PUBLIC;
GRANT USAGE ON SCHEMA fiscal, referentiel TO caisse_app, caisse_lecture;
GRANT SELECT, INSERT ON ALL TABLES IN SCHEMA fiscal, referentiel TO caisse_app;   -- sauf tete_* (ci-dessus)
GRANT SELECT ON ALL TABLES IN SCHEMA fiscal, referentiel TO caisse_lecture;
GRANT USAGE ON SCHEMA technique TO caisse_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA technique TO caisse_app;
ALTER DEFAULT PRIVILEGES FOR ROLE caisse_owner IN SCHEMA fiscal, referentiel
  REVOKE UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER ON TABLES FROM PUBLIC;
ALTER DEFAULT PRIVILEGES FOR ROLE caisse_owner IN SCHEMA fiscal, referentiel
  GRANT SELECT, INSERT ON TABLES TO caisse_app;
ALTER DEFAULT PRIVILEGES FOR ROLE caisse_owner IN SCHEMA fiscal, referentiel
  GRANT SELECT ON TABLES TO caisse_lecture;

-- ============ Paramètres (I-INA-02 ; ADR 0002) ============
ALTER ROLE caisse_app SET synchronous_commit = 'on';
ALTER ROLE caisse_app SET default_transaction_isolation = 'read committed';  -- le verrou de tête sérialise
ALTER ROLE caisse_app SET lock_timeout = '5s';     -- pas d'attente infinie sur une tête verrouillée
REVOKE SET ON PARAMETER synchronous_commit, session_replication_role FROM PUBLIC;   -- [à vérifier, PG ≥ 15]
-- Contrôle au démarrage du serveur : fsync = on, full_page_writes = on, synchronous_commit = on,
-- sinon refus de démarrer et JET ANOMALIE_INTEGRITE {nature: CONFIGURATION}.

-- ============ Blocage des modifications ============
CREATE FUNCTION fiscal.interdit() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  RAISE EXCEPTION 'Table append-only %.% : % interdit (LEG-INALT-01)',
                  TG_TABLE_SCHEMA, TG_TABLE_NAME, TG_OP;
END $$;
-- Pour chaque table de fiscal.* et referentiel.* (généré par la migration) :
--   CREATE TRIGGER t_no_upd_del BEFORE UPDATE OR DELETE ON <t> FOR EACH ROW EXECUTE FUNCTION fiscal.interdit();
--   CREATE TRIGGER t_no_trunc  BEFORE TRUNCATE ON <t> FOR EACH STATEMENT EXECUTE FUNCTION fiscal.interdit();
-- Les triggers sur une table partitionnée s'appliquent à ses partitions.

-- Présence des signatures exigées (la validité est vérifiée en Rust)
CREATE FUNCTION fiscal.verifier_presence_signatures() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE manquantes INTEGER; pol TEXT;
BEGIN
  SELECT e.politique_id INTO pol FROM fiscal.enregistrement e
   WHERE e.source_id = NEW.source_id AND e.seq = NEW.seq;
  IF pol IS NULL THEN
    RAISE EXCEPTION 'Enregistrement absent pour %/%', NEW.source_id, NEW.seq;
  END IF;
  SELECT count(*) INTO manquantes
  FROM jsonb_array_elements_text(
         (convert_from((SELECT document FROM fiscal.politique WHERE politique_id = pol),
                       'UTF8')::jsonb) -> 'algs_obligatoires') AS a(alg)
  WHERE NOT EXISTS (SELECT 1 FROM fiscal.signature s
                    WHERE s.source_id = NEW.source_id AND s.seq = NEW.seq
                      AND s.role = 'EMETTEUR' AND s.alg_id = a.alg::INTEGER);
  IF manquantes > 0 THEN
    RAISE EXCEPTION 'Signatures obligatoires absentes pour %/% (ADR 0001 règle 1)', NEW.source_id, NEW.seq;
  END IF;
  RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER t_signatures AFTER INSERT ON fiscal.chaine_index
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION fiscal.verifier_presence_signatures();

-- Miroirs JET obligatoires (§ 3.4.6, INV-INALT-04 ; INA § 3.9)
CREATE FUNCTION fiscal.exiger_miroir() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE attendu TEXT; nat TEXT;
BEGIN
  attendu := CASE NEW.type_enr
    WHEN 'SESSION_OUVERTURE' THEN 'SESSION_OUVERTE'
    WHEN 'SESSION_FERMETURE' THEN 'SESSION_FERMEE'
    WHEN 'MOUVEMENT_ESPECES' THEN 'MOUVEMENT_ESPECES'
    WHEN 'ARCHIVE'           THEN 'ARCHIVE'
    WHEN 'EXPORT'            THEN 'EXPORT'
    WHEN 'POLITIQUE'         THEN 'CRYPTO_POLITIQUE'
    WHEN 'CLOTURE'           THEN 'CLOTURE_EFFECTUEE'
    ELSE NULL END;
  IF NEW.type_enr = 'TICKET' THEN
    SELECT nature INTO nat FROM fiscal.ticket WHERE source_id = NEW.source_id AND seq = NEW.seq;
    IF nat IN ('ANNULATION','RETOUR') THEN attendu := 'CONTRE_PASSATION'; END IF;
  ELSIF NEW.type_enr = 'IMPRESSION' THEN
    SELECT nature INTO nat FROM fiscal.impression WHERE source_id = NEW.source_id AND seq = NEW.seq;
    attendu := CASE WHEN nat = 'DUPLICATA' THEN 'DUPLICATA'
                    WHEN nat IN ('ECHEC_IMPRESSION','ECHEC_ENVOI') THEN 'ECHEC_IMPRESSION' END;
  END IF;
  IF attendu IS NOT NULL AND NOT EXISTS (
       SELECT 1 FROM fiscal.jet j WHERE j.source_id = NEW.source_id AND j.code = attendu
          AND j.seq > NEW.seq AND j.refs @> jsonb_build_array(jsonb_build_object('seq', NEW.seq))) THEN
    RAISE EXCEPTION 'INV-INALT-04 : miroir JET % absent pour %/%', attendu, NEW.source_id, NEW.seq;
  END IF;
  RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER t_miroir AFTER INSERT ON fiscal.chaine_index
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION fiscal.exiger_miroir();

-- Référentiel : version tracée par un JET PARAM_* et contiguë (§ 3.5 règle 7 ; INA § 3.9)
CREATE FUNCTION referentiel.exiger_jet() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM fiscal.jet j
                  WHERE j.source_id = NEW.jet_source_id AND j.seq = NEW.jet_seq
                    AND j.code IN ('PARAM_MODIFIE','PARAM_FISCAL_MODIFIE')
                    AND j.details->>'hash_contenu' = encode(NEW.hash_contenu, 'hex')) THEN
    RAISE EXCEPTION 'version de référentiel sans JET PARAM_* correspondant (§ 2.3)';
  END IF;
  RETURN NULL;
END $$;
-- Pour chaque table referentiel.*_version (généré par la migration) :
--   CREATE CONSTRAINT TRIGGER t_jet AFTER INSERT ON referentiel.<t>_version
--     DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION referentiel.exiger_jet();
--   + trigger BEFORE INSERT de contiguïté : NEW.version = coalesce(max(version), 0) + 1 pour NEW.id,
--     sous SELECT … FOR UPDATE de la dernière version (ou verrou de la ligne parent pour la v1)

-- DDL bloqué hors migration (liste complétée, I-INA-03)
CREATE FUNCTION technique.bloquer_ddl() RETURNS event_trigger LANGUAGE plpgsql AS $$
BEGIN
  IF coalesce(current_setting('caisse.migration', true), 'off') <> 'on'
     OR NOT pg_has_role(session_user, 'caisse_owner', 'MEMBER') THEN
    RAISE EXCEPTION 'DDL interdit hors migration signée (%)', tg_tag;
  END IF;
END $$;
CREATE EVENT TRIGGER et_bloquer_ddl ON ddl_command_start
  WHEN TAG IN ('ALTER TABLE','DROP TABLE','DROP SCHEMA','ALTER SCHEMA','CREATE RULE','DROP TRIGGER',
               'ALTER TRIGGER','ALTER FUNCTION','DROP FUNCTION','CREATE OR REPLACE FUNCTION',
               'CREATE TRIGGER','CREATE TABLE','DROP INDEX','ALTER INDEX','CREATE POLICY','ALTER POLICY',
               'DROP POLICY','GRANT','REVOKE','ALTER DEFAULT PRIVILEGES','COMMENT','SECURITY LABEL',
               'DROP EVENT TRIGGER','ALTER EVENT TRIGGER')   -- [à vérifier : liste exacte des étiquettes admises]
  EXECUTE FUNCTION technique.bloquer_ddl();
-- Second event trigger ON sql_drop : journalise tout objet supprimé (même en migration) dans pgaudit ;
-- la migration l'inscrit au JET (MIGRATION_SCHEMA {objets_supprimes[]}).
-- pgaudit : pgaudit.log = 'ddl, role, misc_set' (tous) ; 'write, ddl, role, misc_set' pour tout rôle autre que
-- caisse_app ; audit objet via pgaudit.role = 'caisse_auditeur' ; log_min_error_statement = error ;
-- journaux déportés (syslog TLS) ; un observateur inscrit ACCES_BASE_ANORMAL au JET (INA § 3.7).
-- Rappel : un superuser contourne tout cela ; seule la cryptographie fait preuve (§ 2.3).
```

Remarques :
- `chaine_index` (non partitionné) garantit l'unicité globale `(source_id, seq)` que PostgreSQL ne peut pas imposer sur une table partitionnée dont la clé de partition ne fait pas partie de la contrainte. Il reste en ligne à vie (≈ 200 octets par enregistrement) : la chaîne reste vérifiable à travers une purge.
- Les tables de projection détaillées non reprises (`session_caisse` détaillée, `export_journal`, `ereporting_lot`, `einv_transmission`) suivent le même modèle.
- **Numérotation (ADR 0002, proposé ; [défaut D-INA-01])** : **jamais** de `SERIAL`, `IDENTITY` ni `SEQUENCE` pour `seq`, `num_doc`, `numero_niveau`, `rang_duplicata` ou une version de référentiel (trous possibles après `ROLLBACK`, valeurs en cache perdues à l'arrêt, ordre de `nextval` ≠ ordre de validation, `ALTER SEQUENCE … RESTART` possible). Pour les sources serveur et web, et pour l'ingestion d'un lot de poste, la transaction prend le **verrou de ligne** de la tête de la source par `fiscal.verrouiller_tete(source)` (`SELECT … FOR UPDATE` sur `fiscal.tete_chaine`), lit la tête et les compteurs, alloue `seq = dernier_seq + 1`, `num_doc = dernier_num_doc + 1` ; le trigger `t_contiguite` revérifie la contiguïté et le chaînage, `t_avancer_tete` avance le registre dans la même transaction. Isolement `READ COMMITTED` (le verrou sérialise les écritures d'une même source ; deux sources n'entrent jamais en conflit), `lock_timeout = 5s`. Ordre de verrouillage fixe : **source du poste → `SRV-<etab>` → `SRV-A`**. Le verrou consultatif `pg_advisory_xact_lock(hashtext(source_id))` et l'isolement `SERIALIZABLE` de la r1 sont **écartés** (I-INA-01 ; motifs dans l'ADR 0002 : verrou respecté seulement si chaque chemin de code le prend, collisions de `hashtext`, aucune vérification par la base).
- Les identifiants `IDENTITY` de `quarantaine` et des tables techniques ne sont pas des numéros fiscaux.
- **Partitions** créées **24 mois à l'avance** par `caisse_migration` (pas de DDL par l'application) ; alerte s'il reste moins de 3 mois (I-INA-03) ; les triggers d'instruction `TRUNCATE` sont créés **en plus sur chaque partition** (`fiscal.proteger_partition`, migration 0009) : vérifié sur PostgreSQL 18, ils ne sont pas clonés.
- **Empreinte du schéma** (I-INA-04, INA § 3.8) : chaque version du logiciel embarque l'empreinte SHA-512 attendue d'une description canonique du schéma fiscal (tables, colonnes, contraintes, index uniques, triggers et leur état `tgenabled = 'O'`, fonctions fiscales `prosrc` / `prosecdef`, event triggers, privilèges `relacl`, propriétaires) ; calcul au démarrage, toutes les heures et avant chaque clôture ou archive ; écart → JET `ANOMALIE_INTEGRITE {nature: SCHEMA}` et blocage des écritures fiscales (INV-INALT-12).
- RLS : optionnelle, désactivée au MVP, uniquement pour la confidentialité par établissement, jamais restrictive pour `caisse_lecture` de l'administration **[défaut D-INA-13]**.
- La base formation a **le même schéma**, avec `CHECK (mode = 'FORMATION')` propre à cette base (CL § 14.1).

### 3.7 DDL SQLite (poste)

**Configuration** (I-INA-05, INA § 3.10) : `PRAGMA journal_mode = WAL` ; `PRAGMA synchronous = FULL` (en WAL, synchronise le WAL à chaque validation) ; `PRAGMA foreign_keys = ON` ; `PRAGMA secure_delete = ON` (utile pour `technique.db`) ; `PRAGMA trusted_schema = OFF` ; `PRAGMA cell_size_check = ON` ; `PRAGMA locking_mode = EXCLUSIVE` **[défaut D-INA-03]** (aucun autre processus ne peut ouvrir le fichier pendant que la caisse tourne ; sauvegarde par l'API de sauvegarde SQLite dans le processus) ; `PRAGMA application_id` = constante du projet (refus d'ouvrir un autre fichier) ; `PRAGMA user_version` = version du schéma ; `SQLITE_DBCONFIG_DEFENSIVE` activé et `SQLITE_DBCONFIG_TRUSTED_SCHEMA` désactivé (`rusqlite::Connection::set_db_config`) ; `wal_checkpoint(TRUNCATE)` à l'arrêt propre ; fichier propriété du compte de service de la caisse, `caisse-signer` sous un autre compte. Tables `STRICT` (SQLite ≥ 3.37). `rusqlite` 0.44.0 (feature `bundled`).

**Authorizer** (couche 2 du poste, INA § 3.11) installé sur toutes les connexions au fichier fiscal : refus de `SQLITE_UPDATE` / `SQLITE_DELETE` sur toute table fiscale, de `SQLITE_DROP_*`, `SQLITE_ALTER_TABLE`, `SQLITE_CREATE_TRIGGER`, `SQLITE_DROP_TRIGGER`, `SQLITE_ATTACH`, `SQLITE_DETACH`, des `PRAGMA` en écriture hors liste blanche ; `SQLITE_INSERT` seulement pendant une transaction ouverte par `FiscalStore`. Les migrations utilisent une connexion distincte ouverte par le binaire de migration signé (JET `MIGRATION_SCHEMA`) **[à vérifier : feature Cargo et signature de `Connection::authorizer` dans rusqlite 0.44]**.

**Allocation** : toute écriture fiscale se fait dans une transaction `BEGIN IMMEDIATE` (verrou d'écriture pris **avant** la lecture de la tête), qui alloue `seq` et `num_doc` depuis la chaîne elle-même ; le trigger `enregistrement_contiguite` revérifie (ADR 0002, § 6.2).

```sql
CREATE TABLE source (source_id TEXT PRIMARY KEY, nature TEXT NOT NULL, siren TEXT NOT NULL,
  etab_id TEXT NOT NULL, libelle TEXT NOT NULL, genese_hash BLOB NOT NULL CHECK (length(genese_hash)=64),
  enrole_le INTEGER NOT NULL, source_precedente TEXT) STRICT;
CREATE TABLE certificat (key_id BLOB PRIMARY KEY CHECK (length(key_id)=64), pki TEXT NOT NULL,
  alg_id INTEGER NOT NULL, usage TEXT NOT NULL, source_id TEXT, emetteur_key_id BLOB,
  cert_der BLOB NOT NULL, valide_du INTEGER NOT NULL, valide_au INTEGER NOT NULL) STRICT;
CREATE TABLE politique (politique_id TEXT PRIMARY KEY, valide_depuis INTEGER NOT NULL,
  document BLOB NOT NULL, hash BLOB NOT NULL CHECK (length(hash)=64)) STRICT;

CREATE TABLE enregistrement (
  source_id TEXT NOT NULL, seq INTEGER NOT NULL CHECK (seq >= 1),
  type_enr TEXT NOT NULL, num_doc INTEGER NOT NULL CHECK (num_doc >= 1),
  hash_alg INTEGER NOT NULL CHECK (hash_alg = 1), canon_v INTEGER NOT NULL,
  politique_id TEXT NOT NULL REFERENCES politique,
  prev_hash BLOB NOT NULL CHECK (length(prev_hash)=64),
  prev_type_hash BLOB CHECK (prev_type_hash IS NULL OR length(prev_type_hash)=64),
  hash BLOB NOT NULL UNIQUE CHECK (length(hash)=64),
  canon BLOB NOT NULL,
  date_metier TEXT NOT NULL, horodatage_ms INTEGER NOT NULL, tz_min INTEGER NOT NULL,
  version_logicielle TEXT NOT NULL,
  PRIMARY KEY (source_id, seq),
  UNIQUE (source_id, type_enr, num_doc)
) STRICT, WITHOUT ROWID;

CREATE TABLE signature (
  source_id TEXT NOT NULL, seq INTEGER NOT NULL, idx INTEGER NOT NULL,
  role TEXT NOT NULL, alg_id INTEGER NOT NULL, key_id BLOB NOT NULL REFERENCES certificat,
  valeur BLOB NOT NULL,
  PRIMARY KEY (source_id, seq, idx),
  FOREIGN KEY (source_id, seq) REFERENCES enregistrement (source_id, seq)
) STRICT, WITHOUT ROWID;

-- Report de tête et des compteurs d'un segment (fichier par exercice, I-INA-05) : une seule ligne, insérée à la création
CREATE TABLE segment_genese (
  source_id TEXT PRIMARY KEY,
  seq_depart INTEGER NOT NULL CHECK (seq_depart >= 0),          -- dernier seq du segment précédent (0 = genèse)
  hash_depart BLOB NOT NULL CHECK (length(hash_depart) = 64),   -- son hash (ou genèse)
  compteurs_depart TEXT NOT NULL,                               -- JSON canonique {type: [num_doc, hash]}
  segment_precedent TEXT,                                       -- nom du fichier précédent
  cree_le_ms INTEGER NOT NULL
) STRICT;

-- Contiguïté de la chaîne (sous BEGIN IMMEDIATE, aucune autre écriture n'est possible)
CREATE TRIGGER enregistrement_contiguite BEFORE INSERT ON enregistrement
BEGIN
  SELECT RAISE(ABORT, 'INV-01 : seq ou prev_hash inattendu')
   WHERE NEW.seq <> coalesce((SELECT max(seq) FROM enregistrement WHERE source_id = NEW.source_id),
                             (SELECT seq_depart FROM segment_genese WHERE source_id = NEW.source_id)) + 1
      OR NEW.prev_hash <> coalesce((SELECT hash FROM enregistrement WHERE source_id = NEW.source_id
                                     ORDER BY seq DESC LIMIT 1),
                                   (SELECT hash_depart FROM segment_genese WHERE source_id = NEW.source_id));
  SELECT RAISE(ABORT, 'INV-02 : num_doc inattendu')
   WHERE NEW.num_doc <> coalesce(
           (SELECT max(num_doc) FROM enregistrement
             WHERE source_id = NEW.source_id AND type_enr = NEW.type_enr),
           (SELECT json_extract(compteurs_depart, '$.' || NEW.type_enr || '[0]')
              FROM segment_genese WHERE source_id = NEW.source_id),
           0) + 1;
END;

-- Projections locales (rapports, réimpression, Z) : mêmes colonnes que PostgreSQL, types SQLite
CREATE TABLE ticket (source_id TEXT NOT NULL, seq INTEGER NOT NULL, numero TEXT NOT NULL UNIQUE,
  nature TEXT NOT NULL CHECK (nature IN ('VENTE','ANNULATION','RETOUR')), forme TEXT NOT NULL,
  type_correction TEXT CHECK (type_correction IN
       ('ANNULATION_TOTALE','RETOUR_PARTIEL','RETOUR_ECHANGE','CORRECTION_REGLEMENT','REEMISSION')),
  ref_source_id TEXT, ref_seq INTEGER, ref_hash BLOB CHECK (ref_hash IS NULL OR length(ref_hash) = 64),
  lien_seq INTEGER, motif_code TEXT, motif TEXT, operateur_id TEXT NOT NULL, responsable_id TEXT,
  session_seq INTEGER NOT NULL, date_metier TEXT NOT NULL, horodatage_ms INTEGER NOT NULL,
  total_ht INTEGER NOT NULL, total_tva INTEGER NOT NULL, total_ttc INTEGER NOT NULL,
  hors_ligne INTEGER NOT NULL CHECK (hors_ligne IN (0,1)),
  origine_periode_close INTEGER NOT NULL DEFAULT 0 CHECK (origine_periode_close IN (0,1)),
  PRIMARY KEY (source_id, seq), FOREIGN KEY (source_id, seq) REFERENCES enregistrement,
  CHECK (total_ttc = total_ht + total_tva),
  CHECK ((nature = 'VENTE' AND total_ttc >= 0) OR (nature IN ('ANNULATION','RETOUR') AND total_ttc <= 0)),
  CHECK ((nature = 'VENTE') = (type_correction IS NULL OR type_correction = 'REEMISSION')),
  CHECK ((ref_seq IS NULL) = (type_correction IS NULL)),
  CHECK ((ref_seq IS NULL) = (ref_hash IS NULL)),
  CHECK (type_correction IS NULL OR motif_code IS NOT NULL)) STRICT;
CREATE TABLE ticket_ligne (source_id TEXT NOT NULL, seq INTEGER NOT NULL, num INTEGER NOT NULL,
  article_id BLOB, article_version INTEGER, libelle TEXT NOT NULL CHECK (length(libelle) > 0),
  quantite_milli INTEGER NOT NULL, pu_ttc INTEGER NOT NULL, pu_ht INTEGER NOT NULL,
  remise_ttc INTEGER NOT NULL, taux_tva_bp INTEGER NOT NULL, total_ht INTEGER NOT NULL,
  total_tva INTEGER NOT NULL, total_ttc INTEGER NOT NULL,
  ref_num INTEGER, prix_modifie INTEGER NOT NULL DEFAULT 0, prix_reference INTEGER,
  regime TEXT NOT NULL DEFAULT 'CA' CHECK (regime = 'CA'),          -- [défaut D-CLO-04]
  PRIMARY KEY (source_id, seq, num), FOREIGN KEY (source_id, seq) REFERENCES ticket) STRICT;
CREATE TABLE ticket_tva (source_id TEXT NOT NULL, seq INTEGER NOT NULL, taux_tva_bp INTEGER NOT NULL,
  base_ht INTEGER NOT NULL, tva INTEGER NOT NULL, ttc INTEGER NOT NULL,
  PRIMARY KEY (source_id, seq, taux_tva_bp)) STRICT;
CREATE TABLE reglement (source_id TEXT NOT NULL, seq INTEGER NOT NULL, num INTEGER NOT NULL,
  moyen TEXT NOT NULL, montant INTEGER NOT NULL, rendu INTEGER NOT NULL, ref_externe TEXT,
  tentative_seq INTEGER, PRIMARY KEY (source_id, seq, num)) STRICT;
CREATE TABLE paiement_tentative (source_id TEXT NOT NULL, seq INTEGER NOT NULL, phase TEXT NOT NULL,
  initiale_seq INTEGER, moyen TEXT NOT NULL, montant INTEGER NOT NULL, terminal_ref TEXT,
  code_reponse TEXT, PRIMARY KEY (source_id, seq)) STRICT;
CREATE TABLE ticket_remise (source_id TEXT NOT NULL, seq INTEGER NOT NULL, num INTEGER NOT NULL,
  libelle TEXT NOT NULL, montant_ttc INTEGER NOT NULL, ventilation TEXT NOT NULL,
  PRIMARY KEY (source_id, seq, num)) STRICT;
CREATE TABLE justificatif_provisoire (source_id TEXT NOT NULL, seq INTEGER NOT NULL,
  numero TEXT NOT NULL UNIQUE, precedent_seq INTEGER, operateur_id TEXT NOT NULL,
  date_metier TEXT NOT NULL, horodatage_ms INTEGER NOT NULL,
  total_ht INTEGER NOT NULL, total_tva INTEGER NOT NULL, total_ttc INTEGER NOT NULL,
  PRIMARY KEY (source_id, seq), FOREIGN KEY (source_id, seq) REFERENCES enregistrement,
  CHECK (total_ttc = total_ht + total_tva)) STRICT;
CREATE TABLE impression (source_id TEXT NOT NULL, seq INTEGER NOT NULL,
  doc_source_id TEXT NOT NULL, doc_seq INTEGER NOT NULL, doc_hash BLOB NOT NULL CHECK (length(doc_hash) = 64),
  nature TEXT NOT NULL, rang_duplicata INTEGER, canal TEXT NOT NULL, motif_code TEXT, motif TEXT,
  operateur_id TEXT NOT NULL, responsable_id TEXT, PRIMARY KEY (source_id, seq),
  CHECK ((nature = 'DUPLICATA') = (rang_duplicata IS NOT NULL))) STRICT;
CREATE TABLE jet (source_id TEXT NOT NULL, seq INTEGER NOT NULL, code TEXT NOT NULL,
  code_v INTEGER NOT NULL DEFAULT 1, gravite TEXT NOT NULL, operateur_id TEXT, responsable_id TEXT,
  session_seq INTEGER, refs TEXT NOT NULL DEFAULT '[]', miroir_de_seq INTEGER,
  date_metier TEXT NOT NULL, horodatage_ms INTEGER NOT NULL, details TEXT NOT NULL,
  PRIMARY KEY (source_id, seq)) STRICT;
CREATE TABLE session_caisse (source_id TEXT NOT NULL, seq INTEGER NOT NULL, type_enr TEXT NOT NULL,
  ouverture_seq INTEGER, nature TEXT, montant INTEGER, motif TEXT, operateur_id TEXT NOT NULL,
  detail TEXT NOT NULL, PRIMARY KEY (source_id, seq)) STRICT;
-- Clôtures de la source (J/M/A) : CL § 14.2 (I-08)
CREATE TABLE cloture (
  source_id TEXT NOT NULL, seq INTEGER NOT NULL,
  periode TEXT NOT NULL CHECK (periode IN ('J','M','A')),
  numero_niveau INTEGER NOT NULL,                   -- CL § 14.2 « numero » : nom aligné sur PostgreSQL
  declenchement TEXT NOT NULL, exercice_id TEXT NOT NULL, moteur_v INTEGER NOT NULL,
  date_debut TEXT NOT NULL, date_fin TEXT NOT NULL,
  seq_debut INTEGER, seq_fin INTEGER, hash_fin BLOB, -- J seulement
  merkle_racine BLOB NOT NULL CHECK (length(merkle_racine) = 64),
  total_ht INTEGER NOT NULL, total_tva INTEGER NOT NULL, total_ttc INTEGER NOT NULL,
  total_encaisse_net INTEGER NOT NULL,
  cumul_mois_ttc INTEGER, cumul_exercice_ttc INTEGER,
  perpetuel_ttc INTEGER NOT NULL, perpetuel_ht INTEGER NOT NULL, perpetuel_tva INTEGER NOT NULL,
  perpetuel_abs_ttc INTEGER NOT NULL, perpetuel_ventes_ttc INTEGER NOT NULL,
  perpetuel_annulations_ttc INTEGER NOT NULL, perpetuel_retours_ttc INTEGER NOT NULL,
  perpetuel_nb_tickets INTEGER NOT NULL,
  precedente_seq INTEGER, precedente_hash BLOB,
  PRIMARY KEY (source_id, seq),
  UNIQUE (periode, date_debut),
  FOREIGN KEY (source_id, seq) REFERENCES enregistrement (source_id, seq),
  CHECK (total_ttc = total_ht + total_tva),
  CHECK (perpetuel_abs_ttc >= abs(perpetuel_ttc)),
  CHECK ((periode = 'J') = (seq_debut IS NOT NULL AND seq_fin IS NOT NULL AND hash_fin IS NOT NULL))
) STRICT;
CREATE TABLE cloture_ventilation (source_id TEXT NOT NULL, seq INTEGER NOT NULL, axe TEXT NOT NULL,
  cle TEXT NOT NULL, nb INTEGER NOT NULL, ht INTEGER, tva INTEGER, ttc INTEGER NOT NULL,
  encaisse INTEGER, rendu INTEGER,
  PRIMARY KEY (source_id, seq, axe, cle), FOREIGN KEY (source_id, seq) REFERENCES cloture) STRICT;
CREATE TABLE cloture_inclusion (source_id TEXT NOT NULL, seq INTEGER NOT NULL, rang INTEGER NOT NULL,
  inc_seq INTEGER NOT NULL, inc_hash BLOB NOT NULL CHECK (length(inc_hash) = 64),
  PRIMARY KEY (source_id, seq, rang), UNIQUE (inc_seq),       -- un Z dans une seule M, une M dans une seule A
  FOREIGN KEY (source_id, seq) REFERENCES cloture) STRICT;
CREATE TABLE cloture_plage (source_id TEXT NOT NULL, seq INTEGER NOT NULL, type_enr TEXT NOT NULL,
  num_de INTEGER NOT NULL, num_a INTEGER NOT NULL, PRIMARY KEY (source_id, seq, type_enr)) STRICT;
-- Accusés de réception serveur (preuve de dépôt, append-only)
CREATE TABLE accuse (lot_seq INTEGER PRIMARY KEY, seq_fin INTEGER NOT NULL, hash_fin BLOB NOT NULL,
  recu_le_ms INTEGER NOT NULL, accuse_canon BLOB NOT NULL, signatures BLOB NOT NULL) STRICT;

-- Référentiel local versionné (ajout seul)
CREATE TABLE ref_version (domaine TEXT NOT NULL, objet_id BLOB NOT NULL, version INTEGER NOT NULL,
  contenu BLOB NOT NULL, hash_contenu BLOB NOT NULL CHECK (length(hash_contenu) = 64),
  PRIMARY KEY (domaine, objet_id, version)) STRICT, WITHOUT ROWID;
CREATE TABLE ref_jeu (jeu_hash BLOB PRIMARY KEY CHECK (length(jeu_hash) = 64),
  recu_le_ms INTEGER NOT NULL, applique_seq INTEGER,            -- seq du JET REFERENTIEL_APPLIQUE
  membres BLOB NOT NULL) STRICT;                                 -- liste canonique (domaine, id, version)

-- Interdictions : générées par la migration pour CHAQUE table du fichier fiscal (liste exhaustive) :
-- source, certificat, politique, enregistrement, signature, ticket, ticket_ligne, ticket_tva, ticket_remise,
-- reglement, justificatif_provisoire, paiement_tentative, impression, jet, session_caisse, cloture,
-- cloture_ventilation, cloture_inclusion, cloture_plage, accuse, segment_genese, ref_version, ref_jeu
CREATE TRIGGER enregistrement_no_upd BEFORE UPDATE ON enregistrement
  BEGIN SELECT RAISE(ABORT, 'append-only (LEG-INALT-01)'); END;
CREATE TRIGGER enregistrement_no_del BEFORE DELETE ON enregistrement
  BEGIN SELECT RAISE(ABORT, 'append-only (LEG-INALT-01)'); END;
-- (même paire de triggers <t>_no_upd / <t>_no_del pour chaque table de la liste)
-- SQLite n'a pas de TRUNCATE : « DELETE FROM t » sans WHERE est soumis aux triggers DELETE.

-- Seule zone mutable, hors périmètre de preuve, dans un FICHIER SÉPARÉ technique.db (catégorie C, INA § 2.4)
--   sync_etat(source_id, dernier_seq_acquitte, dernier_hash_acquitte)
--   arret_propre(drapeau, horodatage)    -- détection d'arrêt anormal
--   reserve_disque(chemin, octets)       -- fichier de lest (§ 6.5)
--   commande_ouverte, commande_ligne     -- paniers, tables, ventes en attente (non fiscaux)
--   cache_etat                           -- état de la machine à états de la source (recalculé au démarrage)
--   file_impression                      -- travaux d'impression en attente
-- + fichier incidents.ring (hors SQLite, 4 Mo pré-alloués, § 6.3)
```

Le fichier formation (`ecole-<source>.db`, sources `F-*`) a **le même schéma** et les mêmes protections.

**Segmentation locale** : le poste ne fait jamais de `DELETE`. Il ouvre un **fichier par exercice** (`fiscal-<source>-<exercice>.db`) ; la tête de chaîne **et les compteurs `num_doc`** sont reportés dans le nouveau fichier par la ligne `segment_genese` (le premier enregistrement chaîne sur le dernier hash du précédent), ainsi que **la dernière clôture de chaque niveau (J, M, A)** (pour `precedente` et les perpétuels, CL I-08). Un ancien fichier n'est supprimé (suppression de fichier, tracée au JET `PURGE` local) que lorsque : (a) le serveur a acquitté tout son contenu (`accuse`), (b) la clôture d'exercice serveur correspondante est contre-signée, (c) un délai local de conservation est écoulé (par défaut 13 mois **[décision D-11]**). La conservation légale est assurée par le serveur (LEG-CONS-04).

**Vérification au démarrage** (INA § 3.13) : configuration et `application_id` ; `quick_check` (et `integrity_check` après un arrêt anormal et chaque semaine), `foreign_key_check` ; empreinte du schéma (triggers présents et identiques) ; chaîne depuis le dernier Z (au moins 1 000 enregistrements) ; anti-retour (tête ≥ dernier ACK, tête = ou + 1 par rapport à l'état de `caisse-signer`, compteur TPM NV) ; puis JET `SIGNATURE_ORPHELINE` éventuel, `DEMARRAGE`, `VERSION_LOGICIEL` éventuel, `VERIFICATION_INTEGRITE`. Échec → état `BLOQUE` (§ 6.3).

---

## 4. Canonicalisation, chaînage, Merkle, politiques de vérification

### 4.1 Canonicalisation `canon_v = 1`

Choix : **JSON canonique RFC 8785 (JCS)**, restreint. Raisons : lisible par un contrôleur avec un éditeur de texte (format ouvert, LEG-ARCH-03), spécification publique stable, implémentation Rust permissive (`serde_json_canonicalizer` 0.4.1, MIT), réutilisable tel quel dans l'archive JSONL. Le CBOR déterministe (RFC 8949 § 4.2) est plus compact mais illisible sans outil : écarté pour la preuve.

Règles (implémentées dans `tilo-fiscal::canon::v1`, figées pour toujours une fois publiées) :
1. Une structure Rust **dédiée** par type d'enregistrement (`TicketCanonV1`…), distincte du modèle de stockage, `#[serde(deny_unknown_fields)]`. Champ racine `"t"` = type, `"v"` = 1.
2. Noms de champs ASCII `snake_case`, fixes ; ordre imposé par JCS (tri UTF-16 des clés).
3. **Aucun flottant.** Entiers uniquement, bornés à `|n| ≤ 2^53 − 1` (au-delà, erreur de canonicalisation, jamais d'arrondi) : JCS sérialise les nombres comme des doubles IEEE 754, la borne garantit l'exactitude. 2^53 centimes ≈ 90 000 milliards d'euros : suffisant pour les totaux perpétuels.
4. Chaînes normalisées **Unicode NFC** (`unicode-normalization` 0.1.26) **avant** canonicalisation ; caractères de contrôle C0/C1 interdits (tabulations et sauts de ligne compris) ; longueur maximale par champ (libellé : 200 caractères).
5. Pas de `null` : un champ optionnel absent est **omis** ; un tableau vide est écrit `[]` s'il est obligatoire.
6. Dates : chaîne RFC 3339 UTC à la milliseconde `2027-01-15T10:42:07.123Z` + `tz_min` entier ; date métier `YYYY-MM-DD`.
7. Octets (hash, références) : hexadécimal minuscule.
8. Énumérations : chaînes majuscules d'une liste fermée versionnée.
9. Test de stabilité : chaque type a des **vecteurs canoniques figés** (instantanés `insta`) qui ne peuvent jamais changer pour `canon_v = 1` ; toute évolution crée `canon_v = 2`, les deux restant vérifiables indéfiniment.

Aligner la liste des champs sur le référentiel de certification **avant** de figer `canon_v = 1` **[à vérifier NF525/LNE : liste et ordre éventuellement imposés]**. Le canonicaliseur est un trait versionné (§ 12.2) : un format imposé (concaténation de champs) pourrait devenir `canon_v = 2` sans casser l'existant.

### 4.2 Séparation de domaine et encodage du cadre

Toutes les entrées de hash et de signature commencent par une **étiquette de domaine** ASCII terminée par `0x00` et sont encodées en **TLV binaire à longueurs explicites** (gros-boutiste) : aucune ambiguïté de concaténation.

| Étiquette | Usage |
|---|---|
| `FR-TILO/ENR/1\0` | hash d'un enregistrement réel |
| `FR-TILO/GENESE/1\0` | hash de genèse d'une source |
| `FR-TILO/SIG/1\0` | message signé (TBS) |
| `FR-TILO/MERKLE-FEUILLE/1\0`, `FR-TILO/MERKLE-NOEUD/1\0` | arbres de Merkle |
| `FR-TILO/MERKLE-VIDE/1\0` | racine d'un arbre vide (§ 4.4 ; utilisée en r1 sans figurer dans ce tableau) |
| `FR-TILO/MANIFESTE/1\0` | TBS du manifeste d'archive (`TBS_manifeste`, § 10.1) |
| `FR-TILO/ARCHIVE/1\0` | **ajout (AR § 22)** : TBS du **sceau externe du fichier ZIP complet** (`TBS_archive`, § 10.1) |
| `FR-TILO/CHIFFRE/1\0` | **ajout (AR § 22)** : information HKDF-SHA-512 de l'option de chiffrement d'archive **[décision D-A10]** |
| `FR-TILO/CLE/1` | AAD du chiffrement AES-256-GCM de la graine ML-DSA du poste (§ 5.4.3) |
| `FR-TILO-ECOLE/…` | **toutes** les étiquettes ci-dessus, préfixe distinct en mode formation (§ 9), y compris `FR-TILO-ECOLE/ARCHIVE/1\0` et `FR-TILO-ECOLE/CHIFFRE/1\0` |

Notation : `be16(x)`, `be64(x)` entiers gros-boutistes ; `lv16(b) = be16(len(b)) ‖ b` ; `lv32(b) = be32(len(b)) ‖ b`.

### 4.3 Algorithme de chaînage

```text
ENTRÉES : en-tête H (source_id, seq, type_enr, num_doc, hash_alg=1, canon_v, politique_id,
          prev_hash, prev_type_hash?), canon C (octets)

genese(source) =
  SHA-512( "FR-TILO/GENESE/1\0"
           ‖ lv16(siren) ‖ lv16(source_id) ‖ lv16(nature)
           ‖ lv16(key_id_pq_enrolement) ‖ lv16(key_id_cl_enrolement)
           ‖ lv16(hash_tete_source_precedente | vide) )        // reprise après remplacement

cadre(H, C) =
     "FR-TILO/ENR/1\0"
  ‖ be16(hash_alg) ‖ be16(canon_v)
  ‖ lv16(source_id) ‖ be64(seq)
  ‖ lv16(type_enr)  ‖ be64(num_doc)
  ‖ lv16(politique_id)
  ‖ lv16(prev_hash)                                 // 64 octets ; genese(source) si seq = 1
  ‖ lv16(prev_type_hash | vide)                     // vide si premier de son type
  ‖ lv32(C)

hash(H, C) = SHA-512( cadre(H, C) )

TBS(sig) =                                          // message signé, ML-DSA-87 pur, ctx vide
     "FR-TILO/SIG/1\0"
  ‖ be16(alg_id) ‖ lv16(key_id) ‖ lv16(role)
  ‖ be16(hash_alg) ‖ lv16(hash(H, C))
  ‖ lv16(politique_id)

sig_pq = ML-DSA-87.Sign(sk_pq, TBS(alg=0x0101), ctx = "")       // hedged (aléa) par défaut
sig_cl = ECDSA-P384-SHA384.Sign(sk_cl, TBS(alg=0x0201))         // r‖s, 96 octets
```

Choix et justifications :
- **Une seule chaîne par source**, tous types confondus : ordre total prouvable (un `PARAM_FISCAL_MODIFIE` précède ou suit une vente), un seul hash de tête à ancrer, synchronisation simple. Les **compteurs `num_doc` sans trou par type** fournissent la numérotation des tickets, Z, factures ; `prev_type_hash` donne en plus une chaîne par type si le référentiel l'exige.
- **On signe le hash dans un TBS structuré**, pas le canon brut : la signature reste vérifiable depuis le seul hash (preuves Merkle, squelette de chaîne après purge). C'est **ML-DSA pur** sur un message court qui contient un condensat, et **pas** HashML-DSA (variante à OID distinct, interdite par l'ADR). **[à vérifier auprès du certificateur : acceptation de ce schéma « signature d'un condensat encadré »]**.
- **Contexte ML-DSA vide** : la séparation de domaine est dans le TBS, ce qui reste portable entre implémentations (certaines API n'exposent pas le contexte **[à vérifier pour aws-lc-rs]**).
- **ML-DSA hedged** (aléatoire, mode par défaut de FIPS 204) : protège contre les attaques par fautes ; les tests utilisent le mode déterministe pour les vecteurs connus.
- Le TBS inclut `alg_id`, `key_id` et `role` : une signature ne peut pas être réattribuée à une autre clé, un autre algorithme ou un autre rôle.

Vérification d'un enregistrement `n` (ingestion serveur, job périodique, `tilo-verify`) :
1. `seq_n = seq_{n-1} + 1` ; `prev_hash_n = hash_{n-1}` (ou genèse) ; `num_doc` contigu par type ; `prev_type_hash` cohérent.
2. `canon` se re-sérialise à l'identique (le canon est lui-même canonique) ; schéma `canon_v` valide ; colonnes extraites = canon ; projection relationnelle re-canonicalisée = canon.
3. `hash` recalculé = `hash` stocké.
4. Signatures exigées par la politique déclarée présentes et valides, certificats valides à la date (§ 4.5), non révoqués avant la contre-signature serveur ou l'ancrage qui couvre l'enregistrement.
5. Invariants métier par le moteur unique (§ 8.4) : sommes des lignes, TVA, règlements, sessions, clôtures.
6. Monotonie temporelle : `horodatage_n ≥ horodatage_{n-1} − tolérance`, sinon il faut un JET `HEURE_CORRIGEE` intercalé.

Toute anomalie → JET `ANOMALIE_INTEGRITE` (serveur) avec le détail, **aucune correction automatique**.

### 4.4 Arbres de Merkle SHA-512 (clôtures, lots, ancrages)

Construction inspirée de RFC 6962 (arbre non équilibré, découpage à la plus grande puissance de 2 inférieure), avec SHA-512 et étiquettes de domaine :

```text
feuille(h)   = SHA-512("FR-TILO/MERKLE-FEUILLE/1\0" ‖ h)          // h = hash d'un enregistrement
noeud(g, d)  = SHA-512("FR-TILO/MERKLE-NOEUD/1\0" ‖ g ‖ d)
MTH([])      = SHA-512("FR-TILO/MERKLE-VIDE/1\0")
MTH([h])     = feuille(h)
MTH(D[0..n]) = noeud(MTH(D[0..k]), MTH(D[k..n])),  k = plus grande puissance de 2 < n
```

| Arbre | Feuilles | Inscrit dans |
|---|---|---|
| Clôture J d'une source | hashes `[seq_debut..seq_fin]` de la source | enregistrement `CLOTURE` |
| Clôture M / A (source) | hashes des clôtures inférieures incluses, dans l'ordre de leurs numéros | `CLOTURE` M / A |
| Clôture J d'établissement | **hashes des Z de source inclus**, ordre `(source_id, numero_niveau)` (rattrapages compris) (CL I-12) | `CLOTURE` J-etab |
| Clôtures M / A d'établissement, A d'assujetti | hashes des clôtures inférieures incluses, ordre `(source_id, numero_niveau)` | `CLOTURE` |
| Lot d'ingestion | hashes du lot | `LOT_INGESTION` (contre-signature) |
| Ancrage quotidien | hash de tête de chaque source + hash de chaque clôture du jour (ordre trié par `source_id`) | `ANCRAGE` + jeton RFC 3161 |
| Archive (**deux niveaux**, AR § 8.2) | niveau 1 : par source, MTH des hashes `[seq_debut..seq_fin]` dans l'ordre des `seq` (racine de source) ; niveau 2 : MTH des racines de source triées par `source_id` (octets UTF-8) | manifeste (`merkle_racine_archive`), enregistrement `ARCHIVE`, `fiscal.archive_couverture` |

Implémentation interne (≈ 150 lignes dans `tilo-fiscal::merkle`) plutôt que `ct-merkle` 0.3.0 : éviter une dépendance pour une fonction aussi critique et garder la maîtrise de la séparation de domaine. Preuves d'inclusion et de cohérence fournies par `tilo-verify` (« ce ticket est dans l'archive 2027 » : chemin dans l'arbre de la source + chemin de la source dans l'arbre de l'archive ; « ce Z est dans la clôture d'établissement du jour »).

### 4.5 Politiques de scellement et de vérification versionnées

Une **politique** est un document JSON canonique, signé par la clé `POLITIQUE` de l'éditeur (ML-DSA-87 + P-384), publié comme enregistrement `POLITIQUE` et inscrit au JET (`CRYPTO_POLITIQUE`). Exemple :

```json
{"id":"POL-FR-2027-1","valide_depuis":"2027-01-01T00:00:00.000Z",
 "hash_algs":[1],"canon_versions":[1],
 "algs_obligatoires":[257,513],
 "algs_acceptes":[257,513],
 "racines":{"PQ":["<key_id racine PQ>"],"CL":["<key_id racine CL>"]},
 "ecole":false,
 "tolerance_horloge_s":120,
 "notes":"Double signature parallèle ML-DSA-87 + ECDSA P-384 (ADR 0001)"}
```

Règles :
1. Chaque enregistrement déclare `politique_id` **dans son en-tête haché** → pas de rétrogradation par retrait de signature (M6).
2. **Monotonie** : pour une source, la politique déclarée ne peut pas être antérieure à la dernière politique déjà utilisée par cette source ni à celle en vigueur à la date de l'enregistrement.
3. Le vérificateur évalue chaque enregistrement **sous sa politique déclarée**, puis applique une **politique de lecture** courante qui peut déclasser un algorithme (exemple vers 2031+ : « ECDSA P-384 non probant ; la preuve repose sur ML-DSA-87, les contre-signatures et les Evidence Records ») sans rien réécrire.
4. Feuille de route prévisionnelle : `POL-FR-2027-1` (ML-DSA-87 + P-384 obligatoires) → `POL-FR-2031-x` (ML-DSA-87 obligatoire, P-384 facultatif) selon CNSA 2.0 et le référentiel fiscal. Chaque changement : ADR + JET `CRYPTO_POLITIQUE` + évaluation d'une nouvelle justification (ADR 0001 règle 5, LEG-VERS-01).
5. Si un algorithme devient faible **avant** la migration : ajout de **sur-signatures** (`role = SURSIGNATURE`) par le serveur sur les enregistrements existants avec le nouvel algorithme, pendant que l'ancien est encore sûr, et ré-horodatage RFC 4998 des archives.

---

## 5. Gestion des clés et PKI parallèles

### 5.1 Deux PKI parallèles, pas de certificat composite

Conformément à l'ADR 0001 et à la FAQ CNSA 2.0 (pas de certificats composites, PKI parallèles) :

```text
PKI-PQ (ML-DSA-87)                              PKI-CL (ECDSA P-384 / SHA-384)
Racine PQ  (hors ligne, 20 ans)                 Racine CL  (hors ligne, 20 ans)
 ├─ AC Assujetti <SIREN> PQ (en ligne, HSM)      ├─ AC Assujetti <SIREN> CL (en ligne, HSM)
 │   ├─ AC Postes PQ  → cert. SCELLEMENT_POSTE   │   ├─ AC Postes CL  → cert. SCELLEMENT_POSTE (+ TLS client)
 │   └─ AC Services PQ → SCELLEMENT_SERVICE,     │   └─ AC Services CL → SCELLEMENT_SERVICE, ARCHIVE,
 │                       ARCHIVE                 │                       TLS serveur
 ├─ Clé POLITIQUE PQ (éditeur)                   ├─ Clé POLITIQUE CL (éditeur)
 └─ Clé MISE_A_JOUR PQ (+ LMS en option)         └─ (signature plateforme : Authenticode, etc.)
Racine ÉCOLE PQ / Racine ÉCOLE CL : hiérarchies séparées, jamais acceptées dans une politique réelle
```

- Chaque poste possède **deux paires de clés distinctes** et **deux certificats distincts** (un par PKI), avec le même `source_id` dans le sujet (extension ou `CN`) et une extension d'usage propre au projet (OID d'EKU « scellement fiscal » sous un arc privé **[décision D-03 : arc OID de l'éditeur]**).
- Certificats X.509 v3 : ML-DSA dans X.509 selon le RFC de l'IETF LAMPS (OID `id-ml-dsa-87` = 2.16.840.1.101.3.4.3.19) **[à vérifier : numéro de RFC final et prise en charge par `x509-cert` 0.3.2 / `rcgen` 0.14.12]**. Construction avec `x509-cert` + `der` + `spki` et un `Signer` interne si `rcgen` ne couvre pas ML-DSA.
- **Qui opère les AC ?** Mode SaaS : l'éditeur (cérémonies, HSM). Mode sur site : AC assujetti dans le HSM de l'installation, racines de l'éditeur. **[décision D-02]**. Dans tous les cas la clé n'est pas connue de l'utilisateur (LNE 8).
- Durées : racines 20 ans ; AC intermédiaires 5 ans ; certificats de scellement de poste **13 mois** (rotation annuelle) ; services 13 mois.
- **Certificats mTLS des postes** (`tilo-enrolement`) : 13 mois (396 jours) par défaut, `TILO_CERTIFICAT_JOURS` pour l'enrôlement par le serveur MCP (825 au plus) ; usage `digitalSignature`, EKU `clientAuth`. Renouvellement : `tilo-renouveler-certificat --racine <dossiers de poste> --source <P-…>` (nouvelle clé TLS, ancien couple conservé, clés de signature inchangées). Site de vente : `tilo-certificat-site --racine <dossiers> --site <SITE>` émet le certificat `WEB-<SITE>` aux mêmes conditions (`--renouveler` pour le remplacer) ; les outils des postes refusent une source `WEB-` et inversement. Révocation : `TILO_TLS_LCR_POSTES` (une LCR PEM par autorité, lue au démarrage du serveur ; une LCR en retard de mise à jour reste appliquée).
- **Transition** : les certificats émis auparavant, sans borne de validité ni EKU, restent acceptés ; le serveur les signale dans son journal technique, comme ceux qui expirent dans moins de 30 jours. Les renouveler, puis inscrire leurs numéros de série dans la LCR : sans cette seconde étape, l'ancien certificat reste utilisable.

### 5.2 Cérémonies et stockage

| Clé | Conteneur | Accès | Sauvegarde |
|---|---|---|---|
| Racines PQ / CL | HSM hors ligne ou poste « air-gap » + graine chiffrée, cérémonie filmée, quorum **M-de-N** (ex. 3 sur 5) | 2 fois par an | parts de secret (Shamir) chez N dépositaires, coffre |
| AC assujetti, AC postes / services | HSM réseau PKCS#11 3.2 (`cryptoki` 0.12.1, mécanismes `CKM_ML_DSA` / `CKM_ECDSA`) | service d'enrôlement | sauvegarde chiffrée native du HSM (clé de transport AES-256) |
| Clés serveur de scellement (`SRV-*`, `WEB-*`), clé `ARCHIVE` | HSM ; repli : processus signataire isolé, graine ML-DSA chiffrée AES-256-GCM sous une KEK AES-256 **non extractible du HSM** (si le HSM n'a pas ML-DSA) | serveur | idem |
| Clé POLITIQUE, MISE_A_JOUR | HSM hors ligne (LMS : état géré dans le HSM) | éditeur | M-de-N |
| Clés poste | § 5.4 | `caisse-signer` | **aucune** : une clé perdue est remplacée, jamais restaurée |

Disponibilité de ML-DSA dans les HSM : PKCS#11 3.2 définit `CKM_ML_DSA` (`cryptoki` 0.12.1 expose `MlDsa`, `MlDsaKeyPairGen`, `MlKem`) ; la prise en charge dépend du micrologiciel du fabricant ; SoftHSM2 publié (2.7.0) ne gère pas ML-DSA **[à vérifier pour le HSM retenu, décision D-04]**. Le code interroge `C_GetMechanismList` et bascule sur le repli documenté si nécessaire. Un HSM est un **matériel** : il n'introduit pas de licence logicielle commerciale dans le produit, mais son choix est une décision d'exploitation (D-04).

### 5.3 Enrôlement d'un poste

1. Installation : `caisse-signer` génère localement (DRBG du système, `getrandom` 0.4.4) la graine ML-DSA-87 (32 octets, format « seed » de FIPS 204) et la clé ECDSA P-384 (dans le TPM si possible, § 5.4).
2. Deux CSR (PKCS#10) signées par les clés correspondantes ; attestation TPM jointe (quote ou certificat EK) quand disponible.
3. Authentification de l'opérateur d'enrôlement (compte back-office + code à usage unique affiché sur le poste) ; canal TLS 1.3 (§ 7.1).
4. Le service d'enrôlement (AC Postes PQ et CL) émet les deux certificats, inscrit au JET serveur `CLE_ENROLEMENT` (source, key_ids, empreinte d'attestation) et crée la `source` avec son hash de genèse (qui engage les deux key_ids).
5. Premier enregistrement du poste : JET `CLE_ENROLEMENT` local, signé par les nouvelles clés.

### 5.4 Protection de la clé ML-DSA-87 du poste (analyse et choix)

#### 5.4.1 État de l'art (au 2026-12-18)

- La spécification **TPM 2.0 Library v185** du TCG (annoncée vers avril 2026) ajoute ML-KEM et **ML-DSA-44/65/87** (`TPM_ALG_MLDSA = 0x00A1`, `TPM_ALG_HASH_MLDSA = 0x00A2`) et de nouvelles commandes de signature par séquence. Des implémentations logicielles ou micrologicielles existent (wolfTPM, TPM micrologiciel de wolfSSL de mai 2026, émulateur dérivé de libtpms). **Aucune puce TPM discrète v185 d'un grand fabricant (Infineon, ST, Nuvoton) n'a été confirmée en vente**, et les PC de caisse installés n'en ont pas. **[à vérifier : disponibilité fabricants, prise en charge Windows/Linux]**.
- Le profil TCG PC Client v1.07 (projet RC1, déc. 2025) prévoit ML-KEM et des tailles pour ML-DSA-87 : la cible existe, le parc non.
- `tss-esapi` 7.7.0 (stable) ne couvre pas v185 ; 8.0.0-alpha.4 en cours **[à vérifier]**. Sous Windows, l'accès TPM passe par CNG / Platform Crypto Provider **[à vérifier : liaison Rust via la crate `windows`, prise en charge P-384]**.
- ECDSA P-384 dans les TPM 2.0 actuels : souvent pris en charge (courbe NIST P-384 optionnelle dans le profil PC Client) **[à vérifier modèle par modèle ; repli : même schéma que ML-DSA]**.
- Jetons matériels (carte à puce, clé USB HSM) avec ML-DSA : offres émergentes, non confirmées **[à vérifier]**.

#### 5.4.2 Options

| Option | Description | Protection contre root local | Hors ligne | Coût / dépendance | Verdict |
|---|---|---|---|---|---|
| A. Fichier chiffré par mot de passe | graine chiffrée, mot de passe saisi | faible | oui | nul | **rejetée** |
| B. Graine chiffrée AES-256-GCM, **KEK scellée TPM** (politique PCR + authValue) | KEK 256 bits dans un objet scellé TPM, déchiffrée au démarrage du signataire | moyenne : root peut, pendant l'exécution, faire signer ou lire la mémoire du signataire ; **pas d'extraction hors ligne** (disque volé inutilisable) | oui | TPM 2.0 standard | **retenue (socle)** |
| C. Jeton matériel PKCS#11 3.2 avec ML-DSA | clé non extractible | forte (pas d'extraction ; usage possible tant que le jeton est branché) | oui | matériel à acheter, disponibilité incertaine | **profil optionnel**, activable sans changement de format |
| D. TPM v185 natif (ML-DSA dans le TPM) | clé non extractible | forte | oui | matériel futur | **cible**, même trait `Signer` |
| E. Contre-signature serveur (HSM) | le serveur signe chaque lot reçu (racine Merkle + heure) | borne la fenêtre aux enregistrements non synchronisés | non (différé) | inclus | **retenue (complément obligatoire)** |
| F. Signature uniquement par le serveur | le poste ne signe pas | forte | **non** | — | **rejetée** (hors-ligne natif ; leçon Odoo : ne pas dépendre du serveur pour certifier un ticket) |

#### 5.4.3 Choix retenu : B + E (+ C/D dès que disponibles)

1. **ECDSA P-384** : clé **non extractible dans le TPM** quand le TPM gère P-384 ; sinon même schéma que ML-DSA (option B).
2. **ML-DSA-87** : graine (32 octets) chiffrée **AES-256-GCM** (nonce aléatoire 96 bits, AAD = `source_id ‖ key_id ‖ "FR-TILO/CLE/1"`) ; KEK 256 bits **scellée dans le TPM** (objet scellé sous la clé racine de stockage, politique `PolicyPCR` sur l'état de démarrage sécurisé + `PolicyAuthValue` dérivée par HKDF-SHA-512 d'un secret machine). La clé de stockage du TPM est créée avec un modèle **ECC P-384 / AES-256** si le TPM le permet **[à vérifier]** (à défaut RSA-2048/AES-128, écart documenté dans le dossier de conformité, comme le prévoit l'ADR 0001 règle 3).
3. **Processus `caisse-signer` isolé** : compte système dédié, mémoire verrouillée (`mlock` / `VirtualLock`), effacement `zeroize` 1.9.2, désactivation des vidages mémoire ; IPC locale (socket Unix / tube nommé avec ACL). Il **ne signe que des TBS bien formés** et applique ses propres invariants : `seq` strictement croissant par source (dernier `(seq, prev_hash, hash)` signé persisté dans un état scellé et **recoupé avec un compteur monotone TPM NV** incrémenté à chaque Z, à chaque ACK serveur et au plus tous les 100 enregistrements **[défaut D-INA-15]**), refus de tout `seq` inférieur au dernier signé (anti-retour M3), refus si le `prev_hash` ne correspond pas au dernier hash signé.
   **[conflit résolu — écart I-INA-14]** La r1 refusait strictement « un `seq` déjà signé » : après une panne **entre la signature et le commit** (arrêt brutal, disque plein au commit), la position `n` aurait été bloquée à jamais, imposant soit un trou, soit la désactivation de la protection. Règle retenue (INA § 5.12, ADR 0002) — **re-signature d'une position après panne avec publication du hash abandonné** :
   - une demande pour la position du dernier signé avec **le même hash** est idempotente (nouvelle signature du même message) ;
   - une demande pour cette position avec **un autre hash** n'est acceptée que si le `prev_hash` est identique (même position de chaîne) **et** si la demande joint le canon d'un JET `SIGNATURE_ORPHELINE {seq: n, hash_orphelin: h, cause}`, que le signataire (périmètre fiscal) vérifie lui-même ; ce JET occupe la position `n` au redémarrage, avant toute autre opération ;
   - conséquences : aucun trou ; aucune fourche cachée (le hash abandonné est **publié** dans la chaîne ; le serveur et `tilo-verify` refusent tout enregistrement portant un hash orphelin publié, INV-INALT-13) ; un attaquant root n'obtient, par position, qu'un seul contenu signé non publié, aussitôt divulgué ;
   - côté serveur (HSM), une signature orpheline est sans effet visible ; le service de signature en garde une trace technique (`tracing`, hors JET).
4. **Contre-signature serveur par lot** (option E, § 7.4) et **ancrage quotidien** RFC 3161 (§ 4.4).
5. La politique exige **les deux** signatures : falsifier un enregistrement passé demande la clé ML-DSA (logicielle scellée) **et** la clé ECDSA (dans le TPM, non extractible) **ou** un CRQC pour ECDSA. La double signature parallèle sert donc aussi de défense en profondeur aujourd'hui.
6. Déclaration dans le dossier de conformité : « clé post-quantique du poste protégée par chiffrement AES-256-GCM scellé TPM, en l'absence de matériel ML-DSA ; fenêtre de risque bornée par la contre-signature serveur ».

#### 5.4.4 Fenêtres de risque

| Situation | Ce qu'un attaquant ayant volé les deux clés peut forger | Borne |
|---|---|---|
| Enregistrements déjà contre-signés par le serveur | rien d'acceptable : une version différente serait un fork (contre-signature antérieure) | — |
| Enregistrements créés mais non synchronisés | substitution avant sync | **délai de synchronisation** : alerte à 15 min, alerte forte à 24 h, Z bloqué localement si > 72 h hors ligne sans Z imprimé **[décision D-05]** |
| Après la date de révocation | rien : signatures postérieures à la révocation refusées sauf couvertes par une contre-signature antérieure à la révocation | délai de détection + révocation |
| Clé ECDSA seule cassée par CRQC (après 2035 ?) | rien tant que ML-DSA tient (politique : les deux) ; ensuite politique de lecture déclassant ECDSA | — |

### 5.5 Rotation, révocation, remplacement

- **Rotation** annuelle (ou à l'expiration) : nouvelles paires générées, nouveaux certificats ; JET `CLE_ROTATION` contenant les nouveaux key_ids, signé par **les anciennes et les nouvelles** clés (4 signatures) ; la chaîne de la source continue. **Pas encore mise en œuvre** : le serveur n'admet que les deux clés de la genèse, à l'écriture (trigger `fiscal.controler_cle`), à l'ingestion, dans l'export et dans l'archive. La rotation devra étendre cette règle aux quatre endroits : une nouvelle clé n'est légitime que si un `CLE_ROTATION` de la chaîne, signé des clés précédentes, l'introduit.
- **Révocation** : JET serveur `CLE_REVOQUEE` + table `revocation` + LCR publiée par l'AC (et OCSP en option) ; la source est bloquée à l'ingestion jusqu'à réenrôlement.
- **Remplacement de poste, réinstallation avec perte des clés ou TPM défaillant** : nouvelle `source_id` (suffixe de génération, ex. `P03` → `P03B` **[défaut D-INA-10]**) dont la genèse engage le hash de tête de l'ancienne source (`source_precedente`) ; JET serveur `SOURCE_REMPLACEE` ; compteurs repartant à 1. Les totaux perpétuels de l'établissement continuent ; ceux de la source repartent de 0, le premier Z portant `report` (`SOURCE_PRECEDENTE`, informatif) et le JET `COMPTEURS_REPORT` (LEG-CLOT-03, CL § 4.6). Une source n'est jamais réutilisée par un autre matériel.
- **Clés serveur** : rotation annuelle, mêmes règles ; les clés publiques et certificats sont conservés à vie (`certificat`) et copiés dans chaque archive.

### 5.6 Aléa et dérivation

DRBG du système d'exploitation (`getrandom` ; conforme SP 800-90A/B/C côté OS **[à vérifier par plateforme]**) ; HKDF-SHA-512 (`hkdf` 0.13.0 ou `aws-lc-rs::hkdf`) pour toute dérivation ; aucune dérivation à base de SHA-256.

---

## 6. Transactions, invariants et pannes

### 6.1 Invariants (vérifiés à l'écriture, à l'ingestion et par `tilo-verify`)

| ID | Invariant |
|---|---|
| INV-01 | Par source : `seq` = 1, 2, 3… sans trou ni doublon ; `prev_hash` chaîné |
| INV-02 | Par (source, type) : `num_doc` = 1, 2, 3… sans trou |
| INV-03 | Chaque enregistrement porte toutes les signatures exigées par sa politique, valides |
| INV-04 | Ticket : `Σ lignes.total_ttc − remises = total_ttc` ; `Σ tva.ttc = total_ttc` ; `total_ttc = total_ht + total_tva` ; `Σ reglements.montant − rendu = total_ttc` |
| INV-05 | Correction (`ANNULATION`/`RETOUR`) : référence existante, montants de signe opposé, cumul des retours d'un ticket ≤ ticket |
| INV-06 | Aucun enregistrement de date métier ≤ date du dernier Z de la source, hors exemptions : `JET` (y compris les miroirs scellés dans la transaction d'un Z : `SESSION_FERMEE`, `CLOTURE_EFFECTUEE`), `IMPRESSION` (duplicata d'un document d'une période close) et `CLOTURE` (cascade M/A émise après le Z) (CL I-09, I-INA-24). L'intervalle d'un Z couvre **tous** les types d'enregistrement de la source |
| INV-07 | Tout ticket appartient à exactement un intervalle de Z ; Z contigus (`seq_debut(Z_k) = seq_fin(Z_{k-1}) + 1`) |
| INV-08 | Perpétuel(Z_k) = Perpétuel(Z_{k-1}) + Total(Z_k) ; jamais de remise à zéro hors changement de système |
| INV-09 | Projection relationnelle re-canonicalisée = canon |
| INV-10 | Mode : aucune clé, source ou politique école dans la base réelle (et réciproquement) |
| INV-11 | Toute `PAIEMENT_TENTATIVE INITIEE` a une issue (règlement, refus, abandon, inconnue réconciliée) avant le Z |

Invariants complémentaires, vérifiés par le même code à l'écriture (quand c'est possible), à l'ingestion, par la tâche périodique du serveur et par `tilo-verify` ; toute violation → JET `ANOMALIE_INTEGRITE {invariant_id}` (serveur), **aucune correction automatique** (définitions complètes : CL § 7 et INA § 9.2).

| ID | Invariant (résumé) | Réf. |
|---|---|---|
| INV-CLO-01 | Z = Σ enregistrements de `[seq_debut, seq_fin]`, recalculé avec `moteur_v` | CL I-10 |
| INV-CLO-02 | Couverture contiguë des Z (cascade M, A, `CLOTURE_EFFECTUEE` intercalés admis) | CL I-10 |
| INV-CLO-03 | `hash_fin`, `merkle_racine`, plages `num_doc` cohérents et contigus d'un Z à l'autre | CL I-10 |
| INV-CLO-04 | Récurrence du perpétuel par composante ; `report` hors cumul | CL I-10 |
| INV-CLO-05 | Monotonies et cohérences (`abs_ttc ≥ \|ttc\|`, `ttc = ht + tva`, Σ TVA = CA) | CL I-10 |
| INV-CLO-06 | Moyens : Σ net = CA + hors CA ; net = encaissé − rendu | CL I-10 |
| INV-CLO-07 | Additivité de la hiérarchie (M = Σ Z, A = Σ M, J-etab = Σ Z inclus) | CL I-10 |
| INV-CLO-08 | Complétude : une M inclut tous les Z du mois et eux seuls ; mois consécutifs sans trou | CL I-10 |
| INV-CLO-09 | Unicité d'inclusion d'un Z dans une J-etab ; perpétuel d'établissement = Σ perpétuels des sources | CL I-10 |
| INV-CLO-10 | Cumuls à date (mois, exercice) | CL I-10 |
| INV-CLO-11 | Chaîne des clôtures (`precedente`, numéros par niveau contigus) | CL I-10 |
| INV-CLO-12 | Période close (renvoie à INV-06 et à ses exemptions) | CL I-10, I-INA-24 |
| INV-CLO-13 | Séparation des modes réel / formation | CL I-10 |
| INV-CLO-14 | Sessions de l'intervalle fermées dans l'intervalle ; attendus recalculés = stockés | CL I-10 |
| INV-CLO-15 | Au plus un Z par (source, date métier) ; une clôture par (cible, niveau, période) hors rattrapage | CL I-10 |
| INV-CLO-16 | Contre-preuve X / Z sur un même intervalle | CL I-10 |
| INV-INALT-01 | Immutabilité : hash recalculé = stocké ; projection = canon ; même hash que l'archive, le lot contre-signé ou l'ancrage | I-INA-11 |
| INV-INALT-02 | Registre = chaîne (`tete_chaine` / `tete_compteur` = `max(chaine_index)`) ; poste : tête ≥ dernier ACK | I-INA-11 |
| INV-INALT-03 | Contiguïté (`seq`, `num_doc`, segments SQLite, archives successives, versions de référentiel) | I-INA-11 |
| INV-INALT-04 | Miroirs JET présents, dans la même transaction, juste après l'original ; aucun miroir sans original | I-INA-11 |
| INV-INALT-05 | Contre-passation : `ref` antérieure, `VENTE`, hash égal, signes, recopie, cumul ≤ vendu, une seule annulation | I-INA-11 |
| INV-INALT-06 | Pas de correction de correction (sauf `REEMISSION` visant une annulation) | I-INA-11 |
| INV-INALT-07 | Duplicata : document existant (hash égal), rang contigu par (document, source émettrice), remise antérieure réussie | I-INA-11 |
| INV-INALT-08 | Catalogue JET : code connu dans `code_v`, `details` conformes, gravité et chaîne autorisées | I-INA-11 |
| INV-INALT-09 | Temps : horodatage non décroissant (tolérance, `HEURE_CORRIGEE`) ; date métier non décroissante hors exemptions | I-INA-11 |
| INV-INALT-10 | Pas de recul : tête serveur ≥ tout ACK et ≥ dernière tête ancrée ; une source ayant reculé n'écrit plus (sauf JET) | I-INA-11 |
| INV-INALT-11 | Référentiel tracé (`PARAM_*` de même `hash_contenu`) ; jeu appliqué avant le ticket | I-INA-11 |
| INV-INALT-12 | Empreinte du schéma conforme ; triggers fiscaux présents et activés | I-INA-11 |
| INV-INALT-13 | Aucun enregistrement ne porte un hash orphelin divulgué ; `SIGNATURE_ORPHELINE` à la position orpheline | I-INA-11 |
| INV-INALT-14 | Tout changement de `version_logicielle` est porté par un `VERSION_LOGICIEL` | I-INA-11 |
| INV-INALT-15 | `DEMARRAGE` sans `ARRET` précédent ⇒ `arret_anormal = true` | I-INA-11 |
| INV-INALT-16 | Aucune donnée `FORMATION` ni source `F-*` dans la base réelle ; `ENTREE_ECOLE` suivi de `SORTIE_ECOLE` avant toute vente réelle | I-INA-11 |

Une violation d'INV-INALT-05 **inter-sources** (retour excédentaire découvert à l'ingestion) n'est pas un motif de quarantaine : JET serveur `RETOUR_EXCEDENTAIRE` (alerte) **[défaut D-INA-11]**.

### 6.2 Encaissement atomique (poste)

```text
valider_vente(panier, reglements):
  1. Calcul (tilo-domain, moteur unique) : lignes, remises, TVA, totaux → TicketCanonV1 ; contrôles INV-04/05
  2. BEGIN IMMEDIATE                                    -- verrou d'écriture SQLite pris AVANT la lecture de la tête
                                                        -- (locking_mode = EXCLUSIVE : aucun autre processus)
  3. tête ← SELECT seq, hash FROM enregistrement WHERE source_id = ? ORDER BY seq DESC LIMIT 1
            (à défaut : segment_genese.seq_depart / hash_depart)
     num ← dernier num_doc du type TICKET + 1 (à défaut : segment_genese.compteurs_depart) ;
     prev_type ← hash du dernier TICKET
     contrôle INV-06 (date métier > dernier Z) ; cumul des corrections connu (INV-INALT-05)
  4. canon ← canonicalise_v1(ticket) ; h ← hash(en-tête, canon)               (§ 4.3)
  5. sigs ← caisse-signer.signer({source, seq, prev_hash, h}, TBS(h), [ML-DSA-87, ECDSA-P384])  (IPC, ~ms)
       -- refus si seq < dernier signé ; position du dernier signé : même hash ou divulgation (§ 5.4.3)
       → échec ⇒ ROLLBACK, BLOCAGE (§ 6.3)
  6. INSERT enregistrement (trigger enregistrement_contiguite : seq, prev_hash, num_doc revérifiés) ;
     INSERT signature ×2 ; INSERT ticket, ticket_ligne, ticket_tva, ticket_remise, reglement
     + JET agrégé LIGNE_SUPPRIMEE (avant), PRIX_MODIFIE / REMISE_SEUIL (après) le cas échéant ;
     + pour une correction : miroir JET CONTRE_PASSATION scellé au seq suivant (même transaction)
  7. COMMIT                                             -- synchronous=FULL : fsync du WAL
       → échec ⇒ BLOCAGE ; une panne entre 5 et 7 laisse une signature orpheline (§ 5.4.3), pas un trou
  8. Seulement après COMMIT : ouverture du tiroir, affichage « payé », impression (original)
     puis enregistrement IMPRESSION (ORIGINAL ou ECHEC_IMPRESSION) dans une transaction suivante
  9. Notification du synchroniseur (envoi asynchrone)
```

- Le `seq` est alloué **dans** la transaction : un ROLLBACK ne laisse jamais de trou (aucune séquence externe ; démonstration INA § 5.6, ADR 0002).
- Transactions types (ordre des enregistrements scellés dans **une** transaction : vente, correction, échange, duplicata, tiroir hors vente, session, mouvement d'espèces, Z, changement de paramètre) : INA § 9.1 (I-INA-12).
- L'impression se fait **après** le commit : aucun justificatif n'existe sans enregistrement durable (LEG-DATA-03, TECH-STO-06).
- Signer avant le commit est volontaire : un enregistrement sans signature ne doit jamais exister. Coût estimé ML-DSA-87 : ~0,3 à 2 ms par signature **[à mesurer]**, sans effet perceptible en caisse.

### 6.3 Règle « échec du journal = blocage de l'encaissement »

Leçon Dolibarr (« ne jamais cesser silencieusement d'écrire le journal ») :
- Toute erreur aux étapes 2 à 7 (base verrouillée, disque plein, signataire indisponible, TPM en erreur, contrôle d'invariant) **bloque** l'encaissement : écran rouge, tiroir non ouvert, aucun ticket imprimé, la vente reste un panier non fiscal.
- L'opérateur peut réessayer ; il ne peut **pas** « passer outre ». Pas de mode dégradé sans journal, pas de « mode maintenance ».
- L'échec est **enregistré** : si la base accepte encore une écriture, JET `ECHEC_ECRITURE_JOURNAL` immédiatement ; sinon dans un **fichier d'incidents pré-alloué** (anneau de 4 Mo, entrées horodatées et chaînées SHA-512 localement), recopié au JET dès le retour à la normale.
- Si un paiement électronique a déjà été accepté par le TPE quand l'écriture échoue : la `PAIEMENT_TENTATIVE INITIEE` (écrite **avant** l'appel au TPE) permet la réconciliation (§ 6.4, JET `RECONCILIATION_PAIEMENT`) ; un remboursement ou un ticket de régularisation est alors émis par écriture nouvelle.
- **Opérations bloquées** si le JET ne peut pas être scellé (I-INA-13, INA § 7.2) : vente, facture, justificatif provisoire ; annulation, retour, échange, avoir ; ouverture du tiroir (commandée seulement **après** le commit de l'enregistrement qui la justifie) ; ouverture / fermeture de session, mouvement d'espèces ; duplicata ; clôtures ; connexion d'un utilisateur (sauf profil diagnostic) ; changement de paramètre, de référentiel, de droits, d'heure ; entrée / sortie du mode formation ; mise à jour, migration ; archivage, export, purge. **Non bloquées** : la synchronisation des enregistrements déjà scellés (elle met les données à l'abri ; `SYNC_OK` est différé), la consultation, un rapport X affiché sans impression. L'échec de l'enregistrement `IMPRESSION` d'un original met la source en état `BLOQUE` pour la suite.
- **État `BLOQUE` de la source** (INA § 7.4) : entrée sur échec de scellement, échec de l'empreinte de schéma, anomalie d'intégrité, rollback détecté, signataire indisponible, disque sous la réserve (ventes seulement). Écran rouge permanent, tiroir verrouillé, aucune impression fiscale ; actions possibles : nouvel essai, consultation, envoi des enregistrements déjà scellés, **profil diagnostic** (technicien authentifié localement : journaux `tracing`, test des périphériques sans tiroir, export des incidents) qui **n'écrit rien** dans la chaîne et dont l'usage est consigné dans le fichier d'incidents puis au JET (`INTERVENTION_TECHNIQUE`). Sortie automatique dès qu'un scellement de test réussit ; pour une anomalie d'intégrité, un rollback ou un fork : décision humaine tracée (`SOURCE_DEBLOQUEE`), jamais automatique.
- **Alertes** (INA § 7.5) : poste (écran rouge, signal sonore, afficheur « Caisse indisponible », immédiat) ; serveur si le poste est joignable (signal de santé signé, hors chaîne, < 1 min) ; « source silencieuse » si le poste est muet (seuils D-05 : 15 min / 24 h) ; escalade au responsable et, en SaaS, à l'éditeur pour toute `CRITIQUE`.

### 6.4 Paiements électroniques et réconciliation

1. Écrire `PAIEMENT_TENTATIVE {phase: INITIEE, montant, terminal}` (transaction courte, signée).
2. Dialoguer avec le TPE (protocole interne, ex. Caisse-AP).
3. Résultat : accepté → règlement du ticket (§ 6.2) qui référence la tentative ; refusé / annulé → `PAIEMENT_TENTATIVE {phase: REFUSEE|ANNULEE, initiale_seq}`.
4. Au démarrage, toute tentative `INITIEE` sans issue → écran de réconciliation obligatoire (interrogation du TPE si possible) → `INCONNUE` ou issue réelle, avec opérateur et motif.

### 6.5 Pannes

| Panne | Comportement | Détection / trace |
|---|---|---|
| **Coupure de courant** pendant une vente | WAL + `synchronous=FULL` : la transaction est entièrement présente ou absente ; aucun justificatif émis avant commit | au démarrage : absence du drapeau `arret_propre` → JET `DEMARRAGE {arret_anormal: true}` ; `PRAGMA quick_check` ; vérification des 1 000 derniers enregistrements (chaîne + signatures) ; recoupement avec le dernier ACK serveur et le compteur TPM NV |
| Corruption du fichier SQLite | encaissement bloqué ; récupération : le serveur détient tout ce qui est acquitté ; le reste est récupéré du fichier si possible (lecture seule) | JET `ANOMALIE_INTEGRITE` ; procédure `PERTE_DONNEES` si irrécupérable (nouvelle source, § 7.5) |
| **Disque plein** | seuils : alerte à 20 % libre ; **refus de nouvelles ventes** quand l'espace libre passe sous la réserve (500 Mo par défaut **[décision D-11]**), en gardant possibles Z, synchronisation et JET ; un **fichier de lest** (256 Mo) est libéré pour terminer proprement Z et sync | JET `DISQUE_SATURE` |
| Signataire / TPM indisponible | blocage (§ 6.3) | JET `PERIPHERIQUE_ERREUR {peripherique: SIGNATAIRE}` (la cause) **et** `ECHEC_ECRITURE_JOURNAL` (l'opération bloquée), les deux étant émis dès que possible |
| **Horloge** reculée ou dérivée | l'horodatage d'un enregistrement doit être ≥ précédent − 120 s ; au-delà : blocage jusqu'à confirmation d'un responsable → JET `HEURE_CORRIGEE {avant, après, source NTP}` ; état NTP enregistré à chaque ouverture de session ; écart poste/serveur calculé à chaque sync (JET `HORLOGE_ANOMALIE` si > 5 min) | l'heure serveur est prouvée par la contre-signature (§ 7.4), la date certaine par l'ancrage RFC 3161 |
| **Panne entre la signature et le commit** | aucun trou : au redémarrage, la position orpheline est occupée par le JET `SIGNATURE_ORPHELINE` qui publie le hash abandonné (§ 5.4.3) ; la vente non validée reste un panier | JET `SIGNATURE_ORPHELINE` puis `DEMARRAGE {arret_anormal: true}` |
| Restauration d'une ancienne copie (rollback) du poste | `caisse-signer` (dernier `seq` signé, compteur TPM NV) en avance sur la tête locale + 1, ou dernier ACK serveur > tête locale → **blocage** ; si le fichier courant existe encore, il est remis en place ; sinon procédure `PERTE_DONNEES` + **source successeur** (§ 7.5). **Jamais** de reprise de la numérotation depuis la copie restaurée. Restauration volontaire d'un segment ancien en **lecture seule** (`SQLITE_OPEN_READONLY`) : autorisée, JET `RESTAURATION {nature: SEGMENT_POSTE, lecture_seule: true}` | JET `ROLLBACK_DETECTE` (local si le signataire l'accepte, sinon fichier d'incidents ; serveur dans `SRV-<etab>`, source bloquée 423) |
| Crash du serveur | PostgreSQL : commit synchrone ; ingestion idempotente ; le poste renvoie | — |
| **Restauration du serveur** (pgBackRest, PITR) | état `RESTAURE` : ingestion et écritures suspendues ; têtes restaurées comparées au dernier ancrage (`fiscal.ancrage`, copie WORM), aux ACK présentés par les postes et aux archives déposées. Source **de poste** dont la tête serveur a reculé : pas de recul, le poste renvoie ses enregistrements (conservés 13 mois) et le serveur les réingère. Source **serveur ou web** dont la tête a reculé **sous un numéro déjà publié** (ancré, acquitté, imprimé, envoyé) : la source est **close** (`SOURCE_BLOQUEE {motif: RECUL_APRES_RESTAURATION}`), une **source successeur** est créée (genèse engageant la dernière tête connue ; suffixe de génération **[défaut D-INA-10]**), `PERTE_DONNEES` pour l'intervalle perdu ; **jamais** de réémission des numéros perdus (I-INA-15, ADR 0002) | JET `RESTAURATION` (`SRV-A`, HSM) `{point_restaure, tetes_avant, dernier_ancrage}` ; INV-INALT-10 |

---

## 7. Synchronisation poste → serveur, postes virtuels web

### 7.1 Transport

- **HTTP/2 sur TLS 1.3 uniquement**, authentification mutuelle (mTLS). `rustls` 0.23.49 avec le fournisseur `aws-lc-rs` propose les groupes d'échange **`SECP384R1MLKEM1024`** (hybride P-384 + ML-KEM-1024) et **`MLKEM1024`** (pur) — vérifié dans la documentation de `rustls::crypto::aws_lc_rs::kx_group` le 2026-12-18.
  - Configuration : **uniquement** `SECP384R1MLKEM1024` puis `MLKEM1024` (pas de groupe classique seul, pas de X25519MLKEM768). L'hybride répond à la recommandation d'hybridation de l'ANSSI, ML-KEM-1024 au niveau CNSA 2.0.
  - **Conséquence pour l'ADR 0001** : l'écart « X25519MLKEM768 transitoire » n'est plus nécessaire → amendement proposé (§ 14).
  - Suites : `TLS13_AES_256_GCM_SHA384` seule.
- Certificats TLS : **ECDSA P-384** (PKI-CL) dans l'immédiat ; l'authentification post-quantique est assurée **au niveau applicatif** (chaque enregistrement et chaque ACK sont signés ML-DSA-87). Certificats TLS ML-DSA quand `rustls` / `webpki` les vérifient **[à vérifier]**.
- `reqwest` 0.13.5 (poste) / `axum` 0.8.9 (serveur).

### 7.2 Protocole

```text
GET  /v1/sources/{source_id}/tete
     → 200 {dernier_seq, dernier_hash, dernier_lot_seq, politique_courante, heure_serveur}  (signé)

POST /v1/sources/{source_id}/lots
     corps : {de_seq, a_seq, enregistrements: [{entete, canon_b64, signatures:[{idx,role,alg_id,key_id,valeur_b64}]}]}
     (≤ 500 enregistrements ou 8 Mo)
     → 200 ACK {lot: enr. LOT_INGESTION canonique + 2 signatures serveur}
     → 409 {attendu_seq}            trou ou recouvrement partiel : le poste renvoie à partir de attendu_seq
     → 422 {seq, motif}             enregistrement invalide (hash, signature, invariant) : quarantaine
                                    ou enregistrement bien signé d'un type, code JET ou moteur inconnu du
                                    serveur (code NON_PRIS_EN_CHARGE) : quarantaine sans blocage
     → 423                          source bloquée (fork, révocation, rollback) : intervention humaine
```

Traitement serveur d'un lot (une transaction PostgreSQL `READ COMMITTED` ; **[conflit résolu, défaut D-INA-01, ADR 0002]** : la r1 prévoyait « isolement `SERIALIZABLE` ou verrou consultatif par source », remplacé par le verrou de ligne de la tête, I-INA-01) :
1. Certificat client mTLS ↔ `source_id` ; `tête ← fiscal.verrouiller_tete(source_poste)` (`SELECT … FOR UPDATE`, `lock_timeout` 5 s) ; source non bloquée (`bloquee = false`).
2. `de_seq = dernier_seq + 1` (sinon : si `de_seq ≤ dernier_seq`, comparaison des hashes déjà présents → identiques : **idempotent**, on acquitte ; différents : **fork**).
3. Pour chaque enregistrement : vérification complète (§ 4.3), dont les deux signatures **par deux implémentations** si la politique d'ingestion l'exige (§ 12.5).
4. INSERT `chaine_index` (le trigger `t_contiguite` refuse tout trou ou mauvais chaînage, `t_avancer_tete` avance le registre), `enregistrement`, `signature`, projections. Le serveur recalcule chaque Z reçu avec son `moteur_v` (INV-CLO-01..06, 11, 12, 14) avant de l'accepter ; un Z incohérent mais signé va en quarantaine (422) et bloque la source (CL § 9).

Réalisation (`tilo-store-pg`, module `controle`), avant toute insertion :
- **décodage strict** et validation du canon de chaque type connu ; un échec est un refus `INVALIDE` (422, JET `ANOMALIE_INTEGRITE`), sans blocage ;
- **recalcul des clôtures** J, M et A. La couverture d'un Z est déterminée par le serveur (tout ce qui suit le Z précédent), pas par le Z reçu. Seuls ces enregistrements et les dernières clôtures sont relus, hash recalculé, jamais toute la chaîne. Incohérence : JET `ANOMALIE_INTEGRITE {nature: INVARIANT}` puis `SOURCE_BLOQUEE {motif: CLOTURE_INCOHERENTE}` ;
- **nouveauté inconnue du serveur** (type, code JET, politique, version de canon ou de moteur), dans un enregistrement dont les signatures sont valides : refus `NON_PRIS_EN_CHARGE`. Ce n'est pas une altération : ni `ANOMALIE_INTEGRITE`, ni blocage. Le poste garde ses enregistrements et le même lot est accepté après la mise à jour du serveur. **Le serveur se met donc à jour avant les postes.**

Les routes d'établissement (référentiel, commandes à table) exigent un certificat dont la source est **enrôlée** (403 sinon) et **non bloquée** (423) ; une chaîne de formation suit son poste réel. Une source bloquée garde `GET …/tete`, nécessaire à son diagnostic.
5. Création de l'enregistrement `LOT_INGESTION` dans la chaîne `SRV-<etab>` (`verrouiller_tete('SRV-<etab>')` **après** le verrou de la source du poste : ordre fixe **poste → `SRV-<etab>` → `SRV-A`**, aucun interblocage) (racine Merkle du lot, bornes, `recu_le`), signé ML-DSA-87 + P-384 par le HSM.
6. COMMIT, puis ACK = ce `LOT_INGESTION` ; le poste le stocke dans `accuse` et avance `sync_etat` (fichier technique).

### 7.3 Idempotence, trous, forks

- Idempotence par `(source_id, seq, hash)` : renvoyer un lot déjà accepté est sans effet et renvoie l'ACK d'origine.
- **Le serveur ne comble jamais un trou** et n'accepte jamais deux contenus pour un même `seq`.
- Fork : lot conservé tel quel en `quarantaine`, JET serveur `FORK_DETECTE`, source bloquée (423). La version acceptée en premier (contre-signée) fait foi. Résolution humaine documentée au JET ; si le poste est compromis : révocation et nouvelle source.
- Renvoi d'un `seq` déjà accepté avec un `hash` déclaré différent du hash recalculé : refus `INVALIDE` (INV-INALT-01) ; l'accusé ne porte jamais un hash seulement déclaré.
- **Refus répétés** : un poste renvoie son lot tant qu'il est refusé. La même pièce (SHA-512 de l'enregistrement en cause, signatures comprises) n'est mise en quarantaine et inscrite au JET qu'une fois ; un même trou, tant que le `seq` attendu n'est pas reçu, n'est inscrit qu'une fois (`fiscal.trou_signale`).

### 7.4 Contre-signature et heure serveur

Le `LOT_INGESTION` prouve qu'à `recu_le` (heure serveur, NTP) le serveur détenait exactement ces enregistrements. Une seule paire de signatures par lot (et non par enregistrement) : environ 4,7 Ko par lot au lieu de 4,7 Ko par ticket. L'ancrage quotidien RFC 3161 inclut les têtes des chaînes `SRV-*`, donc indirectement tous les lots du jour.

### 7.5 Perte de données d'un poste

Si un poste a perdu des enregistrements non synchronisés (disque détruit) : JET serveur `PERTE_DONNEES {source, dernier_seq_acquitte, estimation (Z imprimé, relevés TPE)}`, signé par un responsable ; création d'une nouvelle source (**source successeur**) dont la genèse engage la tête connue de l'ancienne (§ 5.5). Jamais de reconstitution « inventée » d'enregistrements. Même règle pour une source serveur ou web dont la tête a reculé après une restauration (§ 6.5) : une source dont la tête a reculé n'est **jamais** réutilisée en écriture, ce qui interdit par construction d'émettre deux enregistrements différents sous le même numéro.

**Mise en œuvre** (poste synchronisé, `DepotPg::remplacer_poste`, outil MCP `poste_remplacer`) : la source figée transmet d'abord ce que le serveur n'a pas reçu (sa chaîne est intègre jusqu'à sa tête restaurée ; § 7.3 s'applique sans changement). Puis, dans **une** transaction et sous le verrou de tête de l'ancienne source : enrôlement du successeur (genèse = tête connue du serveur), JET `CLE_ENROLEMENT`, `PARAM_FISCAL_MODIFIE`, `SOURCE_REMPLACEE` et, si le responsable constate une perte, `PERTE_DONNEES`. Ensuite l'ancienne source n'accepte plus d'enregistrement nouveau (423) ; un renvoi à l'identique reste acquitté. Le poste engage la tête du serveur reçue dans son dossier, jamais la sienne.

### 7.6 Postes virtuels web (e-commerce, back-office encaissant)

*Révisé le 2026-12-22 sur les routes réelles ([ADR 0006](../adr/0006-site-poste-virtuel.md), proposé).*

- **Transport** : le site appelle `tilo-serveur` en mTLS avec un certificat client `WEB-<site>` (`tilo-certificat-site`, § 5.1). Ce certificat n'ouvre que les routes `/v1/web/<site>/…` de ce site ; celui d'un poste n'en ouvre aucune, et inversement. Le site n'a ni clé de signature, ni accès à la base.

| Route (`/v1/web/{site}`) | Rôle | Écriture fiscale |
|---|---|---|
| `GET /carte` | carte, prix et textes obligatoires ; site fermé tant qu'un texte manque | aucune |
| `POST /panier`, `GET /creneaux?jour=` | calcul du panier ; créneaux libres | aucune |
| `POST /commandes` | commande idempotente (clé du client), recalculée par le serveur ; rend le secret de suivi une seule fois | `PAIEMENT_TENTATIVE` si payée en ligne |
| `GET /commandes/{id}` | suivi, avec le secret | aucune |
| `POST /commandes/{id}/paiement` | nouvelle tentative après un refus | `PAIEMENT_TENTATIVE` |
| `POST /commandes/{id}/ticket` | ticket : original, puis un duplicata | `IMPRESSION`, JET `ENVOI_ELECTRONIQUE` |
| `POST /paiements/notification` | notification signée du prestataire ; l'issue est relue chez lui | issue, puis `TICKET` si acceptée |
| `POST /paiements/simulation` | prestataire simulé, hors production | comme ci-dessus |

- **Écriture** (`tilo-poste-virtuel`) : le verrou de tête `WEB-<site>` (`SELECT … FOR UPDATE`, ADR 0002) est tenu de la lecture à l'insertion, toujours avant celui de `SRV-…`. Même canon (`tilo-fiscal`), mêmes contrôles et mêmes triggers que l'ingestion d'un lot. Le ticket et l'état `PAYEE` sont dans la même transaction. Signature par les clés de la source, lues dans des fichiers privés (HSM à venir, § 5.2). Pas de contre-signature : le signataire est déjà le serveur ; même ancrage quotidien.
- **Tâche périodique** du serveur (30 s) : relit les paiements sans issue, exécute les annulations demandées, ferme les commandes jamais retirées, puis scelle les clôtures dues. Z à minuit au fuseau du site ; un paiement sans issue le diffère (`CLOTURE_DIFFEREE`, D-FON-16).
- **Annulation d'une vente payée** : le back-office inscrit une demande en ajout seul (`web.annulation_demande`) ; le serveur demande le remboursement avec la clé idempotente `<paiement>-R<rang>`, puis scelle l'inverse exact du ticket au nom de l'auteur. Remboursement refusé : la vente reste, une nouvelle demande est possible.
- **Commande payée au retrait** : le poste la lit et la réserve par `GET /v1/etablissements/{etab}/commandes-retrait` et `POST …/{id}/actions` (`RESERVER`, `LIBERER`, `ENCAISSER`, `REMETTRE`), puis l'encaisse dans **sa** chaîne. Un ticket reçu pour une commande close ou inconnue lève l'alerte `TICKET_SANS_COMMANDE`.
- Les paiements sont des règlements `PAIEMENT_EN_LIGNE` (D-FON-18, proposée) avec la référence de transaction ; la dispense éventuelle (BOI § 35 et § 37) n'est pas présumée.

---

## 8. Sessions de caisse, clôtures, grands totaux, Z

### 8.1 Journée commerciale

`date_metier` = date locale de l'établissement, avec une **heure de coupure** paramétrable (fiscale, versionnée : ex. 04:00 pour un bar). Toute vente entre 00:00 et 03:59 appartient à la journée de la veille.

### 8.2 Sessions de caisse (par poste)

Leçons Pastèque, Dolibarr, Odoo : sessions réelles par poste, distinctes des clôtures fiscales.
- Une seule session ouverte par poste ; ouverture avec **fond de caisse compté** (par dénomination) ; mouvements d'espèces (apport, prélèvement, dépense) avec motif ; comptages intermédiaires ; fermeture avec **attendu** (moteur unique) vs **compté** par moyen de paiement et **écarts** motivés.
- Une session **ne chevauche pas** deux journées commerciales : le Z ferme d'office une session ouverte (`SESSION_FERMETURE` avec `comptage_effectue = false`, motif `Z`, écart non calculé), suivie de son miroir JET `SESSION_FERMEE {forcee_par_z: true}` de gravité `ALERTE`, dans la transaction du Z et **avant** lui (I-INA-21). Tranché dès maintenant (leçon Pastèque).
- Reprise sur un autre poste : impossible (une session appartient à sa source) ; l'opérateur ouvre une nouvelle session ailleurs.

### 8.3 Clôtures

| Niveau | Déclencheur | Contenu spécifique | Signataire |
|---|---|---|---|
| **Z journalier de source** (poste ou web) | manuel (opérateur) ou automatique à la coupure + délai ; impératif avant toute vente du jour métier suivant | intervalle `[seq_debut, seq_fin]`, `hash_fin`, intervalles `num_doc` par type, racine Merkle, sessions couvertes, totaux | clés de la source |
| **Clôture journalière d'établissement** | serveur, quand tous les Z des sources actives du jour sont reçus (ou à J+1 12:00 avec la liste des sources manquantes) | liste des Z inclus (hash), agrégats | clé `SRV-<etab>` |
| **Mensuelle** (source et établissement) | après le dernier Z du mois | racine Merkle des Z du mois, agrégats | idem |
| **Exercice** (source, établissement, assujetti) | dates d'exercice paramétrées | racine des clôtures mensuelles, agrégats ; déclenche l'archive (§ 10) | idem + `SRV-A` |

Contenu commun d'une clôture (charge canonique) :
- nombre de tickets par nature, de factures, d'annulations, de retours, de duplicatas, de tiroirs sans vente ;
- totaux **par taux de TVA** (base HT, TVA, TTC) ;
- totaux **par moyen de paiement**, y compris rendus et mouvements d'espèces ;
- totaux par nature (ventes, annulations, retours, remises) ;
- **grand total de période** (TTC, HT) ;
- **totaux perpétuels** : `perpetuel_ttc` (cumul signé), `perpetuel_ht`, `perpetuel_abs_ttc` (cumul des valeurs absolues, qui révèle les couples vente/annulation) ;
- référence et hash de la clôture précédente du même niveau ; version logicielle ; politique.

Règles :
1. **Z immuable** : c'est un enregistrement scellé ; sa réimpression est un `IMPRESSION DUPLICATA`.
2. **Jamais réouvrable** : INV-06 empêche toute écriture datée d'une période close ; une erreur se corrige dans la période ouverte par une écriture inverse qui référence l'original.
3. **Clôtures cumulatives et impératives** (LEG-CLOT-01) : M exige tous les J du mois ; A exige tous les M ; un poste qui n'a pas fait son Z est bloqué au premier encaissement du jour suivant (il doit d'abord clôturer la veille).
4. **Jamais de remise à zéro** des perpétuels, y compris lors d'une mise à jour (LEG-CLOT-03). Seul un changement de système (nouvelle source suite à remplacement) repart à zéro, avec report signé de l'ancien total et archive.
5. Poste synchronisé en retard : son Z est calculé localement (il couvre sa chaîne) ; la clôture d'établissement déjà émise n'est pas rouverte : la clôture d'établissement suivante inclut le Z tardif dans une rubrique « rattrapage » (dates d'origine conservées, JET `CLOTURE_RATTRAPAGE`). Les Z d'une même source sont inclus **dans l'ordre de leur numéro**, chacun une seule fois (INV-CLO-09).

Règles de déclenchement et cas limites (CL § 4-5, I-11) :
6. **Déclenchement** (`declenchement` dans le canon) : `MANUEL` (opérateur habilité, après un X de contrôle) ; `AUTO_HEURE_FIXE` (à `heure_z_auto`, par défaut = heure de coupure, Z auto activé **[défaut D-CLO-01]**) ; `SECOURS` (journée close non clôturée et action survenue après le changement de journée : encaissement bloqué, Z après confirmation d'un opérateur habilité, automatique au démarrage si aucune session n'était ouverte **[défaut D-CLO-03]**) ; `CASCADE` (M ou A produites à la suite d'un Z) ; `SERVEUR` (clôtures d'établissement et d'assujetti, Z des postes virtuels web) ; `GROUPEE` (le back-office demande en un geste le Z de toutes les sources en ligne ; **chaque poste signe son propre Z** ; JET `CLOTURE_GROUPEE_DEMANDEE`). Un prérequis manquant (paiement en cours, tentative `INITIEE` sans issue) **diffère** le Z (`CLOTURE_DIFFEREE`) ; un rappel précède le Z manuel (`CLOTURE_RAPPEL`).
7. **Le serveur ne produit jamais le Z d'un poste physique** (il n'a ni ses clés ni sa chaîne complète) : un poste injoignable figure dans `sources_manquantes[]` de la J-etab, jamais dans un Z « fabriqué ».
8. **Sources actives et échéance de la J-etab** : source active = source enrôlée, non retirée, qui a émis au moins un enregistrement de la journée connu du serveur, ou qui avait une session ouverte à la fin de la journée précédente. La J-etab est émise dès que les Z de toutes les sources actives sont reçus, ou à l'échéance J+1 12:00 locale **[défaut D-CLO-02]** avec `sources_manquantes[]` (`HORS_LIGNE`, `ETEINTE`, `RETIREE`, `INCONNU`) et JET `CLOTURE_ETAB_INCOMPLETE`.
9. **Journée avec activité** = exactement un Z, même sans vente (Z « à zéro ») ; journée sans activité = pas de Z (les JET de ces jours sont couverts par le Z suivant). **M « vides »** : une M-source (et une M-etab) est produite pour **chaque** mois civil depuis la mise en service, agrégats nuls et perpétuels reportés, en cascade au redémarrage, sans limite de rattrapage. Mois toujours civils ; fin d'exercice en milieu de mois refusée **[défaut D-CLO-08]**.
10. **Commandes ouvertes** au moment du Z : non fiscales, reportées sur la journée suivante, jamais effacées. **Mise à jour logicielle** : seulement journée close ou poste sans session. **Remise à zéro** : aucune commande ; seul un changement de source (remplacement) ou de système repart de 0 avec `report` (`COMPTEURS_REPORT`).
11. **Date certaine des clôtures d'exercice** : en plus de l'ancrage quotidien, chaque clôture **A** (source, établissement, assujetti) reçoit un **jeton RFC 3161 dédié** (empreinte SHA-512), conservé dans l'archive et couvert par les Evidence Records **[défaut D-CLO-13]** (CL I-13).
12. Paramètres de clôture (`fuseau`, `heure_coupure` interdite dans `[02:00, 03:00[`, `heure_z_auto`, `delai_report_z_auto`, `echeance_etab`, `rappel_z_manuel`) : paramètres fiscaux versionnés (`parametre_version`, JET `PARAM_FISCAL_MODIFIE`, effet au jour métier suivant). Exercice : `exercice_version` (§ 3.6) ; changement de date de fin seulement pour l'exercice en cours ou futur.

### 8.4 Moteur unique de calcul

`tilo-fiscal::totaux` : fonctions **pures** `agreger(enregistrements) -> Agregats` et `cloturer(precedente, agregats) -> ClotureCanonV1`, sans I/O. Utilisées **à l'identique** par : Z du poste, clôtures serveur, rapports du back-office, agrégats e-reporting, `tilo-verify`. Leçon TiBillet : un seul moteur, qui lit des ventes réglées et des règlements, avec des tests de bout en bout « de la vente au Z ». Les rapports du back-office ne recalculent jamais « à leur façon » : ils lisent des clôtures ou appellent ce moteur.

### 8.5 Ticket Z et justificatifs

Le Z imprimé reprend les totaux, les perpétuels, le numéro, les 16 premiers caractères hexadécimaux du hash et un **QR code** (`source_id, seq, hash`) vérifiable avec `tilo-verify`. Même principe pour les tickets clients (mention « hors ligne » si applicable, LNE 9).

Mentions détaillées du Z (CL § 10.1, I-15) : titre « TICKET Z — CLÔTURE JOURNALIÈRE N° k » (ou mensuelle / d'exercice), identité de l'établissement et du poste, journée commerciale, horodatage, **mode de déclenchement**, sessions couvertes (dont fermées d'office), plages de tickets et de séquences, CA HT / TVA / TTC et tableau par taux, natures, remises, corrections de périodes antérieures, **chaque** moyen de paiement (nb, encaissé, rendu, net), espèces (fond, mouvements, attendu, compté, écart ou « comptage non effectué »), compteurs, GT de la période, cumuls mois et exercice à date, GT perpétuel et perpétuel absolu, date de mise en service, Z précédent (n° et début de hash), version logicielle, politique, mention de certification (selon D-14), « Émis hors ligne — non encore transmis » le cas échéant. Impression par défaut, désactivable au profit de l'affichage et de l'envoi électronique, toujours tracés **[défaut D-CLO-11]**. Réimpression = `IMPRESSION DUPLICATA` (« DUPLICATA n° k », I-INA-26).

**Rapport X** (non fiscal) : même moteur sur l'intervalle ouvert, titre « RAPPORT X — NON FISCAL — NE VAUT PAS CLÔTURE » ; pas d'enregistrement fiscal, mais chaque impression ou affichage sur un poste est tracé par le JET `RAPPORT_X {seq_fin_couvert, ca_ttc, sha512_contenu}` (contre-preuve INV-CLO-16) ; jamais un duplicata.

---

## 9. Mode formation (mode école)

Le « mode école » de la r1 est désigné « **mode formation** » (vocabulaire de l'expression de besoin et de CL § 12, qui en précise l'application aux clôtures, aux mentions et à la numérotation). Les identifiants techniques historiques restent : codes JET `ENTREE_ECOLE` / `SORTIE_ECOLE`, étiquettes `FR-TILO-ECOLE/…`, politiques `POL-FR-ECOLE-*`, PKI `ECOLE_PQ` / `ECOLE_CL` (CL I-01).

| Aspect | Réalisation |
|---|---|
| Stockage | **fichier SQLite distinct** (`ecole-<source>.db`) sur le poste ; **base PostgreSQL distincte** (`caisse_<siren>_ecole`) côté serveur, rôles distincts. Aucune table, vue ni requête croisée ; **même schéma** que le réel (§ 3.6, § 3.7) avec `CHECK (mode = 'FORMATION')` propre à la base |
| Sources et numérotation | identifiants **`F-<etab>-<poste>`** (r1 : `E-…`) **[défaut D-CLO-10]**, jamais réutilisés en réel ; chaîne, `seq` et `num_doc` propres, mêmes règles d'allocation ; numéro imprimé **`F-<etab>-<poste>-<num_doc>`**, Z « F-Z n° k » ; aucun compteur réel consommé par la formation, sauf un `num_doc(JET)` réel pour chacun des `ENTREE_ECOLE` et `SORTIE_ECOLE` |
| Clés | paires ML-DSA-87 + P-384 **distinctes**, émises par les **racines ÉCOLE** ; protection logicielle simple (pas besoin du TPM) |
| Domaine | étiquettes `FR-TILO-ECOLE/…` : un enregistrement formation ne peut jamais être valide dans une chaîne réelle, même avec une clé détournée |
| Politique | `POL-FR-ECOLE-2027-1` (`"ecole": true`) ; le vérificateur réel rejette toute racine, politique ou étiquette formation (INV-10, INV-CLO-13, INV-INALT-16) |
| Contenu | canon avec `"mode":"FORMATION"` dans **chaque** enregistrement (r1 : `"ECOLE"`, valeur renommée, CL I-01) ; mêmes types, même moteur de totaux, mêmes contrôles et mêmes clôtures J/M/A que le réel (LEG-SECU-04) ; GT et perpétuels **propres à la base formation** ; `Mode` est un paramètre de type Rust (`Reel` / `Formation`) qui rend impossible à la compilation l'addition d'un total formation à un total réel (§ 12.2) |
| Interface | bandeau permanent, couleur distincte, « **FORMATION — AUCUNE VENTE RÉELLE** », non masquable ; opérateur visible (LNE exig. 5) |
| Justificatifs | sur **tous** les formats (ticket, note, facture, Z, X, duplicata, PDF, courriel) : en tête **et** en pied, double hauteur, **« FORMATION - NE PAS ENCAISSER »**, plus « *** SIMULATION – FACTICE *** » répété entre les blocs (au plus toutes les 5 lignes d'articles) ; numéro `F-…`, opérateur, responsable ayant autorisé la formation ; aucune mention de certification ni QR réel. **Remplace** la mention r1 « SIMULATION — FACTICE — NE PAS REMETTRE AU CLIENT » (CL I-02) |
| Traçabilité réelle | `ENTREE_ECOLE {source_formation, responsable}` et `SORTIE_ECOLE {nb_tickets_formation, tete_formation}` inscrits au JET **réel** ; entrée seulement journée ouverte sans vente réelle en cours ou journée close ; la session réelle éventuelle est suspendue, pas fermée |
| Périphériques | tiroir non ouvert en mode formation (par défaut **[décision D-12]**) ; TPE en mode test uniquement, sinon moyens « CB SIMULÉE / ESPÈCES SIMULÉES » ; aucun envoi e-reporting ni comptable |
| Totaux et clôtures | aucun effet sur les totaux réels : bases différentes ; Z formation manuel ou à la sortie du mode, jamais imposé à l'heure fixe réelle, ni bloquant ni bloqué par le Z réel |
| Synchronisation et conservation | synchronisation facultative vers la base formation du serveur ; **conservation et archivage annuels identiques au réel (10 ans)**, en archives séparées `archive-ecole-…` **[défaut D-CLO-09]** (**[conflit résolu]** : la r1 proposait 1 an (D-12), contraire à LEG-DATA-02 / LEG-CONS-01 qui visent aussi les données du mode école ; la proposition la plus stricte est appliquée par défaut, D-12 et D-CLO-09 restant ouvertes) ; une nouvelle base formation peut être ouverte par exercice, chaînée sur la précédente |

---

## 10. Archivage, purge, restitution, tilo-verify

### 10.1 Format d'archive `FR-TILO-ARCHIVE/1`

Périodicité : **au moins une archive par exercice** (LEG-ARCH-01), couvrant **au plus un exercice** (LNE 11) ; archives **mensuelles** activées par défaut en complément **[défaut D-A13]** (dépôt plus fréquent hors du système). Génération possible à tout moment pour toute période passée encore conservée. Archive d'exercice **complète** pour les profils A / B ; variante « par volumes » réutilisant les mensuelles étudiée pour C / D **[décision D-A12]**. Spécification détaillée : AR § 4-9.

**Conteneur (écart r1 → r2, AR § 7, [conflit résolu])** : la r1 prévoyait « deflate niveau fixe, crate `zip` 9.10.0 ». **Suppression de la compression DEFLATE** : ZIP **STORED** (méthode 0), **ZIP64 systématique**, produit par un **écrivain interne** (`caisse-archive::zipw`) selon la spécification `FR-TILO-ZIP/1` **[défaut D-A01, D-A02]**. Motifs : la sortie DEFLATE dépend de la bibliothèque et de sa version (régénérer une archive doit redonner les mêmes octets pendant 10 ans) ; gain faible (≈ 70 % du volume est la signature ML-DSA-87, incompressible) ; robustesse et absence de « bombe de décompression ». Règles : entrées triées par chemin en octets UTF-8, **sauf** `manifeste.json`, `manifeste.sig.json`, `manifeste.tsr` placés en dernier ; date DOS fixe 1980-01-01 ; aucun champ supplémentaire hors ZIP64 ; aucune entrée de répertoire ; noms UTF-8 ; pas de descripteur de données. Le CRC-32 exigé par le format est une donnée de structure, **jamais** un moyen de preuve. La crate `zip` reste utilisée **en lecture** (`tilo-verify`, tests de compatibilité).

```text
archive-<siren>-<exercice>-<nature>-<n>.zip    ZIP STORED, ZIP64, déterministe (FR-TILO-ZIP/1)
│   <exercice> = AAAA ou AAAAMM-AAAAMM ; <nature> = A | M01..M12 | C01.. | Daaaammjj ;
│   <n> = num_doc ARCHIVE de SRV-A sur 6 chiffres (sans trou) ; formation : préfixe « ecole- »
├── LISEZMOI.txt                      où commencer, en français
├── NOTICE_FR.pdf / NOTICE_FR.md      notice pour l'administration (PDF/A-2u), non-informaticien (LEG-ARCH-03, LNE 19)
├── datapackage.json                  Frictionless Data Package v2 : description de tous les CSV (Table Schema)
├── donnees/
│   ├── enregistrements.jsonl         FAIT FOI : 1 ligne par enregistrement (en-tête + canon JCS + hash), trié (source_id, seq)
│   ├── signatures.jsonl              toutes les signatures (N par enregistrement)
│   └── csv/                          tickets, ticket_lignes, ticket_tva, ticket_remises, reglements, justificatifs_provisoires,
│                                      factures, facture_tickets, paiements_tentatives, impressions, sessions,
│                                      mouvements_especes, comptages, clotures, cloture_ventilation, grands_totaux, jet,
│                                      exports, archives, lots_ingestion, ancrages, sources, versions_logicielles, anomalies
│                                      (UTF-8 avec BOM [défaut D-A03], séparateur « ; », colonnes de preuve
│                                      « source_id ; seq ; hash » en tête de CHAQUE CSV, montants en centimes + euros,
│                                      neutralisation des formules [défaut D-A04])
├── preuves/
│   ├── merkle.json                   racines par source, par clôture, racine de l'archive (deux niveaux, § 4.4)
│   ├── lots_ingestion.jsonl          contre-signatures serveur
│   ├── ancrages/<jour>.tsr, .json    jetons quotidiens et feuilles des arbres d'ancrage
│   ├── ers/                          Evidence Records des archives précédentes de la série
│   └── archive_precedente.json       nom, SHA-512 du ZIP et du manifeste de l'archive précédente de la série
├── pki/                              racines, AC, certificats feuilles PQ et CL (DER + PEM), LCR / OCSP, TSA, index.csv
├── politiques/                       politiques signées (POL-FR-2027-1.json + .sig.json), lecture-recommandee.json
├── referentiel/                      versions de référentiel citées (lecture seule, non probant)
├── schemas/                          JSON Schema du canon v1 par type, manifeste-v1, sceau-v1, jsonl-v1,
│                                      jet-codes-v1.json (dictionnaire des codes JET, schémas de details, gravités),
│                                      spécification du chaînage (§ 4, en français) et vecteurs de test figés
├── restitution/<format>/<version>/   export au format de l'administration dès qu'il est défini (§ 10.5)
├── outils/                           tilo-verify (Windows x86_64, Linux x86_64 et aarch64 musl), SHA512SUMS (+ .sig.json),
│                                      SOURCES.txt ; archive d'exercice : code source vendorisé de tilo-verify [défaut D-A09]
├── manifeste.json                    JCS (AR § 8.1), en avant-dernière position
├── manifeste.sig.json                double signature détachée (ML-DSA-87, P-384) par la clé ARCHIVE sur TBS_manifeste
└── manifeste.tsr                     jeton RFC 3161 qualifié eIDAS sur SHA-512(manifeste.json)
```

`manifeste.json` (canonique JCS) : `format` (`FR-TILO-ARCHIVE`, version 1, `zip_profil` `FR-TILO-ZIP/1`), nature et nom, assujetti (SIREN, raison sociale), établissements, exercice et période métier, enregistrement de demande (`ARCHIVE_DEMANDEE`), **pour chaque source** : `seq` premier/dernier, `prev_hash_entree` (genèse ou hash de sortie de l'archive précédente), hash de sortie, nombre d'enregistrements par type, plages `num_doc`, racine Merkle de source, clôtures incluses ; **pour chaque fichier** : chemin, taille, `hash_alg`, SHA-512, nombre de lignes (toutes les entrées sauf les trois `manifeste.*`) ; racine Merkle de l'archive ; totaux de contrôle (période, par taux, par moyen, perpétuels de début et de fin) ; archive précédente ; versions logicielles rencontrées ; politiques et versions de canon ; référence du certificat ou de l'attestation de conformité ; empreintes des racines attendues ; date de génération (issue de la demande, donc reproductible) ; `retain_until` ; `chiffrement` ; `ecole`.

**Scellement à deux niveaux** (AR § 9) :

```text
TBS_manifeste(alg) = "FR-TILO/MANIFESTE/1\0"                     // niveau interne (dans le ZIP)
                   ‖ be16(alg_id) ‖ lv16(key_id) ‖ be16(hash_alg = 1)  // précision r2 : alg_id, key_id,
                   ‖ lv16(SHA-512(manifeste.json))                     // hash_alg ajoutés (AR § 22)

TBS_archive(alg)   = "FR-TILO/ARCHIVE/1\0"                       // niveau externe : ZIP COMPLET
                   ‖ be16(alg_id) ‖ lv16(key_id) ‖ be16(hash_alg = 1)
                   ‖ lv16(nom_fichier) ‖ be64(taille)
                   ‖ lv16(SHA-512(fichier ZIP)) ‖ lv16(SHA-512(manifeste.json))
```

La r1 écrivait `TBS = "FR-TILO/MANIFESTE/1\0" ‖ lv16(SHA-512(manifeste.json))` : `alg_id`, `key_id` et `hash_alg` y sont ajoutés pour la même raison que dans le TBS d'enregistrement (§ 4.3 : une signature ne peut pas être réattribuée à une autre clé ou un autre algorithme). Le **sceau externe** du fichier ZIP complet est détaché (une signature ne peut pas être incluse dans le fichier qu'elle couvre) et produit des **fichiers compagnons** :

| Fichier | Contenu |
|---|---|
| `<nom>.zip.sha512` | une ligne au format `sha512sum` (vérifiable avec `sha512sum`, `certutil`, `Get-FileHash`, `shasum -a 512`) |
| `<nom>.zip.sig` | sceau `FR-TILO-SCEAU/1` en JSON canonique : fichier, taille, `hash_alg`, empreinte, `manifeste_sha512`, `politique_id`, deux signatures (`alg_id` 257 ML-DSA-87 et 513 ECDSA P-384, `key_id`), horodatages, référence de l'enregistrement `ARCHIVE` (`SRV-A`, seq, hash) |
| `<nom>.zip.tsr` | jeton RFC 3161 sur le SHA-512 du ZIP (date certaine de l'archive complète) ; `.zip.tsa2.tsr` si deux TSA (D-07) |
| `<nom>.zip.pq.p7s`, `<nom>.zip.cl.p7s` | option : CMS `SignedData` détaché, un par PKI, vérifiable par un outil généraliste (OpenSSL ≥ 3.5) **[décision D-A06]** |
| `<nom>.zip.ers.<n>` | Evidence Record RFC 4998 cumulatif (§ 10.2) |

Aucun fichier `.sha256` n'est produit par défaut (SHA-256 interdit par l'ADR 0001) ; s'il était exigé, il serait produit dans un export, marqué « informatif, non probant », à côté du SHA-512, après amendement de l'ADR **[décision D-A05 / D-CLO-12]**. Chaque génération d'archive est tracée au JET (`ARCHIVE_DEMANDEE`, enregistrement `ARCHIVE` + miroir `ARCHIVE`, puis `ARCHIVE_DEPOSEE`, `ARCHIVE_VERIFIEE` ou `ARCHIVE_ECHEC`) et enregistrée dans `fiscal.archive`, `archive_couverture`, `archive_horodatage`, `archive_depot` (§ 3.6). Option de chiffrement de l'archive : **désactivée par défaut** **[décision D-A10]** (AR § 17).

### 10.2 Date certaine et vérifiabilité dans le temps

- **RFC 3161** : jeton d'un prestataire **qualifié eIDAS** (liste de confiance ANSSI : Certigna, Universign, Certinomis, Evidency selon des sources secondaires **[à vérifier sur la TSL]**), empreinte **SHA-512** **[à vérifier : acceptation de SHA-512 par le prestataire retenu]**. Client : `tsp-ltv` 0.7.3 (BSD-2-Clause, validation OCSP/LCR long terme) ou `x509-tsp` 0.1.0 + `reqwest`.
- La signature de la TSA est classique (RSA/ECDSA) : elle **complète** les signatures ML-DSA-87 du manifeste, elle ne les remplace pas (ADR 0001).
- **Evidence Records RFC 4998** : chaque archive (et chaque jeton d'ancrage) reçoit un ERS ; **renouvellement des horodatages** tous les 2 ans ou avant l'expiration du certificat de la TSA, et **renouvellement de l'arbre de hash** si SHA-512 venait à être affaibli. Dès qu'un prestataire d'horodatage post-quantique qualifié existe, ses jetons sont ajoutés. Chaque renouvellement est déposé comme **nouvel objet WORM** (`….zip.ers.<n>`), l'original n'est jamais touché, et inscrit au JET (`REHORODATAGE`). Aucune crate Rust ERS identifiée **[à vérifier]** : implémentation interne (`der` 0.8.3, `cms` 0.2.3, `x509-tsp`).
- Deux TSA indépendantes **[décision D-07]** pour éviter un point unique de confiance (M16).
- Deux jetons par archive : sur le SHA-512 du manifeste (interne) et sur le SHA-512 du ZIP (externe). **TSA indisponible** : l'archive **attend** (reprises, alerte à 24 h, alerte critique à 72 h) et bascule sur la seconde TSA si D-07 la retient ; aucune archive n'est enregistrée ni déposée sans jeton **[défaut D-A07]**. Échec de l'ancrage quotidien : JET `ANCRAGE_ECHEC` (I-INA-28).
- Clôtures **A** : jeton RFC 3161 dédié en plus de l'ancrage quotidien **[défaut D-CLO-13]** (§ 8.3 règle 11).
- Périmètre des arbres ERS : par assujetti **[défaut D-A14]**.

### 10.3 Stockage WORM ≥ 10 ans

| Paramètre | Valeur |
|---|---|
| Fournisseurs | **Scaleway Object Storage fr-par (primaire)** et **OVHcloud Object Storage (secondaire)**, sociétés et régions françaises ; S3 **Object Lock mode COMPLIANCE**, versionnement actif |
| Exclus | MinIO CE (archivé en 2026, binaires arrêtés), Garage (pas d'Object Lock), tout service propriétaire à API fermée (leçon QLDB) |
| `retain_until` | **fin de l'exercice + 10 ans + 1 an de marge** (LPF L. 102 B à 10 ans ; marge pour les délais de reprise et contentieux **[à confirmer avec l'expert-comptable]**) ; prolongeable, jamais réductible (JET `ARCHIVE_RETENTION`) ; **legal hold** en cas de contentieux. Les archives **mensuelles**, complémentaires, les **compagnons** (`.sha512`, `.sig`, `.tsr`, `.p7s`) et les **ERS** reçoivent le `retain_until` **de l'exercice** auquel ils appartiennent (AR § 12.3) |
| Clés d'accès | clés S3 d'**écriture** (archiveur) et de **lecture** (vérification, restitution) **séparées** ; aucune clé n'a le droit de réduire une rétention |
| Écriture | **conditionnelle** (pas d'écrasement d'un objet existant ; idempotence par comparaison du SHA-512) ; `checksum_sha512` S3 fourni à l'envoi = somme de **transport**, non probante (la preuve reste le sceau) |
| Objet témoin | une tentative de suppression d'un objet témoin doit être **refusée** (`ArchiveSink::probe_lock`) : contrôle périodique du verrouillage effectif du compartiment |
| Client | `aws-sdk-s3` 1.166.0 (Apache-2.0) avec point de terminaison Scaleway / OVH (en-têtes `x-amz-object-lock-mode`, `…-retain-until-date`) |
| Vérification post-dépôt | relecture depuis **chaque** fournisseur, SHA-512 du flux = `zip_sha512`, `tilo-verify` complet, contrôle des en-têtes de rétention (mode COMPLIANCE, `retain_until` ≥ attendu) → JET `ARCHIVE_VERIFIEE {destination}` et ligne `fiscal.archive_depot` (`VERIFIEE`) |
| File d'attente | `technique.archive_tache` (reconstructible depuis le JET), reprises à attente exponentielle (`backon`), alertes (AR § 12.4) |
| Vérification périodique | annuelle : lecture complète d'un échantillon, `HEAD` de toutes les archives, contrôle de rétention |
| Installation sans cloud | **[décision D-08]** : supports WORM hors ligne + copie chez un tiers ; un WORM sur site ne protège pas contre root |
| Données personnelles | minimisées (pseudonymes clients, nom d'affichage opérateur) car la rétention COMPLIANCE est irréversible |

### 10.4 Purge (facultative) après double vérification

Conditions **cumulatives** :
1. exercice entièrement clôturé (clôture A de l'assujetti scellée) ;
2. archive(s) couvrant tout l'exercice avec `ARCHIVE_VERIFIEE` sur **les deux** fournisseurs ;
3. **seconde vérification** juste avant la purge : comparaison de la base en ligne et de l'archive (nombre d'enregistrements par source, hashes de tête, racine Merkle recalculée depuis les partitions à purger = racine du manifeste) ;
4. délai de sécurité ≥ 30 jours après la vérification ;
5. double validation par deux personnes habilitées distinctes **[décision D-10]** ;
6. **partition entièrement couverte** : chaque sous-partition mensuelle à détacher est intégralement couverte, pour chaque source, par les intervalles `fiscal.archive_couverture` d'archives vérifiées (aucun enregistrement d'une partition hors archive) (AR § 15) ; la seconde vérification (condition 3) est une vérification de nature `AVANT_PURGE`, relue depuis chaque destination et tracée (JET `ARCHIVE_VERIFIEE {nature: AVANT_PURGE}` + ligne `fiscal.archive_depot` `VERIFIEE`).

Procédure : JET `PURGE_DEMANDEE` → contrôles 1 à 5 → procédure de purge signée exécutée sous `caisse_migration` (seule habilitée au DDL) : `DETACH PARTITION` des sous-partitions mensuelles de la classe `TRANSACTION` (`enregistrement`, `signature`, projections) de l'exercice, puis suppression → JET `PURGE {archives, partitions, nombre de lignes, racine Merkle}`.

**Jamais purgés** (LEG-CLOT-04, LEG-ARCH-07) : classe `TRACE` (JET, clôtures, lots d'ingestion, ancrages, archives, exports, politiques) ; `cloture`, `cloture_ventilation`, **`cloture_inclusion`, `cloture_plage`, `cloture_source_manquante`** (CL I-07) ; **`referentiel.exercice_version`** et tout le référentiel versionné ; `chaine_index` (squelette de chaîne) ; **`tete_chaine`, `tete_compteur`** (I-INA-31) ; `source`, `certificat`, `revocation`, `politique` ; **`archive`, `archive_horodatage`, `archive_couverture`, `archive_depot`** (AR § 22) ; `ancrage` ; `quarantaine` ; projections `jet`, `export_journal`, `ereporting_lot`, `einv_transmission`. La chaîne reste vérifiable de bout en bout : les maillons purgés sont prouvés par l'archive. La purge des enregistrements `TRANSACTION` **laisse les miroirs JET** (classe `TRACE`) : un ticket d'annulation, une session, un mouvement d'espèces ou un duplicata purgés restent référencés (source, seq, hash) dans le JET en ligne (I-INA-30).

### 10.5 Restitution à l'administration (format configurable et versionné)

- Trait `Restituteur` (§ 12.2) : chaque format a un identifiant et une version (`FR-TILO-NATIF/1`, `CSV-CONTROLE/1`, plus tard `ADMIN-<norme>/<version>`) ; registre des formats dans le code, tests de non-régression par format.
- Les exports sont produits **depuis les enregistrements canoniques** (en ligne ou archivés), jamais depuis des agrégats : tout format futur pourra être généré sur 10 ans d'historique.
- Chaque export produit un enregistrement `EXPORT` (journal des exports) : demandeur, finalité, format et version, période, SHA-512 du fichier.
- FEC (LPF A. 47 A-1) seulement si un module comptable est ajouté (hors périmètre de ce document).
- Les « normes établies par l'administration » (CGI 286 I 3° bis dernier alinéa) ne sont pas publiées au 18/12/2026 **[à vérifier, veille]** : le format natif + CSV documentés tiennent lieu de restitution en attendant.

### 10.6 Outil `tilo-verify`

- CLI **autonome** : aucun accès réseau, aucune base requise ; binaires statiques Windows et Linux, **builds reproductibles**, empreinte publiée par version ; code source publié sous licence permissive **[décision D-13]** ; manuel en français (LNE 19).
- Entrées : archive ZIP, export de base PostgreSQL (rôle `caisse_lecture`), fichier SQLite de poste, ou un QR de ticket + archive.
- Contrôles : manifeste (2 signatures, chaînes de certificats vers les racines de la politique), jeton RFC 3161 et ERS, SHA-512 des fichiers, chaînage complet par source (INV-01/02), hashes et signatures de chaque enregistrement sous sa politique **et** sous une politique de lecture fournie, recoupement JSONL ↔ CSV, invariants métier (INV-04..11) **avec le moteur unique compilé dans l'outil**, recalcul des Z et des perpétuels, racines Merkle, contre-signatures de lots, continuité entre archives successives (hash de sortie = `prev_hash` d'entrée de la suivante).
- **Implémentation cryptographique indépendante** du serveur : RustCrypto pur Rust (`ml-dsa`, `p384`, `sha2`) alors que la production signe avec `aws-lc-rs` (§ 12.5).
- Sortie : rapport en français (texte, JSON ; PDF en option), code de retour non nul en cas d'anomalie, liste précise des enregistrements fautifs.
- **Commandes** (AR § 14.2) : vérification d'une archive, d'un sceau (`sceau`), d'une série d'archives (`dossier` : continuité `prev_hash_entree` = `hash_sortie`), d'une base ou d'un fichier SQLite, preuve d'inclusion, et **`tilo-verify jet`** (contiguïté, signatures, schéma de `details` par code et `code_v`, gravités, miroirs, orphelins, chronologie : INV-INALT-01 à 16, I-INA-29) ; **codes retour** distincts par classe d'anomalie (AR § 14.4).
- **Ancres de confiance externes** : les empreintes des racines sont fournies **hors archive** (option `ancres`) ; une archive ne peut pas s'auto-certifier.
- **Source vendorisée** : le code source de `tilo-verify` est inclus dans l'archive d'exercice **[défaut D-A09]** ; licence **[décision D-13]**.
- Corpus de compatibilité : des archives produites par chaque version majeure sont conservées dans le dépôt et vérifiées par toutes les versions ultérieures de l'outil (LEG-ARCH-04).

### 10.7 Sauvegardes (distinctes de l'archive)

pgBackRest + archivage WAL vers un compartiment **séparé** (chiffrement AES-256), restauration testée chaque trimestre. Une restauration est un événement JET `RESTAURATION` ; après restauration, le serveur passe en état `RESTAURE` (ingestion et écritures suspendues) et compare ses têtes de chaîne au dernier ancrage, aux ACK des postes et aux archives déposées (détection de perte ou de retour arrière). Une source serveur ou web dont la tête a reculé sous un numéro publié est close et remplacée par une **source successeur** ; les sources de poste sont réingérées depuis les postes (§ 6.5, I-INA-15). LEG-ARCH-09 : la sauvegarde n'est jamais présentée comme archive fiscale.

---

## 11. Volumétrie, performances, index, partitionnement

### 11.1 Taille par enregistrement (estimation)

| Élément | Octets |
|---|---|
| Signature ML-DSA-87 | 4 627 (FIPS 204) |
| Signature ECDSA P-384 (r‖s) | 96 |
| Métadonnées de signature (2 × key_id 64 o + champs) | ≈ 160 |
| En-tête (3 hashes de 64 o + champs) | ≈ 300 |
| Canon d'un ticket de 5 lignes | ≈ 1 500 |
| Projections relationnelles | ≈ 800 |
| `chaine_index` | ≈ 220 |
| Index | ≈ 500 |
| **Total ticket** | **≈ 8 Ko** ; événement JET ≈ 6 Ko |

La signature ML-DSA-87 représente plus de la moitié du volume ; elle est incompressible. Clé publique ML-DSA-87 : 2 592 octets (stockée une fois par certificat).

**Taille dans l'archive** (écart r1 → r2, AR § 19.1, [conflit résolu]) : **≈ 9,5 Ko par enregistrement** **[à mesurer]** (r1 : ≈ 5,3 Ko en ZIP compressé). L'écart vient du conteneur STORED (§ 10.1), du base64 des signatures dans `signatures.jsonl` (ML-DSA-87 : 4 627 → 6 172 caractères ; ≈ 6,6 Ko de signatures par enregistrement), de l'en-tête JSONL avec trois hashes hexadécimaux (≈ 2 Ko avec le canon d'un ticket de 5 lignes) et des projections CSV qui portent chacune le `hash` hexadécimal (≈ 1,5 Ko). La signature ML-DSA-87 représente ≈ 70 % du volume de l'archive.

### 11.2 Estimation sur 10 ans (avant purge)

Hypothèse : 1,5 enregistrement par ticket (impressions, tentatives) + 35 à 50 événements JET / session par jour et par poste, ≈ 6,5 Ko en moyenne.

| Profil | Enregistrements / an | Base serveur / an | **10 ans** | Archive d'exercice (STORED, ≈ 9,5 Ko/enr.) | Avec mensuelles (×2) et 2 fournisseurs (×2) |
|---|---|---|---|---|---|
| A. Petit commerce : 1 poste, 250 tickets/j, 310 j | ≈ 127 000 | ≈ 0,8 Go | **≈ 8 Go** | ≈ 1,2 Go | ≈ 4,8 Go / an |
| B. Supérette : 5 postes, 600 tickets/j/poste, 360 j | ≈ 1,7 M | ≈ 11 Go | **≈ 110 Go** | ≈ 16 Go | ≈ 65 Go / an |
| C. Réseau : 50 postes, 1 000 tickets/j/poste, 360 j | ≈ 28 M | ≈ 180 Go | **≈ 1,8 To** | ≈ 266 Go | ≈ 1,1 To / an |
| D. SaaS : 1 000 assujettis de profil A | ≈ 127 M | ≈ 0,8 To | **≈ 8 To** | 1 000 × 1,2 Go | ≈ 4,8 To / an |

Stock WORM en régime établi (11 exercices retenus) : ≈ 53 Go (A), ≈ 0,7 To (B), ≈ 12 To (C), ≈ 53 To (D) (AR § 19.2). Le doublement mensuelles + exercice est le premier poste de coût pour C et D (variante « par volumes », D-A12). La r1 indiquait ≈ 0,7 / 9 / 150 Go / 0,7 To par an et par fournisseur, sur la base de 5,3 Ko par enregistrement.

Poste (profil B) : ≈ 2,4 Go par an de SQLite, ≈ 2,6 Go avec la rétention locale de 13 mois. Avec ECDSA P-256 seul (étude v1), le volume aurait été environ 2,5 fois plus faible : le surcoût post-quantique est de quelques Go par poste sur 10 ans, conforme à l'ADR 0001.

### 11.3 Performances (à mesurer, `criterion`)

| Opération | Ordre de grandeur attendu | Statut |
|---|---|---|
| Signature ML-DSA-87 (x86-64 récent) | 0,3 à 2 ms (rejets aléatoires) | **[à mesurer]** sur les PC de caisse cibles (y compris ARM) |
| Vérification ML-DSA-87 | 0,1 à 0,5 ms | **[à mesurer]** |
| ECDSA P-384 signature / vérification | ≈ 0,5 / 1 ms | **[à mesurer]** |
| SHA-512 d'un canon de 2 Ko | < 10 µs | — |
| Validation de vente complète (calcul + 2 signatures + commit fsync) | < 30 ms (fsync dominant) | objectif |
| Ingestion serveur (vérification double implémentation) | > 500 enregistrements/s par cœur | objectif |

### 11.4 Index (PostgreSQL)

- `chaine_index` : PK `(source_id, seq)`, unique `(source_id, type_enr, num_doc)`, unique `(hash)`, index `(date_metier, source_id)`.
- `enregistrement` : PK `(source_id, seq, classe, mois)` ; index `(type_enr, date_metier)` par partition ; index `(fiscal.code_jet(canon), recu_le) WHERE type_enr = 'JET'` (présélection, le canon est redécodé en Rust ; migration 0019, qui bloque les écritures pendant la création des index : à jouer hors service sur une base remplie) ; `(lot_seq)`.
- `ticket` : `(numero)`, `(date_metier, source_id)`, `(ref_source_id, ref_seq)` (retrouver les corrections d'un ticket).
- `reglement` : `(moyen, mois)` ; `ticket_ligne` : `(article_id, mois)`.
- `jet` : `(code, horodatage)`, `(gravite, horodatage) WHERE gravite <> 'INFO'` (I-INA-07) ; `cloture` : `(cible, periode, date_debut)` ; `cloture_inclusion` : `(inc_source_id, inc_seq)`.
- `ticket` : en plus `(type_correction)` partiel `WHERE nature <> 'VENTE'` ; `impression` : `(doc_source_id, doc_seq)` (rang des duplicatas).
- `archive_couverture` : `(source_id, seq_debut, seq_fin)` (contrôle de couverture avant purge).
- Pas d'index sur `canon` ni `valeur` (signatures) ; stockage TOAST externe sans compression pour `signature.valeur` (`ALTER COLUMN … SET STORAGE EXTERNAL` dans la migration initiale).

### 11.5 Partitionnement

- **Une base par assujetti** (§ 2.1) ; dans chaque base : `enregistrement` et `signature` partitionnées par **classe** (`TRANSACTION` / `TRACE`) puis par **mois** de date métier ; projections partitionnées par mois (celles de classe `TRACE`, comme `jet`, ne sont jamais détachées) ; création anticipée des partitions (**24 mois** d'avance, par `caisse_migration` ; **[conflit résolu]** r1 : 12 mois, porté à 24 mois par INA § 3.2 / I-INA-03, règle la plus stricte).
- Purge = `DETACH PARTITION` de mois entiers de la classe `TRANSACTION` (exercice aligné sur des mois ; un exercice décalé reste aligné sur le mois **[à vérifier pour les exercices ne commençant pas le 1er]**).
- Profil C/D : PostgreSQL unique par assujetti suffit (≤ 2 To sur 10 ans) ; au-delà, regroupement de petites bases sur des instances partagées.

---

## 12. Organisation en crates Rust

### 12.1 Workspace et périmètre fiscal

L'arborescence esquissée par la r1 (crates `caisse-*`) est **remplacée** par le workspace réel décrit dans `CLAUDE.md` (« Crates et binaires existants »). La **liste exhaustive du périmètre fiscal** exigée par LNE 20 / TECH-VERS-01, la méthode de calcul de son empreinte SHA-512 et la règle de version du noyau fiscal (toute modification du périmètre incrémente la majeure) sont tenues dans [docs/certification/perimetre-fiscal.md](../certification/perimetre-fiscal.md) ; la liste qui fait foi est `crates/tilo-version/src/perimetre.rs`, et l'historique des versions du noyau est [CHANGELOG-FISCAL.md](../../CHANGELOG-FISCAL.md).

Règles : `tilo-domain` et `tilo-fiscal` ne dépendent d'aucune crate d'I/O, d'IHM, de réseau ou de base, ni d'aucune bibliothèque cryptographique concrète autre que celles retenues par l'ADR 0001. Toute modification du périmètre incrémente la version majeure du noyau fiscal et déclenche l'évaluation d'une nouvelle justification.

### 12.2 Traits principaux (esquisses originales)

```rust
/// Identifiants du registre crypto-agile (ADR 0001 règle 2).
pub struct HashAlg(pub u16);   // 1 = SHA-512
pub struct AlgId(pub u16);     // 0x0101 = ML-DSA-87 pur, 0x0201 = ECDSA P-384/SHA-384
pub struct KeyId(pub [u8; 64]);// SHA-512(SPKI DER)

pub trait Canonicalizer {
    fn version(&self) -> u16;
    fn canonicalize(&self, body: &RecordBody) -> Result<Vec<u8>, CanonError>;
    fn parse(&self, canon: &[u8]) -> Result<RecordBody, CanonError>; // doit re-sérialiser à l'identique
}

pub trait Signer: Send + Sync {
    fn alg_id(&self) -> AlgId;
    fn key_id(&self) -> &KeyId;
    /// Signe un TBS déjà encadré (§ 4.3). Le signataire du poste refuse un seq non croissant.
    fn sign(&self, tbs: &Tbs) -> Result<SignatureBytes, SignError>;
}

pub trait Verifier: Send + Sync {
    fn alg_id(&self) -> AlgId;
    fn verify(&self, spki_der: &[u8], tbs: &[u8], sig: &[u8]) -> Result<(), VerifyError>;
}

pub trait PolicyEngine {
    fn required(&self, policy: &PolicyId) -> Result<RequiredSignatures, PolicyError>;
    fn check_record(&self, rec: &SealedRecord, certs: &CertStore, read_policy: &ReadPolicy)
        -> Result<Verdict, PolicyError>;
}

/// Newtypes de numérotation (I-INA-16) : pas d'arithmétique publique, pas de conversion depuis u64
/// hors lecture vérifiée ; on ne peut qu'obtenir le successeur (borne canonique 2^53 − 1).
pub struct Seq(core::num::NonZeroU64);
pub struct NumDoc(core::num::NonZeroU64);
pub struct RangDuplicata(core::num::NonZeroU32);

/// Tête de chaîne lue sous verrou exclusif (SQLite : BEGIN IMMEDIATE ; PostgreSQL :
/// fiscal.verrouiller_tete … FOR UPDATE — ADR 0002).
pub struct ChainHead { pub source: SourceId, pub dernier_seq: Option<Seq>, pub dernier_hash: Hash512, pub bloquee: bool }

/// Jeton d'allocation à usage unique, lié à la transaction qui l'a produit ; abandonné sans
/// append, il ne consomme rien (le ROLLBACK ou l'allocation suivante redonne le même seq).
#[must_use]
pub struct Allocation { /* tx_id, seq, num_doc, type_enr, prev_hash, prev_type_hash */ }

/// Transaction d'écriture d'UNE source. Drop sans commit = ROLLBACK. Aucune méthode de modification.
pub trait FiscalTx {
    fn head(&self) -> &ChainHead;
    fn allocate(&mut self, t: TypeEnr) -> Result<Allocation, StoreError>;
    fn append(&mut self, rec: SealedRecord) -> Result<RecordRef, StoreError>; // vérifie l'allocation
    fn commit(self) -> Result<CommitReceipt, StoreError>;                     // durable au retour
}

/// Stockage fiscal : seules opérations d'écriture = ajout, dans une transaction explicite.
/// Remplace la r1 « append(SealedBatch) » (I-INA-16).
pub trait FiscalStore {
    type Tx<'a>: FiscalTx where Self: 'a;
    fn begin_exclusive(&mut self, source: &SourceId) -> Result<Self::Tx<'_>, StoreError>;
    fn read(&self, r: &RecordRef) -> Result<SealedRecord, StoreError>;          // vérifie le hash
    fn read_range(&self, source: &SourceId, de: Seq, a: Seq) -> Result<Vec<SealedRecord>, StoreError>;
    // Aucune méthode update/delete/truncate. La purge est une procédure d'exploitation séparée (§ 10.4).
}

/// Scellement : canonicalise, hache, fait signer, construit le SealedRecord.
pub trait Sealer { fn seal(&self, alloc: Allocation, body: RecordBody) -> Result<SealedRecord, SealError>; }

/// Signataire du poste (processus caisse-signer) : anti-retour et divulgation des orphelins (§ 5.4.3).
pub trait SignataireChaine: Send + Sync {
    fn etat(&self) -> Result<EtatSignataire, SignerError>;           // dernier (seq, prev_hash, hash) signé
    fn signer(&self, d: DemandeSignature<'_>) -> Result<Vec<SignatureBytes>, SignerRefus>;
    // DemandeSignature { source, seq, prev_hash, hash, tbs, divulgation: Option<canon SIGNATURE_ORPHELINE> }
}

/// Seule porte d'entrée vers le JET (jamais tracing) ; écrit dans la transaction fournie.
pub trait Journal {
    fn record(&self, tx: &mut dyn FiscalTxDyn, commun: JetCommun, evt: JetEvent) -> Result<RecordRef, JournalError>;
}
/// Fichier d'incidents (anneau pré-alloué, chaîné SHA-512), utilisé quand la base refuse (§ 6.3).
pub trait IncidentRing {
    fn push(&mut self, inc: Incident) -> Result<IncidentId, RingError>;
    fn non_recopies(&self) -> Result<Vec<Incident>, RingError>;
    fn marquer_recopies(&mut self, jusqu_a: IncidentId, jet: &RecordRef) -> Result<(), RingError>;
}

/// Une opération = une transaction = enregistrements + JET (miroirs compris). Typestate du ticket :
/// aucune mutation après validation, corrections typées (INA § 10.3-10.4).
pub trait OperationsFiscales {
    fn vendre(&mut self, t: TicketBrouillon<Vente>) -> Result<TicketScelle<Vente, Reel>, OperationError>;
    fn corriger<N: Correction>(&mut self, t: TicketBrouillon<N>) -> Result<TicketScelle<N, Reel>, OperationError>;
    fn duplicata(&mut self, doc: &RecordRef, motif: Motif, canal: Canal, auth: Autorisation<DroitDuplicata>)
        -> Result<DuplicataScelle, OperationError>;
    fn tiroir_sans_vente(&mut self, motif: MotifTiroir, auth: Autorisation<DroitTiroir>)
        -> Result<PermisTiroir, OperationError>;                            // tiroir commandé après COMMIT
}
/// Rendu des justificatifs exclusivement depuis le canon scellé (original et duplicata).
pub trait RenduJustificatif {
    fn original(&self, doc: &SealedRecord, mentions: &[Mention]) -> Result<Justificatif, RenduError>;
    fn duplicata(&self, doc: &SealedRecord, imp: &ImpressionScellee, mentions: &[Mention]) -> Result<Justificatif, RenduError>;
}

/// Mode réel / formation en paramètre de type (CL I-16) : un total formation ne peut pas
/// être additionné à un total réel (erreur de compilation).
pub trait Mode: sealed::Sealed + 'static { const CANON: &'static str; }   // Reel = "REEL", Formation = "FORMATION"

/// Moteur unique de totaux, versionné (moteur_v) ; registre de toutes les versions pour le vérificateur.
pub trait MoteurTotaux {
    fn version(&self) -> MoteurV;
    fn agreger<M: Mode>(&self, enrs: &[Verified<M>], periode: &PeriodeMetier) -> Result<Agregats, TotauxError>;
}
/// Calcul de dates métier (coupure, changements d'heure), injectable pour les tests (crate jiff).
pub trait HorlogeMetier: Send + Sync {
    fn maintenant(&self) -> Horodatage;
    fn date_metier(&self, h: Horodatage, p: &ParametresCloture) -> NaiveDateMetier;
    fn prochaine_echeance_z(&self, apres: Horodatage, p: &ParametresCloture) -> Horodatage;
}
/// Poste et poste virtuel web : Z + cascade M/A en une transaction ; rapport X tracé.
pub trait ClotureService<M: Mode> {
    fn rapport_x(&self, filtre: FiltreX) -> Result<RapportX, ClotureError>;
    fn cloturer_journee(&mut self, d: Declenchement) -> Result<Vec<ClotureScellee>, ClotureError>;
    fn rattraper_cascade(&mut self) -> Result<Vec<ClotureScellee>, ClotureError>;
}
/// Serveur (HSM) : clôtures d'établissement et d'assujetti, clôture groupée.
pub trait ClotureEtablissementService {
    fn cloturer_jour(&mut self, etab: &EtabId, jour: NaiveDateMetier, echeance_atteinte: bool)
        -> Result<Option<ClotureScellee>, ClotureError>;                    // None : attente des Z
    fn cloturer_mois(&mut self, etab: &EtabId, mois: Mois) -> Result<ClotureScellee, ClotureError>;
    fn cloturer_exercice(&mut self, etab: &EtabId, ex: &ExerciceId) -> Result<ClotureScellee, ClotureError>;
    fn cloturer_exercice_assujetti(&mut self, ex: &ExerciceId) -> Result<ClotureScellee, ClotureError>;
}
/// Planificateur (poste et serveur) : Z auto, secours, cascades, échéances.
pub trait PlanificateurClotures { fn tick(&mut self, maintenant: Horodatage) -> Result<Vec<ActionCloture>, ClotureError>; }
// Aucune méthode rouvrir / recalculer / reset / supprimer (CL § 15).

pub trait TimeStamper {
    fn timestamp(&self, digest_sha512: &[u8; 64]) -> Result<TimeStampToken, TsaError>;
}

/// Archivage (AR § 20.2) : l'esquisse r1 « Archiver { build, deposit, verify_deposit } » est REMPLACÉE.
/// Planification pure (tilo-fiscal), à partir d'une vue en lecture du registre.
pub trait ArchivePlanner {
    fn plan(&self, nature: ArchiveNature, registre: &dyn RegistreLecture) -> Result<ArchivePlan, PlanError>;
    fn preconditions(&self, plan: &ArchivePlan, registre: &dyn RegistreLecture) -> Result<(), Vec<Precondition>>;
}
/// Génération, scellement (interne + externe) et enregistrement ARCHIVE + miroir JET (caisse-archive).
pub trait Archiver {
    fn build(&self, plan: &ArchivePlan, source: &mut dyn RecordSource, ws: &mut dyn Workspace)
        -> Result<BuiltArchive, ArchiveError>;
    fn seal(&self, built: BuiltArchive, signers: &[&dyn Signer], tsa: &[&dyn TimeStamper])
        -> Result<SealedArchive, ArchiveError>;
    fn register(&self, sealed: &SealedArchive, store: &mut dyn FiscalStoreDyn) -> Result<RecordRef, ArchiveError>;
}
/// Destination de dépôt (S3 Object Lock, support physique). Aucune méthode de suppression.
pub trait ArchiveSink: Send + Sync {
    fn id(&self) -> &SinkId;
    fn worm(&self) -> WormLevel;
    async fn put(&self, key: &ObjectKey, data: &mut (dyn tokio::io::AsyncRead + Unpin + Send),
                 taille: u64, sha512: &Hash512, retention: &RetentionSpec) -> Result<PutReceipt, SinkError>;
    async fn head(&self, key: &ObjectKey) -> Result<Option<ObjectState>, SinkError>;
    async fn get(&self, key: &ObjectKey) -> Result<Box<dyn tokio::io::AsyncRead + Unpin + Send>, SinkError>;
    async fn extend_retention(&self, key: &ObjectKey, until: jiff::Timestamp) -> Result<(), SinkError>;
    async fn set_legal_hold(&self, key: &ObjectKey, on: bool) -> Result<(), SinkError>;
    async fn probe_lock(&self) -> Result<(), SinkError>;   // Ok seulement si la suppression témoin est REFUSÉE
}
/// Vérification d'archives : nom distinct du trait cryptographique `Verifier` ci-dessus (AR § 22).
pub trait ArchiveVerifier {
    fn verify_archive(&self, zip: &mut dyn ReadSeek, opts: &VerifyOptions) -> VerifyReport;
    fn verify_seal(&self, fichier: &mut dyn std::io::Read, sceau: &Sceau, jetons: &[TimeStampToken],
                   ers: &[EvidenceRecord], opts: &VerifyOptions) -> VerifyReport;
    fn verify_series(&self, archives: &[ArchiveHandle], opts: &VerifyOptions) -> VerifyReport;
    fn prove_inclusion(&self, zip: &mut dyn ReadSeek, source: &SourceId, seq: u64) -> Result<InclusionProof, VerifyError>;
}
/// Evidence Records RFC 4998 (implémentation interne).
pub trait EvidenceRecorder {
    fn initial(&self, empreintes: &[Hash512], tsa: &dyn TimeStamper) -> Result<Vec<EvidenceRecord>, ErsError>;
    fn renouveler_horodatage(&self, ers: &[EvidenceRecord], tsa: &dyn TimeStamper) -> Result<Vec<EvidenceRecord>, ErsError>;
    fn renouveler_arbre(&self, ers: &[EvidenceRecord], donnees: &mut dyn Iterator<Item = Hash512>, nouveau: HashAlg,
                        tsa: &dyn TimeStamper) -> Result<Vec<EvidenceRecord>, ErsError>;
}

pub trait Restituteur {
    fn format_id(&self) -> &'static str;     // "FR-TILO-NATIF"
    fn format_version(&self) -> u16;
    fn export(&self, records: &mut dyn Iterator<Item = SealedRecord>, out: &mut dyn std::io::Write)
        -> Result<ExportSummary, ExportError>;
}

/// Module de sécurisation interchangeable (France par défaut).
pub trait RegimeFiscal {
    fn id(&self) -> &'static str;                         // "FR-286-3BIS"
    fn default_policy(&self) -> PolicyId;
    fn closure_rules(&self) -> ClosureRules;              // J/M/A, impératives
    fn receipt_mentions(&self, rec: &SealedRecord) -> Vec<Mention>;
    fn restituteurs(&self) -> Vec<Box<dyn Restituteur>>;
    fn extra_checks(&self, rec: &SealedRecord) -> Result<(), RegimeError>;
}
```

Esquisses complètes et types associés : INA § 10 (numérotation, transaction, typestate du ticket, JET, signataire, duplicata), CL § 15 (moteur, clôtures, horloge) et AR § 20.2 (archivage). Les traits `Signer`, `Verifier`, `TimeStamper`, `PolicyEngine`, `Restituteur` et `RegimeFiscal` sont inchangés.

### 12.3 Module de sécurisation interchangeable (option)

Le noyau (chaîne, signatures, politiques, archives) est commun. `RegimeFiscal` encapsule ce qui dépend du pays : clôtures, mentions des justificatifs, formats de restitution, contrôles propres, adaptations prévues par CIBS L. 216-40 al. 3 (discothèques, billetterie). `caisse-secu-fr` est la seule implémentation livrée. D'autres régimes (Allemagne, Autriche, Italie, Portugal, Belgique) sont des extensions possibles ; certains imposent un **matériel ou service certifié tiers** (ex. TSE allemande) qui peut être incompatible avec la règle d'indépendance **[à vérifier au cas par cas]**. Hors MVP.

### 12.4 Points d'extension e-reporting et facturation électronique

- `EReporting` : construit les agrégats journaliers B2C par taux de TVA et les données d'encaissement **à partir des clôtures** (moteur unique) ; transmission à une plateforme agréée par un connecteur interne (API publique de la PA, pas de SDK propriétaire) ; chaque transmission et chaque accusé sont des enregistrements `EREPORTING_LOT` (classe `TRACE`). Calendrier : 01/09/2027 pour les PME **[à vérifier]**.
- `FacturationElectronique` : génère la facture électronique (formats du socle : UBL, CII, Factur-X **[à vérifier]**) depuis l'enregistrement `FACTURE` ; états de transmission en `EINV_TRANSMISSION`.

### 12.5 Crates retenues (versions et licences relevées sur crates.io le 2026-12-18)

| Rôle | Crate | Version | Licence | Remarques |
|---|---|---|---|---|
| **Crypto de production** (ML-DSA-87, ECDSA P-384, AES-256-GCM, HKDF-SHA-512, SHA-512) | `aws-lc-rs` | 1.20.0 | ISC AND (Apache-2.0 OR ISC) | ML-DSA **stabilisé** dans `aws_lc_rs::signature` (`ML_DSA_*`, `PqdsaKeyPair` ; l'ancien module `unstable::signature` est déprécié). Dépend de `aws-lc-sys` |
| | `aws-lc-sys` | 0.48.0 | ISC, Apache-2.0, MIT, BSD-3-Clause, MIT-0 (expression composée) | code C : chaîne de compilation C/CMake requise **[à vérifier sous Windows]** ; ajouter `MIT-0` à la liste `cargo-deny` |
| **Vérification indépendante** ML-DSA-87 | `ml-dsa` (RustCrypto) | 0.1.3 | Apache-2.0 OR MIT | FIPS 204 final ; vecteurs ACVP (`key-gen.json`, `sig-gen.json`, `sig-ver.json`) et Wycheproof dans le dépôt ; **jamais audité** (avertissement du README) |
| Alternative / 3e implémentation (tests différentiels) | `fips204` | 0.5.1 | MIT OR Apache-2.0 | FIPS 204 final (13/08/2024), sans `unsafe`, `no_std`, vecteurs NIST + Wycheproof ; audit **[à vérifier]** |
| Veille (implémentation partiellement vérifiée formellement) | `libcrux-ml-dsa` | 0.0.13 | Apache-2.0 | pré-1.0, non retenue pour l'instant |
| ML-KEM-1024 (TLS via rustls ; usage direct éventuel) | `aws-lc-rs` (`kem::ML_KEM_1024`) ; `ml-kem` | 1.20.0 ; 0.3.8 | ; Apache-2.0 OR MIT | `ml-kem` : FIPS 203 final ; `fips203` 0.5.0 (MIT OR Apache-2.0) en tests |
| ECDSA P-384 (vérification indépendante) | `p384` / `ecdsa` | 0.14.0 / 0.17.1 | Apache-2.0 OR MIT | |
| SHA-512 | `sha2` | 0.11.3 | MIT OR Apache-2.0 | |
| HKDF / AES-GCM / AES-GCM-SIV (pur Rust) | `hkdf` / `aes-gcm` / `aes-gcm-siv` | 0.13.0 / 0.11.1 / 0.12.1 | MIT OR Apache-2.0 | repli si `aws-lc-rs` indisponible |
| Traits signature | `signature` | 3.0.0 | Apache-2.0 OR MIT | |
| TLS 1.3 + ML-KEM-1024 | `rustls` (fournisseur aws_lc_rs) | 0.23.49 | Apache-2.0 OR ISC OR MIT | groupes `SECP384R1MLKEM1024` et `MLKEM1024` disponibles ; `rustls-post-quantum` 0.2.4 devenu inutile |
| LMS (option signature logicielle) | `hbs-lms` | 0.1.1 (0.2.0-alpha.1) | Apache-2.0 | dernière publication 09/2024, **immature** ; LMS en HSM préféré |
| TPM 2.0 | `tss-esapi` | 7.7.0 (8.0.0-alpha.4) | Apache-2.0 | Linux ; pas encore v185 **[à vérifier]** |
| PKCS#11 3.2 (HSM, jetons) | `cryptoki` | 0.12.1 | Apache-2.0 | expose `MlDsa`, `MlKem` |
| X.509 / DER / SPKI / PKCS#8 | `x509-cert` / `der` / `spki` / `pkcs8` | 0.3.2 / 0.8.3 / 0.8.1 / 0.11.0 | Apache-2.0 OR MIT | |
| Génération de certificats | `rcgen` | 0.14.12 | MIT OR Apache-2.0 | prise en charge ML-DSA **[à vérifier]** |
| CMS / TSP | `cms` / `x509-tsp` | 0.2.3 / 0.1.0 | Apache-2.0 OR MIT | versions rc en cours (0.3.0-rc.2 / 0.2.0-rc.0) |
| Client RFC 3161 + LTV | `tsp-ltv` | 0.7.3 | BSD-2-Clause | alternative `sigstore-tsa` 0.18.0 (Apache-2.0) |
| Aléa / effacement / temps constant | `getrandom` / `zeroize` / `subtle` | 0.4.4 / 1.9.2 / 2.6.1 | MIT OR Apache-2.0 / Apache-2.0 OR MIT / BSD-3-Clause | |
| JSON canonique | `serde_json_canonicalizer` | 0.4.1 | MIT | RFC 8785 |
| Normalisation Unicode | `unicode-normalization` | 0.1.26 | (MIT OR Apache-2.0) AND Unicode-3.0 | |
| SQLite / PostgreSQL | `rusqlite` / `sqlx` | 0.44.0 / 0.9.1 | MIT / MIT OR Apache-2.0 | |
| S3 Object Lock | `aws-sdk-s3` | 1.166.0 | Apache-2.0 | **confirmée** (AR § 20.4) : `PutObject` expose `object_lock_mode`, `object_lock_retain_until_date`, `object_lock_legal_hold_status` et `checksum_sha512` ; compatibilité Scaleway / OVH **[à vérifier en intégration]** |
| ZIP | `zip` | 9.10.0 | MIT | **lecture seule** (`tilo-verify`, tests de compatibilité) ; l'écriture passe par l'écrivain interne STORED (§ 10.1, D-A01) |
| Dates / décimaux | `jiff` / `rust_decimal` | 1.1.1 / 1.43.0 | Unlicense OR MIT / MIT | `jiff` : calcul des dates locales (coupure, changements d'heure) derrière `HorlogeMetier` ; mise à jour de tzdata **[à vérifier]** (CL I-17) |
| QR code (Z, justificatifs) | `qrcode` | **[à vérifier : version]** | MIT OR Apache-2.0 **[à vérifier]** | candidat (CL I-17) |
| CSV | `csv` | 1.4.0 | Unlicense OR MIT | écriture RFC 4180 des projections d'archive (AR § 20.4) |
| JSON Schema | `jsonschema` / `schemars` | 0.66.1 / 1.2.3 | MIT / MIT | validation (tests, `tilo-verify`) ; `schemars` comme outil de départ seulement : schémas publiés écrits et figés à la main |
| Reprises | `backon` | 1.7.1 | Apache-2.0 | attente exponentielle de la file d'archivage |
| Notice PDF | `typst` | 0.15.1 | Apache-2.0 | candidate (PDF/A **[à vérifier]**) ; alternative `printpdf` 0.13.4 |
| CLI | `clap` | 4.6.10 | MIT OR Apache-2.0 | `tilo-verify` |
| HTTP | `axum` / `reqwest` | 0.8.9 / 0.13.5 | MIT / MIT OR Apache-2.0 | |
| Tests | `proptest` / `insta` | 1.12.0 / 1.49.0 | MIT OR Apache-2.0 / Apache-2.0 | |
| Politique de licences | `cargo-deny` | 0.22.3 | MIT OR Apache-2.0 | |

**Écartées** : `openssl` / `openssl-sys` (banni par `deny.toml`) ; `oqs` 0.11.0 (liaison liboqs, orientée expérimentation **[à vérifier]**) ; `pqcrypto-mldsa` 0.1.2 (PQClean) ; `pkcs11` 0.5.0 (abandonnée, 2020) ; `x509-certificate` / `cryptographic-message-syntax` (MPL-2.0, inutiles ici) ; `ct-merkle` / `rs_merkle` (Merkle interne, § 4.4) ; `ed25519-dalek` et `p256` (algorithmes interdits par l'ADR) ; `object_store` 0.14.3 (aucune API Object Lock) et `rust-s3` 0.39.0 (rétention seulement par en-têtes bruts, repli possible) (AR § 20.4) ; `age` 0.13.0 (X25519 / ChaCha20-Poly1305, hors CNSA 2.0) et `sequoia-openpgp` (LGPL) pour l'option de chiffrement ; la crate `zip` en écriture (D-A01) ; toute implémentation « Kyber/Dilithium » antérieure à FIPS 203/204 ; MinIO, KurrentDB (KLv1), immudb ; tout SDK de caisse ou de TPE.

**Choix de la bibliothèque cryptographique** **[décision D-06]** : signature en production avec `aws-lc-rs` (maturité, même fournisseur que `rustls` pour ML-KEM-1024, module FIPS 140-3 disponible pour AWS-LC — couverture de ML-DSA par la validation **[à vérifier]**) ; **vérification différentielle** par RustCrypto (`ml-dsa`, `p384`) à l'ingestion et dans `tilo-verify`. Alternative « 100 % Rust » (sans code C) : signer avec `ml-dsa` ou `fips204`, au prix de l'absence d'audit.

---

## 13. Stratégie de tests

### 13.1 Tests de propriétés (`proptest`) — `tilo-fiscal`, `tilo-domain`

- Canonicalisation : déterminisme, idempotence `canon(parse(c)) == c`, NFC, refus des flottants et des entiers > 2^53, ordre des clés, refus des champs inconnus.
- Chaînage : pour toute chaîne générée, **toute** mutation d'un octet (en-tête, canon, signature), suppression, insertion, permutation, duplication, troncature est détectée et localisée.
- Moteur de totaux : additivité (`total(A ∪ B) = total(A) + total(B)`), cohérence ventilation TVA / totaux, arrondis (demi supérieur) sur des millions de paniers aléatoires, annulation = inverse exact, perpétuels monotones.
- Clôtures : `Z_M = Σ Z_J`, `Z_A = Σ Z_M`, intervalles contigus, aucun ticket hors clôture.
- Tests de mutation (`cargo-mutants` **[à vérifier : version, licence]**) sur les invariants, pour détecter les tests trop faibles (leçon TiBillet).

### 13.2 Vecteurs officiels et implémentations croisées

- **ACVP NIST** : ML-DSA-87 keyGen / sigGen (déterministe et hedged) / sigVer ; ML-KEM-1024 encap/decap ; ECDSA P-384 SigGen/SigVer ; SHA-512 ; HMAC/HKDF-SHA-512 ; AES-256-GCM. Exécutés contre `aws-lc-rs`, `ml-dsa` et `fips204` en CI.
- **Wycheproof** (ML-DSA, ECDSA P-384, AES-GCM).
- **Tests différentiels** : 10⁶ signatures produites par `aws-lc-rs` vérifiées par RustCrypto et `fips204` (et réciproquement), y compris signatures et clés malformées.
- Vecteurs **propres au projet** figés (instantanés `insta`) : canon, cadre, hash, genèse, Merkle, TBS. Ils deviennent l'annexe de la spécification fournie à l'administration.

### 13.3 Falsification (suite « attaquant »)

Sur un jeu de données réaliste : modification d'un montant via `sqlite3` après suppression des triggers ; `UPDATE` en superuser PostgreSQL ; suppression d'un ticket ; réordonnancement ; rejeu d'un lot ; restauration d'une ancienne copie SQLite (rollback) ; substitution de clé et de certificat ; retrait de la signature ML-DSA (rétrogradation) ; politique antérieure déclarée ; clé école dans une chaîne réelle ; Z modifié ; archive modifiée (un octet d'un CSV, d'un JSONL, du manifeste) ; jeton TSA d'une autre archive. **Chaque cas doit être détecté** par l'ingestion et/ou `tilo-verify`, avec un message précis. Suites complètes : cas T-01 à T-24 d'INA § 9.4 (dont trigger désactivé ou supprimé détecté par l'empreinte de schéma — T-02, T-03 —, restauration d'une sauvegarde PostgreSQL — T-09 —, JET miroir supprimé — T-18 —, modification directe de `fiscal.tete_chaine` — T-19 —, contenu orphelin présenté au serveur — T-21 —, référentiel inséré sans JET — T-23) et CL § 17.4 (I-INA-19) ; archive : un octet modifié dans le ZIP hors manifeste, compagnon `.sig` d'une autre archive, entrée ajoutée au ZIP (AR § 21.1).

### 13.4 Chaos et pannes

- `kill -9` du poste à chaque étape de `valider_vente` (boucle de 10 000 itérations) : ni trou, ni enregistrement non signé, ni justificatif sans enregistrement.
- Coupure d'alimentation simulée (machine virtuelle arrêtée brutalement ; outils de type LazyFS / dm-flakey **[à vérifier]**).
- Disque plein (système de fichiers de petite taille / quota) : blocage propre, Z et sync encore possibles.
- Sauts d'horloge (`libfaketime` **[à vérifier]**), dérive lente.
- Réseau : coupures, latence, lots dupliqués ou réordonnés, ACK perdus (proxy de fautes) ; serveur redémarré pendant un lot.
- TPM / signataire indisponible ; HSM indisponible côté serveur (ingestion suspendue, pas de signature dégradée).
- `kill -9` à chaque étape de l'allocation et du scellement du miroir (avant et après signature, entre deux `INSERT`, pendant le `COMMIT`) : ni trou, ni original sans miroir, signatures orphelines toutes divulguées au redémarrage ; `SQLITE_BUSY` prolongé, `lock_timeout` PostgreSQL ; HSM indisponible au milieu d'un lot ; fichier d'incidents plein (aucune entrée non recopiée écrasée) : INA § 9.5 (I-INA-19). Perte totale de `technique.db` ou du schéma `technique` : aucune perte fiscale (INA T-24).

### 13.5 Scénarios fiscaux de bout en bout

Vente simple ; multi-taux ; remises ligne et globale ; paiement mixte avec rendu ; refus TPE puis espèces ; annulation ; retour partiel ; facture depuis ticket ; duplicata ; addition provisoire puis ticket ; tiroir sans vente ; session avec écart ; Z, M, A ; Z forcé avec session ouverte ; poste hors ligne 3 jours puis resynchronisation ; Z tardif ; panne pendant paiement CB (réconciliation) ; rotation de clé ; remplacement de poste ; mode école (isolation complète, totaux réels inchangés) ; changement de taux de TVA au 1er du mois ; mise à jour logicielle (perpétuels conservés) ; archive annuelle + vérification + purge + vérification après purge ; poste virtuel web ; export de restitution. Compléments : scénarios d'INA § 9.6 (annulation d'un ticket d'une période close, retours partiels successifs, échange avec solde à payer ou à rembourser, avoir émis puis utilisé, correction de moyen de paiement, réémission, double retour inter-postes, duplicatas avec responsable, duplicata d'un ticket purgé relu dans l'archive, restauration serveur, formation) et de CL § 17.3 (Z différé, Z de secours, coupure et changement d'heure, M vides, exercice décalé, J-etab incomplètes puis rattrapage, clôture groupée de 40 postes, purge puis preuve Merkle) (I-INA-19).

### 13.6 Compatibilité dans le temps et migrations

Corpus d'archives et de bases de chaque version majeure conservé dans le dépôt et vérifié par toutes les versions suivantes ; tests de migration de schéma sur jeux réels avec vérification complète de la chaîne avant et après (leçon Dolibarr) ; CI : `cargo fmt --check`, `clippy -D warnings`, `cargo nextest`, `cargo deny check`, `cargo audit`, SBOM `cargo-cyclonedx`, build reproductible de `tilo-verify` vérifié.

---

## 14. Risques, points à vérifier, décisions

### 14.1 Risques

| # | Risque | Impact | Mitigation |
|---|---|---|---|
| R1 | Le certificateur (LNE / NF525) n'accepte pas ML-DSA, ou impose une liste et un ordre de champs, ou des chaînes distinctes par type | refonte du canon | double signature (ECDSA P-384 accepté par LNE v1.8, ≥ 256 bits) ; `canon_v` versionné ; `prev_type_hash` ; **obtenir le référentiel avant de figer `canon_v = 1`** |
| R2 | Aucun TPM ML-DSA disponible à court terme | protection plus faible de la clé PQ du poste | option B + contre-signature + ancrage (§ 5.4) ; trait `Signer` prêt pour TPM v185 / jetons |
| R3 | Bogue dans une implémentation ML-DSA non auditée | signatures invalides acceptées ou valides refusées | vérification différentielle (3 implémentations), ACVP, Wycheproof, `aws-lc-rs` en production |
| R4 | HSM sans ML-DSA | clés serveur PQ hors HSM | repli documenté (graine chiffrée par KEK du HSM, processus isolé) ; choix du HSM (D-04) |
| R5 | Normes de restitution de l'administration publiées tardivement ou incompatibles | développement d'un exporteur | `Restituteur` versionné, export depuis le canon, données complètes conservées |
| R6 | Volumétrie ML-DSA (≈ 2,5× l'étude v1) | coûts de stockage SaaS | estimation § 11 (quelques Go par poste sur 10 ans) ; contre-signature par lot ; purge après archive |
| R7 | Rétention COMPLIANCE irréversible et RGPD | données personnelles conservées 11 ans | minimisation (pseudonymes), aucune donnée client nominative dans le canon des tickets |
| R8 | Défaillance d'un fournisseur S3 ou d'une TSA sur 10 ans | perte d'une copie / d'une date certaine | deux fournisseurs, deux TSA, ERS, archives autoportantes |
| R9 | Évolution du droit (décret L. 216-40, LF 2027, référentiels LNE alignés sur 10 ans) | paramètres à ajuster | veille (CLAUDE.md), paramètres versionnés, rétention paramétrable à la hausse |
| R10 | Dépendance C (`aws-lc-sys`) : compilation Windows, chaîne d'approvisionnement | build | builds reproductibles, CI Windows, alternative pur Rust (D-06) |
| R11 | Erreur de manipulation du DDL de purge | perte de données en ligne | purge seulement après double vérification, double validation, procédure signée, données déjà en WORM, condition de couverture complète des partitions (§ 10.4) |
| R12 | Contention sur la tête de chaîne d'un poste virtuel très sollicité (verrou tenu pendant la signature HSM) | débit web limité | plusieurs sources `WEB-<site>-<n>` ; `lock_timeout` ; mesure en charge **[à mesurer]** (ADR 0002) |
| R13 | Volume des archives STORED (≈ 9,5 Ko par enregistrement, mensuelles + exercice, deux fournisseurs) | coût de stockage WORM pour les profils C / D | variante « par volumes » (D-A12) ; DEFLATE vendorisé seulement si le volume l'impose (D-A02) |
| R14 | Un administrateur racine exploite la re-signature d'une position orpheline | un contenu signé non publié par position | divulgation obligatoire `SIGNATURE_ORPHELINE`, refus du hash orphelin partout (INV-INALT-13), contre-signature serveur |

### 14.2 Points [à vérifier] (consolidés)

1. Référentiels NF525 / LNE v1.8 FR : acceptation de ML-DSA-87 en parallèle d'ECDSA P-384, du schéma « signature d'un TBS contenant le hash », liste et ordre imposés des champs, chaînes distinctes par type, JET.
2. Disponibilité de puces TPM 2.0 v185 (ML-DSA) chez les fabricants et prise en charge par Windows / Linux ; prise en charge de P-384 et d'un SRK ECC P-384 / AES-256 par les TPM des PC de caisse ciblés ; liaison Rust CNG / Platform Crypto Provider ; `tss-esapi` 8.x.
3. Prise en charge de `CKM_ML_DSA` (PKCS#11 3.2) par le HSM retenu ; jetons matériels ML-DSA.
4. `aws-lc-rs` : exposition du contexte ML-DSA ; couverture de ML-DSA par la validation FIPS 140-3 d'AWS-LC ; compilation sous Windows.
5. Audit indépendant de `fips204` ; `rcgen` / `x509-cert` et ML-DSA dans X.509 (numéro de RFC LAMPS final) ; vérification de certificats ML-DSA par `rustls` / `webpki`.
6. Prestataires d'horodatage qualifiés (TSL ANSSI) acceptant SHA-512 ; disponibilité d'un horodatage post-quantique.
7. Absence de crate Rust pour RFC 4998 (ERS).
8. PostgreSQL 19 et pgaudit 19 ; contraintes de partitionnement pour les exercices décalés.
9. Normes de restitution de l'administration (CGI 286 I 3° bis dernier alinéa) ; décret CIBS L. 216-40.
10. Calendrier e-reporting PME (01/09/2027) et formats de facture électronique du socle.
11. Marge de rétention (+1 an) avec l'expert-comptable ; alignement du BOFiP et du référentiel LNE sur 10 ans.
12. Performances ML-DSA-87 sur le matériel de caisse ciblé (dont ARM) **[à mesurer]**.
13. Outils de test (`cargo-mutants`, LazyFS, `libfaketime`) : versions et licences.
14. PostgreSQL : liste exacte des étiquettes admises par `ddl_command_start` ; `REVOKE SET ON PARAMETER` (PG ≥ 15) pour `synchronous_commit` et `session_replication_role` ; clonage des triggers d'instruction `TRUNCATE` sur les partitions ; paramètre `event_triggers` (PG ≥ 17) ; pgaudit pour PG 18 (INA § 3).
15. `rusqlite` 0.44 : feature Cargo et signature de `Connection::authorizer`, `set_db_config` (`SQLITE_DBCONFIG_DEFENSIVE`).
16. LNE exig. 11 et archive d'un premier exercice > 12 mois (une archive d'exercice ≤ 24 mois ou plusieurs archives) (CL I-14, D-CLO-08).
17. ML-DSA dans CMS (RFC LAMPS) et prise en charge par OpenSSL ≥ 3.5 pour les compagnons `.p7s` (D-A06) ; limites de taille d'objet et de multipartie chez les fournisseurs S3.
18. Version et licence de la crate `qrcode` ; mise à jour de tzdata pour `jiff`.
19. Durée de conservation exigée pour les données du mode école (D-CLO-09) ; acceptation par le certificateur de la granularité des suppressions de panier agrégées (D-INA-12).
20. Comportement du compteur TPM NV (usure) pour la fréquence d'incrément proposée (D-INA-15).

### 14.3 Décisions à prendre par l'utilisateur

| ID | Décision | Proposition |
|---|---|---|
| D-01 | Isolation multi-assujetti | **une base PostgreSQL par assujetti** |
| D-02 | Opérateur des AC (éditeur en SaaS / assujetti sur site) | éditeur pour le SaaS ; AC assujetti dans le HSM local pour le sur site, racines éditeur |
| D-03 | Arc OID privé (EKU « scellement fiscal », extensions) | obtenir un arc d'entreprise (IANA PEN) |
| D-04 | HSM serveur (matériel, micrologiciel ML-DSA) et repli | HSM PKCS#11 3.2 avec ML-DSA ; repli graine chiffrée sous KEK HSM |
| D-05 | Seuils hors ligne (alerte 15 min / 24 h ; blocage du Z local au-delà de 72 h sans Z imprimé) | à valider selon les métiers (marchés, foires) |
| D-06 | Bibliothèque crypto de production | **`aws-lc-rs` + vérification RustCrypto** ; alternative 100 % Rust |
| D-07 | Prestataire(s) d'horodatage | deux TSA qualifiées eIDAS |
| D-08 | Installation sans cloud : support WORM | supports WORM hors ligne + copie chez un tiers |
| D-09 | Nom de l'opérateur sur les tickets et dans le canon | nom d'affichage court (prénom ou code) |
| D-10 | Double validation (paramètres fiscaux, purge) | oui, deux personnes habilitées |
| D-11 | Rétention locale du poste et réserve disque | 13 mois ; réserve 500 Mo + lest 256 Mo |
| D-12 | Mode école : tiroir, synchronisation, conservation | tiroir désactivé ; sync facultative ; conservation : **r1 « 1 an » ; proposition remplacée par D-CLO-09 (10 ans, archives séparées)**, appliquée par défaut au § 9, décision toujours ouverte |
| D-13 | Licence de `tilo-verify` (et du projet) | Apache-2.0 OR MIT pour `tilo-verify` |
| D-14 | Voie de justification (LNE ou NF525) | certification (recommandation du document légal) ; choisir l'organisme **avant** de figer le canon |
| D-15 | **Amender l'ADR 0001** : TLS `SECP384R1MLKEM1024` puis `MLKEM1024` (disponibles dans rustls 0.23.49), suppression de l'écart X25519MLKEM768 | oui |
| D-16 | Système d'exploitation des postes (Windows / Linux) : conditionne l'accès TPM | Linux privilégié pour `tss-esapi` ; Windows à qualifier |
| D-17 | Mettre à jour `TECH-STO-03` dans `docs/legal/obligations-caisse.md` (cite encore P-256 / Ed25519 / HMAC-SHA-256) pour renvoyer à l'ADR 0001 | oui, par une PR dédiée |

**Décisions ouvertes reportées des documents complémentaires** (non tranchées ici ; l'option proposée est appliquée par défaut dans ce document là où elle conditionne le schéma, avec la mention **[défaut D-…]**) :

| ID | Décision | Proposition (origine) | Où elle s'applique ici |
|---|---|---|---|
| D-CLO-01 | Heure de Z auto par défaut | = heure de coupure ; Z auto activé (CL) | § 8.3 |
| D-CLO-02 | Échéance de la J-etab | J+1 12:00 locale (CL) | § 8.3 |
| D-CLO-03 | Z de secours automatique ou confirmé | automatique si aucune session ouverte, sinon confirmé (CL) | § 8.3 |
| D-CLO-04 | Lignes hors CA (`regime`) | champ présent dès `canon_v = 1`, valeur `CA` seule (CL) | § 3.4.1, § 3.6, § 3.7 |
| D-CLO-05 | Type `CORRECTION_REGLEMENT` | non au MVP : annulation + ré-émission (CL) ; **à concilier** avec INA § 4.2 qui en fait un `type_correction` d'une `ANNULATION` suivie d'une `REEMISSION` (même mécanisme, pas de type d'enregistrement distinct) | § 3.4.1 |
| D-CLO-06 | Arrondi de caisse | non (France) (CL) | — |
| D-CLO-07 | Seuil de blocage pour dérive d'horloge hors ligne | 10 min (CL) | § 6.5, `HORLOGE_ANOMALIE {action: BLOCAGE}` |
| D-CLO-08 | Exercices à fin en milieu de mois ou > 12 mois | refus des fins en milieu de mois ; archive d'exercice jusqu'à 24 mois (CL) | § 3.6 (`exercice_version`, `fiscal.archive`) |
| D-CLO-09 | Conservation des données formation | 10 ans, archives séparées (CL) ; remplace la proposition D-12 | § 9 |
| D-CLO-10 | Préfixe des sources formation | `F-` (CL) | § 3.2, § 9 |
| D-CLO-11 | Impression du Z | imprimé par défaut, désactivable (CL) | § 8.5 |
| D-CLO-12 | Compagnon `.sha256` | non par défaut (CL) ; identique à D-A05 | § 10.1 |
| D-CLO-13 | Jeton RFC 3161 dédié pour les clôtures A | oui (CL) | § 8.3, § 10.2 |
| D-CLO-14 | Clôture hebdomadaire | non (CL) | — |
| D-A01 | Écrivain ZIP interne vs crate `zip` | écrivain interne STORED + ZIP64 (AR) | § 10.1, § 12.5 |
| D-A02 | Compression | aucune (STORED) ; DEFLATE vendorisé seulement si le volume l'impose (AR) | § 10.1, § 11.1 |
| D-A03 | BOM UTF-8 dans les CSV | oui (AR) | § 10.1 |
| D-A04 | Neutralisation des formules dans les CSV | oui (AR) | § 10.1 |
| D-A05 | Fichier `.sha256` informatif | non (AR) | § 10.1 |
| D-A06 | Compagnons CMS `.p7s` | oui si OpenSSL gère ML-DSA en CMS (AR) | § 10.1 |
| D-A07 | TSA indisponible | attendre + seconde TSA (AR, lié à D-07) | § 10.2 |
| D-A08 | Copie WORM des exports de contrôle remis | oui pour `CONTROLE` / `RESTITUTION` (AR) | § 10.5 |
| D-A09 | Source vendorisée de `tilo-verify` dans l'archive d'exercice | oui (AR) | § 10.1, § 10.6 |
| D-A10 | Option de chiffrement et copie en clair | désactivée par défaut (AR) | § 4.2, § 10.1 |
| D-A11 | Destinataire d'un envoi électronique | empreinte salée (AR) | — |
| D-A12 | Archive d'exercice complète vs « par volumes » | complète pour A / B ; volumes étudiés pour C / D (AR) | § 10.1, § 11.2 |
| D-A13 | Archives mensuelles par défaut | oui (AR) | § 10.1 |
| D-A14 | Périmètre des arbres ERS | par assujetti (AR) | § 10.2 |
| D-INA-01 | Registre monotone `tete_chaine` + `SELECT … FOR UPDATE` au lieu du verrou consultatif | oui (INA) — **ADR 0002 (proposé)** | § 3.6, § 7.2, § 7.6 |
| D-INA-02 | JET miroirs | oui (INA) | § 3.4.6, § 3.6 (`t_miroir`) |
| D-INA-03 | `PRAGMA locking_mode = EXCLUSIVE` sur le poste | oui (INA) | § 3.7 |
| D-INA-04 | Retour sans ticket d'origine | interdit au MVP (INA) | § 3.4.1 |
| D-INA-05 | Délai commercial de retour | 30 jours, paramètre non fiscal (INA) | — |
| D-INA-06 | Seuils (paramètres fiscaux versionnés) | remise > 20 % ; correction > 150 € TTC ou hors journée ; > 5 tiroirs sans vente par session ; 5 échecs de connexion ; écart de caisse > 10 € ; responsable dès le 2ᵉ duplicata (INA) | § 3.4.1, § 3.4.5, § 3.6 (`parametre_version`) |
| D-INA-07 | Duplicata par une autre source ; nouvelle tentative après échec | autorisé, rang par source émettrice ; nouvelle tentative = nouveau rang (INA) | § 3.4.5 |
| D-INA-08 | Dérivation des secrets d'authentification | Argon2id par addendum à l'ADR 0001, à défaut PBKDF2-HMAC-SHA-512 (INA) | § 3.5 |
| D-INA-09 | Agrégation de `SYNC_OK` | 1 par heure et par source + 1 à chaque Z (INA) | § 3.4.6 |
| D-INA-10 | Format des numéros ; suffixe d'une source successeur | 8 chiffres minimum ; `P03` → `P03B` (INA) | § 3.2, § 5.5, § 6.5 |
| D-INA-11 | Retour excédentaire inter-sources | alerte serveur, pas de quarantaine (INA) | § 6.1 |
| D-INA-12 | Suppressions de lignes d'un panier jamais présenté | agrégées dans la transaction du ticket ou de l'abandon (INA) | § 6.2 |
| D-INA-13 | RLS pour la confidentialité par établissement | optionnelle, désactivée au MVP (INA) | § 3.6 |
| D-INA-14 | Vue ou alias `audit_events` | non (INA) | § 3.4.6, § 3.6 |
| D-INA-15 | Fréquence d'incrément du compteur TPM NV | à chaque Z, à chaque ACK, au plus tous les 100 enregistrements (INA) | § 5.4.3 |

---

## 15. Sources

**Documents du projet** : `CLAUDE.md` ; `docs/adr/0001-cryptographie-post-quantique.md` ; `docs/adr/0002-allocation-sequences-et-verrous.md` (proposé) ; `docs/conception/clotures-grands-totaux.md` (§ 16, D-CLO-*) ; `docs/conception/archivage.md` (§ 22, D-A*) ; `docs/conception/inalterabilite-jet.md` (§ 11, D-INA-*) ; `docs/legal/obligations-caisse.md` (LEG-*, TECH-*, BOI-TVA-DECLA-30-10-30 du 25/03/2026, loi n° 2026-534, ord. n° 2026-671, référentiel LNE v1.8) ; `docs/etudes/etude-stockage.md` (v1) ; `docs/etudes/etude-stack-ihm.md` (révision 2, politique `cargo-deny`) ; `docs/etudes/solutions-existantes/` (Dolibarr TakePOS, Pastèque, TiBillet, Odoo POS, autres : sections « Erreurs à éviter »).

**Normes**
- NIST FIPS 204 (ML-DSA), FIPS 203 (ML-KEM), FIPS 180-4 (SHA-2), FIPS 186-5 (ECDSA), SP 800-90A/B/C, SP 800-208 (LMS) — https://csrc.nist.gov/pubs/fips/204/final
- NSA, *CNSA 2.0 FAQ* v2.2 (oct. 2026) ; ANSSI, avis du 04/12/2026 (références dans l'ADR 0001)
- RFC 8785 (JCS), RFC 6962 (Merkle, Certificate Transparency), RFC 3161 (TSP), RFC 4998 (ERS), RFC 5280 (X.509), RFC 5652 (CMS), RFC 8446 (TLS 1.3) ; projet IETF de groupes hybrides ECDHE-MLKEM pour TLS **[à vérifier : statut]**
- OASIS PKCS#11 3.2 (mécanismes `CKM_ML_DSA`, `CKM_ML_KEM`)
- TCG, *TPM 2.0 Library Specification* v185 (ML-KEM, ML-DSA) : https://trustedcomputinggroup.org/new-computing-specification-implements-pqc-measures-to-protect-users-from-quantum-attacks/ ; Part 2 Structures V185 RC2 (10/07/2025) : https://trustedcomputinggroup.org/wp-content/uploads/Trusted-Platform-Module-2.0-Library-Part-2_Structures-V185-RC2_10July2025.pdf ; PC Client Platform TPM Profile v1.07 RC1 (12/12/2025) : https://trustedcomputinggroup.org/wp-content/uploads/PC-Client-Specific-Platform-TPM-Profile-for-TPM-2p0-v1p07_rc1_12Dec2025.pdf
- wolfSSL, *The First Firmware TPM with Post-Quantum Cryptography* (05/2026) : https://posts.wolfssl.com/2026/05/04/the-first-firmware-tpm-with-post-quantum-cryptography/

**Crates et documentation consultées le 2026-12-18**
- API crates.io : https://crates.io/api/v1/crates/<nom> (versions et licences du § 12.5)
- rustls, groupes d'échange aws-lc-rs (`MLKEM1024`, `SECP384R1MLKEM1024`) : https://docs.rs/rustls/0.23.49/rustls/crypto/aws_lc_rs/kx_group/index.html
- aws-lc-rs, signatures ML-DSA stabilisées : https://docs.rs/aws-lc-rs/latest/aws_lc_rs/signature/index.html ; module `unstable` : https://docs.rs/aws-lc-rs/latest/aws_lc_rs/unstable/index.html ; KEM : https://docs.rs/aws-lc-rs/latest/aws_lc_rs/kem/index.html
- RustCrypto ml-dsa (README, tests ACVP/Wycheproof) : https://github.com/RustCrypto/signatures/tree/master/ml-dsa
- RustCrypto ml-kem : https://github.com/RustCrypto/KEMs/tree/master/ml-kem
- fips204 (IntegrityChain) : https://github.com/integritychain/fips204
- cryptoki, mécanismes PKCS#11 : https://docs.rs/cryptoki/latest/cryptoki/mechanism/enum.Mechanism.html
- hbs-lms : https://github.com/Fraunhofer-AISEC/hbs-lms-rust

**Stockage et horodatage** (repris de l'étude v1, toujours valables) : Scaleway Object Lock https://www.scaleway.com/en/docs/object-storage/how-to/use-object-lock/ ; OVHcloud Object Lock https://docs.ovhcloud.com/en/guides/storage-and-backup/object-storage/s3-managing-object-lock ; Garage (pas d'Object Lock) https://garagehq.deuxfleurs.fr/documentation/reference-manual/s3-compatibility/ ; MinIO CE (état 2026) https://en.wikipedia.org/wiki/MinIO ; KurrentDB (KLv1) https://docs.kurrent.io/server/v25.0/quick-start/ ; Certigna horodatage https://www.certigna.com/famille-de-services/horodatage/ ; pgaudit https://github.com/pgaudit/pgaudit.

**Verrous et séquences (ADR 0002)** : PostgreSQL, *Sequence Manipulation Functions* (les séquences ne sont jamais annulées, des trous apparaissent) https://www.postgresql.org/docs/current/functions-sequence.html ; *Explicit Locking* / `SELECT … FOR UPDATE` https://www.postgresql.org/docs/current/explicit-locking.html ; SQLite, *BEGIN TRANSACTION* (`IMMEDIATE`) https://www.sqlite.org/lang_transaction.html ; *Write-Ahead Logging* https://www.sqlite.org/wal.html.

## Historique des révisions

| Révision | Date | Objet |
|---|---|---|
| r1 | 2026-12-18 | Première version (modèle de stockage, ADR 0001) |
| r2 | 2026-12-18 | Intégration des reports de CL § 16, AR § 22 et INA § 11 ; création de l'ADR 0002 (proposé) |
| r2.1 | 2026-12-19 | Encadré de mise en cohérence en tête (écarts E-01 à E-10 de CAT, décisions du lot 1 tranchées) ; § 3.6 : trigger `tete_monotone` corrigé (IF imbriqués, aligné sur `crates/tilo-store-pg/migrations/0001_socle.sql`) ; renommage `caisse-*` → `tilo-*` |

### Révision r2 (2026-12-18) : reports intégrés

**Clôtures et Grands Totaux (CL § 16)**

| Report | Sections modifiées |
|---|---|
| I-01 | § 3.2 (préfixe `F-`), § 3.4.1 (`mode`), § 9 |
| I-02 | § 9 (mentions « FORMATION - NE PAS ENCAISSER ») |
| I-03 | § 9 (aucun Grand Total réel, numérotation distincte) |
| I-04 | § 3.4.1 (signes), § 3.6 (contraintes `ticket`, `ticket_ligne`, `reglement`) |
| I-05 | § 3.4.6 (codes JET de clôture) |
| I-06 | § 3.4.8 (table des champs de CLOTURE), § 3.6 (`fiscal.cloture`, `ventilation`) |
| I-07 | § 3.6 (`cloture_inclusion`, `cloture_plage`, `cloture_source_manquante`), § 10.4 |
| I-08 | § 3.7 (tables de clôture du poste, `numero_niveau`) |
| I-09 | § 6.1 (exemptions INV-06) |
| I-10 | § 6.1 (INV-CLO-01 à 16) |
| I-11 | § 8.3 (règles 6 à 12) |
| I-12 | § 4.4 (feuilles de la J-etab) |
| I-13 | § 8.3, § 10.2 (jeton RFC 3161 des clôtures A) |
| I-14 | § 3.6 (`fiscal.archive` dans l'exercice, `exercice_version`) |
| I-15 | § 8.5 (mentions du Z, rapport X) |
| I-16 | § 12.2 (`MoteurTotaux`, `ClotureService`, `ClotureEtablissementService`, `PlanificateurClotures`, `HorlogeMetier`, `Mode`) |
| I-17 | § 12.5 (`qrcode`, `jiff`) |
| I-18 | § 1.2 (LEG-INALT-02, matrice) |

**Archivage (AR § 22)**

| Report | Sections modifiées |
|---|---|
| STORED + ZIP64, écrivain interne (écart) | § 10.1, § 12.5 |
| Arborescence complétée | § 10.1 |
| Scellement externe et compagnons | § 10.1 |
| `TBS_manifeste` (`alg_id`, `key_id`, `hash_alg`) | § 10.1 |
| Étiquettes `ARCHIVE/1`, `CHIFFRE/1` | § 4.2 |
| Racine de Merkle à deux niveaux | § 4.4 |
| Codes JET d'archivage | § 3.4.6 |
| Canon `ARCHIVE` | § 3.4.9 |
| DDL des tables d'archive | § 3.6 |
| `retain_until` des mensuelles, compagnons et ERS | § 10.3 |
| Condition 6 et vérification `AVANT_PURGE` | § 10.4 |
| Commandes, codes retour, ancres externes, source vendorisée | § 10.6 |
| ≈ 9,5 Ko par enregistrement (écart) | § 11.1, § 11.2 |
| Traits d'archivage | § 12.2 |
| Crates | § 12.5 |
| Décisions D-A01 à D-A14 | § 14.3 |

**Inaltérabilité et JET (INA § 11)**

| Report | Sections modifiées |
|---|---|
| I-INA-01 | § 3.6 (registres monotones), § 7.2, § 7.6 |
| I-INA-02 | § 3.6 (triggers `t_contiguite`, `t_avancer_tete`, `t_monotone`) |
| I-INA-03 | § 3.6 (rôles, droits, privilèges par défaut) |
| I-INA-04 | § 3.6 (trigger d'événement, `sql_drop`) |
| I-INA-05 | § 3.7 (PRAGMA, autorisateur, liste des tables protégées) |
| I-INA-06 | § 3.4.1, § 3.6, § 3.7 (colonnes de correction) |
| I-INA-07 | § 3.4.6 (JetCanonV1, catalogue de 79 codes), § 3.6 (`fiscal.jet`, `t_miroir`) |
| I-INA-08 | § 3.4.5 (impression, duplicata) |
| I-INA-09 | § 3.5 (règles 7 à 10) |
| I-INA-10 | § 3.6 (tables techniques, vues) |
| I-INA-11 | § 6.1 (INV-INALT-01 à 16) |
| I-INA-12 | § 6.2 |
| I-INA-13 | § 6.3 (opérations bloquées, état BLOQUE) |
| I-INA-14 | § 2.3 (M3, M4), § 5.4.3, § 6.5 (signature orpheline) |
| I-INA-15 | § 6.5, § 7.5, § 10.7 (source successeur) |
| I-INA-16 | § 12.2 (`FiscalTx`, `Journal`, `IncidentRing`, `SignataireChaine`, `OperationsFiscales`, `RenduJustificatif`) |
| I-INA-17 | § 1.2 (LEG-INALT-02, TECH-JET-02, TECH-NUM-01) |
| I-INA-18 | § 3.2 (formats des numéros affichés) |
| I-INA-19 | § 13 (cas de test) |
| I-INA-20 | § 14.3 (D-INA-01 à 15) |
| I-INA-21 | § 8.2 (fermeture forcée de session) |
| I-INA-22 | § 3.4.8 |
| I-INA-23 | § 3.4.6 (miroirs exclus des totaux) |
| I-INA-24 | § 6.1 (exemptions INV-06) |
| I-INA-25 | § 3.4.6 (règles d'émission) |
| I-INA-26 | § 8.5 |
| I-INA-27 | § 10.1 |
| I-INA-28 | § 3.4.6, § 10.2 (`ANCRAGE_ECHEC`) |
| I-INA-29 | § 10.6 (`tilo-verify jet`) |
| I-INA-30 | § 10.4 (miroirs conservés) |
| I-INA-31 | § 10.4 (liste des données jamais purgées) |

### Conflits résolus en r2

Règle appliquée : la règle la plus récente ou la plus stricte compatible avec l'ADR 0001 ; chaque cas est marqué **[conflit résolu]** dans le corps.

| Sujet | r1 | r2 | Origine |
|---|---|---|---|
| Sérialisation des allocations serveur | `pg_advisory_xact_lock(hashtext(…))`, SERIALIZABLE évoqué | `SELECT … FOR UPDATE` sur `fiscal.tete_chaine`, READ COMMITTED, ordre poste → SRV-<etab> → SRV-A | I-INA-01, D-INA-01, ADR 0002 |
| Position déjà signée après un crash | refus strict | re-signature autorisée, hash abandonné publié (`SIGNATURE_ORPHELINE`) et refusé partout (INV-INALT-13) | I-INA-14 |
| Contrainte `ref_seq` du ticket | `(nature='VENTE') = (ref_seq IS NULL)` (incompatible avec REEMISSION) | `(ref_seq IS NULL) = (type_correction IS NULL)` | I-INA-06 |
| Durée d'une archive | ≤ 371 jours | période dans l'exercice, exercice ≤ 731 jours (revenir à 371 si D-CLO-08 n'est pas retenue) | I-14, D-CLO-08 |
| Compression de l'archive | DEFLATE (`zip`) | STORED + ZIP64, écrivain interne | AR § 22, D-A01, D-A02 |
| Taille par enregistrement dans l'archive | ≈ 5,3 Ko | ≈ 9,5 Ko | AR § 22 |
| Conservation des données formation | 1 an (D-12) | 10 ans, archives séparées (défaut D-CLO-09 ; D-12 et D-CLO-09 restent ouvertes) | I-01, D-CLO-09 |
| Préfixe des sources formation | `E-` | `F-` | D-CLO-10 |
| Partitions PostgreSQL | 12 mois | 24 mois | INA |
| Numéro de clôture | `numero` | `numero_niveau` (PostgreSQL et SQLite ; le DDL SQLite de CL utilise encore `numero`) | I-06, I-08 |

### Points non intégrés ou partiellement intégrés

- Les schémas `details` des 79 codes JET restent normatifs dans INA § 6.4 ; le § 3.4.6 y renvoie sans les recopier.
- Les colonnes des tables techniques (`credential`, `session_http`, `panier_web`, `alerte`) ne sont décrites qu'en commentaire du DDL.
- Version et licence de `qrcode` (I-17) non vérifiées (§ 14.2).
- Les modifications de `docs/legal/obligations-caisse.md` (TECH-NUM-01, TECH-JET-02) figurent dans la matrice comme exigences « proposées » ; le fichier n'a pas été modifié.
- D-CLO-05 (CL) et INA § 4.2 décrivent la correction de règlement différemment ; à concilier lors de la décision.
