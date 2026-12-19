# Étude technique : solutions de stockage pour un logiciel de caisse Rust conforme (art. 286 I 3° bis CGI / NF525)

> **Révision 2026-12-18.** Cette étude (v1) est **remplacée sur les points suivants** :
> - **cryptographie** : SHA-256 et ECDSA P-256 sont abandonnés au profit de SHA-512 et d'une double signature parallèle ML-DSA-87 + ECDSA P-384 (PKI distinctes), ML-KEM-1024, AES-256-GCM, HKDF-SHA-512 : voir [ADR 0001](../adr/0001-cryptographie-post-quantique.md) ;
> - **rétention** : « exercice + 6 ans + 1 an » devient **exercice + 10 ans + 1 an** (loi n° 2026-534, LPF L. 102 B) ;
> - **modèle de stockage** (schéma, chaînage, signatures, synchronisation, archivage, purge) : voir la conception détaillée [docs/conception/modele-stockage.md](../conception/modele-stockage.md), qui fait foi en cas de conflit.
>
> Le reste de l'étude est conservé tel quel pour l'historique des options évaluées.

> **Date** : 18/12/2026. **Statut** : étude préalable, à valider avant le développement.
> **Périmètre** : serveur de stockage (Rust), postes de caisse (Rust, hors-ligne possible), modules web (back-office, sites e-commerce, Rust).
> **Convention** : les versions de crates ont été relevées sur crates.io le 18/12/2026. Les points que je n'ai pas pu confirmer portent la mention **[à vérifier]**.

---

## 0. Résumé exécutif

1. **Aucune base de données ne suffit à elle seule.** Le BOFiP exige une inaltérabilité « de bas niveau » (empreinte, chaînage, §100) et une sécurisation qui laisse une trace de toute altération, *même pour qui a un accès technique* (§130-140). Un administrateur PostgreSQL, un `root` sur le poste ou un opérateur cloud peuvent toujours modifier des octets. **La preuve doit donc être cryptographique et construite par l'application** : chaînage de hachés, signature, horodatage. Le stockage sert de barrière supplémentaire (défense en profondeur), pas de preuve.
2. **Recommandation** :
   - côté serveur, **PostgreSQL 18 (ou 19) en mode append-only** : rôles séparés, `REVOKE UPDATE/DELETE/TRUNCATE`, triggers de blocage, pgaudit ;
   - côté poste, **SQLite embarqué** (rusqlite) contenant un journal local chaîné et signé, qui sert aussi d'outbox de synchronisation ;
   - **chaînage SHA-256 et signature ECDSA P-256** au niveau de chaque enregistrement fiscal (tickets, règlements, JET, clôtures) ;
   - **clôtures signées** jour, mois et exercice, avec grand total perpétuel ;
   - **archives fiscales** au moins annuelles : ZIP en format ouvert (CSV/JSONL), manifeste, notice en français, signature détachée et **jeton d'horodatage qualifié RFC 3161**, déposées sur un **stockage objet WORM (S3 Object Lock en mode COMPLIANCE) hébergé en France** (Scaleway ou OVHcloud) ;
   - un **vérificateur autonome open-source** livré avec chaque archive.
3. **Options écartées** pour le stockage principal :
   - Amazon QLDB : **service arrêté le 31/07/2025** ;
   - immudb : pas de client Rust officiel ;
   - KurrentDB : licence KLv1 non-OSI, et brique supplémentaire à exploiter ;
   - Kafka/Redpanda : pas un système d'enregistrement ;
   - sled : dormant.
   - redb et fjall sont des KV solides, mais sans SQL. Or l'accès de l'administration aux données doit rester simple (§60).
4. **Point d'attention crypto** : selon des éditeurs certifiés, le référentiel NF525 V2.x n'accepte que **RSA ≥ 2048 avec PSS ou ECDSA ≥ 256 bits**. **Ed25519 n'est donc pas un choix sûr** pour viser la certification. **[à vérifier auprès d'Infocert/LNE]**

---

## 1. Des contraintes légales aux exigences techniques

Référence : BOI-TVA-DECLA-30-10-30, **version en vigueur au 25/03/2026** (elle intègre l'art. 125 de la loi n° 2026-103 du 19/02/2026, qui rétablit l'attestation éditeur). Les § cités renvoient à cette version.

| Exigence légale | § BOFiP | Exigence technique pour le stockage |
|---|---|---|
| Champ : tout règlement B2C, **y compris en ligne** | §10, §30, §40 | Les **modules web e-commerce** sont dans le périmètre. Chaque site est traité comme un « poste virtuel » qui écrit dans la même chaîne fiscale. |
| Logiciels libres et développements internes concernés | §45, §300-315 | L'entité qui modifie les paramètres de sécurisation devient « éditeur ». Il faut versionner séparément le noyau fiscal. |
| Données ligne par ligne : n° de justificatif, date et heure, TTC, détail des articles, règlements, traces de modification | §50, §180 | Tables lignes et règlements. Conserver le Z ne suffit pas. |
| Corrections par opérations « plus » et « moins » uniquement | §90 | Modèle **append-only**. Annulation = écriture inverse liée à l'écriture d'origine. |
| Inaltérabilité logique et inaltérabilité de bas niveau (empreinte, chaînage) | §100 | Hash chaîné par enregistrement, signature. |
| Toute modification ou suppression laisse une trace, quel que soit le niveau d'accès | §130-140 | Chaîne vérifiable de bout en bout, JET chaîné, ancrage externe (RFC 3161, WORM). |
| Mode école ou test identifié (« factice », « simulation ») et rattaché à un opérateur | §150 | Base, chaîne et clé **séparées** pour le mode école. Marquage sur chaque enregistrement et sur les impressions. |
| Conservation 6 ans (LPF L.102 B) | §155 | Rétention ≥ 6 ans après la clôture de l'exercice concerné, avec marge. |
| Clôtures jour, mois, exercice **cumulatives**, cumul de période et **total perpétuel** | §170 | Tables clôtures et grand_totaux signées. Les compteurs repartent à zéro seulement en cas de changement de matériel ou de logiciel, pas sur une version mineure. |
| Centralisation possible | §190 | La conservation peut se faire sur le serveur, à condition que les données des postes y arrivent intègres. |
| Archivage au moins annuel ou par exercice, figé, à date certaine, intègre dans le temps | §220 | Archive signée et horodatée RFC 3161. La sauvegarde technique **n'est pas** une archive. |
| Format ouvert, notice en français, lisible après changement de logiciel | §230 | CSV/JSONL et manifeste, notice FR, vérificateur open-source. |
| Génération d'archive tracée | §240 | Événement JET « ARCHIVE ». |
| Purge seulement après archive complète externe. Totaux cumulés gardés en ligne | §250-260 | Purge par détachement de partition **après** vérification de l'archive. grand_totaux jamais purgé. |
| Justification : certificat accrédité **ou** attestation éditeur | §270-390 | Isoler les « paramètres de sécurisation » dans un module versionné (version majeure ou mineure, §340). |
| Sanctions | §400-420 | Amende de l'art. 1770 duodecies CGI (7 500 € par logiciel, cf. BOI-CF-INF-20-10-20) ; faux certificat ou fausse attestation : art. 441-1 C. pén. (3 ans, 45 000 €). |

Exigences NF525 rapportées par des éditeurs certifiés (le référentiel n'est pas public, environ 100 pages, à obtenir auprès d'Infocert ou du LNE) :
- **JET** : journal des événements techniques chaîné et signé. On y trouve connexions, ouverture et fermeture de caisse, modifications de paramètres, clôtures, exports et archives, interruptions, changements de TVA, remises, réouvertures.
- **Clôture** : date, heure, n° séquentiel, reprise du cumul précédent, total de la période.
- **Archive** : signature électronique des fichiers et liste des données entrant dans la signature.
- **Algorithmes** : RSA-PSS 2048 ou ECDSA ≥ 256 bits.

Tous ces points sont **[à vérifier sur le référentiel officiel]**.

---

## 2. Principe fondamental : la preuve est applicative

```
  Menace                         | Ce que fait la base | Ce qui prouve
  -------------------------------|---------------------|------------------------------------------
  Utilisateur applicatif         | REVOKE / triggers   | chaîne + signature
  DBA / superuser PostgreSQL     | rien (bypass)       | chaîne + signature + ancrage externe
  root sur le poste (SQLite)     | rien                | signature par clé non extractible (TPM)
                                 |                     | + sync rapide vers le serveur
  Réécriture complète de chaîne  | rien                | hash de tête horodaté RFC 3161 et
                                 |                     | déposé en WORM ; Z signés imprimés
  Opérateur cloud                | rien                | Object Lock COMPLIANCE + 2e fournisseur
```

Conséquence : chaque option ci-dessous est jugée sur deux critères, (a) sa capacité à *compléter* une preuve cryptographique applicative et (b) son coût d'exploitation. Une base « immuable » ne dispense jamais du chaînage applicatif. Elle aide au plus à la détection.

---

## 3. Comparatif des options

Légende : I = inaltérabilité, S = sécurisation, C = conservation, A = archivage. ●●● bon fit, ●● partiel, ● faible, ○ hors sujet.

### 3.1 PostgreSQL en mode append-only (serveur)

| Aspect | Détail |
|---|---|
| Maturité | Très élevée. PostgreSQL 18 est stable. PostgreSQL 19 est sorti le 19/11/2026 selon Wikipedia **[à vérifier]**. pgaudit 18.0 existe pour PG18 ; aucun pgaudit 19 n'a été trouvé **[à vérifier]**. |
| Licence | PostgreSQL License (permissive). |
| Crates Rust | `sqlx` 0.9.1 (requêtes vérifiées à la compilation, async), `tokio-postgres` 0.7.19 / `postgres` 0.19.15, `diesel` 2.4.1, `sea-orm` 2.0.4. **Choix : sqlx**, un SQL explicite étant préférable pour du fiscal. Migrations : `sqlx-cli` 0.9.1 ou `refinery` 0.10.0. |
| Mécanismes | Rôle propriétaire `NOLOGIN` réservé aux migrations. Rôle applicatif limité à `INSERT, SELECT`. `REVOKE UPDATE, DELETE, TRUNCATE`. Triggers `BEFORE UPDATE OR DELETE` qui lèvent une exception (ils protègent aussi contre une erreur de rôle). `event trigger` qui bloque `DROP`/`ALTER` hors fenêtre de migration. Partitionnement par exercice pour la purge. `pgcrypto` possible (`digest()`) pour un contrôle de chaîne côté SQL, mais **le calcul de référence reste en Rust**. pgaudit journalise le DDL et les rôles. Archivage WAL et PITR (pgBackRest) pour la **sauvegarde technique**, qui n'est pas l'archive fiscale (§220). |
| Fit | I ●●● (avec chaînage) · S ●●● (avec signature) · C ●●● (requêtes, partitions, totaux) · A ●● (source pour l'export, l'archive se fait ailleurs). |
| Exploitation | Connue et outillée. Services managés FR disponibles (Scaleway, OVH, Clever Cloud). |
| Hors-ligne | Non (serveur). |
| Risques | Un superuser contourne tout : d'où la crypto. Il faut bien gérer `SERIAL`/séquences : la numérotation fiscale ne doit **pas** venir d'une séquence PG, qui peut présenter des trous en cas de rollback. |

Une doc AWS citée par InfoQ recommande d'ailleurs, pour remplacer QLDB, **Aurora PostgreSQL append-only avec un schéma de vérification implémenté dans l'application**. C'est exactement le modèle proposé ici.

### 3.2 SQLite embarqué sur le poste (hors-ligne et synchronisation)

| Aspect | Détail |
|---|---|
| Maturité | Très élevée. `rusqlite` 0.44.0 (feature `bundled`, `libsqlite3-sys` 0.41.0) ou `sqlx` (feature sqlite). **Choix : rusqlite**, synchrone, simple et déterministe pour un poste. |
| Licence | SQLite domaine public. rusqlite sous MIT. |
| Mécanismes | `journal_mode=WAL`, `synchronous=FULL` (durabilité de chaque ticket). Triggers `BEFORE UPDATE/DELETE ... RAISE(ABORT)` sur les tables fiscales. Journal local chaîné et signé. **L'outbox, c'est le journal lui-même** : un curseur `last_acked_seq` stocké dans une table technique mutable séparée (`sync_state`). Numérotation par poste sans trou. |
| Fit | I ●● (le root du poste peut modifier le fichier, la signature par clé TPM le détecte) · S ●●● · C ● (local et temporaire, la conservation se fait sur le serveur, §190) · A ○. |
| Hors-ligne | ●●● c'est sa raison d'être. |
| Risques | Perte du disque avant synchronisation : il faut une sync fréquente, l'impression du ticket et un éventuel double fichier (miroir USB) **[à décider]**. Horloge du poste dérivée : enregistrer heure locale, heure serveur à la sync et écart, et tracer au JET les changements d'heure. |

Alternatives de synchronisation examinées : PowerSync Rust SDK 0.2.2 (« experimental »), cr-sqlite/CRDT. **Écartées** : la sémantique CRDT (fusion ou modification) est contraire à l'append-only. Une synchronisation maison est plus simple et plus auditable : poussée de lots ordonnés, idempotente.

### 3.3 Event stores dédiés et bus de messages

| Option | Maturité / licence | Rust | Fit I/S/C/A | Commentaire |
|---|---|---|---|---|
| **KurrentDB** (ex-EventStoreDB), v25.x | Mature. **Licence KLv1, non OSI** (source disponible, fonctions entreprise sous clé) | `kurrentdb` 1.2.0 (client gRPC officiel, MIT). L'ancien crate `eventstore` 4.0.0 est obsolète | ●●/●●/●●/● | Streams append-only natifs, mais suppression et tombstone de stream possibles, donc chaînage toujours nécessaire. Brique supplémentaire à exploiter, et le risque licence est à évaluer. **Non retenu.** |
| **cqrs-es** 0.5.0 (+ `postgres-es`) | Apache-2.0, actif | natif | dépend du backend | Bon cadre CQRS au-dessus de PostgreSQL. Optionnel, le domaine caisse est simple. |
| **disintegrate** 4.0.0 | MIT, actif (02/2026) | natif, backend PG | idem | Intéressant (« dynamic consistency boundary »), mais adoption faible. |
| **esrs** 0.20.0 | MIT/Apache, actif | natif, PG | idem | Alternative opinionated (Prima.it). |
| **eventually** 0.4.0 | dernière version en **2020** | — | — | **Abandonné**, à exclure. |
| **Kafka** (`rdkafka` 0.40.0) / **Redpanda** | Kafka Apache-2.0 ; **Redpanda BSL 1.1** (Community) | via librdkafka (C) | ●/●/●/○ | Log à rétention, compaction possible : pas un système d'enregistrement fiscal. Surdimensionné. **Non retenu.** |
| **NATS JetStream** (`async-nats` 0.53.0) | Apache-2.0, mature | natif | ●/●/●/○ | Les options de stream `deny_delete`/`deny_purge` existent **[à vérifier sur la version courante]**. Peut servir de **transport** (sync postes vers serveur, notifications web), jamais de source de vérité. Optionnel. |

**Conclusion** : l'event sourcing est un bon *modèle* (tickets = événements immuables), mais un event store dédié n'apporte rien de légalement décisif face à PostgreSQL append-only, et il ajoute une brique. Le modèle événementiel sera implémenté **dans PostgreSQL**.

### 3.4 Registres vérifiables et bases immuables

| Option | État fin 2026 | Rust | Fit | Verdict |
|---|---|---|---|---|
| **Amazon QLDB** | **Arrêté le 31/07/2025**, données supprimées, API retirées | — | — | **Exclu.** Exemple type de dépendance à un service propriétaire face à une obligation de 6 ans. |
| **immudb** (Codenotary) v1.11.x | Actif | Le crate `immudb` 0.1.0 est **non officiel et non maintenu** selon l'éditeur. Voies officielles : protocole PG wire ou client gRPC généré (tonic/prost) | ●●●/●●/●●/● | Merkle intégré, intéressant comme témoin, mais client Rust à construire, licence du crate « Apache-2.0 AND BUSL-1.1 » et licence serveur **[à vérifier]**. **Non retenu.** |
| **SQL Server ledger** (2022+, Azure SQL) | Mature. Tables `APPEND_ONLY` bloquées même pour le DBA au niveau API, digests exportables | `tiberius` 0.13.0 | ●●●/●●●/●●/● | Techniquement le meilleur « ledger SQL », mais licence Microsoft, Windows/Linux, écosystème Rust moins riche. Option si le client impose SQL Server. |
| **Azure Confidential Ledger** | Mature (TEE) | **Pas de SDK Rust officiel**. `azure_svc_confidentialledger` non officiel, gelé en 10/2024 | ancrage | Ancrage externe possible via REST. Dépendance cloud US (souveraineté). **Non retenu.** |
| **Trillian / Tessera** | Trillian v1 en maintenance. **Tessera v1.0.4 (07/2026), production-ready** (Go) | Go uniquement. `siglog` (Rust, 33 téléchargements) anecdotique | ancrage | Transparency log en Go : brique hétérogène. Utile seulement pour publier des têtes de chaîne à des tiers. Hors MVP. |
| **Merkle en Rust** | `rs_merkle` 1.5.0 (02/2025), `ct-merkle` 0.3.0 (05/2026, RFC 6962) | natif | ●●● (preuves d'inclusion) | **Retenu en option** : racine Merkle des enregistrements d'une période incluse dans la clôture et l'archive. Permet des preuves d'inclusion compactes. |

### 3.5 Stockages KV natifs Rust

| Option | Version | Licence | Fit | Commentaire |
|---|---|---|---|---|
| sled | 0.34.7 (stable 2021), 1.0 en alpha figée depuis 10/2024 | MIT/Apache | — | **Exclu** : dormant, format disque instable, le README lui-même recommande SQLite pour la fiabilité. |
| **redb** | 5.0.1 (12/2026) | MIT/Apache | I ●● · C ● | Pur Rust, ACID, stable. Bon candidat pour un poste *si* on refuse SQLite, mais sans SQL, sans outillage d'inspection et sans triggers. |
| **fjall** | 3.1.13 | MIT/Apache | idem | LSM pur Rust, actif. Même remarque. |
| RocksDB (`rocksdb` 0.25.0) | — | Apache-2.0 | idem | Build C++ lourd, réglage complexe. Aucun intérêt ici. |
| TiKV (`tikv-client` 0.4.0) | — | Apache-2.0 | idem | Cluster distribué : largement surdimensionné. |

**Conclusion** : les KV n'apportent aucune propriété d'inaltérabilité. Ils perdent face à SQLite/PostgreSQL sur l'accès aux données par l'administration (§60), le requêtage pour les contrôles et l'outillage.

### 3.6 Archivage, horodatage, signature, clés

**Format d'archive** (contrainte §230 : format ouvert, notice en français) :

| Format | Avantages | Inconvénients | Verdict |
|---|---|---|---|
| **CSV (UTF-8, `;`) + JSONL** | Lisible par tout le monde (tableur, outils DGFiP), pérenne | Typage faible | **Retenu** (CSV pour les tables plates, JSONL pour JET et détail) |
| Parquet (`parquet` 60.2.0) | Compact, typé | Illisible sans outil, notice plus complexe | Optionnel, copie analytique uniquement |
| ZIP (`zip` 9.10.0) comme conteneur | Universel | Il faut un ZIP déterministe (dates fixées, ordre trié) | **Retenu** comme enveloppe |

**Stockage WORM** :

| Option | Object Lock | Souveraineté | Verdict |
|---|---|---|---|
| **Scaleway Object Storage** | Oui, GOVERNANCE/COMPLIANCE, versioning obligatoire, irréversible. Config via API S3 (console à vérifier) | FR (fr-par), société FR | **Retenu (primaire)** |
| **OVHcloud Object Storage** | Oui, GOVERNANCE/COMPLIANCE, à activer à la création du bucket | FR (gra, sbg, rbx), société FR | **Retenu (secondaire / 2e copie)** |
| AWS S3 Object Lock | Référence, évaluée SEC 17a-4 | Région Paris, mais société US (Cloud Act) | Alternative |
| **MinIO** CE | Object Lock présent, mais **CE archivée en 2026**, binaires arrêtés en 10/2025, CVE non corrigées hors AIStor (commercial) | on-prem | **Exclu** pour une nouvelle installation |
| RustFS | Object Lock annoncé comme supporté **[à vérifier : maturité]** | on-prem | À surveiller pour l'on-prem |
| Garage | **Pas d'Object Lock ni de versioning** | on-prem | Exclu pour le WORM |

Note : sur un serveur auto-hébergé, « root gagne toujours ». Un WORM on-prem ne protège pas contre l'administrateur. D'où le fournisseur externe et l'horodatage tiers.

Crates S3 : `aws-sdk-s3` 1.166.0 (support complet d'Object Lock : `ObjectLockMode`, `ObjectLockRetainUntilDate`, fonctionne avec un endpoint Scaleway ou OVH), `object_store` 0.14.3, `opendal` 0.60.0, `rust-s3` 0.39.0. **Choix : aws-sdk-s3**, le plus complet sur les en-têtes Object Lock. Le support d'Object Lock dans object_store et opendal est **[à vérifier]**.

**Horodatage RFC 3161** (date certaine, §220) :
- Prestataires **qualifiés eIDAS** inscrits sur la liste de confiance ANSSI (statut « granted » au 16/10/2026 d'après des sources secondaires **[à vérifier sur la TSL ANSSI]**) : Certigna, Universign, Certinomis, Evidency. Un horodatage qualifié bénéficie d'une présomption d'exactitude (art. 41 eIDAS).
- Crates :
  - `x509-tsp` 0.1.0 et `cms` 0.2.3 (RustCrypto) pour les types ASN.1 ;
  - `tsp-ltv` 0.7.3 (BSD-2, client TSP avec OCSP, CRL et validation long terme : le plus adapté) ;
  - `sigstore-tsa` 0.18.0 (Apache-2.0, client async, orienté Sigstore) ;
  - `tsp-http-client` 0.1.0 (marginal).
- **Choix : tsp-ltv**, avec repli sur `x509-tsp` et `reqwest`. Maturité à éprouver **[à vérifier]**.

**Signature** :
- `p256` 0.14.0 (ECDSA P-256, RustCrypto) ;
- `ring` 0.17.14 (ECDSA P-256 et RSA-PSS, audité, mais RSA en vérification seulement côté ring) **[à vérifier : génération de signature RSA-PSS disponible dans ring]** ;
- `ed25519-dalek` 3.0.0 : techniquement excellent, mais **probablement non accepté par NF525** (voir §0).
- **Choix : ECDSA P-256 / SHA-256.** `p256` pour les clés logicielles, PKCS#11 ou TPM pour les clés matérielles.

**Clés et HSM** :
- `cryptoki` 0.12.1 (PKCS#11 : HSM réseau, Nitrokey HSM, SoftHSM en dev) ;
- `tss-esapi` 7.7.0 (TPM 2.0 sous Linux ; sous Windows, TPM via CNG / Platform Crypto Provider : bindings `windows` à prévoir **[à vérifier]**) ;
- `keyring` 4.2.0 (stockage OS, repli logiciel) ;
- `zeroize` 1.9.2 ;
- `x509-cert` 0.3.2 et `rcgen` 0.14.12 (PKI interne d'enrôlement des postes) ;
- KMS cloud FR (OVHcloud KMS, Scaleway Key Manager) : **[à vérifier : signature asymétrique ECDSA disponible]**.

---

## 4. Matrice de synthèse

| Option | Inaltérabilité | Sécurisation | Conservation | Archivage | Hors-ligne | Complexité exploit. | Licence / risque | Rôle proposé |
|---|---|---|---|---|---|---|---|---|
| PostgreSQL append-only + chaînage | ●●● | ●●● | ●●● | ●● | ○ | Faible | Permissive | **Stockage central** |
| SQLite + journal chaîné | ●● | ●●● | ● | ○ | ●●● | Très faible | Domaine public | **Stockage poste** |
| KurrentDB | ●● | ●● | ●● | ● | ○ | Moyenne | KLv1 non OSI | Non |
| cqrs-es / disintegrate / esrs | = backend | = backend | = backend | — | — | Faible | Permissive | Option de modélisation |
| Kafka / Redpanda | ● | ● | ● | ○ | ○ | Élevée | Apache / BSL | Non |
| NATS JetStream | ● | ● | ● | ○ | ●● | Moyenne | Apache-2.0 | Transport optionnel |
| immudb | ●●● | ●● | ●● | ● | ○ | Moyenne | pas de client Rust | Non |
| QLDB | — | — | — | — | — | — | **arrêté** | Exclu |
| SQL Server ledger | ●●● | ●●● | ●● | ● | ○ | Moyenne | Propriétaire | Alternative si imposé |
| Azure Conf. Ledger / Tessera | ancrage | ancrage | ○ | ● | ○ | Moyenne/élevée | Cloud US / Go | Hors MVP |
| rs_merkle / ct-merkle | ●●● | ●●● | ○ | ●● | ●●● | Nulle | Permissive | **Racine Merkle de clôture** |
| redb / fjall | ● | ○ | ● | ○ | ●●● | Faible | Permissive | Non (SQLite préféré) |
| sled | — | — | — | — | — | — | dormant | Exclu |
| S3 Object Lock COMPLIANCE (Scaleway/OVH) | ○ | ●● | ●●● | ●●● | ○ | Faible | Commercial FR | **Archives** |
| RFC 3161 qualifié | ○ | ●●● | ○ | ●●● | ○ | Faible | Service payant | **Date certaine** |

---

## 5. Recommandation d'architecture

### 5.1 Vue d'ensemble

```
 ┌───────────────────────┐   HTTPS/mTLS (lots signés,        ┌──────────────────────────────────┐
 │ Poste de caisse (Rust)│   idempotents, ordonnés)          │ Serveur de stockage (Rust/axum)  │
 │  - SQLite (WAL, FULL) │ ────────────────────────────────▶ │  - vérifie chaîne + signature    │
 │  - chaîne locale/poste│ ◀──────── ACK (seq, hash) ──────── │  - PostgreSQL append-only        │
 │  - clé ECDSA (TPM)    │                                   │  - clôtures établissement        │
 │  - Z signé imprimé    │                                   │  - JET serveur chaîné            │
 └───────────────────────┘                                   │  - clé serveur (HSM / PKCS#11)   │
 ┌───────────────────────┐   API interne (poste virtuel)     │                                  │
 │ Modules web (Rust)    │ ────────────────────────────────▶ │  Archiveur (job) :               │
 │  - e-commerce : chaîne│                                   │   export → ZIP déterministe      │
 │    "WEB-xx" signée    │                                   │   manifeste signé + RFC 3161     │
 │    côté serveur       │                                   │   → S3 Object Lock COMPLIANCE    │
 │  - back-office lecture│                                   │     Scaleway (FR) + OVH (FR)     │
 └───────────────────────┘                                   └──────────────────────────────────┘
                                                                 ▲ caisse-verify (CLI open-source)
                                                                 │ fourni à l'administration
```

Principes :
- **Une chaîne par « source de numérotation »** : un poste physique, un poste virtuel web, ou le serveur pour ses propres JET et clôtures d'établissement. Ce choix évite toute coordination réseau au moment de la vente, ce qui est indispensable hors-ligne.
- Le **serveur ne re-signe pas** les tickets : il vérifie, stocke, puis **scelle** au moment des clôtures. Le serveur ajoute sa propre chaîne d'ingestion et une racine Merkle par clôture.
- Les **modules web** n'écrivent jamais directement en base. Ils appellent l'API fiscale du serveur, qui tient la chaîne `WEB-<site>` avec une clé HSM.
- **Mode école** : fichier SQLite et schéma PG distincts (`ecole.*`), chaîne et clé distinctes, champ `mode='ECOLE'` en dur, impression « FACTICE / SIMULATION ». L'entrée et la sortie du mode école sont journalisées au JET réel avec l'opérateur.

### 5.2 Schéma de données (PostgreSQL ; SQLite identique à quelques types près)

Conventions :
- montants en **centimes `BIGINT`**, jamais de flottants ; `rust_decimal` seulement pour les calculs de TVA intermédiaires, arrondis ensuite explicitement ;
- horodatages `TIMESTAMPTZ` en UTC (précision ms) ;
- identifiants techniques UUIDv7 ;
- chaque table fiscale porte le **bloc de scellement**.

```sql
-- Bloc de scellement commun (répété dans chaque table fiscale)
--   source_id    TEXT    -- 'P-<etab>-<poste>' | 'WEB-<site>' | 'SRV-<etab>'
--   seq          BIGINT  -- n° séquentiel strict, sans trou, par (source_id, chain)
--   chain        TEXT    -- 'TICKET' | 'JET' | 'CLOTURE' | 'ARCHIVE'
--   prev_hash    BYTEA   -- 32 octets ; genèse = SHA-256("GENESIS"||source_id||chain)
--   hash         BYTEA   -- 32 octets
--   sig          BYTEA   -- ECDSA P-256 (DER ou r||s 64 octets, à figer)
--   key_id       TEXT    -- empreinte SHA-256 du certificat de la clé signataire
--   canon_v      SMALLINT-- version de l'algorithme de canonicalisation
--   mode         TEXT    -- 'REEL' | 'ECOLE' (le mode école vit dans un schéma séparé)
--   UNIQUE (source_id, chain, seq), UNIQUE (hash)

CREATE TABLE sources (            -- postes physiques, postes web, serveur (append-only aussi)
  source_id TEXT PRIMARY KEY, etab_id TEXT NOT NULL, kind TEXT NOT NULL,
  enrolled_at TIMESTAMPTZ NOT NULL,                -- le retrait d'une source = événement JET
  software_version TEXT NOT NULL);
CREATE TABLE cles_publiques (     -- jamais supprimées, archivées dans chaque archive
  key_id TEXT PRIMARY KEY, source_id TEXT REFERENCES sources, cert_der BYTEA NOT NULL,
  valid_from TIMESTAMPTZ NOT NULL);                -- révocation = événement JET 'CLE_REVOQUEE'

CREATE TABLE tickets (
  id UUID PRIMARY KEY, numero TEXT NOT NULL,      -- '<etab>-<poste>-<seq>' imprimé
  type TEXT NOT NULL CHECK (type IN ('VENTE','ANNULATION','AVOIR','NOTE','DUPLICATA')),
  ref_ticket_id UUID REFERENCES tickets,          -- écriture inverse : pointe l'original
  operateur_id TEXT NOT NULL, horodatage_local TIMESTAMPTZ NOT NULL,
  horodatage_recu TIMESTAMPTZ,                     -- posé par le serveur à l'ingestion,
                                                   -- hors du périmètre signé
  total_ht BIGINT NOT NULL, total_tva BIGINT NOT NULL, total_ttc BIGINT NOT NULL,
  client_ref TEXT,
  /* bloc de scellement */ ...);
CREATE TABLE lignes_ticket (      -- couvertes par le hash du ticket (incluses dans sa forme canonique)
  ticket_id UUID REFERENCES tickets, num_ligne INT, article_ref TEXT, libelle TEXT,
  quantite_milli BIGINT, pu_ht BIGINT, remise BIGINT, taux_tva_bp INT,  -- 2000 = 20,00 %
  total_ht BIGINT, total_ttc BIGINT, PRIMARY KEY (ticket_id, num_ligne));
CREATE TABLE ventilation_tva (ticket_id UUID, taux_tva_bp INT, base_ht BIGINT, tva BIGINT,
  PRIMARY KEY (ticket_id, taux_tva_bp));
CREATE TABLE reglements (         -- inclus dans la forme canonique du ticket (voir 5.3)
  id UUID PRIMARY KEY, ticket_id UUID REFERENCES tickets, moyen TEXT NOT NULL,
  montant BIGINT NOT NULL, ref_externe TEXT, horodatage TIMESTAMPTZ NOT NULL);
CREATE TABLE jet (                -- journal des événements techniques
  id UUID PRIMARY KEY, code TEXT NOT NULL, -- 'LOGIN','OUVERTURE','PARAM_TVA','CLOTURE','ARCHIVE',
                                           -- 'ARCHIVE_VERIFIEE','ENTREE_ECOLE','SORTIE_ECOLE','SYNC',
                                           -- 'HEURE_CORRIGEE','CLE_ROTATION','CLE_REVOQUEE','PURGE',
                                           -- 'VERSION_LOGICIEL','ANOMALIE_CHAINE','FORK_DETECTE'...
  operateur_id TEXT, horodatage TIMESTAMPTZ NOT NULL, details JSONB NOT NULL /* + scellement */);
CREATE TABLE clotures (
  id UUID PRIMARY KEY, periode TEXT CHECK (periode IN ('JOUR','MOIS','EXERCICE')),
  perimetre TEXT CHECK (perimetre IN ('POSTE','ETABLISSEMENT')), etab_id TEXT, source_ref TEXT,
  debut TIMESTAMPTZ, fin TIMESTAMPTZ, numero BIGINT NOT NULL,
  premier_seq BIGINT, dernier_seq BIGINT, dernier_hash BYTEA,      -- borne la chaîne couverte
  merkle_root BYTEA,                                               -- racine des hash de la période
  total_periode_ttc BIGINT, total_periode_ht BIGINT, ventilation JSONB, -- par taux et par moyen
  grand_total_perpetuel_ttc BIGINT NOT NULL,                       -- cumul précédent + période
  grand_total_perpetuel_abs BIGINT NOT NULL,                       -- cumul des valeurs absolues
  cloture_precedente_hash BYTEA /* + scellement, chaîne 'CLOTURE' */);
CREATE TABLE grand_totaux (       -- append-only : une ligne par clôture
  cloture_id UUID PRIMARY KEY REFERENCES clotures, source_ref TEXT, periode TEXT,
  perpetuel_ttc BIGINT, perpetuel_abs BIGINT, depuis TIMESTAMPTZ);  -- jamais purgé (§250-260)
CREATE TABLE archives (
  id UUID PRIMARY KEY, exercice TEXT, debut TIMESTAMPTZ, fin TIMESTAMPTZ,
  manifest_sha256 BYTEA NOT NULL, manifest_sig BYTEA NOT NULL, tsr_der BYTEA NOT NULL,
  s3_uris TEXT[] NOT NULL, retain_until DATE NOT NULL /* + scellement */);
  -- vérification post-dépôt = événement JET 'ARCHIVE_VERIFIEE' (pas d'UPDATE)
CREATE TABLE sync_state (         -- SEULE table mutable, hors périmètre fiscal
  source_id TEXT, chain TEXT, last_acked_seq BIGINT, last_acked_hash BYTEA,
  PRIMARY KEY (source_id, chain));
```

Durcissement PostgreSQL (extrait) :

```sql
CREATE ROLE caisse_owner NOLOGIN;                 -- propriétaire des objets, migrations uniquement
CREATE ROLE caisse_app LOGIN;                     -- serveur applicatif
CREATE ROLE caisse_lecture LOGIN;                 -- back-office / export administration
REVOKE ALL ON ALL TABLES IN SCHEMA fiscal FROM PUBLIC;
GRANT SELECT, INSERT ON ALL TABLES IN SCHEMA fiscal TO caisse_app;
GRANT SELECT ON ALL TABLES IN SCHEMA fiscal TO caisse_lecture;
CREATE FUNCTION fiscal.interdit() RETURNS trigger LANGUAGE plpgsql AS
$$ BEGIN RAISE EXCEPTION 'Table fiscale append-only : % interdit', TG_OP; END $$;
CREATE TRIGGER no_upd_del BEFORE UPDATE OR DELETE ON fiscal.tickets
  FOR EACH ROW EXECUTE FUNCTION fiscal.interdit();
CREATE TRIGGER no_trunc BEFORE TRUNCATE ON fiscal.tickets
  FOR EACH STATEMENT EXECUTE FUNCTION fiscal.interdit();
-- (répété sur toutes les tables du schéma fiscal, sauf sync_state qui est hors schéma)
-- + event trigger bloquant DROP/ALTER sur schema fiscal hors migration ; pgaudit (ddl, role)
-- + partitionnement par exercice ; purge = DETACH PARTITION après archive vérifiée + JET 'PURGE'
```

### 5.3 Algorithme de chaînage

**Canonicalisation (`canon_v = 1`)** :
1. Construire une structure Rust `#[derive(Serialize)]` **dédiée au scellement**, distincte du modèle de stockage. Elle contient l'ensemble exhaustif des champs fiscaux, y compris les lignes, la ventilation TVA et les règlements du ticket.
2. Sérialiser en **JSON canonique RFC 8785 (JCS)** avec `serde_json_canonicalizer` 0.4.1 :
   - clés triées et sans espaces ;
   - **aucun nombre flottant** : montants en entiers (centimes), ce qui évite les ambiguïtés de représentation des nombres ;
   - chaînes normalisées en Unicode NFC avant sérialisation ;
   - dates au format RFC 3339 UTC `YYYY-MM-DDTHH:MM:SS.mmmZ`.
3. Alternative plus proche des pratiques NF525 : une concaténation de champs ordonnés séparés par `,`, avec un échappement défini **[à aligner sur le référentiel, qui peut imposer la liste et l'ordre des champs]**. L'abstraction `Canonicalizer` versionnée permet de basculer sans casser les chaînes existantes : le `canon_v` est stocké sur chaque enregistrement.

**Calcul** :

```
domain   = "FR-CAISSE/v1/" || chain            // séparation de domaine (TICKET/JET/CLOTURE/ARCHIVE)
genesis  = SHA-256(domain || "GENESIS" || source_id)
hash_n   = SHA-256( domain
                  || u8(canon_v)
                  || u64_be(seq_n)
                  || prev_hash                  // = hash_{n-1}, ou genesis si n = 1
                  || u32_be(len(canon_n)) || canon_n )
sig_n    = ECDSA-P256-SHA256(sk_source, hash_n) // signature du hash ; key_id stocké
```

**Vérification** (serveur à l'ingestion, job périodique, CLI `caisse-verify`) :
- seq contigus depuis 1 ;
- recalcul de chaque hash et égalité de `prev_hash` ;
- signature valide avec une clé valide à la date ;
- cohérence des totaux : somme des lignes = total ; somme des tickets de la période = total de clôture ; cumul n = cumul n-1 + période ;
- racine Merkle de la clôture = racine recalculée.

Toute anomalie produit un événement JET `ANOMALIE_CHAINE`, sans aucune correction automatique.

**Racine Merkle** : à chaque clôture, `ct-merkle` 0.3.0 (RFC 6962) est calculé sur les `hash` de la période. La racine est incluse dans la clôture signée et dans le manifeste d'archive. Elle permet de prouver qu'un ticket précis appartient à une archive sans tout fournir.

### 5.4 Signature et gestion des clés

| Clé | Stockage | Usage | Rotation |
|---|---|---|---|
| **CA interne de l'éditeur ou de l'établissement** | HSM hors-ligne ou PKCS#11 (`cryptoki`), cérémonie documentée | Signe les certificats des postes et des services | Pluriannuelle |
| **Clé poste** (une par poste physique) | **TPM 2.0 non extractible** (`tss-esapi` sous Linux, CNG/PCP sous Windows **[à vérifier : binding Rust]**). Repli : fichier chiffré et `keyring` (moins fort, à déclarer dans le dossier de conformité) | Signe tickets, JET et Z du poste | À chaque remplacement de poste, ce qui crée une nouvelle `source_id` et une nouvelle chaîne ; sinon annuelle avec événement JET `CLE_ROTATION` signé par l'ancienne **et** la nouvelle clé |
| **Clé serveur / web** | HSM réseau ou KMS (PKCS#11). SoftHSM en dev uniquement | Chaînes `WEB-*` et `SRV-*`, clôtures d'établissement, manifestes d'archive | Annuelle |
| **Clé mode école** | Distincte, logicielle | Chaîne `ECOLE` | Libre |

Règles :
- algorithme unique **ECDSA P-256 / SHA-256** ;
- les certificats et clés publiques sont **conservés à vie** dans `cles_publiques` et **copiés dans chaque archive** ;
- la révocation passe par un événement JET, jamais par une suppression ;
- enrôlement d'un poste : CSR générée dans le TPM, signée par la CA, puis mTLS (`rustls` 0.23.49) avec ce même certificat pour la synchronisation.

### 5.5 Synchronisation postes vers serveur et numérotation

- **Numérotation** : `numero = <etab>-<poste>-<seq>`, où `seq` est attribué par le **poste**. Il est strictement croissant, sans trou, et alloué dans la même transaction SQLite que l'insertion du ticket. Il n'y a pas de numérotation globale d'établissement au moment de la vente, ce qui permet le fonctionnement hors-ligne.
- **Protocole** (HTTP/2 + mTLS, `axum` 0.8.9 côté serveur, `reqwest` 0.13.5 côté poste) :
  1. Le poste envoie `POST /sync/{source}/{chain}` avec un lot ordonné `[seq_from..seq_to]` d'enregistrements scellés (corps en JSON canonique ou postcard, au choix).
  2. Le serveur vérifie la continuité `prev_hash(seq_from) == last_hash_serveur`, puis chaque hash et chaque signature. Il insère le lot dans **une seule transaction**. Il est **idempotent** : un `(source, chain, seq)` déjà présent avec un hash identique est accepté, un hash différent est **rejeté et journalisé** au JET serveur (`FORK_DETECTE`).
  3. ACK `{last_seq, last_hash}`. Le poste met à jour `sync_state`, seule écriture mutable.
- **Trou ou fork** : le serveur ne comble jamais. Il bloque l'ingestion de la source et alerte. La résolution est humaine et documentée au JET.
- **Horloge** : le poste signe son heure locale. Le serveur ajoute `horodatage_recu` hors signature et calcule l'écart. Une dérive > N minutes déclenche un événement JET.
- **Clôtures** :
  - **Z poste** : clôture journalière signée par le poste, imprimée, synchronisée.
  - **Clôture d'établissement** : calculée par le serveur quand tous les Z postes du jour sont reçus, signée par la clé serveur. Elle agrège les grands totaux des postes.
  - Mois et exercice sont toujours calculés par cumul des clôtures inférieures.
- **Web** : le module e-commerce appelle `POST /fiscal/web/{site}/ticket`. Le serveur attribue `seq`, chaîne et signe avec la clé HSM `WEB-<site>` dans une transaction PG avec `SELECT ... FOR UPDATE` sur la tête de chaîne.

### 5.6 Conservation, purge, archivage

1. **Archive** au moins annuelle (fin d'exercice), mensuelle recommandée en complément. Contenu du ZIP **déterministe** :
   - `tickets.csv`, `lignes.csv`, `ventilation_tva.csv`, `reglements.csv`, `clotures.csv`, `grand_totaux.csv`, `jet.jsonl`, `cles_publiques/*.pem` ;
   - `manifest.json` : période, SIRET, version logicielle, n° de certificat ou d'attestation, et pour chaque fichier nom, taille, SHA-256 et nombre de lignes ; têtes de chaîne de début et de fin par source ; racines Merkle ; totaux ; liste et ordre des champs signés ;
   - `manifest.sig` : ECDSA, clé serveur ;
   - `manifest.tsr` : jeton RFC 3161 qualifié sur le SHA-256 du manifeste ;
   - `NOTICE_FR.md` et sa version PDF (§230) ;
   - `caisse-verify` : binaires Windows et Linux, avec leur code source ou un lien vers le dépôt public.
2. **Dépôt** sur S3 Object Lock en mode **COMPLIANCE** :
   - Scaleway fr-par (primaire) et OVHcloud (secondaire) ;
   - `retain_until` = fin de l'exercice + 6 ans + 1 an de marge (à confirmer avec l'expert-comptable, en tenant compte des délais de reprise) ;
   - événement JET `ARCHIVE` et ligne dans `archives`.
3. **Vérification post-dépôt** : relecture depuis S3, `caisse-verify`, puis événement JET `ARCHIVE_VERIFIEE`.
4. **Purge** (facultative) : uniquement après vérification réussie sur les **deux** copies, par `DETACH PARTITION` et un événement JET `PURGE`. `clotures`, `grand_totaux`, `sources` et `cles_publiques` restent en ligne (§250-260).
5. **Sauvegardes techniques** (pgBackRest et WAL vers un bucket séparé) : indispensables mais **distinctes** des archives fiscales (§220).

### 5.7 Structure du workspace Cargo

```
caisse/
├── Cargo.toml                  # [workspace] resolver = "3", edition 2024
├── crates/
│   ├── fiscal-core/            # types métier purs : montants (centimes), TVA, ticket, clôture. no I/O
│   ├── fiscal-seal/            # ★ PARAMÈTRES DE SÉCURISATION ★ canonicalisation versionnée,
│   │                           #   chaînage, Merkle, vérification. Versionné à part (majeure/mineure §340)
│   ├── fiscal-crypto/          # trait Signer/Verifier ; impl. p256 logiciel, PKCS#11 (cryptoki), TPM
│   ├── fiscal-proto/           # DTO de sync versionnés (serde), codes JET
│   ├── store-sqlite/           # repo poste (rusqlite) : migrations, triggers, outbox
│   ├── store-pg/               # repo serveur (sqlx) : migrations, rôles, triggers, partitions
│   ├── archive/                # export CSV/JSONL, ZIP déterministe, manifeste, RFC 3161, S3 Object Lock
│   └── tsa-client/             # wrapper RFC 3161 (tsp-ltv / x509-tsp) + validation
├── apps/
│   ├── caisse-server/          # axum : ingestion sync, API fiscale web, clôtures, jobs archive/vérif
│   ├── caisse-pos/             # poste : logique + SQLite + sync (UI séparée : Slint/egui/Tauri, à décider)
│   ├── caisse-web/             # back-office et intégration e-commerce (leptos ou askama + axum)
│   └── caisse-verify/          # CLI autonome, sans dépendance réseau ni base, fournie à l'administration
└── xtask/                      # tâches : génération notice, cérémonie de clés de dev, fixtures
```

Règle d'architecture : `fiscal-seal` et `fiscal-crypto` n'ont **aucune** dépendance vers le stockage, le réseau ou l'UI. Toute modification de ces crates est une **version majeure** au sens §340, donc une nouvelle justification. Les autres crates peuvent évoluer en version mineure.

### 5.8 Crates recommandées (versions relevées sur crates.io le 18/12/2026)

| Rôle | Crate | Version | Licence |
|---|---|---|---|
| Runtime async | tokio | 1.54.2 | MIT |
| Serveur HTTP | axum / tower | 0.8.9 / 0.5.3 | MIT |
| Client HTTP | reqwest | 0.13.5 | MIT/Apache |
| TLS / mTLS | rustls / rustls-pki-types | 0.23.49 / 1.16.0 | Apache/ISC/MIT |
| PostgreSQL | sqlx (+ sqlx-cli) | 0.9.1 | MIT/Apache |
| SQLite poste | rusqlite (feature `bundled`) | 0.44.0 | MIT |
| Sérialisation | serde / serde_json | 1.0.230 / 1.0.157 | MIT/Apache |
| JSON canonique RFC 8785 | serde_json_canonicalizer | 0.4.1 | MIT |
| (alt. JCS) | serde_jcs | 1.0.0 | MIT/Apache |
| Hachage | sha2 | 0.11.3 | MIT/Apache |
| Signature ECDSA P-256 | p256 / signature | 0.14.0 / 3.0.0 | Apache/MIT |
| (alt. crypto auditée) | ring | 0.17.14 | Apache/ISC |
| Merkle RFC 6962 | ct-merkle | 0.3.0 | MIT/Apache |
| (alt. Merkle) | rs_merkle | 1.5.0 | Apache/MIT |
| PKCS#11 / HSM | cryptoki | 0.12.1 | Apache-2.0 |
| TPM 2.0 (Linux) | tss-esapi | 7.7.0 | Apache-2.0 |
| Certificats X.509 / PKI interne | x509-cert / rcgen / der | 0.3.2 / 0.14.12 / 0.8.3 | Apache/MIT |
| CMS / types TSP | cms / x509-tsp | 0.2.3 / 0.1.0 | Apache/MIT |
| Client RFC 3161 + LTV | tsp-ltv | 0.7.3 | BSD-2 |
| (alt. client TSA) | sigstore-tsa | 0.18.0 | Apache-2.0 |
| Secrets | zeroize / keyring | 1.9.2 / 4.2.0 | Apache/MIT ; MIT/Apache |
| S3 Object Lock | aws-sdk-s3 | 1.166.0 | Apache-2.0 |
| Archive ZIP | zip | 9.10.0 | MIT |
| CSV | csv | 1.4.0 | Unlicense/MIT |
| Identifiants | uuid (feature v7) | 1.29.3 | Apache/MIT |
| Dates | jiff (ou chrono 0.4.46 / time 0.3.55) | 1.1.1 | Unlicense/MIT |
| Décimaux (calcul TVA) | rust_decimal | 1.43.0 | MIT |
| Traces | tracing | 0.1.45 | MIT |
| Tests | proptest / insta / testcontainers | 1.12.0 / 1.49.0 / 0.29.2 | MIT/Apache ; Apache ; MIT/Apache |
| Impression ticket (option) | escpos | 0.20.2 | MIT |
| Optionnel transport | async-nats | 0.53.0 | Apache-2.0 |
| Optionnel CQRS | cqrs-es | 0.5.0 | Apache-2.0 |

À **éviter** : `sled` (dormant), `eventually` (2020), le crate `immudb` (non officiel, non maintenu), `eventstore` (renommé `kurrentdb`), `azure_svc_confidentialledger` (non officiel, gelé), MinIO CE (archivé).

---

## 6. Risques et points ouverts

| # | Risque / question | Mitigation |
|---|---|---|
| 1 | Liste et ordre exacts des champs à signer, format de signature, contenu d'archive imposés par NF525 / LNE | Obtenir le référentiel (Infocert ou LNE) **avant** de figer `canon_v=1`. La canonicalisation est versionnée. |
| 2 | Ed25519 refusé par le référentiel | ECDSA P-256 retenu par défaut **[à vérifier]**. |
| 3 | Poste sans TPM (matériel bas de gamme) | Clé logicielle chiffrée, sync rapide, Z imprimé. À déclarer comme limite dans l'attestation. |
| 4 | Perte d'un poste avant synchronisation | Sync en continu, double écriture locale optionnelle, procédure d'incident journalisée. |
| 5 | Choix du modèle de justification (certificat ou attestation éditeur) | Les deux sont admis depuis le 21/02/2026 (§270). Pour une attestation : modèle BOI-LETTRE-000242. La certification reste un argument commercial. |
| 6 | Durée de rétention Object Lock COMPLIANCE irréversible (coût, RGPD sur les données client) | Minimiser les données personnelles dans les tickets (pseudonymiser `client_ref`). Rétention calculée par objet. |
| 7 | Dépendance aux fournisseurs (prestataire TSA, cloud) sur 6 ans et plus | Deux fournisseurs S3, archive autoportante (vérificateur inclus), prestataire TSA qualifié interchangeable. Ne **jamais** dépendre d'un service propriétaire de type QLDB. |
| 8 | PostgreSQL 19 vs 18 ; pgaudit 19 non publié | Démarrer en PG18 avec pgaudit 18.0, migrer ensuite **[à vérifier]**. |
| 9 | Paiements e-commerce intégralement via un PSP bancaire | Possible tempérament §35-37 (dispense si tous les paiements passent par un établissement de crédit). À analyser site par site : il tombe dès qu'un autre moyen est accepté. |

---

## 7. Sources

**Textes et doctrine**
- BOFiP BOI-TVA-DECLA-30-10-30 (version du 25/03/2026) : https://bofip.impots.gouv.fr/bofip/10691-PGP.html/identifiant=BOI-TVA-DECLA-30-10-30-20260325
- BOFiP, version du 01/10/2025 : https://bofip.impots.gouv.fr/bofip/10691-PGP.html/identifiant=BOI-TVA-DECLA-30-10-30-20251001
- BOFiP, version du 19/05/2021 : https://bofip.impots.gouv.fr/bofip/10691-PGP.html/identifiant=BOI-TVA-DECLA-30-10-30-20210519
- ACTU-2026-00073 (rétablissement de l'attestation éditeur, LF 2026 art. 125) : https://bofip.impots.gouv.fr/bofip/15035-PGP.html/ACTU-2026-00073
- ACTU-2025-00160 (prorogation au 31/08/2026) : https://bofip.impots.gouv.fr/bofip/14826-PGP.html/ACTU-2025-00160
- economie.gouv.fr, certification des logiciels de caisse : https://www.economie.gouv.fr/entreprises/gerer-son-entreprise-au-quotidien/gerer-sa-comptabilite-et-ses-demarches/ce-quil-faut-savoir-sur-la-certification-des-logiciels-de-caisse
- Légifiscal, LF 2026 et auto-certification : https://www.legifiscal.fr/actualites-fiscales/4460-loi-finances-2026-retablissement-auto-certification-logiciels-caisse.html

**NF525 (sources secondaires : éditeurs)**
- Crisalid, compte rendu de certification : https://doc.crisalid.com/home/certification-nf/compte-rendu-de-certification
- Medialog, NF525 : https://www.medialog.fr/blog/nf525/
- fiskaltrust, paquet d'archive NF525 v2 : https://github.com/fiskaltrust/middleware/pull/823
- efsta, France fiscal : https://docs.efsta.eu/efr/FR/fiscal

**Bases et registres**
- QLDB arrêté (InfoQ) : https://www.infoq.com/news/2024/07/aws-kill-qldb/
- Migration QLDB vers Azure SQL ledger : https://techcommunity.microsoft.com/blog/azuresqlblog/moving-from-amazon-quantum-ledger-database-qldb-to-ledger-in-azure-sql/4246237
- SQL Server append-only ledger tables : https://learn.microsoft.com/en-us/sql/relational-databases/security/ledger/ledger-append-only-ledger-tables
- immudb 1.11.2 (crate Rust non officiel) : http://immudb.io/blog/immudb-1.11.2-closing-three-paths-to-server-downtime/
- KurrentDB, licence KLv1 : https://docs.kurrent.io/server/v25.0/quick-start/ ; client Rust : https://docs.rs/kurrentdb/latest/kurrentdb/
- Redpanda, licences : https://docs.redpanda.com/streaming/current/get-started/licensing/overview/
- Tessera : https://github.com/transparency-dev/tessera
- pgaudit : https://github.com/pgaudit/pgaudit
- sled, état : https://lib.rs/crates/sled

**Stockage objet WORM**
- Scaleway Object Lock : https://www.scaleway.com/en/docs/object-storage/how-to/use-object-lock/
- OVHcloud Object Lock : https://docs.ovhcloud.com/en/guides/storage-and-backup/object-storage/s3-managing-object-lock
- Garage, compatibilité S3 : https://garagehq.deuxfleurs.fr/documentation/reference-manual/s3-compatibility/
- MinIO CE (état 2026) : https://en.wikipedia.org/wiki/MinIO ; https://www.gigenet.com/blog/minio-alternatives/

**Horodatage**
- Certigna, horodatage qualifié : https://www.certigna.com/famille-de-services/horodatage/
- Comparatif de prestataires qualifiés : https://www.horodate.fr/comparatif-horodatage
- Crates RFC 3161 : https://lib.rs/crates/sigstore-tsa ; https://docs.rs/tsp-ltv ; https://lib.rs/crates/x509-tsp

**Crates** : https://crates.io/crates/<nom> (versions relevées via l'API crates.io le 18/12/2026).
