# Architecture de Tilo

Ce document donne une vue d'ensemble de l'architecture de **Tilo**, logiciel de caisse en Rust conforme à l'article 286 I 3° bis du CGI. Les diagrammes sont écrits en [Mermaid](https://mermaid.js.org/) et rendus directement par GitHub.

Il **résume** sans les remplacer : [CLAUDE.md](../CLAUDE.md) (règles non négociables), les ADR ([0001](adr/0001-cryptographie-post-quantique.md), [0002](adr/0002-allocation-sequences-et-verrous.md), [0003](adr/0003-diffusion-justification-licences.md), [0004](adr/0004-stack-ihm-et-acces-donnees.md), [0005](adr/0005-borne-commande-table.md)), la [formalisation légale](legal/obligations-caisse.md) (exigences `LEG-*` / `TECH-*`) et la conception détaillée ([modele-stockage.md](conception/modele-stockage.md), [inalterabilite-jet.md](conception/inalterabilite-jet.md), [clotures-grands-totaux.md](conception/clotures-grands-totaux.md), [archivage.md](conception/archivage.md)). En cas de conflit, ces documents font foi.

État au 2026-12-22, établi à partir du code (`Cargo.toml`, `apps/`, `crates/`, `tools/`).

## Sommaire

1. [Vue de contexte (C4 niveau 1)](#1-vue-de-contexte-c4-niveau-1)
2. [Vue des conteneurs (C4 niveau 2)](#2-vue-des-conteneurs-c4-niveau-2)
3. [Graphe des crates du workspace](#3-graphe-des-crates-du-workspace)
4. [Séquences : vente au poste et commande à table](#4-séquences--vente-au-poste-et-commande-à-table)
5. [Chaîne des clôtures et archivage](#5-chaîne-des-clôtures-et-archivage)

---

## 1. Vue de contexte (C4 niveau 1)

```mermaid
flowchart TB
    commercant["Commerçant et personnel<br/>caissiers, gérant"]
    client["Client à table<br/>téléphone, QR code"]
    controleur["Administration fiscale<br/>contrôleur"]
    ia["Assistant IA<br/>client MCP"]

    tilo(["Tilo<br/>caisse enregistreuse conforme CGI 286 I 3° bis<br/>serveur, postes, back-office, borne"])

    tsa["Autorité d'horodatage<br/>TSA RFC 3161"]
    worm["Stockage objet WORM<br/>S3 Object Lock, mode compliance"]
    materiel["TPE et périphériques<br/>imprimante ESC/POS, tiroir, afficheur, balance, scanner"]

    commercant -->|"encaisse, clôture, paramètre"| tilo
    client -->|"commande à table, sans paiement"| tilo
    ia -->|"administre par outils MCP, mandat tracé au JET"| tilo
    controleur -->|"exports de contrôle, archives"| tilo
    controleur -.->|"vérifie hors ligne avec tilo-verify"| worm
    tilo -->|"demande de jetons d'horodatage"| tsa
    tilo -->|"dépose les archives scellées"| worm
    tilo <-->|"protocoles documentés, implémentés en interne"| materiel

    classDef personne fill:#08427b,stroke:#052e56,color:#ffffff
    classDef systeme fill:#1168bd,stroke:#0b4884,color:#ffffff
    classDef externe fill:#999999,stroke:#6b6b6b,color:#ffffff
    class commercant,client,controleur,ia personne
    class tilo systeme
    class tsa,worm,materiel externe
```

- Tilo est la **seule** brique logicielle de caisse : aucun SDK ni logiciel de caisse tiers, périphériques et TPE implémentés en interne ([CLAUDE.md](../CLAUDE.md), § Indépendance et licences).
- L'administration accède aux données d'origine, à l'export intégral et à un vérificateur open source (LEG-INALT-05, TECH-ACCES-01, LEG-ARCH-04).
- L'horodatage RFC 3161 et le dépôt WORM fournissent l'ancrage externe et la date certaine des archives (TECH-STO-04, LEG-ARCH-01, TECH-ARCH-02) : voir [archivage.md](conception/archivage.md).
- L'IA n'agit que par les outils MCP, sous l'identité d'un compte du back-office ; classes fiscales et taux restent des **propositions** validées par un humain, chaque écriture est inscrite au JET (TECH-JET-01, TECH-CAT-04).
- La commande à table n'est pas une vente : elle n'émet aucun justificatif et n'encaisse rien (TECH-RES-01, [ADR 0005](adr/0005-borne-commande-table.md)).

---

## 2. Vue des conteneurs (C4 niveau 2)

```mermaid
flowchart LR
    subgraph etab ["Établissement"]
        direction TB
        poste1["tilo-poste P01<br/>Tauri 2 + React 19 + Astryx<br/>noyau Rust, hors ligne"]
        poste2["tilo-poste P02<br/>même binaire"]
        sqlite1[("SQLite local<br/>WAL, triggers ajout seul<br/>outbox de synchro")]
        sqlite2[("SQLite local")]
        periph["Périphériques et TPE"]
        pwa["PWA de la borne<br/>React 19 + Astryx<br/>téléphone du client"]
        poste1 --- sqlite1
        poste2 --- sqlite2
        poste1 --- periph
    end

    subgraph central ["Serveur central"]
        direction TB
        serveur["tilo-serveur<br/>axum, mTLS, TLS 1.3 ML-KEM-1024<br/>source de vérité fiscale"]
        borne["tilo-borne<br/>backend axum de la PWA<br/>calcul par tilo-domain"]
        backoffice["tilo-backoffice<br/>Laravel Rust + Inertia<br/>React 19 + Astryx"]
        site["tilo-site<br/>vente en ligne, sans base<br/>ni clé fiscale"]
        mcp["tilo-mcp<br/>rmcp, stdio par défaut<br/>HTTP en option"]
        archivage["tilo-archivage<br/>archive annuelle scellée"]
        pg[("PostgreSQL 18<br/>ajout seul : REVOKE UPDATE DELETE TRUNCATE<br/>triggers, tables partitionnées")]
        valkey[("Valkey, cible ADR 0004<br/>cache, sessions, files<br/>aucune donnée fiscale")]
    end

    subgraph outils ["Outils"]
        direction TB
        verify["tilo-verify<br/>vérificateur open source<br/>Apache-2.0 OR MIT"]
        simulateur["tilo-simulateur<br/>journées de service simulées"]
    end

    ia["Assistant IA"]
    tsa["TSA RFC 3161"]
    worm[("S3 WORM<br/>Object Lock compliance")]

    poste1 -->|"synchro ajout seul : lots chaînés et signés"| serveur
    poste2 -->|"synchro ajout seul"| serveur
    serveur -->|"référentiel publié : jeux signés"| poste1
    poste1 -->|"lit la file commandes-table, mTLS"| serveur
    pwa -->|"HTTPS, jeton Bearer de table"| borne
    borne -->|"schéma borne, ajout seul"| pg
    serveur -->|"SQL explicite sqlx"| pg
    backoffice -->|"référentiel, publications, exports"| pg
    backoffice -.-> valkey
    site -->|"/v1/web, mTLS WEB-site"| serveur
    ia -->|"MCP"| mcp
    mcp -->|"outils d'administration"| pg
    archivage -->|"lit les données de l'exercice"| pg
    archivage -->|"jeton d'horodatage"| tsa
    archivage -->|"dépôt, rétention 10 ans et plus"| worm
    verify -.->|"vérifie archives et exports"| worm
    simulateur -->|"postes réels + serveur interne"| serveur

    classDef app fill:#1168bd,stroke:#0b4884,color:#ffffff
    classDef donnees fill:#2f6f4f,stroke:#1e4a34,color:#ffffff
    classDef oss fill:#e8a33d,stroke:#a86f1c,color:#000000
    classDef externe fill:#999999,stroke:#6b6b6b,color:#ffffff
    class poste1,poste2,pwa,serveur,borne,backoffice,site,mcp,archivage,simulateur app
    class sqlite1,sqlite2,pg,valkey donnees
    class verify oss
    class ia,tsa,worm,periph externe
```

- **Poste** : chaque poste tient sa propre chaîne (`<etablissement>-<poste>-<sequence>`), persiste durablement avant d'émettre le ticket et fonctionne hors ligne ; SQLite sert d'outbox (TECH-STO-06, TECH-NUM-01, [ADR 0002](adr/0002-allocation-sequences-et-verrous.md)).
- **Synchronisation** en ajout seul par `tilo-sync` (`/v1/sources/{source_id}/lots`) : le serveur rejette tout trou ou toute divergence et l'inscrit au JET (TECH-STO-01, TECH-STO-03, [modele-stockage.md](conception/modele-stockage.md)).
- **Transport** : mTLS entre postes et serveur, TLS 1.3 restreint à ML-KEM-1024 et AES-256-GCM ([ADR 0001](adr/0001-cryptographie-post-quantique.md)).
- **Partitions** : `fiscal.enregistrement` est partitionnée par classe (traces, transactions), puis prévue par mois ; seules les partitions `DEFAULT` existent à ce jour (`migrations/0001_socle.sql`). Il n'y a pas de partition par exercice.
- **PostgreSQL** n'est qu'une protection supplémentaire : la preuve repose sur le chaînage et la double signature applicative (LEG-SECU-01, LEG-INALT-04). Valkey ne porte jamais de donnée fiscale ([ADR 0004](adr/0004-stack-ihm-et-acces-donnees.md)) ; il n'est pas encore intégré au code.
- **Borne** : file `commandes-table` en ajout seul (schéma `borne`), encaissée par un poste réel de l'établissement (TECH-RES-02, TECH-RES-03, [ADR 0005](adr/0005-borne-commande-table.md)).
- **Archives** et exports de contrôle : voir § 5 et [archivage.md](conception/archivage.md) (LEG-ARCH-01 à 06, TECH-ARCH-01).

---

## 3. Graphe des crates du workspace

Dépendances normales (hors `[dev-dependencies]`), relevées par `cargo metadata --no-deps`. Une flèche `A --> B` signifie « A dépend de B » ; `A --> B & C` regroupe plusieurs dépendances. `tilo-essais-pg` et `tilo-e2e`, réservés aux tests, n'y figurent pas.

```mermaid
flowchart TB
    subgraph apps_g ["Applications et outils"]
        poste["tilo-poste<br/>apps/tilo-poste/src-tauri"]
        serveur["tilo-serveur"]
        backoffice["tilo-backoffice"]
        borne["tilo-borne"]
        site["tilo-site"]
        mcp["tilo-mcp"]
        simulateur["tilo-simulateur<br/>tools/"]
    end

    subgraph io_g ["Adaptateurs I/O et orchestration"]
        poste_noyau["tilo-poste-noyau<br/>noyau du poste, sans IHM"]
        poste_virtuel["tilo-poste-virtuel<br/>ventes en ligne WEB-site"]
        sync["tilo-sync<br/>reqwest, rustls"]
        store_local["tilo-store-local<br/>rusqlite"]
        store_pg["tilo-store-pg<br/>sqlx"]
        archivage["tilo-archivage<br/>RFC 3161, S3 WORM"]
        enrolement["tilo-enrolement<br/>clés et certificats"]
        tls["tilo-tls<br/>rustls, ML-KEM-1024"]
        tpe["tilo-tpe<br/>terminal de paiement"]
        peripheriques["tilo-peripheriques<br/>ESC/POS, tiroir"]
    end

    subgraph noyau_g ["Noyau sans I/O"]
        domain["tilo-domain<br/>montants, TVA"]
        referentiel["tilo-referentiel<br/>catalogue versionné"]
        carte["tilo-carte<br/>carte et panier"]
        preparation["tilo-preparation<br/>planning de cuisine"]
        scellement["tilo-scellement<br/>métier vers fiscal"]
        facturation["tilo-facturation<br/>factures, e-reporting"]
        api_types["tilo-api-types<br/>types d'échange"]
        version["tilo-version<br/>empreinte du périmètre"]
    end

    subgraph oss_g ["Open source : Apache-2.0 OR MIT"]
        fiscal["tilo-fiscal<br/>JET, chaînage, signature, clôtures"]
        verify["tilo-verify<br/>tools/"]
    end

    poste --> api_types & domain & fiscal & poste_noyau & referentiel & sync & tls & version
    serveur --> api_types & carte & domain & fiscal & poste_virtuel & preparation & referentiel & scellement & store_pg & tls & version
    backoffice --> carte & domain & facturation & fiscal & preparation & referentiel & store_pg & tls & version
    borne --> api_types & carte & domain & fiscal & preparation & referentiel & store_pg & tls
    site --> api_types & tls
    mcp --> archivage & backoffice & domain & enrolement & facturation & fiscal & preparation & referentiel & store_pg & tls & verify & version
    simulateur --> api_types & borne & domain & enrolement & fiscal & poste_noyau & referentiel & serveur & store_local & store_pg & sync & tls & tpe & verify & version
    poste_noyau --> api_types & domain & fiscal & peripheriques & referentiel & scellement & store_local & sync & tpe & version
    poste_virtuel --> carte & domain & fiscal & peripheriques & scellement & store_pg & version
    sync --> api_types & fiscal
    store_local --> fiscal
    store_pg --> domain & facturation & fiscal & preparation & referentiel & version
    archivage --> fiscal & store_pg & verify & version
    enrolement --> fiscal & tls
    tpe --> fiscal
    peripheriques --> fiscal
    referentiel --> domain & fiscal
    carte --> api_types & domain & fiscal & referentiel
    preparation --> domain
    scellement --> domain & fiscal
    facturation --> fiscal
    api_types --> domain & fiscal
    version --> fiscal
    verify --> fiscal

    classDef app fill:#1168bd,stroke:#0b4884,color:#ffffff
    classDef io fill:#7a4fa3,stroke:#553672,color:#ffffff
    classDef noyau fill:#2f6f4f,stroke:#1e4a34,color:#ffffff
    classDef oss fill:#e8a33d,stroke:#a86f1c,color:#000000
    class poste,serveur,backoffice,borne,site,mcp,simulateur app
    class poste_noyau,poste_virtuel,sync,store_local,store_pg,archivage,enrolement,tls,tpe,peripheriques io
    class domain,referentiel,carte,preparation,scellement,facturation,api_types,version noyau
    class fiscal,verify oss
```

- **Orange** : crates open source `tilo-fiscal` et `tilo-verify` (Apache-2.0 OR MIT, [ADR 0003](adr/0003-diffusion-justification-licences.md), [LICENSING.md](../LICENSING.md)). Elles ne dépendent d'aucune crate propriétaire : `tilo-fiscal` n'a aucune dépendance interne, `tilo-verify` ne dépend que de `tilo-fiscal`.
- **Vert** : noyau sans I/O (ni IHM, ni réseau, ni base de données), partagé par le poste, le serveur et la borne ; le périmètre fiscal y est isolé et versionné (TECH-VERS-01, LEG-VERS-01). Tous les calculs fiscaux restent en Rust (TECH-RES-03, TECH-CAT-01).
- **Violet** : adaptateurs (SQLite, PostgreSQL, TLS, horodatage, S3, périphériques) ; **bleu** : binaires.
- Les dépendances de test (par exemple `tilo-poste-noyau` vers `tilo-serveur` pour les tests de bout en bout) ne figurent pas ici.

---

## 4. Séquences : vente au poste et commande à table

### 4.1 Vente au poste

```mermaid
sequenceDiagram
    autonumber
    actor Caissier
    participant UI as IHM React (affichage seul)
    participant Noyau as tilo-poste-noyau + tilo-domain
    participant Fiscal as tilo-fiscal (scellement)
    participant SQLite as SQLite du poste
    participant Imp as Imprimante ESC/POS
    participant Sync as tilo-sync
    participant Serveur as tilo-serveur
    participant PG as PostgreSQL 18

    Caissier->>UI: saisit les articles et le règlement
    UI->>Noyau: commande IPC Tauri
    Noyau->>Noyau: prix, TVA, remises, totaux en rust_decimal
    Noyau->>Fiscal: canon du ticket, numéro sans trou
    Fiscal->>Fiscal: SHA-512 chaîné sur le précédent
    Fiscal->>Fiscal: signatures ML-DSA-87 et ECDSA P-384, clés distinctes
    Fiscal->>SQLite: ticket, règlement et JET dans une transaction
    SQLite-->>Noyau: validation durable
    Noyau->>Imp: ticket rendu depuis le canon signé
    Note over SQLite,Sync: hors ligne, les enregistrements attendent dans l'outbox
    Sync->>Serveur: lot chaîné et signé, mTLS
    Serveur->>Serveur: contrôle séquence, chaînage et signatures
    alt chaîne continue et signatures valides
        Serveur->>PG: INSERT seul, aucune réécriture
        Serveur-->>Sync: accusé de réception
    else trou ou divergence
        Serveur->>PG: lot rejeté, événement inscrit au JET serveur
        Serveur-->>Sync: refus motivé
    end
```

- Le calcul est fait **en Rust** par le même code que le serveur et la borne ; React n'affiche que (règle IHM de l'[ADR 0004](adr/0004-stack-ihm-et-acces-donnees.md), TECH-RES-03).
- Chaque enregistrement est chaîné (SHA-512, sérialisation canonique) et doublement signé, avec `hash_alg`, `alg_id` et `key_id` (LEG-SECU-03, TECH-STO-03, [ADR 0001](adr/0001-cryptographie-post-quantique.md)).
- La persistance précède l'impression, et l'échec d'écriture du JET bloque la vente (TECH-STO-06, TECH-JET-02, [inalterabilite-jet.md](conception/inalterabilite-jet.md)).
- La synchronisation ajoute et ne réécrit jamais ; trous et divergences sont rejetés et tracés (TECH-STO-01, TECH-NUM-01, [modele-stockage.md](conception/modele-stockage.md)).
- Une correction est un nouveau ticket (annulation ou retour) qui cite l'original (LEG-INALT-02, TECH-STO-02).

### 4.2 Commande à table puis encaissement

```mermaid
sequenceDiagram
    autonumber
    actor Client as Client à table
    participant PWA as PWA de la borne
    participant Borne as tilo-borne (axum)
    participant PG as PostgreSQL, schéma borne
    participant Serveur as tilo-serveur
    participant P01 as Poste P01 (tilo-sync + noyau)

    Client->>PWA: scanne le QR code de la table
    PWA->>Borne: carte et panier, jeton Bearer
    Borne->>Borne: prix et TVA par tilo-domain et tilo-referentiel
    Client->>PWA: envoie la commande
    PWA->>Borne: POST /api/commandes
    Borne->>PG: commande RECUE, ajout seul, numéro non fiscal
    P01->>Serveur: GET commandes-table, mTLS
    Serveur->>PG: lit la file de l'établissement
    Serveur-->>P01: commandes en attente
    P01->>P01: rejoue les lignes sur son propre catalogue
    P01->>P01: vente normale, ticket chaîné et signé
    P01->>Serveur: POST état ENCAISSEE citant le ticket
    Serveur->>PG: nouvel état en ajout seul
```

- La commande n'est **pas une vente** : aucun justificatif, aucun numéro fiscal, aucun encaissement ; le récapitulatif porte la mention « note non valant facture » (TECH-RES-01).
- Commandes, états et demandes sont conservés en ajout seul (triggers), dans l'ordre `RECUE`, `PRISE_EN_CHARGE`, `EN_PREPARATION`, `SERVIE`, `ENCAISSEE` ou `ANNULEE` ; l'état `ENCAISSEE` cite le ticket du poste (TECH-RES-02).
- Le poste reprend la commande dans un panier vide et recalcule tout : la seule donnée fiscale reste le ticket du poste (TECH-RES-03, [ADR 0005](adr/0005-borne-commande-table.md)).
- Les bornes (jeton par table, QR code, révocation) sont administrées par les outils MCP, avec un événement JET `PARAM_MODIFIE` (TECH-JET-01).

---

## 5. Chaîne des clôtures et archivage

```mermaid
flowchart TB
    subgraph source ["Poste, chaîne de la source"]
        direction LR
        tickets["Tickets, règlements, JET<br/>chaînés et doublement signés"]
        zsrc["Z de source, jour<br/>racine Merkle de l'intervalle"]
        msrc["M-source, mois"]
        asrc["A-source, exercice"]
        tickets --> zsrc --> msrc --> asrc
    end

    subgraph etablissement ["Serveur, établissement et assujetti"]
        direction LR
        jetab["J-etab, jour"]
        metab["M-etab, mois"]
        aetab["A-etab, exercice"]
        aassuj["A-assujetti, exercice"]
        jetab --> metab --> aetab --> aassuj
    end

    gt[("Grand total perpétuel<br/>jamais remis à zéro<br/>totaux toujours en ligne")]

    zsrc -->|"synchro ajout seul"| jetab
    zsrc -.-> gt
    jetab -.-> gt

    aassuj -->|"déclenche"| archive["Archive d'exercice<br/>ZIP CSV et JSONL, notice en français<br/>manifeste ML-DSA-87 + ECDSA P-384"]
    archive -->|"jeton RFC 3161"| tsa["TSA"]
    archive -->|"dépôt"| worm[("S3 WORM, Object Lock compliance<br/>rétention 10 ans + marge")]
    worm -->|"ré-horodatage périodique RFC 4998"| worm
    worm --> verify["tilo-verify<br/>vérification indépendante"]
    verify -->|"archive vérifiée"| purge["Purge partielle autorisée<br/>cumuls et clôtures conservés<br/>(prévue, non livrée)"]

    classDef fiscal fill:#2f6f4f,stroke:#1e4a34,color:#ffffff
    classDef archivage fill:#7a4fa3,stroke:#553672,color:#ffffff
    classDef oss fill:#e8a33d,stroke:#a86f1c,color:#000000
    classDef externe fill:#999999,stroke:#6b6b6b,color:#ffffff
    class tickets,zsrc,msrc,asrc,jetab,metab,aetab,aassuj,gt fiscal
    class archive,purge archivage
    class verify oss
    class tsa,worm externe
```

- Clôtures journalières, mensuelles et d'exercice, cumulatives et impératives ; chaque niveau n'agrège que le niveau inférieur, par hashes et racine Merkle (LEG-CLOT-01, TECH-CLOT-01, [clotures-grands-totaux.md](conception/clotures-grands-totaux.md) § 4).
- Chaque clôture enregistre le grand total de la période et le total perpétuel, qui n'est remis à zéro qu'au changement de système (LEG-CLOT-02, LEG-CLOT-03, TECH-CLOT-02). Aucune transaction dans une période clôturée (LEG-CLOT-05).
- L'archive d'exercice est figée, en format ouvert avec notice en français, doublement signée et horodatée, puis ré-horodatée périodiquement (LEG-ARCH-01 à 04, TECH-ARCH-01, [archivage.md](conception/archivage.md)).
- Conservation de 10 ans minimum sur stockage WORM ; aucune purge sans archive vérifiée, et les cumuls restent en ligne (LEG-CONS-01, TECH-CONS-01, LEG-ARCH-06, LEG-ARCH-07, TECH-ARCH-02).
- `tilo-verify` est open source et vérifie archives et exports sans le reste de Tilo, même après un changement de version (LEG-ARCH-04, TECH-ACCES-01, [ADR 0003](adr/0003-diffusion-justification-licences.md)).
