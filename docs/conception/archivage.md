# Conception détaillée — Archivage : export structuré et scellé

> **Date** : 2026-12-18. **Statut** : conception proposée, à valider par l'utilisateur (décisions § 21), puis à décliner en ADR. **Révision du 2026-12-18** : intégration des reports d'inalterabilite-jet.md § 11.3 (I-INA-27 à 31) et des reports croisés de clotures-grands-totaux.md (voir « Historique des révisions » en fin de document).
> **Besoin couvert** : « 4. Archivage : export structuré et scellé » (expression de besoin de l'utilisateur).
> **Documents qui font foi** (cette conception s'y intègre et ne les contredit pas) : `CLAUDE.md`, `docs/adr/0001-cryptographie-post-quantique.md` (ADR 0001), `docs/conception/modele-stockage.md` (« MS », dont elle détaille le § 10), `docs/legal/obligations-caisse.md` (exigences `LEG-*` / `TECH-*`). Documents de conception liés : `docs/conception/inalterabilite-jet.md` (« INA » : **catalogue normatif du JET**, numérotation, contre-passation, duplicata, traits `FiscalTx` / `Journal`), `docs/conception/clotures-grands-totaux.md` (« CL » : clôtures, grands totaux, mode formation).
> **Conventions** : **[à vérifier]** = non confirmé sur source primaire ; **[à mesurer]** = valeur à établir par banc d'essai ; **[décision D-Axx]** = choix à trancher (§ 21). Les identifiants de MS (tables, types d'enregistrement, étiquettes de domaine, `D-xx`) sont réutilisés tels quels ; les codes JET sont ceux du catalogue normatif d'INA § 6.4 (`code_v = 1`). Pseudo-code et signatures de traits Rust **originaux** ; aucun code repris de projets GPL/AGPL (démarche « clean room »). Versions de crates relevées sur l'API crates.io le 2026-12-18.

---

## Table des matières

1. [Synthèse et écarts avec l'expression de besoin](#1-synthèse-et-écarts-avec-lexpression-de-besoin)
2. [Exigences couvertes](#2-exigences-couvertes)
3. [Trois objets distincts : archive fiscale, export de contrôle, sauvegarde](#3-trois-objets-distincts--archive-fiscale-export-de-contrôle-sauvegarde)
4. [Périmètre et périodicité](#4-périmètre-et-périodicité)
5. [Choix du format des données](#5-choix-du-format-des-données)
6. [Arborescence, nommage et contenu de l'archive](#6-arborescence-nommage-et-contenu-de-larchive)
7. [Conteneur déterministe](#7-conteneur-déterministe)
8. [Manifeste](#8-manifeste)
9. [Scellement : empreinte, double signature, horodatage](#9-scellement--empreinte-double-signature-horodatage)
10. [Vérifiabilité dans le temps : ré-horodatage RFC 4998](#10-vérifiabilité-dans-le-temps--ré-horodatage-rfc-4998)
11. [Processus de génération et enregistrement au JET](#11-processus-de-génération-et-enregistrement-au-jet)
12. [Dépôt externe](#12-dépôt-externe)
13. [Vérification post-dépôt et contrôles périodiques](#13-vérification-post-dépôt-et-contrôles-périodiques)
14. [Outil `tilo-verify` et documentation du contrôleur](#14-outil-tilo-verify-et-documentation-du-contrôleur)
15. [Purge partielle après archive vérifiée](#15-purge-partielle-après-archive-vérifiée)
16. [Lecture à long terme et migration de format](#16-lecture-à-long-terme-et-migration-de-format)
17. [Chiffrement (option) et clé de restitution](#17-chiffrement-option-et-clé-de-restitution)
18. [Confidentialité et RGPD](#18-confidentialité-et-rgpd)
19. [Volumétrie et performances](#19-volumétrie-et-performances)
20. [API Rust et crates](#20-api-rust-et-crates)
21. [Tests, risques, décisions ouvertes](#21-tests-risques-décisions-ouvertes)
22. [Impacts sur modele-stockage.md](#22-impacts-sur-modele-stockagemd)
23. [Sources](#23-sources)

---

## 1. Synthèse et écarts avec l'expression de besoin

### 1.1 Choix clés

| Sujet | Choix |
|---|---|
| Objets | **Archive fiscale** (`FR-TILO-ARCHIVE/1`, WORM, ≥ 10 ans) ≠ **export de contrôle / restitution** (à la demande, formats versionnés) ≠ **sauvegarde technique** (pgBackRest). Le FEC est un export **distinct**, hors archive fiscale |
| Périodicité | **Exercice** obligatoire (archive complète et autonome) ; **mensuelle** activée par défaut (dépôt externe rapide) ; **complémentaire** pour les données synchronisées en retard ; **à la demande** pour toute période passée encore conservée |
| Couverture | Par **intervalles de séquences** de chaque chaîne de source (et non par requête métier sur des dates) : chaque série d'archives **partitionne** chaque chaîne sans trou ni recouvrement. Rien ne peut « manquer » dans une archive (leçon TiBillet : chèques, tireuses, remboursements absents) |
| Format | **JSON Lines** (enregistrements canoniques JCS, **font foi**) + **CSV RFC 4180 UTF-8** (projections lisibles au tableur) + **Frictionless Data Package / Table Schema** (dictionnaire des CSV) + **JSON Schema 2020-12** (canon, manifeste) + notice française (PDF/A et Markdown) |
| Conteneur | **ZIP sans compression (méthode STORED), ZIP64**, entrées triées, dates et attributs fixes, sans champs supplémentaires, écrit par un **écrivain interne minimal** : sortie octet pour octet reproductible, lisible par l'Explorateur Windows, 7-Zip, `unzip` |
| Scellement | Deux niveaux : (1) **interne** : `manifeste.json` (SHA-512 de chaque fichier, têtes de chaîne, racines de Merkle, totaux de contrôle) doublement signé + jeton RFC 3161, dans le ZIP ; (2) **externe** : **SHA-512 du ZIP complet**, fichiers compagnons `.sha512`, `.sig` (ML-DSA-87 + ECDSA P-384), `.tsr` (RFC 3161), et en option `.p7s` (CMS vérifiable avec OpenSSL) |
| Chaîne fiscale | Un enregistrement `ARCHIVE` (source `SRV-A`) porte l'empreinte du ZIP et du manifeste et ses signatures ; JET `ARCHIVE`, `ARCHIVE_DEPOSEE`, `ARCHIVE_VERIFIEE`, `ARCHIVE_ECHEC`, `REHORODATAGE`, `EXPORT`, `PURGE` (catalogue INA § 6.4.11 ; `ARCHIVE` et `EXPORT` sont les **miroirs** de leurs enregistrements) |
| Dépôt | **S3 Object Lock en mode COMPLIANCE** chez **deux** fournisseurs français (Scaleway fr-par, OVHcloud), `retain_until` = fin d'exercice + 10 ans + 1 an ; file d'attente persistante, reprises, alertes. Alternative sans cloud : **deux supports physiques** (dont un hors site), dont au moins un WORM |
| Long terme | Evidence Records **RFC 4998** (renouvellement des horodatages au moins tous les 2 ans), `tilo-verify` autonome embarqué dans chaque archive, corpus de compatibilité, migration de format **par ajout** (jamais de réécriture) |
| Chiffrement | **Désactivé par défaut** (lisibilité, BOFiP § 230). Option : AES-256-GCM par archive, clé de données encapsulée en ML-KEM-1024 + ECDH P-384, clé de restitution remise archive par archive |

### 1.2 Écarts avec l'expression de besoin (arbitrages imposés par les documents du projet)

| Expression de besoin | Ce projet retient | Motif |
|---|---|---|
| « conserver les données **6 ans** minimum » | **10 ans minimum** (+ 1 an de marge sur la rétention WORM) | LPF L. 102 B modifié par la loi n° 2026-534 art. 36 (délais expirant après le 01/01/2027) ; LEG-CONS-01, TECH-CONS-01, CLAUDE.md règle 6. Le BOFiP (§ 155, § 250) et le référentiel LNE v1.8 (exig. 11, 16, 17) parlent encore de 6 ans (7 ans pour la génération d'archives) : non encore alignés |
| « hash **SHA-256** du fichier d'archive complet » | **SHA-512** du fichier d'archive complet, **double signature parallèle ML-DSA-87 + ECDSA P-384**, jeton **RFC 3161**, puis Evidence Records RFC 4998 | ADR 0001 (SHA-256 interdit hors paramètres internes LMS ; jamais d'algorithme classique seul) |
| fichier compagnon « **.sig ou .sha256** » | `.sha512` **et** `.sig` **et** `.tsr` (+ `.p7s` en option). **Pas de `.sha256`** par défaut (voir § 9.6 et décision D-A05, même objet que D-CLO-12 de CL) | ADR 0001 ; les outils standards calculent SHA-512 (`sha512sum`, `certutil -hashfile … SHA512`, `Get-FileHash -Algorithm SHA512`, `shasum -a 512`) |
| « CSV, XML ou JSON + description des champs » | **CSV + JSON Lines**, décrits par **Table Schema** (Frictionless) et **JSON Schema** ; XML seulement si une norme de l'administration l'impose (dossier `restitution/`) | § 5 |
| « archive au minimum une fois par an » | Une fois par **exercice** au minimum (archive complète) **et** mensuelle par défaut | LEG-ARCH-01 ; dépôt externe plus fréquent = fenêtre de perte plus courte (menace M2 de MS) |
| exemple de code Python / PHP / Node.js | **Rust uniquement** : pseudo-code et signatures de traits (§ 20) | CLAUDE.md (100 % Rust) |
| « serveur distant, S3 Object Lock / WORM, **ou** support physique » | S3 Object Lock COMPLIANCE chez **deux** fournisseurs (défaut) ; alternative **deux** supports physiques ; un seul dépôt ne suffit jamais pour autoriser une purge | MS § 10.3, § 10.4 ; menace R8 (défaillance d'un fournisseur sur 10 ans) |

---

## 2. Exigences couvertes

| Exigence | Élément de conception | § |
|---|---|---|
| LEG-ARCH-01 (archive au moins annuelle / exercice, figée, date certaine ; BOI § 220) | Archive d'exercice obligatoire, mensuelles, RFC 3161 qualifié eIDAS | 4, 9 |
| LEG-ARCH-02 (intégrité, conformité aux données d'origine ; BOI § 220) | Enregistrements canoniques recopiés **octet pour octet** (mêmes hashes et signatures que la base), manifeste SHA-512, double signature, Merkle, recoupement base ↔ archive | 6, 8, 15 |
| LEG-ARCH-03 (format ouvert, notice FR, chiffrement admis si lecture sans contrainte ; BOI § 230) | JSONL + CSV + schémas publics ; `NOTICE_FR.pdf` ; chiffrement désactivé par défaut, clé de restitution sinon | 5, 6, 17 |
| LEG-ARCH-04 (lisible et vérifiable après changement de logiciel ou de version ; LNE exig. 12) | `tilo-verify` autonome embarqué, spécification du chaînage en français, corpus de compatibilité, ERS, migration par ajout | 10, 14, 16 |
| LEG-ARCH-05 (traçabilité de la génération et des purges ; BOI § 240 ; LNE exig. 15) | Enregistrement `ARCHIVE` + codes JET, `fiscal.archive_depot` en ajout seul | 11 |
| LEG-ARCH-06 (archive complète sur support externe avant purge ; fonction de génération ; BOI § 250) | Dépôt externe automatique, conditions de purge cumulatives | 12, 15 |
| LEG-ARCH-07, LEG-CLOT-04 (purge partielle, cumuls en ligne ; BOI § 170, § 260) | Classe `TRACE` jamais purgée (MS § 10.4) | 15 |
| LEG-ARCH-08, TECH-ARCH-03 (restitution aux normes de l'administration) | Exports de contrôle versionnés (trait `Restituteur` de MS), dossier `restitution/` | 3.2, 5.5 |
| LEG-ARCH-09 (archive ≠ sauvegarde ; BOI § 220 ; LNE exig. 10) | Trois objets distincts, compartiments distincts | 3 |
| LEG-CONS-01/02, TECH-CONS-01 (10 ans) | `retain_until` fin d'exercice + 10 + 1 ans, prolongeable, jamais réductible | 12.3 |
| LEG-CONS-03 (ligne à ligne ; BOI § 180) | Lignes de tickets dans le canon (JSONL) et dans `ticket_lignes.csv` | 6.3 |
| LEG-CONS-05 (forme informatique) | Archives électroniques ; aucune impression comme support de conservation | 5 |
| TECH-ARCH-01 (archive ≤ 1 an / exercice, manifeste signé, horodatage, notice, CLI) | Contrainte `periode_fin − periode_debut ≤ 371` (MS ; borne maintenue tant que CL D-CLO-08 n'est pas tranchée, § 22), manifeste, `tilo-verify` | 4, 8, 14 |
| TECH-JET-01, TECH-JET-02 (JET chaîné ; l'échec d'écriture du JET bloque l'archivage, l'export et la purge) | Codes du catalogue INA § 6.4.11, `jet.csv` + `schemas/jet-codes-v1.json`, `tilo-verify jet` | 6, 11, 14 |
| LEG-DATA-02, LEG-SECU-04, TECH-ECOLE-01 (données du mode école) | Série d'archives formation séparée, conservée comme le réel (option par défaut de CL D-CLO-09) | 4.3 |
| TECH-ARCH-02 (purge seulement après archive vérifiée sur stockage externe / WORM) | Double dépôt vérifié + seconde vérification + délai + double validation | 15 |
| TECH-CONS-02 (formats ouverts, clés publiques archivées, rotation documentée) | Dossier `pki/` (deux PKI, chaînes, LCR, réponses OCSP, politiques) | 6.3 |
| LNE exig. 11 (toute période passée < 7 ans générable à tout moment) | Génération à la demande depuis la base, ou restitution de l'archive WORM d'origine si la période est purgée | 4.4 |
| LNE exig. 19 (accès administration, outil de vérification, manuel FR pour non-informaticien) | `tilo-verify` + notice + procédure pas à pas | 14 |
| ADR 0001 règles 1, 2, 5 | Double signature sur manifeste, ZIP et enregistrement `ARCHIVE` ; `hash_alg` / `alg_id` / `key_id` partout ; changement de format ou d'algorithme = ADR + JET | 8, 9, 16 |

---

## 3. Trois objets distincts : archive fiscale, export de contrôle, sauvegarde

BOI § 220 et LEG-ARCH-09 : archivage et sauvegarde sont deux choses distinctes. On distingue en plus l'**export de contrôle**, produit à la demande pour un destinataire.

| | **Archive fiscale** | **Export de contrôle / restitution** | **Sauvegarde technique** |
|---|---|---|---|
| Finalité | Figer et dater les données clôturées ; preuve sur ≥ 10 ans ; condition préalable à toute purge | Remettre les données d'une période à un contrôleur, à l'expert-comptable, ou au format imposé par l'administration (LEG-ARCH-08) | Reprise d'activité après sinistre (PRA) |
| Déclencheur | Automatique (clôture mensuelle, clôture d'exercice), complément, à la demande | Manuel (back-office, rôle habilité) ou `tilo-verify extraire` | Continu (WAL) + complète hebdomadaire |
| Contenu | Tous les enregistrements des intervalles couverts, preuves, PKI, schémas, notice, outil | Sous-ensemble ou format cible (`FR-TILO-NATIF/1`, `CSV-CONTROLE/1`, futur `ADMIN-<norme>/<version>`) **produit depuis les enregistrements canoniques** (MS § 10.5) | Base complète (fichiers PostgreSQL) |
| Format | `FR-TILO-ARCHIVE/1` (§ 6) | Selon le format ; enveloppe scellée identique (§ 9) | pgBackRest (format propre à l'outil) |
| Trace fiscale | Enregistrement `ARCHIVE` (`SRV-A`) + JET | Enregistrement `EXPORT` (demandeur, finalité, format et version, période, SHA-512) | JET `RESTAURATION` si restauration |
| Stockage | WORM COMPLIANCE × 2 fournisseurs (ou 2 supports physiques) | Remis au demandeur ; copie WORM facultative de ce qui a été remis **[décision D-A08]** | Compartiment **séparé**, chiffré AES-256, rétention courte |
| Probant ? | Oui (objet de la preuve) | Oui pour son contenu (scellé), mais ne remplace pas l'archive | **Jamais** présenté comme archive |

**Règle de l'instantané (export de contrôle serveur, 2026-12-19).** L'enregistrement `EXPORT` porte le SHA-512 du `manifeste.json` de l'export : il ne peut donc être scellé qu'**après** l'écriture de l'export, et l'export N ne contient pas son propre enregistrement. L'export N est attesté par l'enregistrement `EXPORT` (et son miroir JET) visible dans les exports suivants et dans l'archive ; `tilo-verify` accepte les deux cas (export sans sa propre trace, export qui contient les traces des exports antérieurs) et recoupe le manifeste avec les fichiers présents (`MANIFESTE_EXPORT_DIVERGENT`). Si l'inscription échoue, le répertoire d'export est supprimé (TECH-JET-02 : pas d'export sans trace).

**FEC (LPF art. A. 47 A-1)** : export comptable **distinct**, produit seulement si un module comptable est ajouté (TECH-ARCH-03, MS § 10.5). Il ne figure pas dans l'arborescence de l'archive fiscale : ce sont des écritures comptables dérivées des clôtures, pas des données de caisse. S'il est produit, il suit la même enveloppe de scellement (§ 9) et est tracé par un enregistrement `EXPORT` (format `FEC-A47A1/1`). Leçon TiBillet : le numéro d'écriture (`EcritureNum`) doit être continu **[à vérifier : exigence exacte de l'arrêté]** ; FEC refusé pour les périodes antérieures à la mise en service.

---

## 4. Périmètre et périodicité

### 4.1 Natures d'archive

| Nature | Code | Déclencheur | Couverture | Obligatoire ? |
|---|---|---|---|---|
| **Exercice** | `A` | Automatique après scellement de la clôture d'exercice de l'assujetti (`CLOTURE` `periode = A`, `perimetre = ASSUJETTI`), au plus tard J+2 | **Complète et autonome** : pour chaque source, tout l'intervalle de séquences de l'exercice (voir § 4.2) | **Oui** (LEG-ARCH-01). C'est l'archive remise au contrôleur et la condition de purge. Premier exercice > 12 mois : une seule archive si l'option par défaut de CL **D-CLO-08** est retenue (borne assouplie jusqu'à 24 mois), sinon deux archives `A` successives **[à vérifier LNE exig. 11]** |
| **Mensuelle** | `M01` … `M12` (rang dans l'exercice) | Automatique après la clôture mensuelle d'établissement de tous les établissements | Pour chaque source, les intervalles clos et reçus depuis l'archive mensuelle précédente | Recommandée, **activée par défaut** (désactivation tracée au JET `PARAM_FISCAL_MODIFIE`) |
| **Complémentaire** | `C<k>` | Réception, après une archive mensuelle, d'enregistrements d'une période déjà archivée (poste synchronisé en retard, Z tardif, MS § 8.3 règle 5) | Intervalles reçus en retard | Automatique si le cas se produit |
| **À la demande** | `D<aaaammjj>` | Responsable habilité (back-office) ; contrôle ; changement de système (LEG-CLOT-03 : archivage des anciens compteurs) ; retrait d'un poste | Période choisie ≤ 1 exercice (LNE exig. 11 ; contrainte `≤ 371 jours`, maintenue tant que CL D-CLO-08 n'est pas tranchée, § 22) | Non |

Rappel : une archive **ne déclenche jamais de clôture** et n'en invente jamais (leçon TiBillet : clôture automatique « de secours » à éviter). Si une clôture attendue manque, l'archive attend, et le JET reçoit `ARCHIVE_ECHEC {etape: "PRECONDITION", clotures_manquantes}` avec alerte.

### 4.2 Règle de couverture : partition des chaînes par intervalles de séquences

Une archive est définie par sa **couverture**, liste de triplets `(source_id, seq_debut, seq_fin)`, et non par une requête sur des dates :

1. **Série « exercice »** (`A`) : pour chaque source active pendant l'exercice, `seq_debut` = premier `seq` après la fin de la couverture de l'archive d'exercice précédente (ou 1) ; `seq_fin` = `seq_fin` de la **dernière clôture de la source incluse dans la clôture d'exercice** (sources de poste et `WEB-*` : Z journaliers ; `SRV-<etab>` : clôture d'exercice d'établissement ; `SRV-A` : clôture d'exercice de l'assujetti).
2. **Série « mensuelle + complémentaire »** (`M`, `C`) : même règle avec les clôtures mensuelles et les intervalles reçus en retard.
3. Chaque série **partitionne** chaque chaîne : pour toute source, l'archive `k+1` commence exactement à `seq_fin(k) + 1`, et son `prev_hash` d'entrée est le hash de sortie de l'archive `k`. Les deux séries sont indépendantes (une donnée figure dans une mensuelle **et** dans l'archive d'exercice).
4. Les dates métier sont **descriptives** (bornes affichées dans le manifeste et la notice), pas constitutives : un enregistrement tardif daté de mars, reçu en mai, figure dans `C1` ou `M05`, marqué « rattrapage » ; il figure de toute façon dans l'archive d'exercice, générée après la clôture d'exercice qui exige tous les Z (MS § 8.3 règle 3).
5. Les enregistrements postérieurs à la coupure (par exemple un JET entre la clôture d'exercice et la génération) appartiennent à l'archive suivante.
6. L'enregistrement `ARCHIVE` d'une archive ne peut pas figurer dans l'archive qu'il décrit (il la scelle) : il figure dans l'archive **suivante** de la même série, ce qui chaîne les archives entre elles (§ 8.3).

Conséquence : le **périmètre** d'une archive est par construction **toute la chaîne** de chaque source (ventes, annulations, retours, factures, tentatives de paiement, impressions et duplicatas, sessions, mouvements d'espèces, comptages, clôtures, JET, lots d'ingestion, ancrages, politiques, exports, archives précédentes). Aucun type ne peut être oublié par une requête (leçons TiBillet : chèque à zéro, ventes des tireuses absentes ; leçon générale : périmètres de rapport divergents).

**Contrôle de complétude à la génération** (bloquant) : pour chaque source, Σ des intervalles couverts par les clôtures incluses = couverture ; aucune source enrôlée active sur la période n'est absente (sinon : source manquante listée et archive refusée, sauf événement `PERTE_DONNEES` ou retrait de poste au JET) ; Σ des totaux des enregistrements = totaux des clôtures (moteur unique, MS § 8.4). **Mise en œuvre** (`DepotPg::sources_incompletes`) : une source `POSTE` ou `WEB` enrôlée au plus tard à la fin de l'exercice, ou qui y a écrit, est incomplète si une vente ou un mouvement d'espèces suit sa dernière clôture, ou si le registre n'a ni enregistrement postérieur à l'exercice ni clôture du dernier jour (la chaîne étant sans trou, l'un ou l'autre prouve que ce qui précède est reçu). Dérogation possible sur motif, inscrite avec la liste des sources dans `ARCHIVE_DEMANDEE` (`derogation_sources`, `sources_incompletes`).

### 4.3 Mode école

Les données du mode formation (« mode école » de MS § 9 ; bases séparées, sources `F-*` — préfixe proposé par CL **D-CLO-10**, `E-*` dans MS tant que la décision n'est pas prise —, AC École, étiquettes `FR-TILO-ECOLE/…` conservées, CL § 12) **n'entrent jamais** dans une archive fiscale réelle. **Conservation : 10 ans, comme le réel** (option par défaut proposée par CL **D-CLO-09**, qui remplace D-12 « 1 an » de MS ; règle la plus stricte au regard de LEG-DATA-02 et LEG-CONS-01, appliquée tant que la décision n'est pas prise). Elles ont leur **propre série** d'archives : nom préfixé `ecole-`, format `FR-TILO-ARCHIVE-ECOLE/1`, étiquette de domaine `FR-TILO-ECOLE/MANIFESTE/1\0`, bandeau « FORMATION - NE PAS ENCAISSER — SIMULATION – FACTICE » en tête de la notice et de chaque CSV (colonne `mode` = `FORMATION`, valeur canonique proposée par CL I-01 ; `ECOLE` dans MS tant que D-CLO-10 n'est pas tranchée), compartiment S3 distinct, `retain_until` identique au réel ; verrou COMPLIANCE proposé par cohérence avec cette durée (GOVERNANCE seulement si D-CLO-09 retenait une durée courte). `tilo-verify` refuse une archive formation présentée comme réelle (INV-10 de MS, INV-CLO-13, INV-INALT-16). Les événements `ENTREE_ECOLE` / `SORTIE_ECOLE` du JET réel figurent, eux, dans l'archive réelle.

### 4.4 Génération à la demande d'une période ancienne (LNE exig. 11)

- Période encore en ligne : génération normale (nature `D`) depuis les enregistrements canoniques.
- Période purgée : **restitution de l'archive WORM d'origine** (téléchargement depuis un fournisseur, vérification `tilo-verify`, remise) ; on ne régénère jamais une archive à partir d'agrégats. Tracé par un enregistrement `EXPORT` (finalité `RESTITUTION_ARCHIVE`).
- Au-delà de la conservation légale : refus motivé (archives expirées), jamais de reconstitution.

---

## 5. Choix du format des données

### 5.1 Options comparées

| Critère | CSV RFC 4180 seul | **JSON Lines** (JSONL) | JSON (un document) | XML + XSD | Parquet / SQLite |
|---|---|---|---|---|---|
| Format ouvert (loi n° 2004-575 art. 4, LNE exig. 10) | oui | oui (JSON = RFC 8259) | oui | oui | oui mais binaire |
| Lisible sans outil spécialisé | tableur | éditeur de texte | éditeur (gros fichier) | éditeur (verbeux) | non |
| Données imbriquées (lignes, TVA, règlements) | non : plusieurs fichiers reliés | oui | oui | oui | partiel |
| **Octets exacts du canon signé** (JCS, MS § 4.1) | non | **oui** (une ligne = canon JCS) | oui | non (re-codage) | non |
| Traitement en flux (gros volumes) | oui | **oui** | non | difficile | oui |
| Description des champs | Table Schema (Frictionless) | JSON Schema | JSON Schema | XSD | intégrée |

### 5.2 Décision

- **JSON Lines = format de preuve.** `donnees/enregistrements.jsonl` contient chaque enregistrement scellé avec son **canon JCS identique octet pour octet** à celui stocké en base et signé. La vérification recalcule hash et signatures **sans transformation** : c'est la garantie de « conformité aux données d'origine » (BOI § 220, LEG-ARCH-02).
- **CSV = format de lecture.** Les CSV sont des **projections** dérivées du JSONL par le même code que la base (projection relationnelle de MS § 3.6). Chaque ligne de CSV porte `source_id`, `seq` et `hash` (hex) pour relier la donnée lue à sa preuve. `tilo-verify` recoupe intégralement CSV ↔ JSONL (une divergence = anomalie).
- **Description** : `datapackage.json` au format **Frictionless Data Package v2** avec un **Table Schema** par CSV (noms, types, unités, contraintes, clés primaires et étrangères entre CSV), et **JSON Schema 2020-12** pour le canon v1 de chaque type, le manifeste et le sceau. Raisons : spécifications publiques, stables, lisibles, outillées par des validateurs indépendants (dont le validateur Frictionless de référence, utilisable par un contrôleur ou un expert), et le dictionnaire est **à la fois** documentation humaine et contrat vérifiable par machine.
- **XML écarté** pour l'archive native (verbeux, aucun gain de preuve, ré-encodage). Il reste possible dans `restitution/` si une norme de l'administration l'impose.
- **JSON unique écarté** (pas de traitement en flux sur des Go). **Parquet / SQLite écartés** pour la preuve (binaires, lisibilité, dépendance d'outil sur 10 ans) ; une copie SQLite « commodité » pourrait être ajoutée plus tard dans `restitution/`, jamais comme preuve.

### 5.3 Règles des CSV

| Règle | Valeur | Justification |
|---|---|---|
| Syntaxe | RFC 4180 : séparateur **`;`**, guillemet `"` (doublé à l'intérieur), fin de ligne **CRLF**, ligne d'en-tête obligatoire | `;` : usage français (la virgule est le séparateur décimal) ; dialecte déclaré dans `datapackage.json` |
| Encodage | UTF-8, **avec BOM** **[décision D-A03]** | Ouverture correcte des accents par double-clic dans les tableurs courants (leçon TiBillet) ; Table Schema déclare `"encoding": "utf-8-sig"` **[à vérifier : valeur exacte attendue par la spécification v2]** |
| Montants | colonne `*_centimes` (entier signé, **fait foi**) + colonne `*_eur` (décimal à virgule, 2 décimales, pour lecture) | aucune valeur flottante (CLAUDE.md règle 9) ; la colonne en euros est dérivée et contrôlée |
| Taux | `taux_tva_bp` (points de base, entier) + `taux_tva_pct` (« 20,00 ») | idem |
| Quantités | `quantite_milli` (entier) + `quantite` (décimal) | idem (MS § 3.2) |
| Dates | `horodatage_utc` RFC 3339 à la ms ; `horodatage_local` ; `tz_min` ; `date_metier` `AAAA-MM-JJ` | lecture humaine sans calcul de fuseau |
| Ordre des lignes | `(source_id, seq)`, puis numéro de ligne | déterminisme |
| Valeur absente | champ vide (jamais `NULL` ni `N/A`) | déclaré `missingValues: [""]` |
| Injection de formules | une valeur texte commençant par `=`, `+`, `-`, `@`, tabulation ou retour chariot est **refusée** dès la canonicalisation (caractères de contrôle interdits, MS § 4.1) ; pour `=` `+` `-` `@` en tête de libellé, le CSV préfixe une apostrophe et le Table Schema le documente **[décision D-A04]** | protection du contrôleur qui ouvre le fichier dans un tableur ; le JSONL reste la valeur exacte |

### 5.4 Règles du JSONL

- Une ligne = un objet JSON **canonique JCS** (RFC 8785), terminé par `\n` (LF), encodage UTF-8 sans BOM.
- `enregistrements.jsonl` : `{"canon": <objet canonique imbriqué>, "canon_v", "hash", "hash_alg", "num_doc", "politique_id", "prev_hash", "prev_type_hash"?, "seq", "source_id", "type_enr"}`. Comme la ligne entière est JCS et que le canon est lui-même canonique (MS § 4.3, vérification 2), la sous-chaîne `canon` de la ligne est **exactement** l'octet-flux signé. `tilo-verify` le contrôle (re-sérialisation identique, sinon anomalie).
- `signatures.jsonl` : `{"alg_id", "idx", "key_id", "role", "seq", "source_id", "valeur"}` (`valeur` en base64 standard RFC 4648 avec remplissage ; hashes et identifiants en hexadécimal minuscule comme dans le canon).
- Un fichier par source pour les gros volumes ? Non : un seul fichier trié `(source_id, seq)` ; au-delà de 4 Gio par fichier, découpage en `enregistrements-0001.jsonl`, `-0002`… (ordre conservé, chaque partie listée au manifeste).

### 5.5 Format de restitution versionné

Le dossier `restitution/<format_id>/<version>/` accueille les exports au format de l'administration **dès leur publication** (LEG-ARCH-08 ; normes non identifiées au 18/12/2026 **[à vérifier, veille]**). Chaque format est un `Restituteur` (MS § 12.2) identifié et versionné ; tant qu'aucune norme n'existe, l'archive contient seulement le format natif (JSONL + CSV documentés), qui tient lieu de restitution. Une norme publiée après la génération d'une archive ne la rend pas caduque : l'export au nouveau format est produit **depuis l'archive** (ou la base) et tracé par un `EXPORT` (§ 16.3).

---
## 6. Arborescence, nommage et contenu de l'archive

### 6.1 Nommage

`archive-<siren>-<exercice>-<nature>-<n>.zip` (motif de MS § 10.1, champ `<periode>` précisé ici sous le nom `<nature>`) :

| Élément | Valeur |
|---|---|
| `<siren>` | 9 chiffres de l'assujetti |
| `<exercice>` | `AAAA` si l'exercice correspond à l'année civile, sinon `AAAAMM-AAAAMM` (mois de début et de fin) |
| `<nature>` | `A`, `M01`…`M12`, `C01`…, `D20280314` |
| `<n>` | rang de l'archive dans l'assujetti, sur 6 chiffres (`000042`), égal au `num_doc` du type `ARCHIVE` de la source `SRV-A` : numérotation sans trou |

Exemple : `archive-123456789-2027-A-000013.zip` et ses compagnons `archive-123456789-2027-A-000013.zip.sha512`, `.zip.sig`, `.zip.tsr`, (`.zip.pq.p7s`, `.zip.cl.p7s`), puis au fil des ans `.zip.ers.1`, `.zip.ers.2`…

Noms en ASCII sans espace (portabilité des systèmes de fichiers et des supports optiques). Mode école : préfixe `ecole-`.

### 6.2 Arborescence

```text
archive-123456789-2027-A-000013.zip            ZIP STORED, ZIP64, déterministe (§ 7)
├── LISEZMOI.txt                               « par où commencer », français, texte brut UTF-8
├── NOTICE_FR.pdf                              notice pour l'administration (PDF/A-2u), non-informaticien (LEG-ARCH-03, LNE exig. 19)
├── NOTICE_FR.md                               même contenu en texte (source de la notice)
├── datapackage.json                           Frictionless Data Package v2 : description de tous les CSV (Table Schema)
├── donnees/
│   ├── enregistrements.jsonl                  FAIT FOI : en-tête + canon JCS + hash, trié (source_id, seq)
│   ├── signatures.jsonl                       toutes les signatures (N par enregistrement)
│   └── csv/                                   projections lisibles (§ 6.3)
├── preuves/
│   ├── merkle.json                            racines par source, par clôture, racine de l'archive (§ 8.2)
│   ├── lots_ingestion.jsonl                   contre-signatures serveur (redondant avec enregistrements.jsonl, indexé)
│   ├── ancrages/<AAAA-MM-JJ>.tsr              jetons RFC 3161 quotidiens (DER)
│   ├── ancrages/<AAAA-MM-JJ>.json             feuilles de l'arbre d'ancrage du jour
│   ├── ers/                                   Evidence Records des archives précédentes de la série (§ 10)
│   ├── clotures_a/<source_id>-A<n>.tsr        jetons RFC 3161 dédiés des clôtures d'exercice (CL § 9 ; présent si CL D-CLO-13 est retenue, option par défaut proposée : oui)
│   └── archive_precedente.json                nom, SHA-512 du ZIP et du manifeste de l'archive précédente de la série
├── pki/
│   ├── racines/                               certificats racines PQ, CL (DER + PEM) et empreintes SHA-512
│   ├── ac/                                    AC assujetti, AC postes, AC services (PQ et CL)
│   ├── certificats/                           tous les certificats feuilles ayant signé un enregistrement couvert, ou le manifeste
│   ├── revocation/                            LCR et réponses OCSP à la date de génération (validation long terme)
│   ├── tsa/                                   certificats et chaînes des TSA, LCR / OCSP
│   └── index.csv                              key_id ; pki ; alg ; usage ; source_id ; valide_du ; valide_au ; révoqué_le
├── politiques/
│   ├── POL-FR-2027-1.json (+ .sig.json)       politiques de scellement et de vérification signées (MS § 4.5)
│   └── lecture-recommandee.json               politique de lecture en vigueur à la génération
├── referentiel/                               versions de référentiel citées par les enregistrements couverts (lecture seule, non probant)
│   ├── taux_tva.csv, moyens_paiement.csv, etablissements.csv, postes.csv, operateurs.csv, parametres_fiscaux.csv
├── schemas/
│   ├── canon-v1/<TYPE>.schema.json            JSON Schema 2020-12 de chaque type d'enregistrement
│   ├── manifeste-v1.schema.json, sceau-v1.schema.json, jsonl-v1.schema.json
│   ├── jet-codes-v1.json                      dictionnaire des codes JET (code_v = 1) : libellés FR, schémas des details, gravités, chaînes autorisées (INA § 6.4)
│   ├── specification-chainage-v1.md           cadre, TBS, genèse, Merkle, politiques (MS § 4), en français, avec vecteurs de test
│   └── vecteurs/                              vecteurs de test figés (canon → cadre → hash → TBS → signatures)
├── restitution/<format>/<version>/            formats de l'administration dès leur publication (§ 5.5) ; vide sinon
├── outils/
│   ├── tilo-verify-<version>-x86_64-pc-windows-msvc.exe
│   ├── tilo-verify-<version>-x86_64-unknown-linux-musl
│   ├── tilo-verify-<version>-aarch64-unknown-linux-musl
│   ├── SHA512SUMS, SHA512SUMS.sig.json        empreintes et double signature (clé MISE_A_JOUR) des binaires
│   └── SOURCES.txt                            URL, version, SHA-512 de l'archive de code source ; archive d'exercice : source incluse (§ 14.6)
├── manifeste.json                             JCS (§ 8)
├── manifeste.sig.json                         double signature détachée du manifeste (§ 9.2)
└── manifeste.tsr                              jeton RFC 3161 sur SHA-512(manifeste.json)
```

### 6.3 Fichiers CSV

Chaque CSV commence par les colonnes `source_id ; seq ; hash` (preuve) puis les colonnes métier. Le dictionnaire complet (types, unités, contraintes, clés) est dans `datapackage.json` ; l'extrait ci-dessous fixe le périmètre.

| Fichier | Une ligne par | Colonnes principales (en plus de source_id ; seq ; hash) |
|---|---|---|
| `tickets.csv` | ticket (vente, annulation, retour) | numero imprimé (`<etab>-<poste>-<num_doc>`, `num_doc` sur 8 chiffres selon INA § 5.3 et D-INA-10), nature, **type_correction**, forme, ref_seq / ref_numero / **ref_hash**, **lien** (échange), **motif_code**, motif, **responsable**, **origine_periode_close**, etablissement_siret, poste, operateur_id, session_seq, horodatage_utc, horodatage_local, date_metier, total_ht/tva/ttc (centimes + euros), hors_ligne, version_logicielle, client_ref |
| `ticket_lignes.csv` | ligne de ticket (LEG-CONS-03) | num_ligne, article_ref, article_version, libelle, quantite_milli, pu_ttc, pu_ht, remise_ttc, taux_tva_bp, total_ht, total_tva, total_ttc, unite, categorie, **ref_num** (ligne de l'original, correction), **prix_reference** (prix modifié à la volée) |
| `ticket_tva.csv` | (ticket, taux) | taux_tva_bp, base_ht, tva, ttc |
| `ticket_remises.csv` | remise globale | libelle, montant_ttc, ventilation |
| `reglements.csv` | règlement | moyen, montant, rendu, ref_externe (n° d'autorisation, n° de chèque), tentative_seq |
| `justificatifs_provisoires.csv` | addition / pré-note | numero, totaux, tickets liés |
| `factures.csv`, `facture_tickets.csv` | facture ; lien facture-ticket | numero, client (personne morale), totaux ; tickets référencés |
| `paiements_tentatives.csv` | tentative de paiement | phase, moyen, montant, terminal_ref, code_reponse |
| `impressions.csv` | impression, duplicata, envoi, échec | document_source_id, document_seq, document_hash, nature, rang_duplicata (par document et source émettrice, INA § 8.2), canal, motif, operateur_id, responsable |
| `sessions.csv` | ouverture / fermeture de session | type, operateur_id, fond_initial, attendu / compté / écart par moyen, comptage_effectue |
| `mouvements_especes.csv`, `comptages.csv` | mouvement ; comptage | nature, montant, motif ; par moyen et dénomination |
| `clotures.csv` | clôture (Z J, M, A ; source, établissement, assujetti) | periode, perimetre, numero (`numero_niveau`), declenchement, moteur_v, exercice_id, cible, date_debut, date_fin, seq_debut, seq_fin, hash_fin, merkle_racine, nb_tickets, total_ht/tva/ttc, **grand total de période**, **perpetuel_ttc, perpetuel_ht, perpetuel_abs_ttc**, precedente_seq |
| `cloture_ventilation.csv` | (clôture, axe, clé) | axe (TAUX_TVA, MOYEN, NATURE, SESSION, HORS_CA, ESPECES, COMPTEUR, RATTRAPAGE, CATEGORIE : axes de CL § 14.1), cle, nb, ht, tva, ttc, encaisse, rendu, date_origine — compteurs de CL § 8.2 compris (`corrections_par_type`, `prix_modifies`, `remises_seuil`…) ; **tous** les taux et **tous** les moyens, y compris à zéro (leçon Dolibarr / TiBillet : Z sans ventilation TVA ou sans tous les moyens) |
| `cloture_inclusions.csv`, `cloture_plages.csv`, `cloture_sources_manquantes.csv` | inclusion d'une clôture inférieure ; plage de numéros d'un Z ; source manquante d'une J-etab | clôture englobante, rang, clôture incluse (source_id, seq, hash), rattrapage ; type_enr, num_de, num_a ; source, motif (tables de CL § 14.1) |
| `grands_totaux.csv` | (clôture, cible) | vue de lecture : grand total de période et totaux perpétuels par source, établissement, assujetti, à la fin de chaque clôture |
| `jet.csv` | événement du JET | numero_jet (`<source_id>#J<num_doc>`), code, **code_v**, libelle_code, gravite, horodatage_utc, date_metier, operateur_id, **responsable**, session_seq, **refs** (JSON : source_id, seq, hash, role ; dont `MIROIR_DE`), details (JSON canonique de l'événement), version_logicielle — dictionnaire des codes dans `schemas/jet-codes-v1.json` |
| `exports.csv` | enregistrement `EXPORT` | demandeur, finalite, format, version, periode, sha512 |
| `archives.csv` | enregistrement `ARCHIVE` antérieur | nom, nature, couverture, zip_sha512, manifeste_sha512, retain_until |
| `lots_ingestion.csv`, `ancrages.csv` | lot ; ancrage quotidien | bornes, racine, recu_le ; jour, racine, jeton |
| `sources.csv` | source couverte | nature, etablissement, libelle, genese_hash, enrole_le, source_precedente |
| `versions_logicielles.csv` | version rencontrée | semver, hash de build, premier et dernier seq par source, référence du certificat ou de l'attestation |
| `anomalies.csv` | anomalie connue à la génération | référence JET `ANOMALIE_INTEGRITE` / `PERTE_DONNEES` / `FORK_DETECTE` et résolution : rien n'est caché au contrôleur |

### 6.4 Notice en français (`NOTICE_FR.pdf` / `.md`)

Écrite pour un **non-informaticien** (LNE exig. 19) ; générée par gabarit (données de l'assujetti, période, empreintes), texte figé par version de format. Plan :
1. Identification : assujetti, établissements, période, nature d'archive, logiciel et version(s), référence du certificat ou de l'attestation de conformité, éditeur.
2. **Vérifier l'archive en 4 étapes** : (a) empreinte SHA-512 du fichier avec un outil du système (commandes exactes Windows, Linux, macOS) et comparaison avec le `.sha512` et la valeur publiée dans le JET ; (b) **comparer les empreintes des certificats racines** à celles publiées hors archive (site de l'éditeur, dossier de certification, notice papier remise à l'installation) — une racine lue dans l'archive seule ne prouve rien ; (c) lancer `tilo-verify` (commande exacte, lecture du rapport, codes retour) ; (d) ouvrir les CSV dans un tableur.
3. Contenu de l'archive, fichier par fichier ; lecture des montants (centimes / euros), des dates, des numéros.
4. Où trouver : un ticket par numéro ; un Z ; le grand total perpétuel ; les annulations et retours (colonnes `type_correction`, `ref_hash` ; JET `CONTRE_PASSATION`) ; les duplicatas (JET `DUPLICATA`) ; les ouvertures de tiroir sans vente ; les changements de paramètres ; les mises à jour logicielles.
5. Principes de sécurisation (chaînage, double signature, horodatage, ré-horodatage) en langage courant, avec renvoi à `schemas/specification-chainage-v1.md`.
6. Vérification indépendante sans l'outil de l'éditeur (§ 14.5).
7. Anomalies connues de la période (reprise de `anomalies.csv`).
7 bis. Dictionnaire des événements du JET : description en français de chaque code, de ses détails et de sa gravité (reprise de `schemas/jet-codes-v1.json`, INA § 6.9).
8. Glossaire, contacts.

PDF/A-2u généré par `typst` (prise en charge PDF/A **[à vérifier]**) ; en repli, la notice Markdown seule fait foi et un PDF simple est produit.

---

## 7. Conteneur déterministe

### 7.1 ZIP ou TAR

| Critère | **ZIP** | TAR (ustar / pax) |
|---|---|---|
| Ouverture native par un contrôleur | Explorateur Windows, macOS, toutes distributions | Windows 11 récent seulement **[à vérifier : version minimale]**, outils tiers sinon |
| Accès aléatoire (lire un fichier sans tout lire) | oui (répertoire central) | non |
| Déterminisme | à configurer (dates, attributs, ordre, extra fields) | à configurer (uid/gid, mtime, ordre, en-têtes pax) |
| Taille > 4 Gio | ZIP64 | natif |
| Intégrité interne | CRC-32 (obligatoire dans le format, **non probante**) | aucune |

**Décision : ZIP**, pour l'ouverture par double-clic chez le contrôleur. Le CRC-32 exigé par le format ZIP est une donnée **de structure du conteneur**, jamais un moyen de preuve : la preuve repose sur SHA-512 et les signatures (l'ADR 0001 interdit le CRC **pour l'intégrité**, pas comme champ obligatoire d'un format standard).

### 7.2 Sans compression (méthode STORED)

**Décision : aucune compression** (méthode 0, STORED). Justification :
1. **Reproductibilité indépendante des bibliothèques** : la sortie DEFLATE dépend de l'implémentation, de sa version et de ses réglages (`miniz_oxide`, zlib, zopfli ne produisent pas les mêmes octets). Une mise à jour de dépendance changerait l'empreinte d'une archive régénérée et casserait les tests « régénérer = mêmes octets ». STORED ne dépend que de l'ordre et des métadonnées, entièrement spécifiés ici.
2. **Gain faible** : la signature ML-DSA-87 (4 627 octets, aléatoire donc incompressible ; ≈ 6,2 Ko en base64 qui ne se recompresse que de 25 %) représente environ 70 % du volume (§ 19).
3. **Lisibilité et robustesse** : un fichier STORED reste extractible même avec un ZIP partiellement endommagé (données contiguës, en-têtes locaux) et par les lecteurs les plus anciens.
4. **Pas de risque de « bombe de décompression »** pour le contrôleur.

Contrepartie : archive ≈ 1,6 fois plus grosse qu'en DEFLATE **[à mesurer]**. Coût de stockage marginal (§ 19). Alternative documentée : DEFLATE avec implémentation **figée et vendorisée** (version épinglée, tests de vecteurs) **[décision D-A02]**.

### 7.3 Règles de déterminisme (spécification `FR-TILO-ZIP/1`)

1. Entrées triées par **chemin en octets UTF-8** (ordre lexicographique), **sauf** les trois fichiers `manifeste.json`, `manifeste.sig.json`, `manifeste.tsr`, placés en dernier dans cet ordre. Séparateur `/`, aucun chemin absolu, aucun `..`, aucune entrée de répertoire (les répertoires sont implicites), aucun doublon.
2. Méthode 0 (STORED) ; drapeau bit 11 (noms UTF-8) positionné ; pas de chiffrement ZIP ; pas de descripteur de données (bit 3 à 0 : tailles et CRC dans l'en-tête local).
3. Date et heure DOS fixes : **1980-01-01 00:00:00** pour toutes les entrées ; **aucun champ supplémentaire** (ni horodatage étendu 0x5455, ni NTFS 0x000A, ni UID/GID 0x7875), à l'exception du champ **ZIP64 (0x0001)**, présent sur **toutes** les entrées et dans l'enregistrement de fin (uniformité, aucune décision dépendant de la taille).
4. « Version made by » = 0x033F (Unix, 6.3) ; « version needed » = 45 (ZIP64) ; attributs externes = `0o100644 << 16` pour les fichiers, `0o100755 << 16` pour les binaires de `outils/` ; attributs internes = 0.
5. Commentaire d'archive et commentaires de fichiers vides.
6. Contenu des fichiers lui-même déterministe : JSON en JCS, CSV triés, notice générée sans date de génération variable (la date de génération est une donnée de l'archive, identique d'une régénération à l'autre car elle vient de l'enregistrement de demande), PDF sans identifiant aléatoire ni date de production variable.

**Écrivain interne minimal** (`caisse-archive::zipw`, ≈ 300 lignes, en-têtes locaux + répertoire central + ZIP64, STORED uniquement) plutôt que la crate `zip` 9.10.0 en écriture : les octets du conteneur font partie d'un format qui doit rester **stable 10 ans**, indépendamment des évolutions d'une dépendance (champs ajoutés, « version made by », ordre des extra fields). La crate `zip` (MIT) reste utilisée **en lecture** dans `tilo-verify` et dans les tests de compatibilité, avec d'autres lecteurs **[décision D-A01]**. Lecture robuste dans `tilo-verify` : refus des chemins dangereux, des doublons, des entrées non listées au manifeste, des écarts entre en-tête local et répertoire central, limites de taille.

---

## 8. Manifeste

### 8.1 Contenu (`manifeste.json`, JSON canonique JCS)

```json
{
  "format": "FR-TILO-ARCHIVE", "format_version": 1, "zip_profil": "FR-TILO-ZIP/1",
  "nature": "A", "nom": "archive-123456789-2027-A-000013.zip",
  "assujetti": {"siren": "123456789", "raison_sociale": "…", "etablissements": [{"siret": "…", "etab_id": "…", "adresse": "…"}]},
  "exercice": {"debut": "2027-01-01", "fin": "2027-12-31"},
  "periode_metier": {"debut": "2027-01-01", "fin": "2027-12-31"},
  "demande": {"source_id": "SRV-A", "seq": 90211, "hash": "…", "operateur": "…", "declencheur": "AUTO_CLOTURE_EXERCICE"},
  "couverture": [
    {"source_id": "75001-P01", "seq_debut": 1, "seq_fin": 186540,
     "prev_hash_entree": "<genèse ou hash de sortie de l'archive précédente>", "hash_sortie": "…",
     "nb_enregistrements": 186540, "nb_par_type": {"TICKET": 120113, "JET": 41022, "…": 0},
     "num_doc": {"TICKET": [1, 120113], "CLOTURE": [1, 312]},
     "merkle_racine": "…", "clotures_incluses": [{"seq": 186540, "hash": "…", "periode": "A"}]}
  ],
  "merkle_racine_archive": "…",
  "totaux_controle": {
    "par_source": [{"source_id": "75001-P01", "periode_ttc": 0, "periode_ht": 0,
                    "par_taux": [{"taux_tva_bp": 2000, "base_ht": 0, "tva": 0, "ttc": 0}],
                    "par_moyen": [{"moyen": "ESPECES", "montant": 0}],
                    "perpetuel_debut": {"ttc": 0, "ht": 0, "abs_ttc": 0},
                    "perpetuel_fin": {"ttc": 0, "ht": 0, "abs_ttc": 0}}],
    "assujetti": {"periode_ttc": 0, "perpetuel_fin_ttc": 0}
  },
  "fichiers": [{"chemin": "donnees/enregistrements.jsonl", "taille": 0, "hash_alg": "SHA-512", "empreinte": "…", "lignes": 0}],
  "archive_precedente": {"nom": "…", "zip_sha512": "…", "manifeste_sha512": "…"},
  "politiques": ["POL-FR-2027-1"], "canon_versions": [1],
  "versions_logicielles": ["1.4.2+9f3c1ab"], "version_archiveur": "1.4.2+9f3c1ab",
  "justification_conformite": {"type": "CERTIFICAT", "organisme": "…", "reference": "…"},
  "racines_attendues": {"PQ": ["<SHA-512 SPKI>"], "CL": ["<SHA-512 SPKI>"]},
  "genere_le": "2028-01-02T03:10:00.000Z",
  "retain_until": "2038-12-31",
  "chiffrement": null,
  "ecole": false
}
```

(Montants entiers en centimes ; valeurs à 0 ci-dessus = espaces réservés de l'exemple.)

Règles : JCS ; tous les entiers bornés à 2^53 − 1 (MS § 4.1) ; `fichiers` trié par chemin et couvrant **toutes** les entrées du ZIP sauf les trois `manifeste.*` ; aucune entrée du ZIP absente du manifeste et inversement ; schéma `schemas/manifeste-v1.schema.json`.

### 8.2 Racines de Merkle

Construction de MS § 4.4 (SHA-512, étiquettes `FR-TILO/MERKLE-FEUILLE/1\0`, `FR-TILO/MERKLE-NOEUD/1\0`, `FR-TILO/MERKLE-VIDE/1\0`) :
- **racine de source** = MTH des hashes `[seq_debut..seq_fin]` de la source, dans l'ordre des `seq` ;
- **racine de l'archive** = MTH des racines de source, triées par `source_id` (octets UTF-8).

Ce découpage à deux niveaux **précise** MS § 4.4 (« hashes de tous les enregistrements de la période ») : il permet une preuve d'inclusion courte « ce ticket est dans l'archive 2027 » (chemin dans l'arbre de la source + chemin de la source dans l'arbre de l'archive) et le recoupement direct avec les racines des clôtures. Voir § 22.

### 8.3 Chaînage des archives

- Chaque archive cite l'**archive précédente de sa série** (`archive_precedente`) : SHA-512 du ZIP et du manifeste.
- Pour chaque source, `prev_hash_entree` = `hash_sortie` de l'archive précédente de la série (continuité vérifiée par `tilo-verify dossier`).
- L'enregistrement `ARCHIVE` de l'archive `k` est un maillon de la chaîne `SRV-A`, donc couvert par l'archive `k+1` et par les ancrages quotidiens.

---

## 9. Scellement : empreinte, double signature, horodatage

### 9.1 Deux niveaux, pourquoi

| Niveau | Objet scellé | Où | Utilité |
|---|---|---|---|
| **Interne** | `manifeste.json` (qui contient le SHA-512 de chaque fichier) | dans le ZIP : `manifeste.sig.json`, `manifeste.tsr` | l'archive est **autoportante** : un ZIP copié seul, sans compagnons, reste vérifiable ; un fichier extrait est vérifiable individuellement |
| **Externe** | **le fichier ZIP complet** (SHA-512 de tous ses octets) | fichiers compagnons détachés `.sha512`, `.sig`, `.tsr` (+ `.p7s`) ; enregistrement `ARCHIVE` | répond à l'exigence « hash du fichier d'archive complet, signé » ; vérification de l'objet WORM **avant** ouverture ; détecte toute modification du conteneur lui-même (ajout d'entrée, en-têtes) |

Une signature ne peut pas être **intégrée** dans le fichier qu'elle couvre en entier : le niveau externe est donc nécessairement **détaché**. On ne recourt pas à des astuces (signature dans le commentaire ZIP, exclusion d'une plage d'octets) qui compliquent la vérification par des outils standards.

### 9.2 Signatures (TBS)

Clé `ARCHIVE` (AC Services, deux PKI, HSM ; MS § 5.1, § 5.2), ML-DSA-87 **pur** (contexte vide) et ECDSA P-384 / SHA-384, sur des TBS encadrés comme dans MS § 4.2 / § 4.3 :

```text
TBS_manifeste(alg) = "FR-TILO/MANIFESTE/1\0"                 // étiquette existante (MS § 4.2)
                   ‖ be16(alg_id) ‖ lv16(key_id) ‖ be16(hash_alg = 1)
                   ‖ lv16(SHA-512(manifeste.json))

TBS_archive(alg)   = "FR-TILO/ARCHIVE/1\0"                   // NOUVELLE étiquette (§ 22)
                   ‖ be16(alg_id) ‖ lv16(key_id) ‖ be16(hash_alg = 1)
                   ‖ lv16(nom_fichier) ‖ be64(taille)
                   ‖ lv16(SHA-512(fichier ZIP)) ‖ lv16(SHA-512(manifeste.json))
```

Précision : MS § 10.1 écrit `TBS = "FR-TILO/MANIFESTE/1\0" ‖ lv16(SHA-512(manifeste.json))` ; on y ajoute `alg_id`, `key_id` et `hash_alg` pour la même raison que dans le TBS d'enregistrement (MS § 4.3 : une signature ne peut pas être réattribuée à une autre clé ou un autre algorithme). Voir § 22. Mode école : étiquettes `FR-TILO-ECOLE/…`.

### 9.3 Fichiers compagnons

| Fichier | Contenu | Vérifiable avec |
|---|---|---|
| `<nom>.zip.sha512` | une ligne au format `sha512sum` : `<128 hex>  <nom>.zip` (deux espaces), LF | `sha512sum -c` ; `certutil -hashfile <nom>.zip SHA512` ; `Get-FileHash -Algorithm SHA512` ; `shasum -a 512` |
| `<nom>.zip.sig` | **sceau** `FR-TILO-SCEAU/1` en JSON canonique : `{format, fichier, taille, hash_alg: "SHA-512", empreinte, manifeste_sha512, politique_id, signatures: [{alg_id: 257, alg: "ML-DSA-87", key_id, certificat_ref, valeur}, {alg_id: 513, alg: "ECDSA-P384-SHA384", …}], horodatages: ["<nom>.zip.tsr"], enregistrement_archive: {source_id: "SRV-A", seq, hash}}` | `tilo-verify sceau` ; spécification publique (schéma `sceau-v1`) |
| `<nom>.zip.tsr` | jeton RFC 3161 (DER) d'une TSA qualifiée eIDAS, `messageImprint` = SHA-512 du ZIP ; seconde TSA : `<nom>.zip.tsa2.tsr` si D-07 retient deux TSA | `tilo-verify` ; `openssl ts -verify` |
| `<nom>.zip.pq.p7s`, `<nom>.zip.cl.p7s` (option, **[décision D-A06]**) | CMS `SignedData` détaché (RFC 5652), un par PKI, attribut signé `message-digest` SHA-512 du ZIP | **OpenSSL ≥ 3.5** (ML-DSA pris en charge) : `openssl cms -verify -binary -inform DER -in <nom>.zip.cl.p7s -content <nom>.zip -CAfile racine-cl.pem` ; ML-DSA dans CMS selon le RFC LAMPS **[à vérifier : numéro de RFC et prise en charge OpenSSL]** |
| `<nom>.zip.ers.<n>` | Evidence Record RFC 4998 (DER), cumulatif (§ 10) | `tilo-verify` |

Le CMS signe ses **attributs signés** (qui contiennent l'empreinte SHA-512) avec ML-DSA **pur** : ce n'est pas HashML-DSA (interdit par l'ADR 0001). Intérêt : un contrôleur ou un expert peut vérifier le sceau **avec un outil généraliste sans lien avec l'éditeur**.

### 9.4 Horodatage RFC 3161

- Deux jetons par archive : sur le SHA-512 du manifeste (interne, `manifeste.tsr`) et sur le SHA-512 du ZIP (externe, `.zip.tsr`). Le second fixe la **date certaine** de l'archive complète (BOI § 220).
- TSA qualifiée eIDAS de la liste de confiance (MS § 10.2 ; acceptation de SHA-512 **[à vérifier]** — la crate `tsp-ltv` 0.7.3 gère SHA-512 côté client, vérifié dans son code source) ; deux TSA indépendantes si D-07.
- Le jeton est **vérifié immédiatement** (signature de la TSA, `messageImprint`, nonce, chaîne de certificats, révocation) et les éléments de validation long terme (certificats, LCR, OCSP) sont joints dans `pki/tsa/` de l'archive suivante et dans l'ERS.
- La signature de la TSA est classique : elle **complète** les signatures ML-DSA-87, elle ne les remplace pas (ADR 0001).
- TSA indisponible : le jeton interne (`manifeste.tsr`) faisant partie du ZIP, l'archive **attend** (reprises, alerte au-delà de 24 h, alerte critique au-delà de 72 h) et bascule sur la **seconde TSA** si D-07 la retient **[décision D-A07]**. Aucune archive n'est enregistrée ni déposée sans jeton. Pendant l'attente, les données restent protégées par les contre-signatures de lots et les ancrages déjà émis (MS § 7.4, § 4.4).

### 9.5 Enregistrement `ARCHIVE` (chaîne `SRV-A`)

Canon : `{nom, nature, exercice, periode_metier, couverture (résumé : par source seq_debut, seq_fin, hash_sortie), zip_sha512, zip_taille, manifeste_sha512, merkle_racine_archive, signatures_sceau (alg_id, key_id, SHA-512 de la valeur), jetons_tsa (SHA-512 des DER), retain_until, destinations prévues, chiffrement, version_archiveur, archive_precedente}`. Il est lui-même doublement signé par la clé `SRV-A` (scellement de service), comme tout enregistrement. Il **prouve dans la chaîne fiscale** qu'à cette date la base a produit exactement cette archive.

### 9.6 Et le `.sha256` ?

Non produit par défaut : SHA-256 est interdit par l'ADR 0001 hors usages internes LMS, et tous les outils standards calculent SHA-512. Si un contrôleur ou une future norme de l'administration exige une empreinte SHA-256, elle serait produite **dans un export** (`restitution/` ou sceau d'export), marquée « informative, non probante », **toujours à côté** du SHA-512, après amendement de l'ADR **[décision D-A05]**.

---

## 10. Vérifiabilité dans le temps : ré-horodatage RFC 4998

- **Evidence Record initial** (`.zip.ers.1`) créé dès le dépôt : `ArchiveTimeStamp` sur un arbre de hash SHA-512 dont une feuille est le SHA-512 du ZIP. Pour économiser les jetons, **un arbre par campagne** couvre toutes les archives de l'assujetti (ou de l'instance SaaS, feuilles = empreintes seules, sans donnée) ; chaque archive reçoit son chemin réduit.
- **Renouvellement des horodatages** (RFC 4998 § 5.2) : au moins **tous les 2 ans**, et en tout cas avant l'expiration du certificat de la TSA ou un affaiblissement de son algorithme de signature. Nouveau jeton sur le hash de l'`ArchiveTimeStamp` précédent ; ERS cumulatif déposé comme **nouvel objet WORM** `.zip.ers.<n+1>` (l'ancien n'est jamais modifié) ; JET `REHORODATAGE {archives, racine, tsa, n}` ; `fiscal.archive_depot` événement `REHORODATEE`.
- **Renouvellement de l'arbre de hash** (RFC 4998 § 5.3) si SHA-512 venait à être affaibli : relecture de chaque archive depuis le WORM, nouveau hash (algorithme alors retenu par un nouvel ADR), nouvel arbre. Procédure longue : budgétée dans la feuille de route crypto (MS § 4.5 règle 5).
- **Horodatage post-quantique** : dès qu'un prestataire qualifié propose des jetons signés en ML-DSA, ils sont **ajoutés** (nouvelle chaîne d'ATS), sans retirer les jetons classiques (ADR 0001).
- **Sur-signature** des archives (option) : si ECDSA P-384 est déclassé (politique de lecture `POL-FR-2031-x`), la preuve repose sur ML-DSA-87 + ERS ; aucune réécriture.
- Implémentation : aucune crate Rust RFC 4998 identifiée **[à vérifier]** ; implémentation interne (`der` 0.8.3, `cms` 0.2.3, `x509-tsp` 0.1.0), testée contre une implémentation tierce en CI si disponible **[à vérifier]**.
- Calendrier piloté par le serveur (tâche `rehorodatage`) ; alerte 90 jours avant l'échéance d'un certificat de TSA.

---
## 11. Processus de génération et enregistrement au JET

### 11.1 Machine à états

```text
 PLANIFIEE ──► PRECONDITIONS_OK ──► GENEREE ──► VERIFIEE_LOCALEMENT ──► SCELLEE ──► ENREGISTREE
     │               │                  │                │                  │            │
     └──── ECHEC (JET ARCHIVE_ECHEC {etape}, reprise automatique ou intervention) ◄─────┘
                                                                                         ▼
                                                  DEPOSEE(f1), DEPOSEE(f2) ──► VERIFIEE(f1), VERIFIEE(f2)
                                                                                         ▼
                                                               ELIGIBLE_PURGE (archive A seulement, § 15)
```

L'**état courant** est dans une table technique mutable (`technique.archive_tache`, hors périmètre de preuve) ; chaque **transition significative** est un ajout dans la chaîne fiscale (JET ou `fiscal.archive_depot`). La table technique peut être perdue sans perte de preuve : elle se reconstruit depuis le JET.

### 11.2 Étapes

1. **Demande** : enregistrement JET `ARCHIVE_DEMANDEE {nature, periode, couverture calculée, declencheur, operateur}` (nouveau code, § 22). Sa date fixe la date de génération utilisée dans le manifeste (déterminisme).
2. **Préconditions** (bloquantes) : clôtures requises scellées ; complétude des sources (§ 4.2) ; aucune source en quarantaine non résolue sur l'intervalle (sinon archive refusée et alerte : un fork doit d'abord être tranché, MS § 7.3) ; HSM, TSA et espace disque disponibles.
3. **Génération en flux** dans un répertoire de travail du serveur (volume chiffré, quota) : lecture des enregistrements **canoniques** par source et par `seq` (jamais des projections), écriture du JSONL et des CSV, SHA-512 en continu ; fichiers de `pki/`, `politiques/`, `preuves/`, `schemas/`, notice, outils ; `fsync`.
4. **Vérification avant scellement** : moteur de `tilo-verify` (lié en bibliothèque, implémentation crypto RustCrypto indépendante de la production) sur les fichiers produits : chaînage, signatures, invariants, recalcul des clôtures et des perpétuels, recoupement CSV ↔ JSONL, totaux de contrôle = clôtures. Échec = `ARCHIVE_ECHEC {etape: "VERIFICATION"}` + `ANOMALIE_INTEGRITE`, **jamais de correction automatique**.
5. **Manifeste** (JCS), signature ML-DSA-87 + P-384 par le HSM (`TBS_manifeste`), jeton RFC 3161 → assemblage du ZIP (§ 7.3) → SHA-512 du ZIP → signatures `TBS_archive` → jeton RFC 3161 sur le ZIP → compagnons (`.sha512`, `.sig`, `.tsr`, `.p7s`).
6. **Enregistrement** (une transaction de la source `SRV-A`, ouverte par `FiscalStore::begin_exclusive` sous `fiscal.verrouiller_tete('SRV-A')`, INA § 5.5 et § 10.2 ; dépend de D-INA-01, option par défaut proposée : oui) : enregistrement `ARCHIVE` (`SRV-A`) + projection `fiscal.archive` (+ `fiscal.archive_couverture`, § 22) + JET `ARCHIVE {nom, zip_sha512, manifeste_sha512}`, **miroir** de l'enregistrement (INA § 6.3). L'archive est désormais **tracée** même si le dépôt échoue ensuite (LEG-ARCH-05).
7. **Dépôts** (§ 12) sur chaque destination, indépendamment ; chaque succès : JET `ARCHIVE_DEPOSEE {fournisseur, uri, version_id, retain_until}` + `archive_depot(DEPOSEE)`.
8. **Vérification post-dépôt** (§ 13) : JET `ARCHIVE_VERIFIEE {fournisseur, rapport_sha512}` + `archive_depot(VERIFIEE)`.
9. **ERS initial** (§ 10) et nettoyage du répertoire de travail (le fichier local est conservé jusqu'à `VERIFIEE` sur toutes les destinations).

**Échec du JET** (INA § 7.2, TECH-JET-02) : si un JET de cette procédure (`ARCHIVE_DEMANDEE`, `ARCHIVE`, `ARCHIVE_DEPOSEE`…) ne peut pas être scellé, l'étape correspondante n'a pas lieu (génération, enregistrement, export et purge bloqués) ; l'encaissement n'est pas bloqué (§ 12.4).

Une archive générée n'est **jamais régénérée sous le même nom** : en cas d'échec après l'étape 6, on reprend les dépôts (un objet déjà au seau n'est accepté que s'il est identique, en `COMPLIANCE` et retenu assez longtemps ; jamais écrasé) ; les fichiers ne prennent leur nom définitif qu'après l'étape 6, et seule une archive inscrite se dépose ; une archive invalide est **remplacée** par une nouvelle (nouveau `num_doc`) qui cite l'ancienne et le motif (JET `ARCHIVE_ECHEC`), l'ancienne restant tracée.

### 11.3 Codes JET utilisés

Le catalogue **normatif** est celui d'INA § 6.4.11 (`code_v = 1`) ; le tableau ci-dessous en est un extrait, et le catalogue fait foi en cas de divergence.

| Code | Existant dans MS § 3.4.6 ? | Détails canoniques |
|---|---|---|
| `ARCHIVE_DEMANDEE` | **nouveau** (catalogue INA) | nature, période, couverture, déclencheur, opérateur |
| `ARCHIVE` | oui ; **miroir** de l'enregistrement `ARCHIVE` (INA § 6.3, J-02) | nom, nature, zip_sha512, manifeste_sha512 ; l'enregistrement reflété est cité dans `refs` (`MIROIR_DE`) |
| `ARCHIVE_DEPOSEE` | oui | destination, type (S3 / SUPPORT), uri ou identifiant de support, version_id, retain_until effectif, mode de verrou |
| `ARCHIVE_VERIFIEE` | oui | destination, nature de vérification (POST_DEPOT / PERIODIQUE / AVANT_PURGE), résultat, SHA-512 du rapport |
| `ARCHIVE_ECHEC` | oui | étape (PRECONDITION, GENERATION, VERIFICATION, SCELLEMENT, TSA, DEPOT, VERIF_DEPOT, CONTROLE_PERIODIQUE), destination, erreur, tentative n |
| `ARCHIVE_RETENTION` | **nouveau** | prolongation de `retain_until` ou pose / levée de *legal hold* : archive, destination, ancienne et nouvelle valeur, motif, deux validateurs |
| `ARCHIVE_MIGREE` | **nouveau** | archive d'origine, nouvelle archive, format source et cible, résultat de l'équivalence (§ 16.3) |
| `REHORODATAGE` | oui | archives couvertes, racine, TSA, rang n |
| `EXPORT` | oui ; **miroir** de l'enregistrement `EXPORT` (INA § 6.3, J-01) | demandeur, finalité, format et version, période, SHA-512 |
| `PURGE_DEMANDEE` | **cité dans MS § 10.4 mais absent de la liste § 3.4.6** ; ajouté au catalogue INA (J-03) | exercice, archives, validateurs |
| `PURGE` | oui | archives, partitions, nombre de lignes, racine de Merkle recalculée |
| `CLE_RESTITUTION_REMISE` | **nouveau** (seulement si chiffrement, § 17) | archive, destinataire, motif, validateurs |
| `ANCRAGE_ECHEC` | **nouveau** (catalogue INA § 6.4.11) | jour, TSA, erreur, tentative : échec de l'ancrage quotidien RFC 3161 (date certaine des enregistrements et des clôtures, CL § 9) |
| `VERIFICATION_INTEGRITE`, `ANOMALIE_INTEGRITE` | catalogue INA § 6.4.9 | contrôle avant scellement (§ 11.2 étape 4, `portee = AVANT_ARCHIVE`) ; anomalie avec `invariant_id` |

---

## 12. Dépôt externe

### 12.1 Destinations (trait `ArchiveSink`, § 20)

| Destination | Pour qui | Garantie |
|---|---|---|
| **S3 Object Lock COMPLIANCE**, fournisseur 1 : Scaleway Object Storage `fr-par` | défaut (SaaS et sur site connecté) | WORM au sens du fournisseur : ni l'assujetti, ni l'éditeur, ni le compte racine ne peuvent supprimer ou raccourcir avant `retain_until` **[à vérifier : prise en charge du mode COMPLIANCE et conditions contractuelles]** |
| **S3 Object Lock COMPLIANCE**, fournisseur 2 : OVHcloud Object Storage (région française) | défaut | idem **[à vérifier]** |
| **Support physique** (`SupportAmovible`) | petits commerçants sans cloud **[décision D-08]** | voir § 12.5 |
| Serveur distant de l'éditeur (« coffre ») en S3 compatible | option SaaS / contrat | selon l'hébergement ; Object Lock requis |

**Indépendance du poste** : le dépôt part du **serveur** (source `SRV-A`), jamais d'un poste ; si le serveur est installé sur le même PC que l'unique poste (très petit commerce), le disque local ne compte **pas** comme destination externe.

### 12.2 Configuration S3

- Compartiment **créé avec Object Lock** (impossible à activer a posteriori chez certains fournisseurs **[à vérifier]**), **versionnement** actif, **rétention par défaut COMPLIANCE** au niveau du compartiment (filet de sécurité), **plus** `retain_until` explicite sur chaque objet.
- Clés d'accès séparées : **écriture** (`PutObject`, `PutObjectRetention` pour prolonger, `PutObjectLegalHold`, `GetObjectRetention`, `HeadObject` ; **pas** de `DeleteObject` / `DeleteObjectVersion`) ; **lecture** distincte (vérification, restitution). Clés stockées chiffrées (AES-256-GCM-SIV, MS § 5) sur le serveur.
- Aucune règle de cycle de vie qui expire ou transfère les objets avant `retain_until`.
- Clé d'objet : `<siren>/<exercice>/<nom>.zip` et compagnons au même préfixe ; ERS `…/<nom>.zip.ers.<n>`.
- Écriture **conditionnelle** `If-None-Match: *` pour ne jamais créer une seconde version d'un même nom **[à vérifier : prise en charge par les deux fournisseurs]** ; à défaut `HEAD` préalable et comparaison d'empreinte.
- **Somme de contrôle de transport** : le SDK `aws-sdk-s3` 1.166.0 expose `checksum_sha512` (vérifié sur docs.rs) : on envoie `x-amz-checksum-sha512` quand le fournisseur l'accepte **[à vérifier chez Scaleway / OVH]**. Sinon le protocole S3 exige pour les écritures sous Object Lock un `Content-MD5` ou une somme `x-amz-checksum-*` (CRC64NVME, SHA-256…) **[à vérifier : règle exacte du fournisseur]** : ce champ est une **exigence de protocole de transport**, jamais un élément de preuve ; la preuve est le SHA-512 relu et comparé (§ 13). Signalé pour transparence vis-à-vis de l'ADR 0001.
- Gros fichiers : téléversement multipartie (parties de 64 Mio), en-têtes de verrou portés par `CreateMultipartUpload` ; reprise des parties manquantes après coupure.
- Transport : HTTPS TLS 1.3 ; le client HTTP du SDK doit utiliser `rustls` avec les groupes `SECP384R1MLKEM1024` / `MLKEM1024` (MS § 7.1) ; si le point de terminaison du fournisseur ne les propose pas, repli sur un groupe classique **[à vérifier ; écart à documenter : l'archive étant publique pour son destinataire et scellée, la confidentialité en transit est secondaire, l'intégrité ne dépend pas de TLS]**.

### 12.3 Rétention

- `retain_until` = **fin de l'exercice + 10 ans + 1 an de marge** (MS § 10.3 ; TECH-CONS-01), identique pour l'archive d'exercice, les mensuelles, complémentaires et leurs compagnons et ERS de l'exercice. Exemple : exercice 2027 → 31/12/2038. L. 102 B fait courir le délai « à compter de la date de la dernière opération » : la fin d'exercice est la borne prudente.
- **Prolongeable, jamais réductible** (propriété du mode COMPLIANCE) : prolongation en cas de contentieux, de délai de reprise allongé ou d'évolution légale (JET `ARCHIVE_RETENTION`, double validation D-10). ***Legal hold*** posé à la demande (contrôle en cours).
- Paramètre de rétention modifiable **à la hausse seulement** (TECH-CONS-01) ; changement = JET `PARAM_FISCAL_MODIFIE`.
- Fin de rétention : aucune suppression automatique par le logiciel ; l'expiration du verrou rend la suppression **possible**, décidée et tracée par l'assujetti.

### 12.4 File d'attente, reprises, alertes

- File persistante `technique.archive_tache` (PostgreSQL, `SELECT … FOR UPDATE SKIP LOCKED`) : une tâche par (archive, destination, action ∈ DEPOT, VERIF, ERS, CONTROLE). Aucune file en mémoire seule.
- Reprises avec attente exponentielle plafonnée (1 min → 6 h), sans limite de durée tant que l'archive n'est pas `VERIFIEE` sur la destination. Chaque échec : JET `ARCHIVE_ECHEC {etape, destination, tentative}` (agrégé : un événement par tranche d'échecs consécutifs pour ne pas noyer le JET).
- **Alertes** (back-office, courriel, supervision) : échec > 24 h → avertissement ; archive d'exercice non `VERIFIEE` sur **les deux** destinations 7 jours après la clôture d'exercice → alerte critique ; aucune archive mensuelle depuis 45 jours → alerte ; destination physique : rappel tant que le support n'a pas été déclaré « rangé hors site ».
- L'échec de dépôt **ne bloque pas l'encaissement** (aucune base légale à bloquer la vente) ; il bloque toute **purge** (§ 15).
- Fournisseur défaillant durablement : ajout d'une nouvelle destination (ADR, JET), redépôt des archives en cours de rétention depuis l'autre fournisseur ou la copie locale, vérifiée.

### 12.5 Alternative sans cloud : supports physiques

Pour une installation sans accès à un stockage objet (D-08) :

| Option | Garantie WORM | Remarques |
|---|---|---|
| **Disque optique non réinscriptible** (BD-R, idéalement de type « archivage longue durée ») | physique (non réinscriptible) | lecteurs de moins en moins courants ; capacité 25-100 Go par disque suffisante pour les profils A et B **[à vérifier : durée de vie annoncée et normes de test]** |
| **Disque externe USB** dédié, deux exemplaires en rotation, un hors site | aucune (la preuve reste cryptographique : toute modification est détectée) | simple ; protège contre la perte, pas contre un administrateur malveillant qui détruirait les deux copies |
| **NAS avec instantanés immuables / WORM** chez un tiers ou hors site | logicielle (selon le produit) | produit matériel, pas une dépendance logicielle du projet ; à qualifier **[à vérifier]** |

Règles : **deux supports distincts**, dont un **hors des locaux** ; écriture par l'`ArchiveSink` `SupportAmovible` (copie de l'archive et des compagnons, `fsync`, démontage, **relecture complète** et vérification SHA-512 + `tilo-verify`) ; enregistrement de l'identifiant du support (numéro de série du volume, étiquette, emplacement déclaré par l'opérateur) dans `ARCHIVE_DEPOSEE` ; contrôle périodique annuel par relecture (§ 13.2) ; un WORM sur site seul ne protège pas contre root (MS § 10.3), d'où l'exigence d'une copie hors site.

---

## 13. Vérification post-dépôt et contrôles périodiques

### 13.1 Après chaque dépôt

Avec la **clé de lecture** (distincte de la clé d'écriture), pour chaque destination :
1. `HeadObject` / `GetObjectRetention` / `GetObjectLegalHold` : présence, `version_id`, taille, mode = `COMPLIANCE`, `retain_until` ≥ valeur attendue.
2. **Relecture intégrale** en flux et **SHA-512** comparé à l'enregistrement `ARCHIVE` ; idem pour chaque compagnon.
3. `tilo-verify archive` complet sur la copie relue (et non sur le fichier local) : rapport JSON dont le SHA-512 est inscrit au JET.
4. JET `ARCHIVE_VERIFIEE {destination, POST_DEPOT, OK}` + `archive_depot(VERIFIEE)` ; en cas d'écart : `ARCHIVE_ECHEC {etape: "VERIF_DEPOT"}`, alerte critique, nouveau dépôt **sous un nouveau nom** si l'objet déposé est corrompu (l'objet corrompu, verrouillé, reste en place et tracé).

### 13.2 Contrôles périodiques

| Contrôle | Fréquence | Action |
|---|---|---|
| `HEAD` + rétention de **toutes** les archives et compagnons sur chaque destination | mensuel | JET agrégé `ARCHIVE_VERIFIEE {PERIODIQUE}` |
| Relecture intégrale + `tilo-verify` d'un **échantillon** (toutes les archives d'exercice + 10 % des mensuelles, tirage aléatoire) | annuel | idem |
| **Objet témoin** : tentative de suppression d'un objet témoin verrouillé, avec une clé d'administration de test → doit être refusée | trimestriel | preuve que le verrou est effectif ; `ARCHIVE_ECHEC` critique sinon |
| Supports physiques : relecture complète déclarée par l'opérateur avec l'outil | annuel | rappel ; JET |
| Échéances de TSA et ERS | quotidien (calcul) | tâche `rehorodatage` (§ 10) |

---

## 14. Outil `tilo-verify` et documentation du contrôleur

### 14.1 Principes (complète MS § 10.6)

- **Autonome** : aucun réseau, aucune base, aucun secret ; binaires statiques (Windows x86_64, Linux x86_64 et aarch64 musl), **builds reproductibles**, SHA-512 publié par version, signé (clé `MISE_A_JOUR` ML-DSA-87 + signature de plateforme). Code source sous licence permissive (D-13 : Apache-2.0 OR MIT).
- **Implémentation cryptographique indépendante** de la production (RustCrypto `ml-dsa`, `p384`, `sha2` ; production : `aws-lc-rs`).
- **Moteur unique** de totaux compilé dans l'outil (MS § 8.4) : les Z et perpétuels sont recalculés, pas seulement relus.
- **Ancres de confiance externes** : l'outil compare les racines de l'archive à des empreintes fournies **hors archive** (option `--racines <fichier>`, ou empreintes intégrées au binaire signé) ; sans ancre externe, le rapport le signale en avertissement (« cohérence interne vérifiée, origine non établie »).
- Rétro-compatibilité : chaque version vérifie **toutes** les versions de format antérieures (corpus, § 16.1).

### 14.2 Commandes

| Commande | Rôle |
|---|---|
| `tilo-verify archive <zip> [--sceau <zip.sig>] [--racines <f>] [--politique-lecture <f>]` | vérification complète d'une archive (structure, manifeste, sceaux, TSA, ERS, chaînes, signatures, invariants INV-*, INV-CLO-* et INV-INALT-*, clôtures, perpétuels, Merkle, CSV ↔ JSONL) |
| `tilo-verify jet <archive\|base>` | vérification du JET : contiguïté, signatures, catalogue (`code_v`, schéma des `details`, gravités, chaînes autorisées), miroirs présents (INV-INALT-04), signatures orphelines (INV-INALT-13), chronologie (INV-INALT-09) ; contrôles INV-INALT-01 à 16 (INA § 9.2) ; export `JET-CONTROLE/1` (INA § 6.9) |
| `tilo-verify sceau <fichier>` | vérifie seulement `.sha512` / `.sig` / `.tsr` / `.ers.n` d'un fichier (rapide, avant ouverture) |
| `tilo-verify dossier <répertoire>` | vérifie une **série** d'archives : continuité par source (`hash_sortie` = `prev_hash_entree`), numérotation des archives sans trou, absence de recouvrement, chaînage `archive_precedente`, cohérence mensuelles ↔ exercice |
| `tilo-verify ticket --qr <texte> --archive <zip>` | retrouve un ticket (QR imprimé, MS § 8.5) et prouve son inclusion (chemin de Merkle) |
| `tilo-verify inclusion <source> <seq> --archive <zip>` | preuve d'inclusion exportable |
| `tilo-verify base --sqlite <fichier>` / `--pg-export <rép.>` | vérification d'un poste ou d'un export de base (MS § 10.6) |
| `tilo-verify extraire <zip> --vers <rép.>` | extraction sûre (chemins contrôlés) pour lecture au tableur |
| `tilo-verify notice` | affiche le manuel en français |

### 14.3 Sorties

- **Rapport texte en français** (par défaut) : résumé (« ARCHIVE CONFORME » / « ANOMALIES DÉTECTÉES »), puis section par contrôle, puis liste précise des anomalies (fichier, ligne, `source_id`, `seq`, numéro de ticket, nature de l'écart, valeur attendue / trouvée).
- **Rapport JSON** (`--format json`, schéma publié) pour automatisation ; **PDF** en option (`--rapport-pdf`).
- Le rapport porte la version de l'outil, son SHA-512, la politique de lecture appliquée, la date, et son propre SHA-512 (pour inscription au JET lors des vérifications internes).

### 14.4 Codes retour

| Code | Signification |
|---|---|
| 0 | Conforme : aucun écart, toutes les signatures exigées valides sous la politique déclarée et sous la politique de lecture |
| 1 | **Anomalie d'intégrité** : hash, signature, chaînage, Merkle, manifeste, sceau ou totaux incohérents (falsification ou corruption) |
| 2 | **Incomplet / discontinu** : fichier ou entrée manquant, trou ou recouvrement entre archives, source absente (export : source citée par l'ancre, un accusé, un `EXPORT` ou une `ARCHIVE`, sauf périmètre déclaré partiel, `--perimetre-partiel`), type d'enregistrement inconnu |
| 3 | Conforme **avec avertissements** : par exemple ancre de confiance externe non fournie, algorithme déclassé par la politique de lecture mais preuve maintenue par ML-DSA-87 et ERS, réponse OCSP absente, source dont les clôtures s'arrêtent avant la fin de l'exercice (§ 4.2 : la date d'arrêt des données est donnée), source couverte par l'archive précédente et absente de celle-ci, exercice sauté dans une série, jeton RFC 3161 dont le certificat n'a pas l'usage `id-kp-timeStamping` ou ne valait pas à sa date (§ 9.4), contenu non contrôlé (`FACTURE`, D-FAC-01) |
| 4 | Format ou version non pris en charge (archive plus récente que l'outil) |
| 64 | Erreur d'utilisation (arguments) |
| 70 | Erreur interne de l'outil |

En cas de cumul, le code le plus grave l'emporte (1 > 2 > 4 > 3 > 0).

### 14.5 Vérification indépendante sans l'outil de l'éditeur

Documentée dans la notice et dans `schemas/specification-chainage-v1.md` :
1. SHA-512 du ZIP avec un outil du système ; comparaison avec `.sha512`.
2. Signatures du ZIP avec **OpenSSL ≥ 3.5** sur les `.p7s` (si D-A06) ; jeton avec `openssl ts -verify`.
3. Ouverture du ZIP avec n'importe quel outil ; SHA-512 de chaque fichier comparé au manifeste.
4. Validation des CSV par le validateur Frictionless de référence et des JSONL par un validateur JSON Schema quelconque.
5. Recalcul du chaînage : spécification complète (cadre TLV, étiquettes, TBS, genèse, Merkle) avec **vecteurs de test** permettant à un expert de réimplémenter le contrôle dans le langage de son choix.

### 14.6 Pérennité de l'outil

- Binaire de `tilo-verify` **embarqué dans chaque archive** (≈ 10-20 Mo **[à mesurer]**).
- Archive d'exercice : **code source complet** de `tilo-verify` avec dépendances vendorisées (`cargo vendor`) et `rust-toolchain.toml`, pour pouvoir le recompiler dans 10 ans (≈ 30-80 Mo **[à mesurer]**) **[décision D-A09]** ; archives mensuelles : référence (URL + SHA-512).
- Corpus de compatibilité dans le dépôt (§ 16.1).

---

## 15. Purge partielle après archive vérifiée

Reprend MS § 10.4 (conditions cumulatives) en les précisant :

1. Clôture d'exercice de l'assujetti scellée.
2. **Archive d'exercice** (nature `A`) couvrant tout l'exercice, `ARCHIVE_VERIFIEE {POST_DEPOT}` sur **les deux** destinations (ou les deux supports physiques), ERS initial présent.
3. **Seconde vérification** juste avant la purge (`ARCHIVE_VERIFIEE {AVANT_PURGE}`) : relecture de l'archive depuis une destination, comparaison **base en ligne ↔ archive** : même nombre d'enregistrements par source, mêmes hashes de tête, racine de Merkle recalculée depuis les partitions à purger = `merkle_racine` de la source dans le manifeste.
4. Délai de sécurité ≥ 30 jours après la vérification post-dépôt.
5. Double validation par deux personnes habilitées distinctes (D-10), JET `PURGE_DEMANDEE`.
6. **Couverture** : seules les partitions mensuelles dont **tous** les enregistrements sont dans la couverture de l'archive d'exercice sont détachables ; un enregistrement tardif hors couverture bloque la partition (il sera purgé avec l'exercice suivant).

Jamais purgés (LEG-ARCH-07, LEG-CLOT-04, BOI § 170, § 260) : classe `TRACE` (JET, clôtures, lots, ancrages, archives, exports, politiques), `cloture`, `cloture_ventilation`, `cloture_inclusion`, `cloture_plage`, `cloture_source_manquante` et `referentiel.exercice_version` (grands totaux et perpétuels en ligne, CL § 11), `chaine_index`, `source`, `certificat`, `revocation`, `politique`, `archive`, `archive_horodatage`, `archive_couverture`, `archive_depot`, `ancrage`, `jet`, `quarantaine`, et les registres monotones `tete_chaine` / `tete_compteur` (INA § 2.2, § 2.5 ; report I-INA-31).

**Miroirs JET** (I-INA-30) : la purge des enregistrements de classe `TRANSACTION` (sessions, mouvements d'espèces, tickets d'annulation et de retour, factures d'avoir, impressions dont duplicatas et échecs) **laisse en ligne leurs miroirs JET** (`SESSION_OUVERTE`, `SESSION_FERMEE`, `MOUVEMENT_ESPECES`, `CONTRE_PASSATION`, `DUPLICATA`, `ECHEC_IMPRESSION` ; classe `TRACE`, INA § 6.3) : un ticket d'annulation purgé reste référencé (source, seq, hash) et résumé dans le JET en ligne, et son canon complet reste dans l'archive. Après purge, la consultation d'un ticket purgé renvoie vers l'archive (nom, chemin de Merkle) ; le back-office propose le téléchargement et la vérification depuis le WORM.

Postes : segments SQLite par exercice supprimés selon MS § 3.7 (acquittement serveur + clôture d'exercice contre-signée + délai local), indépendamment de la purge serveur.

---

## 16. Lecture à long terme et migration de format

### 16.1 Compatibilité

- Format **versionné** : `FR-TILO-ARCHIVE/1`, `FR-TILO-ZIP/1`, `FR-TILO-SCEAU/1`, `canon_v`, schémas. Toute modification incompatible crée une version **2**, la version 1 restant vérifiable indéfiniment.
- **Corpus de compatibilité** : une archive de référence par version de format et par version majeure du logiciel, conservée dans le dépôt et vérifiée en CI par **toutes** les versions ultérieures de `tilo-verify` (LEG-ARCH-04, MS § 13.6).
- Ce qui rend la lecture indépendante du logiciel : formats texte normalisés, spécification en français, binaires statiques embarqués, source vendorisée, clés publiques et éléments de révocation embarqués.

### 16.2 Changement de version ou d'outil

- Une mise à jour du logiciel **ne modifie jamais** une archive existante ; la version de l'archiveur est dans le manifeste ; le JET `VERSION_LOGICIEL` / `MISE_A_JOUR` figure dans l'archive qui couvre la période.
- Changement de logiciel de caisse (remplacement complet) : archive à la demande de clôture des anciens compteurs (LEG-CLOT-03), restitution de la série complète à l'assujetti avec `tilo-verify` ; le nouvel éditeur n'a pas besoin de notre logiciel pour lire les archives.

### 16.3 Migration de format sans perte de preuve

Si un format devient illisible ou si l'administration impose une norme de restitution :
1. On **n'écrit jamais** dans l'archive d'origine ; elle reste en WORM jusqu'à son `retain_until`.
2. On produit une **nouvelle archive** (nature `D`, format cible), **depuis l'archive d'origine** (la base peut être purgée) ; les **octets canoniques signés sont recopiés à l'identique** (la preuve d'origine reste vérifiable : mêmes hashes, mêmes signatures) ; seules les vues (CSV, format de restitution) changent.
3. `tilo-verify` prouve l'**équivalence** : mêmes enregistrements, mêmes hashes, même racine de Merkle par source.
4. La nouvelle archive cite l'ancienne (SHA-512) ; JET `ARCHIVE_MIGREE` ; enregistrement `EXPORT` si c'est une restitution.
5. Changement d'algorithme de hash (affaiblissement de SHA-512) : traité par le renouvellement d'arbre RFC 4998 (§ 10), pas par une migration de format.

---

## 17. Chiffrement (option) et clé de restitution

### 17.1 Position par défaut : pas de chiffrement de l'archive fiscale

BOI § 230 / LEG-ARCH-03 : le chiffrement est admis **si l'administration peut lire sans contrainte**. Le chiffrement ajoute un risque majeur : **une clé perdue = une archive illisible = défaut de conservation**. Les données sont minimisées (§ 18), le stockage est privé chez des hébergeurs français (chiffrement côté fournisseur au repos), et le transport est en TLS 1.3 : **pas de chiffrement applicatif par défaut**.

### 17.2 Option « archive chiffrée » **[décision D-A10]**

Pour les assujettis qui l'exigent (données sensibles, stockage chez un tiers) :
- **Ordre** : l'archive est **d'abord** construite et scellée **en clair** (manifeste, ZIP, sceau ; la preuve porte sur le clair), **puis** chiffrée dans une enveloppe `FR-TILO-CHIFFRE/1` (`<nom>.zip.chiffre`) elle-même scellée (`.sha512` / `.sig` sur le chiffré, pour vérifier le dépôt sans déchiffrer).
- **Algorithmes (ADR 0001)** : AES-256-GCM par segments de 1 Mio (nonce = préfixe aléatoire 32 bits ‖ compteur 63 bits ‖ drapeau « dernier segment » 1 bit ; en-tête authentifié en données associées) avec une **clé de données (DEK) aléatoire propre à chaque archive** ; DEK encapsulée par **ML-KEM-1024 + ECDH P-384** (hybride ANSSI), dérivation HKDF-SHA-512, enveloppe AES-256-GCM, pour **chacun** des destinataires : clé de restitution de l'assujetti, clé de séquestre de l'éditeur (HSM, quorum M-de-N). Format documenté dans l'archive de spécification ; **pas** d'`age` (X25519 / ChaCha20-Poly1305, hors CNSA 2.0) ni d'OpenPGP.
- **Clé de restitution** : en cas de contrôle, l'assujetti (ou l'éditeur par séquestre) **remet la DEK de l'archive demandée** (et elle seule) ou l'archive déchiffrée ; `tilo-verify dechiffrer --cle <fichier>` ; JET `CLE_RESTITUTION_REMISE`. Une DEK par archive limite l'exposition.
- **Copie en clair** conservée au moins sur une destination maîtrisée par l'assujetti **[décision D-A10]**, ou séquestre obligatoire chez deux dépositaires : pas de clé unique dont la perte rendrait l'archive illisible.
- Mode école : jamais chiffré (inutile).

---

## 18. Confidentialité et RGPD

| Donnée dans l'archive | Nature | Traitement |
|---|---|---|
| Opérateur | identifiant + nom d'affichage court (D-09) | nécessaire à la traçabilité (BOI, LNE exig. 5) ; `referentiel/operateurs.csv` limité à id, nom d'affichage, rôle |
| Client (tickets B2C) | `client_ref` pseudonyme ou absent (MS § 3.4.1) | aucun nom, courriel, téléphone dans le canon |
| Client (factures B2B) | personne morale (SIREN, adresse) ; entrepreneur individuel = donnée personnelle | mentions obligatoires de facture ; conservées pour obligation légale |
| Envoi électronique de justificatif | destinataire | **pas d'adresse en clair** dans `IMPRESSION` : empreinte SHA-512 salée par assujetti **[décision D-A11]** |
| Moyens de paiement | référence d'autorisation, n° de chèque | jamais de numéro de carte (PAN) ni de donnée d'authentification |

- **Base légale** : obligation légale (RGPD art. 6.1.c : CGI 286 I 3° bis, LPF L. 102 B) ; durée fixée par la loi ; le droit à l'effacement ne s'applique pas pendant la durée légale (RGPD art. 17.3.b) ; le droit d'accès reste exerçable (extraction par `tilo-verify extraire` filtrée).
- La rétention COMPLIANCE est **irréversible** : toute donnée personnelle entrée dans une archive y reste 11 ans. D'où la minimisation **dès le canon** (R7 de MS).
- Hébergeurs français, compartiments privés, clés d'accès séparées ; journal des accès en lecture côté fournisseur si disponible **[à vérifier]** ; registre des traitements (RGPD art. 30) à tenir par l'assujetti, modèle fourni ; AIPD probablement non requise **[à vérifier avec le DPO / CNIL]**.
- Exports de contrôle : remis sur support chiffré si transmis hors des locaux (le scellement reste en clair dans l'enveloppe), sauf demande contraire du contrôleur.

---
## 19. Volumétrie et performances

### 19.1 Taille d'un enregistrement dans l'archive (STORED)

| Élément | Octets (estimation) |
|---|---|
| Ligne JSONL : en-tête (3 hashes en hexadécimal = 384 caractères + champs) + canon d'un ticket de 5 lignes | ≈ 2 000 |
| `signatures.jsonl` : ML-DSA-87 en base64 (4 627 → 6 172) + P-384 (96 → 128) + 2 `key_id` hex + champs | ≈ 6 600 |
| Projections CSV (ticket + 5 lignes + TVA + règlement, chaque ligne avec `hash` hex de 128 caractères) | ≈ 1 500 |
| **Total moyen** (tickets, JET, impressions confondus) | **≈ 9,5 Ko** **[à mesurer]** |

**Miroirs et nouveaux codes JET** (INA § 6.3, risque RI-1) : +10 à 60 enregistrements par poste et par jour **[à mesurer]**, soit pour le profil A (≈ 350 enregistrements par jour) +3 % à +17 % du volume d'archive ; le tableau du § 19.2 ne l'inclut pas encore. Un enregistrement JET pèse ≈ 6 Ko en base (INA § 4.1) et ≈ 9,5 Ko dans l'archive, comme les autres.

MS § 11.1 estimait ≈ 5,3 Ko par enregistrement en ZIP compressé ; l'écart vient du choix STORED (§ 7.2), du base64 des signatures et des projections CSV. La signature ML-DSA-87 représente ≈ 70 % du volume.

### 19.2 Volumes (hypothèses de MS § 11.2)

| Profil | Enr. / an | Archive d'exercice | Avec mensuelles (× 2) et 2 fournisseurs (× 2) | Stock en régime établi (11 exercices retenus) |
|---|---|---|---|---|
| A. Petit commerce | ≈ 127 000 | ≈ 1,2 Go | ≈ 4,8 Go / an | ≈ 53 Go |
| B. Supérette 5 postes | ≈ 1,7 M | ≈ 16 Go | ≈ 65 Go / an | ≈ 0,7 To |
| C. Réseau 50 postes | ≈ 28 M | ≈ 266 Go | ≈ 1,1 To / an | ≈ 12 To |
| D. SaaS, 1 000 × A | ≈ 127 M | 1 000 × 1,2 Go | ≈ 4,8 To / an | ≈ 53 To |

Le doublement mensuelles + exercice est le premier poste de coût pour C et D : la variante « archive d'exercice par volumes » (§ 21.3, D-A12) le supprime. Taille maximale d'objet et nombre maximal de parties en multipartie chez les fournisseurs **[à vérifier]** : avec des parties de 64 Mio et 10 000 parties, la limite est ≈ 640 Gio ; taille de partie adaptée au-delà.

### 19.3 Temps (ordres de grandeur, **[à mesurer]**)

| Opération | Profil B (16 Go) | Profil C (266 Go) |
|---|---|---|
| Vérification avant scellement (≈ 1,5 ms par enregistrement et par cœur : ML-DSA-87 + P-384) | ≈ 5 min sur 8 cœurs | ≈ 1 h 30 sur 8 cœurs |
| SHA-512 (≈ 1 Go/s) et écriture | < 1 min | ≈ 5 min |
| Dépôt par fournisseur (1 Gbit/s ; 100 Mbit/s) | ≈ 2 min ; ≈ 20 min | ≈ 36 min ; ≈ 6 h |
| Relecture et vérification post-dépôt | ≈ dépôt + vérification | idem |

Génération en flux (mémoire bornée, indépendante du volume), vérification parallélisée par source, priorité basse pour ne pas gêner l'ingestion.

---

## 20. API Rust et crates

### 20.1 Répartition dans le workspace (MS § 12.1)

- `tilo-fiscal` (sans I/O) : types `ArchivePlan`, `Couverture`, calcul de couverture et de complétude, construction du manifeste (JCS), TBS `MANIFESTE` / `ARCHIVE`, Merkle à deux niveaux, canon de l'enregistrement `ARCHIVE`.
- `caisse-archive` (I/O) : écrivain ZIP déterministe, CSV, JSONL, Data Package, notice, assemblage, scellement, ERS, puits de dépôt (S3, support amovible), file d'attente.
- `caisse-restitution` : formats de restitution et FEC éventuel.
- `tools/tilo-verify` : CLI ; la bibliothèque de vérification (`tilo-verify-core`) est aussi liée par le serveur pour l'étape 4 (§ 11.2).

### 20.2 Traits (esquisses originales ; `Archiver` **remplace** l'esquisse de MS § 12.2)

```rust
/// Nature d'archive (§ 4.1).
pub enum ArchiveNature { Exercice, Mensuelle(u8), Complement(u16), Demande(jiff::civil::Date) }

/// Intervalle couvert pour une source (§ 4.2).
pub struct IntervalleSource {
    pub source_id: SourceId,
    pub seq_debut: u64,
    pub seq_fin: u64,
    pub prev_hash_entree: Hash512,
    pub hash_sortie: Hash512,
}

pub struct ArchivePlan {
    pub nature: ArchiveNature,
    pub exercice: Exercice,
    pub couverture: Vec<IntervalleSource>,      // trié par source_id
    pub demande: RecordRef,                     // JET ARCHIVE_DEMANDEE (fixe la date de génération)
    pub precedente: Option<ArchiveRef>,         // même série
    pub retain_until: jiff::civil::Date,
    pub destinations: Vec<SinkId>,
}

/// Planification : pure, sans I/O (tilo-fiscal), à partir d'une vue en lecture du registre.
pub trait ArchivePlanner {
    fn plan(&self, nature: ArchiveNature, registre: &dyn RegistreLecture) -> Result<ArchivePlan, PlanError>;
    /// Clôtures présentes, sources complètes, pas de quarantaine ouverte, totaux = clôtures.
    fn preconditions(&self, plan: &ArchivePlan, registre: &dyn RegistreLecture) -> Result<(), Vec<Precondition>>;
}

/// Génération et scellement (caisse-archive).
pub trait Archiver {
    /// Écrit les fichiers de contenu en flux dans l'espace de travail et construit le manifeste (non signé).
    fn build(&self, plan: &ArchivePlan, source: &mut dyn RecordSource, ws: &mut dyn Workspace)
        -> Result<BuiltArchive, ArchiveError>;
    /// Signe le manifeste (ML-DSA-87 + P-384), obtient manifeste.tsr, assemble le ZIP (FR-TILO-ZIP/1),
    /// calcule SHA-512 du ZIP, signe TBS_archive, obtient le jeton externe, écrit les compagnons.
    fn seal(&self, built: BuiltArchive, signers: &[&dyn Signer], tsa: &[&dyn TimeStamper])
        -> Result<SealedArchive, ArchiveError>;
    /// Ajoute l'enregistrement ARCHIVE (SRV-A), ses projections et le JET ARCHIVE (miroir, via Journal),
    /// dans la transaction de SRV-A ouverte par FiscalStore::begin_exclusive (INA § 10.2, § 10.5) ;
    /// l'appelant valide par FiscalTx::commit.
    fn register(&self, sealed: &SealedArchive, tx: &mut dyn FiscalTxDyn, journal: &dyn Journal)
        -> Result<RecordRef, ArchiveError>;
}

pub struct SealedArchive {
    pub nom: String,
    pub zip: Utf8PathBuf,
    pub zip_sha512: Hash512,
    pub zip_taille: u64,
    pub manifeste_sha512: Hash512,
    pub merkle_racine: Hash512,
    pub compagnons: Vec<Utf8PathBuf>,           // .sha512, .sig, .tsr (+ .p7s)
}

pub enum WormLevel { Compliance, Physique, Aucun }

pub struct RetentionSpec { pub mode: WormLevel, pub retain_until: jiff::Timestamp, pub legal_hold: bool }

/// Destination de dépôt. Aucune méthode de suppression : par construction, le logiciel ne supprime jamais une archive.
#[async_trait::async_trait] // ou fonctions async natives dans les traits selon la version de Rust retenue
pub trait ArchiveSink: Send + Sync {
    fn id(&self) -> &SinkId;
    fn worm(&self) -> WormLevel;
    async fn put(&self, key: &ObjectKey, data: &mut (dyn tokio::io::AsyncRead + Unpin + Send),
                 taille: u64, sha512: &Hash512, retention: &RetentionSpec) -> Result<PutReceipt, SinkError>;
    async fn head(&self, key: &ObjectKey) -> Result<Option<ObjectState>, SinkError>; // taille, version, rétention, legal hold
    async fn get(&self, key: &ObjectKey) -> Result<Box<dyn tokio::io::AsyncRead + Unpin + Send>, SinkError>;
    async fn extend_retention(&self, key: &ObjectKey, until: jiff::Timestamp) -> Result<(), SinkError>;
    async fn set_legal_hold(&self, key: &ObjectKey, on: bool) -> Result<(), SinkError>;
    /// Tentative de suppression d'un objet témoin : Ok(()) si et seulement si elle est REFUSÉE.
    async fn probe_lock(&self) -> Result<(), SinkError>;
}

/// Vérification d'archives (nommé ainsi pour ne pas confondre avec le trait crypto Verifier de MS § 12.2).
pub trait ArchiveVerifier {
    fn verify_archive(&self, zip: &mut dyn ReadSeek, opts: &VerifyOptions) -> VerifyReport;
    fn verify_seal(&self, fichier: &mut dyn std::io::Read, sceau: &Sceau, jetons: &[TimeStampToken],
                   ers: &[EvidenceRecord], opts: &VerifyOptions) -> VerifyReport;
    fn verify_series(&self, archives: &[ArchiveHandle], opts: &VerifyOptions) -> VerifyReport;
    fn prove_inclusion(&self, zip: &mut dyn ReadSeek, source: &SourceId, seq: u64) -> Result<InclusionProof, VerifyError>;
}

pub struct VerifyOptions {
    pub ancres: TrustAnchors,                   // empreintes des racines obtenues hors archive
    pub politique_lecture: Option<ReadPolicy>,
    pub limites: Limits,                        // tailles, nombre d'entrées, profondeur JSON
}

impl VerifyReport { pub fn exit_code(&self) -> u8 { /* § 14.4 */ unimplemented!() } }

/// Evidence Records RFC 4998 (implémentation interne).
pub trait EvidenceRecorder {
    fn initial(&self, empreintes: &[Hash512], tsa: &dyn TimeStamper) -> Result<Vec<EvidenceRecord>, ErsError>;
    fn renouveler_horodatage(&self, ers: &[EvidenceRecord], tsa: &dyn TimeStamper) -> Result<Vec<EvidenceRecord>, ErsError>;
    fn renouveler_arbre(&self, ers: &[EvidenceRecord], donnees: &mut dyn Iterator<Item = Hash512>, nouveau: HashAlg,
                        tsa: &dyn TimeStamper) -> Result<Vec<EvidenceRecord>, ErsError>;
}
```

Les traits `Signer`, `TimeStamper`, `Restituteur`, `PolicyEngine` sont ceux de MS § 12.2, sans changement. `FiscalStore`, `FiscalTx` (`FiscalTxDyn`), `Sealer` et `Journal` sont ceux d'INA § 10.2 et § 10.5, qui remplacent `FiscalStore::append(SealedBatch)` de MS (report I-INA-16). Le nom `ArchiveVerifier` est conservé dans tous les documents de conception pour ne pas le confondre avec le trait cryptographique `Verifier`.

### 20.3 Pseudo-code de la tâche d'archivage

```text
tache_archive(nature):
  plan ← planner.plan(nature, registre)                         // couverture par intervalles
  jet ARCHIVE_DEMANDEE(plan)                                     // fixe la date de génération
  si planner.preconditions(plan) échoue : jet ARCHIVE_ECHEC(PRECONDITION, détail) ; alerte ; fin (reprise planifiée)
  built  ← archiver.build(plan, registre.flux_canonique(plan.couverture), espace_travail)
  rapport ← verify_core.verify_built(built)                      // implémentation crypto indépendante
  si rapport ≠ conforme : jet ARCHIVE_ECHEC(VERIFICATION) + ANOMALIE_INTEGRITE ; fin (intervention humaine)
  sealed ← archiver.seal(built, [cle_archive_pq, cle_archive_cl], [tsa1, tsa2?])   // attend la TSA si besoin
  tx ← store.begin_exclusive(SRV-A)                              // verrouiller_tete('SRV-A') (INA § 5.5)
  archiver.register(sealed, tx, journal) ; tx.commit()           // ARCHIVE + fiscal.archive* + JET ARCHIVE (miroir)
  pour chaque destination d : file.ajouter(DEPOT(sealed, d))     // tâches indépendantes, persistantes

worker DEPOT(a, d):
  si d.head(cle) existe et sha512 = a.zip_sha512 : passer à VERIF  // idempotence
  d.put(...) avec retention(COMPLIANCE, retain_until) ; idem compagnons
  jet ARCHIVE_DEPOSEE(d, version_id, retain_until) ; file.ajouter(VERIF(a, d))
  en cas d'erreur : jet ARCHIVE_ECHEC(DEPOT, d, n) (agrégé) ; reprogrammer (attente exponentielle)

worker VERIF(a, d):
  etat ← d.head(cle) ; exiger COMPLIANCE et retain_until ≥ attendu
  flux ← d.get(cle) ; exiger SHA-512(flux) = a.zip_sha512 ; rapport ← tilo-verify(flux)
  jet ARCHIVE_VERIFIEE(d, POST_DEPOT, sha512(rapport))
  si toutes destinations VERIFIEE : file.ajouter(ERS_INITIAL(a)) ; nettoyer l'espace de travail
```

### 20.4 Crates (versions et licences relevées sur crates.io le 2026-12-18)

| Rôle | Crate | Version | Licence | Constat / décision |
|---|---|---|---|---|
| CSV | `csv` | 1.4.0 | Unlicense OR MIT | retenue (écriture RFC 4180, CRLF configurable) |
| JSON | `serde_json` | 1.0.157 | MIT OR Apache-2.0 | retenue |
| JSON canonique | `serde_json_canonicalizer` | 0.4.1 | MIT | déjà retenue (MS) |
| Validation JSON Schema (tests, `tilo-verify`) | `jsonschema` | 0.66.1 | MIT | retenue ; schémas **écrits et figés à la main** (pas générés à chaque build) |
| Génération initiale des schémas | `schemars` | 1.2.3 | MIT | outil de départ seulement ; le schéma publié est figé et testé par instantané |
| ZIP (lecture, tests de compatibilité) | `zip` | 9.10.0 | MIT | lecture ; options d'écriture déterministes disponibles (`last_modified_time`, `compression_method`, `unix_permissions`, `large_file`, vérifié dans le code source) mais écriture par **écrivain interne** (D-A01) |
| TAR | `tar` | 0.4.47 | MIT OR Apache-2.0 | non retenue (§ 7.1) |
| **S3 avec Object Lock** | `aws-sdk-s3` | 1.166.0 | Apache-2.0 | **retenue** : `PutObject` expose `object_lock_mode`, `object_lock_retain_until_date`, `object_lock_legal_hold_status` et `checksum_sha512` (vérifié sur docs.rs 1.166.0) ; compatibilité avec les points de terminaison Scaleway / OVH **[à vérifier en intégration]** ; vérifier la pile TLS (rustls + aws-lc-rs) du client HTTP |
| S3 générique | `object_store` | 0.14.3 | MIT/Apache-2.0 | **écartée** : aucune API Object Lock (attributs limités à Content-*, Cache-Control, StorageClass, métadonnées ; vérifié dans le code source) |
| S3 léger | `rust-s3` | 0.39.0 | MIT | **écartée** (repli possible) : lit les en-têtes de verrou en `HEAD` et crée des compartiments verrouillables, mais la rétention à l'écriture passe par des en-têtes bruts (`with_extra_headers`), sans API typée (vérifié dans le code source) |
| Accès stockage multi-services | `opendal` | 0.60.0 | Apache-2.0 | non évaluée en détail (Object Lock non trouvé dans la façade **[à vérifier]**) |
| Client RFC 3161 + validation long terme | `tsp-ltv` | 0.7.3 | BSD-2-Clause | retenue (SHA-512 géré, OCSP / LCR) ; alternative `sigstore-tsa` 0.18.0 (Apache-2.0) |
| TSP / CMS / DER (ERS, `.p7s`) | `x509-tsp` / `cms` / `der` | 0.1.0 / 0.2.3 / 0.8.3 | Apache-2.0 OR MIT | retenues ; ML-DSA dans CMS **[à vérifier]** |
| Crypto | `aws-lc-rs` (production), `ml-dsa`, `p384`, `sha2` (vérification) | 1.20.0 / 0.1.3 / 0.14.0 / 0.11.3 | voir MS § 12.5 | inchangé |
| AES-256-GCM, ML-KEM-1024, HKDF-SHA-512 (option chiffrement) | `aws-lc-rs` ; repli `aes-gcm` 0.11.1 | | | `age` 0.13.0 **écartée** (X25519 / ChaCha20-Poly1305, hors CNSA 2.0) ; `sequoia-openpgp` 2.6.0 **écartée** (LGPL-2.0-or-later, OpenPGP) |
| Reprises | `backon` | 1.7.1 | Apache-2.0 | retenue (attente exponentielle) ; file d'attente : table PostgreSQL interne plutôt qu'`apalis` 1.4.0 (MIT OR Apache-2.0), pour rester dans la transaction fiscale |
| Notice PDF | `typst` | 0.15.1 | Apache-2.0 | candidate (PDF/A **[à vérifier]**) ; `printpdf` 0.13.4 (MIT AND BSD-3-Clause) en alternative |
| CLI | `clap` | 4.6.10 | MIT OR Apache-2.0 | retenue |
| Chemins, fichiers temporaires | `camino` / `tempfile` | 1.2.6 / 3.27.0 | MIT OR Apache-2.0 | retenues |
| Tests CLI / conteneurs | `assert_cmd` / `testcontainers` | 2.2.2 / 0.29.2 | MIT OR Apache-2.0 | retenues |
| Émulateur S3 avec Object Lock (tests) | — | — | — | MinIO CE archivé (MS § 10.3) ; candidat à évaluer **[à vérifier]** ; à défaut, compartiments de test réels en mode **GOVERNANCE** (le mode COMPLIANCE est irréversible : jamais en test) |

---

## 21. Tests, risques, décisions ouvertes

### 21.1 Stratégie de tests

| Famille | Contenu |
|---|---|
| **Déterminisme** | générer deux fois la même archive (même machine, machines et OS différents, versions de dépendances différentes) → mêmes octets ; instantané `insta` du SHA-512 d'une archive de référence |
| **Compatibilité des lecteurs** | ouverture et extraction par la crate `zip`, 7-Zip, Explorateur Windows, `unzip` (Info-ZIP), `bsdtar`, module `zipfile` de Python (outillage de CI uniquement) ; import des CSV dans LibreOffice et un tableur courant (accents, séparateur, montants) |
| **Schémas** | validation de tous les JSONL et du manifeste par `jsonschema` ; validation du Data Package par le validateur Frictionless de référence (outillage de CI, hors produit) |
| **Propriétés (`proptest`)** | couverture : partition sans trou ni recouvrement pour des scénarios aléatoires de postes en retard ; CSV ↔ JSONL bijectifs ; totaux de contrôle = Σ clôtures ; Merkle : preuves d'inclusion valides, toute mutation détectée |
| **Falsification (suite « attaquant »)** | modification d'un octet de chaque fichier ; ajout, suppression, renommage, réordonnancement d'entrée ; manifeste remplacé ; `.sig` d'une autre archive ; `.tsr` d'une autre archive ; certificat substitué ; racine non attendue ; archive formation présentée comme réelle ; miroir JET `ARCHIVE` supprimé (INV-INALT-04) ; code JET absent du catalogue ou `details` non conforme (INV-INALT-08) ; troncature ; trou entre deux archives d'une série ; ZIP malicieux (chemins `..`, doublons, en-têtes incohérents, tailles énormes) → chaque cas détecté avec le bon code retour |
| **Pannes** | coupure pendant la génération, pendant le téléversement multipartie, pendant la vérification ; HSM ou TSA indisponible ; fournisseur qui renvoie une rétention incorrecte ; disque de travail plein → aucune archive partielle enregistrée, reprise idempotente |
| **Intégration S3** | compartiments de test en mode GOVERNANCE chez les deux fournisseurs : écriture conditionnelle, rétention, legal hold, prolongation, refus de suppression (objet témoin), `checksum_sha512` |
| **Bout en bout** | scénario fiscal « exercice complet » : ventes, Z J/M/A, poste en retard (archive complémentaire), archive d'exercice, dépôt, vérification, purge, vérification après purge, restitution depuis le WORM (MS § 13.5) |
| **Long terme** | corpus d'archives v1 vérifié par chaque version ; simulation d'horloge pour le renouvellement ERS ; migration de format avec preuve d'équivalence |
| **Contrôleur** | test d'utilisabilité de la notice par une personne non informaticienne (LNE exig. 19) |

### 21.2 Risques

| # | Risque | Impact | Mitigation |
|---|---|---|---|
| R-A1 | Un fournisseur ne gère pas COMPLIANCE, l'écriture conditionnelle ou `x-amz-checksum-sha512` | dépôt dégradé | vérification en intégration avant choix ; somme de transport sans valeur de preuve ; fournisseur de remplacement |
| R-A2 | Volume (STORED + mensuelles doublées) pour les profils C / D | coût | D-A02 (DEFLATE figé), D-A12 (exercice par volumes) |
| R-A3 | TSA qualifiée refusant SHA-512 | pas de jeton conforme | choix de la TSA (D-07) conditionné à SHA-512 |
| R-A4 | Implémentation interne ERS incorrecte | renouvellement inexploitable | tests contre une implémentation tierce, vecteurs, revue externe |
| R-A5 | Écrivain ZIP interne illisible par un lecteur courant | contrôleur bloqué | matrice de compatibilité en CI ; profil ZIP minimal et classique |
| R-A6 | Normes de restitution de l'administration incompatibles | export à développer | `Restituteur` versionné, production depuis le canon ou l'archive |
| R-A7 | Contrôleur qui ne peut pas exécuter un binaire (politique de sécurité) | vérification bloquée | vérification indépendante documentée (OpenSSL, outils système, spécification, vecteurs) |
| R-A8 | Binaire embarqué signalé par un antivirus | méfiance | signature de plateforme et ML-DSA, empreintes publiées, builds reproductibles |
| R-A9 | Perte de clé si chiffrement activé | archive illisible = défaut de conservation | désactivé par défaut ; séquestre M-de-N ; copie en clair maîtrisée |
| R-A10 | Données personnelles figées 11 ans | RGPD | minimisation dès le canon, revue avant gel du `canon_v = 1` |
| R-A11 | Enregistrements tardifs empêchant la purge d'une partition | purge retardée | purge partition par partition (§ 15 condition 6) |
| R-A12 | Supports physiques dégradés ou perdus | perte d'une copie | deux supports, relecture annuelle, rappels, copie hors site |
| R-A13 | Référentiel de certification imposant un format ou une périodicité d'archive différente | adaptation | format versionné ; obtenir le référentiel (D-14) avant de figer `FR-TILO-ARCHIVE/1` |

### 21.3 Décisions ouvertes

| ID | Décision | Proposition |
|---|---|---|
| D-A01 | Écrivain ZIP interne vs crate `zip` en écriture | **écrivain interne STORED + ZIP64** ; `zip` en lecture et en test |
| D-A02 | Compression | **aucune (STORED)** ; DEFLATE vendorisé et figé seulement si le volume l'impose (profils C / D) |
| D-A03 | BOM UTF-8 dans les CSV | **oui** (lisibilité tableur) |
| D-A04 | Neutralisation des formules dans les CSV (apostrophe) | **oui**, documentée dans le Table Schema ; JSONL inchangé |
| D-A05 | Fichier `.sha256` informatif | **non** ; seulement dans un export, sur demande, après amendement de l'ADR (même objet que CL D-CLO-12 : à trancher ensemble ; cette formulation, la plus stricte, est reprise par CL) |
| D-A06 | Compagnons CMS `.p7s` (vérification OpenSSL) | **oui** si OpenSSL et `cms` gèrent ML-DSA en CMS **[à vérifier]** |
| D-A07 | TSA indisponible | **attendre** (aucune archive sans jeton) + seconde TSA de repli (lié à D-07) |
| D-A08 | Copie WORM des exports de contrôle remis | **oui** pour les exports à finalité `CONTROLE` / `RESTITUTION` |
| D-A09 | Code source vendorisé de `tilo-verify` dans l'archive d'exercice | **oui** |
| D-A10 | Option de chiffrement et copie en clair | option **désactivée par défaut** ; si activée : séquestre éditeur + clé assujetti + copie en clair sur une destination maîtrisée |
| D-A11 | Destinataire d'un envoi électronique | empreinte salée, pas d'adresse en clair |
| D-A12 | Archive d'exercice complète vs « par volumes » réutilisant les mensuelles | **complète** pour les profils A / B ; « par volumes » (volume de tête qui lie les SHA-512 des mensuelles et des complémentaires + clôture d'exercice) étudiée pour C / D |
| D-A13 | Archives mensuelles activées par défaut | **oui** |
| D-A14 | Périmètre des arbres ERS | par assujetti (isolement, MS D-01) ; regroupement SaaS possible (feuilles = empreintes seules) |
| rappel | D-07 (TSA), D-08 (sans cloud), D-10 (double validation), D-13 (licence de `tilo-verify`), D-14 (voie de justification) | voir MS § 14.3 |
| rappel | CL D-CLO-08 (borne de l'archive d'exercice), D-CLO-09 (conservation formation), D-CLO-10 (préfixe `F-`), D-CLO-13 (jeton dédié des clôtures A) ; INA D-INA-01 (verrou `SRV-A`), D-INA-10 (format des numéros) | non tranchées ; options par défaut appliquées dans ce document en attendant : § 4.1, § 4.3, § 6.2, § 11.2, § 22 |

### 21.4 Points [à vérifier] propres à l'archivage

1. Scaleway et OVHcloud : mode Object Lock COMPLIANCE, rétention par défaut, écriture conditionnelle, `x-amz-checksum-sha512`, en-têtes de verrou sur multipartie, taille maximale d'objet, journal d'accès.
2. Prestataires d'horodatage qualifiés acceptant SHA-512 ; prestataire post-quantique.
3. ML-DSA dans CMS (RFC LAMPS) et dans `openssl cms` / `openssl ts` ; prise en charge par la crate `cms`.
4. Crate ou implémentation de référence RFC 4998 pour les tests croisés.
5. Valeur `encoding` pour un CSV avec BOM dans Table Schema / Data Package v2.
6. PDF/A avec `typst` 0.15.1.
7. Ouverture native des TAR et des ZIP64 par les versions de Windows des contrôleurs.
8. Normes de restitution de l'administration (CGI 286 I 3° bis dernier alinéa) ; arrêté FEC (continuité d'`EcritureNum`).
9. Alignement du BOFiP (§ 155, § 250) et du référentiel LNE (exig. 11, 16, 17) sur 10 ans.
10. Durée de vie et normes des disques optiques d'archivage ; qualification d'un NAS WORM.

---

## 22. Impacts sur modele-stockage.md

Ajouts et écarts à reporter dans MS (aucun ne remet en cause ses principes). **Suivi au 2026-12-18** : ces reports visent MS et sont intégrés par la révision dédiée de MS, hors du périmètre de la présente révision ; leurs reflets dans CL, INA et OC sont listés dans l'« Historique des révisions ». Les codes JET de la ligne § 3.4.6 figurent désormais dans le catalogue normatif d'INA § 6.4.11.

| § de MS | Nature | Modification |
|---|---|---|
| § 10.1 | **Écart** | « deflate niveau fixe (zip 9.10.0) » → **STORED sans compression, ZIP64 systématique, écrivain interne** (§ 7) ; ordre des entrées : tri UTF-8 sauf `manifeste.*` en dernier |
| § 10.1 | Ajout | arborescence complétée : `datapackage.json`, `politiques/`, `referentiel/`, `preuves/ers/`, `preuves/archive_precedente.json`, CSV `grands_totaux`, `sources`, `versions_logicielles`, `anomalies`, `archives`, `ticket_remises`, `justificatifs_provisoires`, `mouvements_especes`, `comptages` ; colonnes de preuve `source_id ; seq ; hash` sur chaque CSV ; BOM |
| § 10.1 | Ajout | **scellement externe** du ZIP complet : `.sha512`, `.sig` (`FR-TILO-SCEAU/1`), `.tsr`, option `.p7s` ; `.ers.<n>` |
| § 10.1 | Précision | `TBS_manifeste` inclut `alg_id`, `key_id`, `hash_alg` (§ 9.2) |
| § 4.2 | Ajout | étiquettes `FR-TILO/ARCHIVE/1\0` (sceau du ZIP) et `FR-TILO/CHIFFRE/1\0` (information HKDF de l'option de chiffrement) ; variantes `FR-TILO-ECOLE/…` |
| § 4.4 | Précision | racine de Merkle de l'archive à deux niveaux (racines de source triées par `source_id`) |
| § 3.4.6 | Ajout | codes JET `ARCHIVE_DEMANDEE`, `ARCHIVE_RETENTION`, `ARCHIVE_MIGREE`, `CLE_RESTITUTION_REMISE` ; **`PURGE_DEMANDEE`** (utilisé en § 10.4 mais absent de la liste) |
| § 3.4.9 | Ajout | canon `ARCHIVE` : `nom`, `nature`, `couverture`, `zip_sha512`, `zip_taille`, `merkle_racine_archive`, `chiffrement`, `archive_precedente` (§ 9.5) ; `EXPORT` : même enveloppe de scellement |
| § 3.6 | Ajout DDL | voir ci-dessous ; la colonne `jeton_tsa` de `fiscal.archive` passe dans une table fille (deux TSA, deux cibles) |
| § 10.3 | Précision | `retain_until` des mensuelles / complémentaires / compagnons / ERS = celui de l'exercice ; clés écriture / lecture séparées ; écriture conditionnelle ; `checksum_sha512` (somme de transport non probante) ; objet témoin ; *legal hold* |
| § 10.4 | Ajout | condition 6 (partition entièrement couverte) et vérification `AVANT_PURGE` |
| § 10.6 | Ajout | commandes, codes retour, ancres de confiance externes, source vendorisée (§ 14) |
| § 11.1 / 11.2 | **Écart** | taille dans l'archive ≈ 9,5 Ko par enregistrement (STORED + CSV) au lieu de ≈ 5,3 Ko (§ 19) |
| § 12.2 | Remplacement | trait `Archiver` remplacé (§ 20.2) ; nouveaux `ArchivePlanner`, `ArchiveSink`, `ArchiveVerifier` (nom distinct du trait crypto `Verifier`), `EvidenceRecorder` |
| § 12.5 | Ajout | `csv`, `jsonschema`, `schemars`, `backon`, `typst`, `clap` ; `object_store` et `rust-s3` écartées (motifs § 20.4) ; `aws-sdk-s3` confirmée (Object Lock, `checksum_sha512`) |
| § 14.3 | Ajout | décisions D-A01 à D-A14 |

DDL complémentaire (PostgreSQL, mêmes conventions et mêmes triggers d'interdiction `UPDATE` / `DELETE` / `TRUNCATE` que MS § 3.6 ; remplace les définitions de `fiscal.archive` et `fiscal.archive_depot` de MS avant toute mise en production) :

```sql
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
  CHECK (periode_fin - periode_debut <= 371)                 -- au plus un an (LNE 11) ; si l'option par défaut de
                                                             -- CL D-CLO-08 est retenue, remplacer par : periode_debut >= exercice_debut
                                                             -- AND periode_fin <= exercice_fin AND exercice_fin - exercice_debut <= 731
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
-- file d'attente : schéma technique (mutable, hors preuve, reconstructible depuis le JET)
CREATE TABLE technique.archive_tache (
  id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  archive_seq BIGINT, destination TEXT,
  action TEXT NOT NULL CHECK (action IN ('GENERATION','DEPOT','VERIF','ERS','CONTROLE','REHORODATAGE')),
  etat TEXT NOT NULL, tentatives INTEGER NOT NULL DEFAULT 0,
  prochaine_tentative TIMESTAMPTZ NOT NULL, derniere_erreur TEXT
);
```

Les tables `fiscal.archive*` relèvent de la classe `TRACE` (jamais purgées) et sont exposées au rôle `caisse_lecture` et dans `archives.csv`. Elles sont protégées comme toute table de catégorie A (INA § 2.2, § 3.2 : `REVOKE UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER`, triggers d'interdiction). La liste « jamais purgées » de MS § 10.4 comprend aussi `fiscal.tete_chaine` et `fiscal.tete_compteur` (INA § 2.5, report I-INA-31), mis à jour uniquement vers l'avant ; `technique.archive_tache` reste en catégorie C (INA § 2.4).

---

## 23. Sources

**Documents du projet** : `CLAUDE.md` ; `docs/adr/0001-cryptographie-post-quantique.md` ; `docs/conception/inalterabilite-jet.md` (§ 2.2, 2.4, 2.5, 4.1, 5.3, 5.5, 6.3, 6.4.9, 6.4.11, 6.5, 6.9, 7.2, 8.2, 9.2, 10.2, 10.5, 11.3) ; `docs/conception/clotures-grands-totaux.md` (§ 4.5, 8.2, 9, 11, 12, 14.1, 16, 18.3) ; `docs/conception/modele-stockage.md` (§ 3.4, 3.6, 4, 5, 8, 10, 11, 12, 14) ; `docs/legal/obligations-caisse.md` (§ 3.7 L. 102 B et loi n° 2026-534 art. 36 ; § 4.6 BOI § 155-200 ; § 4.7 BOI § 220-260 ; § 5.5 LEG-CONS / LEG-CLOT ; § 5.6 LEG-ARCH ; § 6.1 LNE v1.8 exig. 10-15, 19 ; § 7 TECH-ARCH / TECH-CONS) ; `docs/etudes/solutions-existantes/` : Dolibarr (export CSV signé par HMAC à clé secrète, invérifiable par un tiers ; pas de date certaine ni d'outil autonome), Pastèque (archives ZIP signées GPG, pas d'outil distribué au contrôleur), TiBillet (archive inopérante à cause du mode école, chèque à zéro, ventes des tireuses absentes, vérification dépendante d'une clé secrète ; bonnes pratiques : période ≤ 1 an, notice, export administration), Odoo (aucune archive figée signée).

**Normes et spécifications**
- RFC 4180 (CSV) ; RFC 8259 (JSON) ; JSON Lines (jsonlines.org) ; RFC 8785 (JCS) ; JSON Schema 2020-12 (json-schema.org)
- Frictionless Data : Data Package et Table Schema v2 (datapackage.org) **[à vérifier : version stable en vigueur]**
- PKWARE *APPNOTE.TXT* (format ZIP, ZIP64) **[à vérifier : version]**
- RFC 3161 (TSP), RFC 4998 (ERS), RFC 5652 (CMS), RFC 5280 (X.509), RFC 6962 (Merkle), RFC 4648 (base64)
- NIST FIPS 180-4, FIPS 186-5, FIPS 203, FIPS 204 ; NSA CNSA 2.0 FAQ v2.2 ; ANSSI avis du 04/12/2026 (via ADR 0001)
- Amazon S3, *Object Lock* (modes GOVERNANCE / COMPLIANCE, rétention, legal hold) et *Checking object integrity* (sommes `x-amz-checksum-*`) **[à vérifier : pages de référence et équivalents Scaleway / OVHcloud]**
- RGPD (règlement (UE) 2016/679) art. 6.1.c, 17.3.b, 30

**Crates consultées le 2026-12-18**
- API crates.io (versions, licences) : https://crates.io/api/v1/crates/<nom>
- `aws-sdk-s3` 1.166.0, `PutObjectFluentBuilder` (`object_lock_mode`, `object_lock_retain_until_date`, `object_lock_legal_hold_status`, `checksum_sha512`) : https://docs.rs/aws-sdk-s3/1.166.0/aws_sdk_s3/operation/put_object/builders/struct.PutObjectFluentBuilder.html
- Code source lu (archives .crate de crates.io) : `object_store` 0.14.3 (`src/attributes.rs`, `src/aws/`), `rust-s3` 0.39.0 (`src/bucket.rs`, `src/bucket_ops.rs`, `src/utils/mod.rs`), `zip` 9.10.0 (`src/write/options.rs`), `tsp-ltv` 0.7.3 (`src/crypto/algorithm.rs`)

---

## Historique des révisions

| Date | Révision | Contenu |
|---|---|---|
| 2026-12-18 | 1.0 | Version initiale (proposition) |
| 2026-12-18 | 1.1 | Intégration des reports croisés (détail ci-dessous) |

### Révision 1.1 du 2026-12-18 — reports intégrés

| Report | Origine | Section(s) modifiée(s) |
|---|---|---|
| I-INA-27 | inalterabilite-jet.md § 11.3 | § 6.2 (`schemas/jet-codes-v1.json`) ; § 6.3 (`jet.csv` : `code_v`, `responsable`, `refs`… ; `tickets.csv` : `type_correction`, `ref_hash`, `motif_code`, `responsable` ; `ticket_lignes.csv` : `ref_num`, `prix_reference` ; `impressions.csv`) ; § 6.4 (notice : dictionnaire des codes, contre-passations) |
| I-INA-28 | inalterabilite-jet.md § 11.3 | § 1.1 et § 11.3 (`ARCHIVE` et `EXPORT` miroirs ; `ANCRAGE_ECHEC` ; renvoi au catalogue normatif) ; § 11.2 étape 6 |
| I-INA-29 | inalterabilite-jet.md § 11.3 | § 14.2 (commande `tilo-verify jet` ; contrôles INV-INALT-01 à 16 dans `tilo-verify archive`) |
| I-INA-30 | inalterabilite-jet.md § 11.3 | § 15 (miroirs JET laissés en ligne par la purge des enregistrements `TRANSACTION`) |
| I-INA-31 | inalterabilite-jet.md § 11.3 | § 15 et § 22 (`tete_chaine` / `tete_compteur` jamais purgées) |
| I-INA-01 / I-INA-16 (reflets) | inalterabilite-jet.md § 11.1 | § 11.2 étape 6, § 20.2 (`register` sur `FiscalTxDyn` + `Journal`), § 20.3 (pseudo-code) ; dépend de D-INA-01 |
| I-INA-13 (reflet) | inalterabilite-jet.md § 7.2 | § 11.2 (échec du JET : génération, export, purge bloqués) ; § 2 (TECH-JET-02) |
| RI-1 (reflet) | inalterabilite-jet.md § 12.1 | § 19.1 (effet des miroirs JET sur le volume) |
| I-01, I-03 | clotures-grands-totaux.md § 16 | § 4.3 (sources `F-*`, `mode = FORMATION`, conservation 10 ans par défaut ; D-CLO-09 / D-CLO-10 ouvertes) ; § 2 |
| I-07 | clotures-grands-totaux.md § 16 | § 6.3 (`cloture_ventilation` : axes de CL § 14.1 ; nouveaux CSV `cloture_inclusions`, `cloture_plages`, `cloture_sources_manquantes`) ; § 15 |
| I-13 | clotures-grands-totaux.md § 16 | § 6.2 (`preuves/clotures_a/`, sous réserve de D-CLO-13) |
| I-14 | clotures-grands-totaux.md § 16 | § 2, § 4.1, § 22 (DDL : borne de 371 jours maintenue, remplacement prévu si D-CLO-08 retient l'option par défaut) |
| I-INA-22 (reflet) | inalterabilite-jet.md § 11.2 | § 6.3 (compteurs de clôture dans `cloture_ventilation.csv`) |
| D-CLO-12 ↔ D-A05 | clotures-grands-totaux.md § 18.3 | § 1.2, § 21.3 |
| § 22 (ce document) | archivage.md → modele-stockage.md | § 22 (suivi : hors périmètre de cette révision, confié à la révision de MS) |

**Conflits résolus** : (1) conservation des données formation : « 1 an, si activée » (MS D-12) remplacé par 10 ans (option par défaut de CL D-CLO-09, règle la plus stricte) ; (2) préfixe et valeur de mode formation : `F-` / `FORMATION` (option par défaut de D-CLO-10, déjà appliquée par INA) ; (3) borne de l'archive : la contrainte la plus stricte (371 jours) reste en vigueur tant que D-CLO-08 n'est pas tranchée ; (4) `.sha256` : formulation de D-A05 (amendement préalable de l'ADR 0001) reprise par CL ; (5) codes JET : le catalogue d'INA fait foi sur la liste de MS § 3.4.6. Aucune décision D-* n'a été tranchée.
