# Conception détaillée — Inaltérabilité : modèle append-only, contre-passation, numérotation sans trou, JET

- **Date** : 2026-12-18. **Statut** : proposition, à valider par l'utilisateur (décisions § 12.3), puis à décliner en ADR (ADR 0002 proposé : « allocation des compteurs fiscaux sans séquence de base de données »). **Révision du 2026-12-18** : reports du § 11 intégrés dans CL, AR et OC ; reports croisés de CL et AR intégrés ici (voir « Historique des révisions » en fin de document).
- **Besoin couvert** : « 1. Inaltérabilité : modèle de données append-only » (expression de besoin de l'utilisateur) : aucune mise à jour ni suppression sur les tables financières, contre-passation obligatoire, numérotation séquentielle sans trou, journal des événements techniques (JET).
- **Documents qui font foi** (cette conception s'y intègre et réutilise leurs tables, noms et conventions) : [CLAUDE.md](../../CLAUDE.md), [ADR 0001](../adr/0001-cryptographie-post-quantique.md), [modele-stockage.md](modele-stockage.md) (abrégé **MS**), [clotures-grands-totaux.md](clotures-grands-totaux.md) (**CL**), [archivage.md](archivage.md) (**AR**), [obligations-caisse.md](../legal/obligations-caisse.md) (**OC**), [études des solutions existantes](../etudes/solutions-existantes/).
- **Exigences principales** : LEG-INALT-01 à 06, LEG-SECU-01 à 04, LEG-DATA-01 à 04, LEG-TICKET-04, LEG-CLOT-05, LEG-ARCH-05, LEG-VERS-01/03 ; TECH-STO-01/02/03/05/06, TECH-JET-01, TECH-TICKET-01, TECH-VERS-02, TECH-ACCES-01 ; BOI-TVA-DECLA-30-10-30 § 50, § 80, § 90, § 100, § 120, § 130, § 140, § 150 ; référentiel LNE v1.8 exig. 3, 4, 8, 9, 15, 18, 21.
- **Langage** : 100 % Rust. Les blocs de code sont des esquisses originales (types, traits, pseudo-code, DDL), pas du code à copier. Aucune reprise de code, de schéma ou de format de projets GPL/AGPL (démarche « clean room »). Aucun exemple Python, PHP ou Node.js.
- **Conventions** : **[à vérifier]** = non confirmé sur source primaire ; **[à mesurer]** = valeur à établir par banc d'essai ; **[D-INA-nn]** = décision à prendre (§ 12.3). Les identifiants d'invariants sont `INV-INALT-nn` ; ils complètent INV-01 à INV-11 (MS § 6.1) et INV-CLO-01 à 16 (CL § 7).

---

## Table des matières

0. [Synthèse et écarts avec l'expression de besoin](#0-synthèse-et-écarts-avec-lexpression-de-besoin)
1. [Matrice exigences → éléments de conception](#1-matrice-exigences--éléments-de-conception)
2. [Périmètre append-only](#2-périmètre-append-only)
3. [Défense en profondeur dans les bases](#3-défense-en-profondeur-dans-les-bases)
4. [Contre-passation](#4-contre-passation)
5. [Numérotation sans trou](#5-numérotation-sans-trou)
6. [JET : journal des événements techniques](#6-jet--journal-des-événements-techniques)
7. [Règle « l'échec d'écriture du JET bloque l'opération »](#7-règle--léchec-décriture-du-jet-bloque-lopération-)
8. [Duplicata](#8-duplicata)
9. [Transactions, invariants et tests](#9-transactions-invariants-et-tests)
10. [API Rust](#10-api-rust)
11. [Impacts sur les autres documents de conception](#11-impacts-sur-les-autres-documents-de-conception)
12. [Risques, points à vérifier, décisions ouvertes, sources](#12-risques-points-à-vérifier-décisions-ouvertes-sources)

---

## 0. Synthèse et écarts avec l'expression de besoin

### 0.1 Choix clés

| Sujet | Choix |
|---|---|
| Preuve | L'inaltérabilité est **prouvée par la cryptographie** (chaîne SHA-512 par source, double signature ML-DSA-87 + ECDSA P-384, contre-signature serveur, ancrage RFC 3161 : MS § 4-7). Les protections de base de données (privilèges, triggers, event triggers, authorizer SQLite) sont une **défense en profondeur** : elles empêchent l'erreur et compliquent la fraude, mais ne prouvent rien face à un superutilisateur (BOI § 100 : « détecter et prouver tout contournement »). |
| Périmètre | **Toutes** les tables du schéma `fiscal` (PostgreSQL) et du fichier fiscal SQLite sont en ajout seul, pas seulement « tickets, lignes, encaissements, clôtures ». Les données de référence (catalogue, prix, TVA, utilisateurs, droits, paramètres) sont **versionnées par ajout** et tracées au JET. Seules quelques tables **techniques** listées (§ 2.4) sont mutables ; elles sont hors du périmètre de preuve et reconstructibles. |
| Unique exception contrôlée | `fiscal.tete_chaine` et `fiscal.tete_compteur` (PostgreSQL) : **registres monotones** qui portent les compteurs ; mis à jour uniquement vers l'avant, d'un pas, par un trigger qui vérifie la cohérence avec l'enregistrement inséré. Ils sont dérivés de `chaine_index` et ne font pas preuve. |
| Corrections | Contre-passation par **nouvel enregistrement** : `TICKET` de nature `ANNULATION` (inverse exact) ou `RETOUR` (partiel, lignes référencées), montants négatifs, motif obligatoire, droits ; échange = `RETOUR` + `VENTE` liés ; correction de moyen de paiement = annulation + ré-émission (CL § 3.2). **Le type système Rust interdit** d'annuler une annulation ou de muter un ticket scellé. |
| Numérotation | **Aucune `SEQUENCE`/`SERIAL`/`IDENTITY`** pour un numéro fiscal. Le compteur est **dérivé de la tête de chaîne** et alloué **dans la transaction d'insertion**, sous verrou exclusif : `BEGIN IMMEDIATE` (SQLite, poste) ; `SELECT … FOR UPDATE` sur `fiscal.tete_chaine` (PostgreSQL, sources serveur et web, et ingestion). Contrainte `UNIQUE` + trigger de contiguïté + vérification cryptographique (`prev_hash`). |
| Compteurs | `seq` par source (tous types confondus) + `num_doc` par (source, type) ; rang de duplicata par (document, source émettrice). Les noms de l'expression de besoin correspondent : `ticket_seq` → `num_doc(TICKET)`, `cloture_z_seq` → `num_doc(CLOTURE)` et `numero_niveau` J, `jet_seq` → `num_doc(JET)` (§ 5.2). |
| JET | Pas de table `audit_events` : le JET est le type d'enregistrement **`JET`** de MS (registre `fiscal.enregistrement` + projection `fiscal.jet` ; `jet` côté SQLite), **dans la même chaîne que les ventes** (ordre total prouvé). Catalogue **normatif et fermé** de 79 codes (§ 6.4), dont 23 nouveaux, versionné (`code_v`). Règle d'**autosuffisance** : tout événement sensible a une entrée JET (classe `TRACE`, jamais purgée), y compris lorsqu'un enregistrement métier existe déjà (entrée « miroir » dans la même transaction). JET ≠ journalisation technique `tracing`. |
| Échec du JET | **Bloque** toute opération fiscale ou sensible (vente, correction, tiroir, duplicata, clôture, changement de paramètre…). Pas de mode dégradé d'encaissement. Fichier d'incidents chaîné pré-alloué, recopié au JET au retour à la normale (MS § 6.3). |
| Duplicata | Rendu **exclusivement depuis le canon scellé** de l'original ; mention « DUPLICATA n° k » en tête et en pied ; enregistrement `IMPRESSION` (nature `DUPLICATA`) + JET `DUPLICATA` ; motif et droit requis. |
| Signature orpheline | Cas « signé mais non validé » (panne entre signature et commit) traité explicitement : `caisse-signer` ne re-signe la même position qu'à condition que l'enregistrement **divulgue** le hash orphelin (JET `SIGNATURE_ORPHELINE`) : ni trou, ni fourche cachée (§ 5.12). |

### 0.2 Écarts avec l'expression de besoin (arbitrages imposés par les documents du projet)

| Expression de besoin | Décision | Motif |
|---|---|---|
| Compteurs « gérés par des séquences atomiques en base de données (**SERIAL / SEQUENCE**) » | **Rejeté pour la numérotation fiscale.** Compteur dérivé de la tête de chaîne, incrémenté dans la même transaction que l'insertion, sous verrou exclusif ; `UNIQUE` + trigger de contiguïté. `IDENTITY` reste admis pour des identifiants **techniques** non fiscaux (ex. `fiscal.quarantaine.id`, `technique.archive_tache.id`) | Une séquence PostgreSQL n'est **pas transactionnelle** : `nextval` n'est jamais annulé par un `ROLLBACK`, et les valeurs en cache sont perdues après un arrêt brutal ; elle produit donc des trous (documentation PostgreSQL, `CREATE SEQUENCE`, et MS § 3.6 « jamais de séquence PostgreSQL pour seq ou num_doc »). Elle est en outre **inutilisable hors ligne** : le poste numérote lui-même sa chaîne (CLAUDE.md règle 8). Démonstration de l'absence de trou : § 5.6 |
| « Sans possibilité de réinitialisation » | Couvert, et **renforcé** : aucune commande de remise à zéro (leçon TiBillet) ; un compteur ne peut pas reculer (registre monotone, `caisse-signer`, ACK serveur, ancrage) ; une source dont la tête a reculé n'est **jamais** réutilisée en écriture : on ouvre une source successeur (§ 5.9) | CL § 4.6 ; MS § 5.5, § 7.5 |
| Table dédiée « **audit_events** » | **Nom non retenu** : le JET est le type d'enregistrement `JET` (MS § 3.4.6) ; correspondance des noms au § 6.1. Le mot « audit » est réservé à `pgaudit` (journal du SGBD) pour éviter la confusion avec la journalisation technique | MS § 3.4.6, § 3.6 ; CLAUDE.md (« tracing ≠ JET ») |
| JET dans une table **distincte** des ventes | Le JET est **dans la même chaîne** que les ventes (ordre total prouvable entre un changement de paramètre et une vente) ; seule la **projection** `fiscal.jet` est une table distincte | MS § 1.3, § 4.3 |
| Tables financières visées : « tickets, lignes de vente, encaissements, clôtures » | **Étendu** à toutes les tables fiscales (signatures, sessions, mouvements d'espèces, tentatives de paiement, impressions, JET, archives, sources, certificats, politiques…) et au **référentiel** (versionné par ajout). Liste exhaustive au § 2 | BOI § 50 (données de traçabilité, d'intégrité, d'archivage, mode école) ; leçons uniCenta « Edit Sales », OSPOS, Dolibarr (clôture rouvrable) |
| « ticket d'annulation (avec montants négatifs) » | Couvert ; précisé : annulation = inverse **exact** (lignes, TVA, règlements) ; retour partiel = lignes référencées, quantités négatives, prix et taux **recopiés de l'original** ; **jamais** de ticket mixte ; échange = deux tickets ; avoir = `RETOUR` réglé par `AVOIR_EMIS` (CL § 3.2) | BOI § 90 ; LNE exig. 4 |
| « référençant l'identifiant du ticket d'origine » | Référence **cryptographique** : `{source_id, seq, numero, hash}` de l'original, et pour un retour, le numéro de **ligne** d'origine | Une référence par identifiant seul pourrait viser un autre contenu après une substitution ; le hash la fige |
| JET : « horodatage, utilisateur et détail » | Couvert, et étendu : gravité, session, responsable ayant autorisé, références d'enregistrements liés, version logicielle, détails **typés par code** (schéma canonique fermé), version du catalogue | MS § 3.4.6 ; CLAUDE.md règle 10 (version dans chaque événement) |
| Duplicata « marqué explicitement DUPLICATA » | Couvert, et étendu : numéro de duplicata par document, référence à l'original, motif, rendu depuis le canon scellé, traçabilité au JET | LNE exig. 9 ; LEG-TICKET-04 |
| Exemples de code Python / PHP / Node.js | **Rust uniquement** (pseudo-code et signatures de traits) | CLAUDE.md |

---

## 1. Matrice exigences → éléments de conception

| Exigence | Élément de conception | § |
|---|---|---|
| LEG-INALT-01, TECH-STO-01 (aucune modification ni suppression directe ; BOI § 80) | API sans `update`/`delete` (`FiscalStore`), typestate (ticket scellé non mutable), privilèges `REVOKE UPDATE, DELETE, TRUNCATE`, triggers `BEFORE UPDATE/DELETE/TRUNCATE`, event trigger DDL, authorizer SQLite, triggers `RAISE(ABORT)` | 2, 3, 10 |
| LEG-INALT-02, TECH-STO-02 (« plus » et « moins » ; BOI § 90 ; LNE exig. 4) | Typologie des documents correctifs, références à l'original et à la ligne, signes imposés, cumul des retours, motif, droits, mentions | 4 |
| LEG-INALT-03 (haut niveau : aucune fonction de modification, détection prouvable ; BOI § 100) | Aucune fonction d'édition/suppression dans l'interface ni l'API ; tout contournement détecté par la chaîne et les invariants `INV-INALT-*` ; JET `ANOMALIE_INTEGRITE`, `ACCES_BASE_ANORMAL` | 3, 9 |
| LEG-INALT-04, LEG-SECU-03, TECH-STO-03 (bas niveau : chaînage, signature ; BOI § 100, § 140) | Chaîne SHA-512 par source + double signature (MS § 4.3), compteurs couverts par le hash (`seq`, `num_doc` dans le cadre) | 5, 6.6 |
| LEG-INALT-05 (accès aux originaux et au détail daté des corrections) | Correction = enregistrement distinct, daté, référencé ; original intact ; vue `fiscal.v_corrections` ; JET `CONTRE_PASSATION` | 4, 6 |
| LEG-INALT-06 (intégrité démontrable dans le temps ; BOI § 120) | Invariants vérifiés par `tilo-verify` sur base et archive ; empreinte de schéma ; JET jamais purgé | 6.7, 9 |
| LEG-SECU-01 (aucune trace effacée, administrateur compris ; BOI § 130) | Rôle propriétaire `NOLOGIN`, application non propriétaire, `pgaudit` déporté, empreinte du catalogue, preuve cryptographique ; détection de retour arrière (§ 5.9) | 3, 5.9 |
| LEG-SECU-02 (données servant aux justificatifs) | Justificatifs et duplicatas rendus depuis le canon scellé, jamais depuis une projection ou le référentiel courant | 8 |
| LEG-SECU-04, TECH-ECOLE-01 (mode école ; BOI § 150) | Numérotation `F-`, base et chaîne séparées, JET réel `ENTREE_ECOLE`/`SORTIE_ECOLE` | 5.11, 6.4 |
| LEG-DATA-01 (données de transaction ; BOI § 50) | Inchangé (MS § 3.4.1) ; ajout des références de ligne pour les retours | 4.8 |
| LEG-DATA-02 (traçabilité, intégrité, mode école) | JET autosuffisant, catalogue normatif | 6 |
| LEG-DATA-03 (dès qu'un justificatif peut être émis) | Périmètre fiscal du panier et des commandes ouvertes tranché ; `JUSTIFICATIF_PROVISOIRE` ; JET `LIGNE_SUPPRIMEE`, `VENTE_ABANDONNEE` | 4.1 |
| LEG-DATA-04, TECH-ACCES-01 (accès de l'administration) | Rôle `caisse_lecture`, vues de consultation du JET, export JET, `tilo-verify` | 6.8, 6.9 |
| LEG-TICKET-04, TECH-TICKET-01 (duplicata ; LNE exig. 9) | Règles du duplicata, rang, mentions, JET `DUPLICATA` | 8 |
| LEG-CLOT-05 (aucune transaction ni correction dans une période close) | INV-06 / INV-CLO-12 réutilisés ; correction d'une période close = écriture dans la période ouverte | 4.5 |
| LEG-ARCH-05, LNE exig. 15 (traçabilité archivage, purge, restauration) | Codes `ARCHIVE*`, `PURGE*`, `RESTAURATION` ; JET jamais purgé | 6.4 |
| LEG-VERS-01/03, TECH-VERS-01 (versions) | `version_logicielle` dans chaque événement ; JET `VERSION_LOGICIEL`, `MISE_A_JOUR`, `MIGRATION_SCHEMA` ; INV-INALT-14 | 6.4, 9 |
| TECH-VERS-02 (paramètres impactant la conformité figés) | Référentiel versionné ; paramètres fiscaux à effet au jour métier suivant, double validation ; JET `PARAM_FISCAL_MODIFIE` | 2.3 |
| TECH-STO-05 (données élémentaires, entiers) | Montants en centimes `i64`, quantités en millièmes ; aucun champ dérivé dans le hash | 4.8 |
| TECH-STO-06, LNE exig. 3 et 18 (persistance avant justificatif ; complétude de la synchronisation) | Allocation dans la transaction, `synchronous=FULL` / `synchronous_commit=on`, impression après commit, contiguïté vérifiée à l'ingestion | 5 |
| TECH-JET-01 (JET chaîné) | Catalogue § 6.4 (couvre et étend la liste de TECH-JET-01) ; normatif pour CL § 13 et AR § 11.3 | 6 |
| TECH-JET-02 (l'échec d'écriture du JET bloque l'opération ; ajoutée à OC § 7 le 2026-12-18) | Règle du § 7, état `BLOQUE`, fichier d'incidents | 7 |
| TECH-NUM-01 (numérotation fiscale sans séquence de base de données ; ajoutée à OC § 7 le 2026-12-18) | Compteurs dérivés de la tête, allocation transactionnelle, registre monotone, source successeur après recul | 5 |
| LNE exig. 8 (signature inclut le précédent et un compteur ; restauration détectée ou impossible) | `prev_hash` et `seq` dans le cadre haché ; compteur de `caisse-signer` (TPM NV), registres monotones, ACK, ancrage ; source successeur après retour arrière | 5.9, 5.12 |
| LNE exig. 20 et 21 (périmètre fiscal, versions visibles, empreinte par version majeure) | Empreinte SHA-512 du périmètre fiscal et version du noyau dans `VERSION_LOGICIEL` ; liste du périmètre : [perimetre-fiscal.md](../certification/perimetre-fiscal.md) | 6.4 |
| ADR 0001 règles 1, 2, 5 | Tout enregistrement JET est doublement signé ; `hash_alg`, `alg_id`, `key_id` ; changement crypto = JET `CRYPTO_POLITIQUE` | 6.6 |
| Études : Dolibarr (journal limité aux événements finaux, arrêt silencieux, clôture rouvrable), Odoo (hash sur champs dérivés, chaînage après coup), uniCenta/OSPOS (édition des ventes par l'administrateur), TiBillet (trous ignorés, ordre par date + UUID, remise à zéro, correction qui casse l'empreinte), Pastèque (« l'utilisateur n'a pas accès à la base ») | Respectivement : JET des opérations provisoires (§ 4.1) et blocage (§ 7) ; canon figé des valeurs stockées (MS § 4.1) ; aucun droit d'édition, même administrateur (§ 3) ; séquence stricte, refus de tout trou, aucune remise à zéro, correction par écriture (§ 4, § 5) ; preuve cryptographique indépendante de l'accès à la base (§ 3.14) | — |

---

## 2. Périmètre append-only

### 2.1 Principe

Trois catégories, et seulement trois :

| Catégorie | Règle | Exemples |
|---|---|---|
| **A. Données fiscales** (enregistrements scellés et leurs projections) | Ajout seul, jamais d'`UPDATE`, `DELETE`, `TRUNCATE` ni réécriture de fichier ; purge **uniquement** par la procédure d'archive vérifiée (MS § 10.4, AR § 15), qui détache des partitions entières sous `caisse_migration` | `fiscal.enregistrement`, `fiscal.ticket`, `fiscal.jet` |
| **B. Données de référence** | Ajout seul de **versions** ; la « version courante » est une vue ; chaque version produit un JET dans la même transaction ; les tickets **recopient** les valeurs utilisées | `referentiel.article_version` |
| **C. Données techniques** | Mutables, **hors périmètre de preuve**, reconstructibles depuis A et B ou sans valeur probante ; jamais lues par le moteur de totaux ni par `tilo-verify` comme source de vérité | `technique.archive_tache`, `sync_etat` (poste) |

Une table ne peut pas changer de catégorie sans ADR. Le **registre monotone** (`fiscal.tete_chaine`, `fiscal.tete_compteur`) est rangé en A pour sa protection (schéma `fiscal`, mêmes privilèges restreints) mais obéit à une règle propre (§ 2.5).

### 2.2 Liste exhaustive des tables fiscales (catégorie A)

**PostgreSQL (serveur, une base par assujetti, schéma `fiscal`)** — origine entre parenthèses :

| Table | Contenu | Classe de purge |
|---|---|---|
| `politique` (MS) | politiques de scellement et de vérification | jamais purgée |
| `source` (MS) | sources (postes, web, serveur), genèse, source précédente | jamais |
| `certificat`, `revocation` (MS) | certificats des deux PKI, révocations | jamais |
| `chaine_index` (MS) | squelette de chaîne (seq, type, num_doc, hashes) | jamais |
| `enregistrement` (+ partitions `_trace_*`, `_transaction_*`) (MS) | registre complet (en-tête + canon) | `TRACE` jamais ; `TRANSACTION` après archive vérifiée |
| `signature` (+ partitions) (MS) | N signatures par enregistrement | comme l'enregistrement |
| `ticket`, `ticket_ligne`, `ticket_tva`, `ticket_remise` (MS, AR) | projections des tickets (ventes, annulations, retours) | `TRANSACTION` |
| `reglement` (MS) | encaissements (règlements, y compris négatifs) | `TRANSACTION` |
| `facture`, `facture_ticket` (MS) | factures et liens vers les tickets | `TRANSACTION` |
| `justificatif_provisoire` (**ajout** : projection du type MS § 3.4.2, mêmes conventions que `ticket`) | projection des additions et pré-notes | `TRANSACTION` |
| `paiement_tentative` (MS) | tentatives de paiement électronique | `TRANSACTION` |
| `impression` (MS) | originaux, duplicatas, envois, échecs | `TRANSACTION` (le JET miroir `DUPLICATA` / `ECHEC_IMPRESSION` reste, § 6.3) |
| `session_caisse` (MS) | ouvertures, mouvements d'espèces, comptages, fermetures | `TRANSACTION` (miroirs JET conservés) |
| `jet` (MS) | projection du JET | jamais |
| `cloture`, `cloture_ventilation`, `cloture_inclusion`, `cloture_plage`, `cloture_source_manquante` (MS, CL) | clôtures et grands totaux | jamais |
| `archive`, `archive_horodatage`, `archive_couverture`, `archive_depot` (MS, AR) | archives, horodatages, couverture, dépôts | jamais |
| `ancrage` (MS) | ancrages quotidiens RFC 3161 | jamais |
| `export_journal`, `ereporting_lot`, `einv_transmission` (MS) | projections des types `EXPORT`, `EREPORTING_LOT`, `EINV_TRANSMISSION` | jamais |
| `quarantaine` (MS) | lots refusés tels que reçus (fork, signature invalide) | jamais (preuve d'expertise) |
| `tete_chaine`, `tete_compteur` (**ajout**) | registres monotones des compteurs (§ 2.5) | jamais ; mise à jour vers l'avant seulement |

**SQLite (poste, fichier `fiscal-<source>-<exercice>.db`, MS § 3.7)** : `source`, `certificat`, `politique`, `enregistrement`, `signature`, `ticket`, `ticket_ligne`, `ticket_tva`, `ticket_remise`, `reglement`, `justificatif_provisoire`, `paiement_tentative`, `impression`, `jet`, `session_caisse`, `cloture`, `cloture_ventilation`, `cloture_inclusion`, `cloture_plage` (CL), `accuse` (ACK serveur), et **ajouts** : `segment_genese` (report de tête d'un segment, § 3.12), `ref_version` et `ref_jeu` (copie locale versionnée du référentiel, § 2.3). Aucune n'est mutable. Le fichier formation (`ecole-<source>.db`, sources `F-*`) a **le même schéma** et les mêmes protections ; sa conservation suit CL **D-CLO-09** (option par défaut proposée, appliquée en attendant la décision : 10 ans, série d'archives `ecole-` séparée, AR § 4.3).

### 2.3 Données de référence mutables, versionnées (catégorie B)

Règles communes (reprennent MS § 3.5 et les précisent) :
1. **Jamais d'`UPDATE` en place** : chaque modification insère `(id, version, valide_depuis, actif, contenu…, hash_contenu SHA-512, auteur, jet_source_id, jet_seq)` ; `version` = précédente + 1, allouée sous verrou `SELECT … FOR UPDATE` sur la dernière version de l'objet (contrainte `UNIQUE (id, version)`, trigger de contiguïté identique à celui des chaînes, § 3.9). La suppression est une version `actif = false`.
2. **Dans la même transaction**, un JET `PARAM_MODIFIE` (ou `PARAM_FISCAL_MODIFIE`) est scellé dans la chaîne `SRV-<etab>` (ou `SRV-A` pour l'assujetti) avec `{domaine, table, id, version, hash_contenu, resume_diff, auteur, validateurs}` ; la ligne de version cite ce JET (`jet_source_id, jet_seq`). Un trigger différé refuse une version sans JET correspondant (§ 3.9).
3. Le poste reçoit un **jeu de référentiel** identifié par son hash (Merkle SHA-512 des `hash_contenu` triés), l'insère dans `ref_version` / `ref_jeu` (ajout seul), puis scelle `REFERENTIEL_APPLIQUE {hash_jeu}` **avant** de l'utiliser.
4. Les tickets **recopient** libellé, prix, taux, unité, catégorie et citent `article_version` (MS § 3.4.1) : une modification ultérieure n'a aucun effet rétroactif.

| Domaine (`domaine` du JET) | Table de versions | Effet | Code JET | Particularités |
|---|---|---|---|---|
| `CATALOGUE` | `referentiel.article_version` (MS) | immédiat (après `REFERENTIEL_APPLIQUE` sur le poste) | `PARAM_MODIFIE` | libellé obligatoire (LNE exig. 3) |
| `PRIX` | `article_version` (prix) ; `regle_prix_version` (**ajout** : promotions, listes de prix) | immédiat | `PARAM_MODIFIE` | un prix modifié **à la volée** en caisse n'est pas un changement de référentiel : JET `PRIX_MODIFIE` (§ 6.4) |
| `TVA` | `taux_tva_version` (MS) | au **jour métier suivant** (ou date d'effet légale) | `PARAM_FISCAL_MODIFIE` | double validation [D-10] |
| `MOYEN_PAIEMENT` | `moyen_paiement_version` (MS) | immédiat ; retrait d'un moyen : au jour métier suivant | `PARAM_MODIFIE` | `rendu_autorise` (CL § 3.4) |
| `UTILISATEUR` | `utilisateur_version` (MS) | immédiat | `PARAM_MODIFIE` | identité et rattachement seulement ; **aucun secret** (voir ci-dessous) |
| `DROITS` | `role_version` (MS) + `attribution_role_version` (**ajout** : utilisateur ↔ rôle ↔ établissement) | immédiat | `PARAM_MODIFIE` ; `PARAM_FISCAL_MODIFIE` pour les droits « fiscaux » (annulation, paramètres fiscaux, purge) | séparation des tâches : un utilisateur ne valide pas sa propre élévation |
| `ETABLISSEMENT`, `POSTE` | `etablissement_version`, `poste_version` (MS) | jour métier suivant | `PARAM_FISCAL_MODIFIE` (SIRET, adresse, fuseau, mentions) | recopiés dans les tickets (autoportance) |
| `PARAMETRE` | `parametre_version` (MS, colonne `fiscal`) | fiscal : jour métier suivant ; sinon immédiat | selon `fiscal` | seuils de ce document (§ 6.4, D-INA-06) = paramètres **fiscaux** |
| `EXERCICE` | `exercice_version` (CL) | — | `PARAM_FISCAL_MODIFIE` + `EXERCICE_DEFINI` | CL § 4.5 |
| `HORLOGE` | (pas de table : action système) | — | `HEURE_CORRIGEE`, `HORLOGE_ANOMALIE` | MS § 6.5 |
| `POSTE_LOCAL` | `ref_version` locale (imprimante, tiroir, afficheur) | immédiat | `PARAM_MODIFIE` (chaîne du poste) | sans effet fiscal, mais tracé (un tiroir reconfiguré peut s'ouvrir sans vente) |

**Secrets d'authentification** (code PIN, empreinte de mot de passe, identifiant de badge) : ils ne doivent ni être conservés 10 ans ni figurer dans un enregistrement scellé. Ils vivent dans une table **technique** mutable (`technique.credential`, § 2.4), et chaque changement produit un JET `SECRET_UTILISATEUR_MODIFIE {utilisateur, nature, par}` **sans la valeur**. Algorithme de dérivation des secrets : **[D-INA-08]** (Argon2id RFC 9106 proposé ; il n'est pas couvert par l'ADR 0001, qui ne traite que des fonctions d'intégrité et d'authenticité : addendum à l'ADR à prévoir).

### 2.4 Tables techniques mutables autorisées (catégorie C)

| Base | Table | Contenu | Pourquoi mutable | Reconstruction / garde-fou |
|---|---|---|---|---|
| PG `technique` | `job_etat` (MS) | dernier succès des tâches | état opérationnel | depuis le JET |
| PG `technique` | `archive_tache` (AR) | file d'archivage | état de file | depuis le JET (`ARCHIVE*`) |
| PG `technique` | `credential` (**ajout**) | secrets d'authentification | les secrets ne se conservent pas et changent | changement tracé au JET (`SECRET_UTILISATEUR_MODIFIE`) |
| PG `technique` | `session_http` (**ajout**) | jetons de session back-office | éphémère | — |
| PG `technique` | `panier_web` (**ajout**) | paniers e-commerce non payés | non fiscal tant qu'aucun justificatif n'est émis (§ 4.1) | abandon d'un panier payé impossible : le paiement déclenche le ticket |
| PG `technique` | `alerte` (**ajout**) | alertes en cours (acquittement) | état d'IHM | depuis le JET |
| SQLite `technique.db` (fichier séparé, MS § 3.7) | `sync_etat` | dernier seq acquitté | curseur de file | depuis `accuse` |
| SQLite `technique.db` | `arret_propre` | drapeau d'arrêt propre | détection d'arrêt anormal | absence = arrêt anormal (sûr par défaut) |
| SQLite `technique.db` | `reserve_disque` | fichier de lest | exploitation | — |
| SQLite `technique.db` | `commande_ouverte`, `commande_ligne` (**ajout**) | paniers, tables ouvertes, ventes en attente | non fiscales tant qu'aucun justificatif n'est émis (§ 4.1) | suppressions tracées au JET ; jamais effacées par un Z (CL § 5.3) |
| SQLite `technique.db` | `cache_etat` (CL § 6.1) | état de la machine à états de la source | cache | recalculé au démarrage depuis la chaîne |
| SQLite `technique.db` | `file_impression` (**ajout**) | travaux d'impression en attente | file | chaque impression est tracée par `IMPRESSION` |
| Fichier (hors SQLite) | `incidents.ring` (MS § 6.3) | anneau de 4 Mo d'incidents chaînés SHA-512 | doit rester écrivable quand la base ne l'est plus | recopié au JET au retour à la normale (§ 7.3) |

Règle : **rien** dans la catégorie C n'est lu par `tilo_fiscal::totaux`, par la vérification d'ingestion, par `tilo-verify` ni par le rendu d'un justificatif. La perte totale de `technique.db` ou du schéma `technique` ne perd aucune donnée fiscale (test de chaos § 9.6).

### 2.5 Registre monotone (`fiscal.tete_chaine`, `fiscal.tete_compteur`)

Pourquoi un état mutable au milieu de tables en ajout seul ? Pour que l'allocation des compteurs côté PostgreSQL repose sur un **verrou de ligne** explicite (`SELECT … FOR UPDATE`) et sur une vérification **par la base** de la contiguïté, au lieu d'un verrou consultatif (`pg_advisory_xact_lock(hashtext(…))`, MS § 7.6) qui n'est respecté que si chaque chemin de code pense à le prendre et dont la clé peut entrer en collision.

Règles :
1. Une ligne par source (`tete_chaine`) et par (source, type d'enregistrement) (`tete_compteur`), créée à l'enrôlement avec `dernier_seq = 0` et `dernier_hash = genese_hash`.
2. Seules mises à jour admises : `dernier_seq` +1, `dernier_hash` = hash de l'enregistrement qui vient d'être inséré dans `chaine_index` **dans la même transaction**. Toute autre mise à jour, toute suppression, tout `TRUNCATE` est refusé par trigger. L'application n'a **aucun privilège** direct sur ces tables : la mise à jour est faite par un trigger `AFTER INSERT` sur `chaine_index` (fonction `SECURITY DEFINER` appartenant à `caisse_owner`), le verrouillage par la fonction `fiscal.verrouiller_tete(source_id)`.
3. Le registre est **dérivé** : il doit toujours être égal à `max(seq)` et au hash correspondant dans `chaine_index` (INV-INALT-02). Il ne fait **pas** preuve ; un administrateur qui le falsifierait provoquerait un refus d'insertion ou une anomalie détectée, jamais une fausse preuve.

---
## 3. Défense en profondeur dans les bases

### 3.1 Couches et ce que chacune garantit

| # | Couche | Empêche | Détecte | Contournée par |
|---|---|---|---|---|
| 1 | **API Rust** (`FiscalStore` sans `update`/`delete`, typestate, § 10) | toute modification par le logiciel lui-même | — | un autre programme qui ouvre la base |
| 2 | **Privilèges** (PostgreSQL : application non propriétaire, `REVOKE UPDATE, DELETE, TRUNCATE`) ; **authorizer** SQLite | modification par l'application compromise ou une injection SQL | — | propriétaire, superutilisateur ; accès direct au fichier SQLite |
| 3 | **Triggers** `BEFORE UPDATE/DELETE/TRUNCATE` (PG) et `RAISE(ABORT)` (SQLite) ; triggers de contiguïté | modification accidentelle, même par un rôle privilégié non superutilisateur | — | désactivation des triggers (propriétaire), `session_replication_role = replica` (superutilisateur), `DROP TRIGGER` (SQLite) |
| 4 | **Event trigger DDL** (PG) | `DROP`, `ALTER`, `DISABLE TRIGGER` hors migration signée | — | superutilisateur (`event_triggers = off` **[à vérifier : paramètre disponible depuis PostgreSQL 17]**, mode mono-utilisateur) |
| 5 | **pgaudit** déporté + journal des erreurs SQL | — | toute écriture ou DDL par un autre rôle que l'application ; tentatives refusées | superutilisateur qui coupe la journalisation (l'arrêt lui-même est visible dans le journal déporté) |
| 6 | **Empreinte du schéma** vérifiée au démarrage et périodiquement (PG : catalogue ; SQLite : `sqlite_schema`) | fonctionnement sur un schéma altéré (le poste ou le serveur se bloque) | triggers supprimés ou désactivés, privilèges élargis | modification du binaire (couverte par l'empreinte de version, LNE exig. 21) |
| 7 | **Cryptographie** (chaîne SHA-512, double signature, contre-signature, ancrage, archives WORM) | — | **toute** modification, suppression, insertion, réordonnancement, retour arrière d'enregistrements scellés | rien d'acceptable sans les clés (MS § 2.3) |

Seule la couche 7 fait **preuve** (BOI § 100, § 120, § 140 ; LEG-SECU-01). Les couches 1 à 6 réduisent la probabilité d'altération et rendent toute tentative **visible**. Aucune ne doit être présentée au contrôleur comme une preuve d'inaltérabilité (leçon Pastèque : « l'utilisateur n'a pas accès à la base » n'est pas une garantie).

### 3.2 PostgreSQL : rôles et privilèges

| Rôle | LOGIN | Propriétaire de | Droits | Usage |
|---|---|---|---|---|
| `caisse_owner` | **NOLOGIN** | schémas `fiscal`, `referentiel`, `technique`, toutes les tables, fonctions, triggers | tous (en tant que propriétaire) | jamais utilisé directement |
| `caisse_migration` | LOGIN (outil de migration seul, mot de passe en coffre, accès réseau restreint) | — (membre de `caisse_owner`, `NOINHERIT` : doit faire `SET ROLE caisse_owner` explicitement, journalisé) | DDL sous `caisse.migration = on` | migrations signées, création anticipée des partitions, purge |
| `caisse_app` | LOGIN (serveur applicatif, certificat client) | rien | `SELECT, INSERT` sur `fiscal.*` (sauf registres monotones) et `referentiel.*` ; `SELECT, INSERT, UPDATE, DELETE` sur `technique.*` ; `EXECUTE` sur les fonctions listées | serveur de stockage, ingestion, postes virtuels web |
| `caisse_lecture` | LOGIN | rien | `SELECT` sur `fiscal.*`, `referentiel.*` et les vues de consultation | back-office (lecture), **administration fiscale** (TECH-ACCES-01) |
| `caisse_auditeur` | NOLOGIN | rien | rôle d'audit objet de `pgaudit` (§ 3.7) | journalisation seulement |

Règles :
1. **Aucun** rôle applicatif n'est superutilisateur, propriétaire, `BYPASSRLS`, `CREATEROLE` ni `REPLICATION`.
2. `REVOKE UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER` explicites sur toutes les tables fiscales **et sur chaque partition** (l'accès direct à une partition contrôle les privilèges de la partition, pas ceux de la table mère) ; privilèges par défaut (`ALTER DEFAULT PRIVILEGES FOR ROLE caisse_owner`) pour couvrir les partitions futures.
3. `synchronous_commit` forcé à `on` pour `caisse_app` (`ALTER ROLE … SET`) et `REVOKE SET ON PARAMETER synchronous_commit, session_replication_role FROM PUBLIC` **[à vérifier : `GRANT/REVOKE SET ON PARAMETER` disponible depuis PostgreSQL 15 ; `synchronous_commit` est modifiable par tout utilisateur par défaut]**. Contrôle au démarrage du serveur : `fsync = on`, `full_page_writes = on`, `synchronous_commit = on` (sinon refus de démarrer, JET `ANOMALIE_INTEGRITE {nature: CONFIGURATION}`).
4. Partitions créées **à l'avance** (24 mois) par `caisse_migration` ; alerte si moins de 3 mois de partitions restent (pas de DDL par l'application).

### 3.3 Triggers d'interdiction et de contiguïté

- `fiscal.interdit()` (MS § 3.6) sur **chaque** table des schémas `fiscal` et `referentiel` : `BEFORE UPDATE OR DELETE … FOR EACH ROW` et `BEFORE TRUNCATE … FOR EACH STATEMENT`. Les triggers de ligne d'une table partitionnée sont clonés sur ses partitions ; les triggers d'instruction `TRUNCATE` sont créés **en plus sur chaque partition** par la migration (`fiscal.proteger_partition`, migration 0009) : vérifié sur PostgreSQL 18, ils ne sont pas clonés.
- **Aucun ajout tardif** (migration 0009, `t_conforme`) : une ligne d'`enregistrement` ou une signature `EMETTEUR` n'est admise que dans la transaction qui ajoute sa position à `chaine_index`, une seule fois et avec les mêmes valeurs ; une sur-signature ou un témoin ultérieur exige une clé de source serveur.
- **Contiguïté** (`fiscal.controler_contiguite()`, `BEFORE INSERT` sur `chaine_index`) : sous le verrou de la ligne `tete_chaine`, exige `NEW.seq = dernier_seq + 1`, `NEW.prev_hash = dernier_hash`, `NEW.num_doc = dernier_num_doc(type) + 1`, `NEW.prev_type_hash = dernier_hash_type(type)` (ou NULL si premier de son type).
- **Avancement du registre** (`fiscal.avancer_tete()`, `AFTER INSERT` sur `chaine_index`).
- **Monotonie du registre** (`fiscal.tete_monotone()`, `BEFORE UPDATE` sur `tete_chaine` / `tete_compteur`).
- **Présence des signatures** (MS § 3.6, trigger de contrainte différé, inchangé).
- **Version de référentiel tracée** (`referentiel.exiger_jet()`, trigger de contrainte différé sur chaque `*_version`) : le JET cité existe, est `PARAM_MODIFIE` ou `PARAM_FISCAL_MODIFIE`, et son détail porte le même `hash_contenu`.
- **Miroir JET** (`fiscal.exiger_miroir()`, trigger de contrainte différé sur `chaine_index` pour les types à miroir, § 6.3) : l'enregistrement miroir existe dans la même transaction.

### 3.4 Event trigger DDL (complète MS § 3.6)

La liste de MS est complétée par : `CREATE TRIGGER`, `CREATE TABLE` (dans `fiscal` et `referentiel`), `DROP INDEX`, `ALTER INDEX`, `CREATE POLICY`, `ALTER POLICY`, `DROP POLICY`, `GRANT`, `REVOKE`, `ALTER DEFAULT PRIVILEGES`, `COMMENT` (sur les objets fiscaux), `SECURITY LABEL`, `DROP EVENT TRIGGER` et `ALTER EVENT TRIGGER` **[à vérifier : liste exacte des commandes qui déclenchent `ddl_command_start` ; `ALTER ROLE` et les objets globaux ne sont pas couverts par les event triggers]**. Un second event trigger sur `sql_drop` journalise tout objet supprimé (même en migration) dans le journal `pgaudit` et le fait inscrire au JET par la migration (`MIGRATION_SCHEMA`).

### 3.5 RLS (sécurité au niveau des lignes)

L'inaltérabilité ne repose **pas** sur la RLS (elle est redondante avec les privilèges et contournée par le propriétaire). La RLS est **optionnelle** et sert à la **confidentialité** : restreindre la lecture du back-office d'un établissement à ses propres sources (`FORCE ROW LEVEL SECURITY`, politique `USING (etab_id = current_setting('caisse.etab'))`). Le rôle `caisse_lecture` de l'administration fiscale lit **tout** (aucune politique restrictive, LEG-DATA-04) **[D-INA-13]**.

### 3.6 Paramètres de session dangereux

`session_replication_role = replica` désactive les triggers ordinaires : réservé au superutilisateur (ou à un rôle auquel on a accordé `SET` sur ce paramètre) ; jamais accordé. Le contrôle d'empreinte (§ 3.8) vérifie qu'aucun trigger fiscal n'est en mode `ENABLE REPLICA` ou `DISABLE` (`pg_trigger.tgenabled = 'O'` exigé).

### 3.7 pgaudit et journaux

- `pgaudit.log = 'ddl, role, misc_set'` pour tous les rôles ; `pgaudit.log = 'write, ddl, role, misc_set'` pour tout rôle autre que `caisse_app` (`ALTER ROLE … SET pgaudit.log`) ; audit objet via `pgaudit.role = 'caisse_auditeur'` avec `GRANT UPDATE, DELETE ON <tables fiscales> TO caisse_auditeur` (le rôle d'audit ne sert qu'à désigner les objets audités) ; `log_min_error_statement = error` pour journaliser les tentatives **refusées** (pgaudit ne journalise que les instructions exécutées).
- Journaux envoyés **hors du serveur** (syslog TLS vers un collecteur à accès séparé). Un **observateur** (tâche du serveur) lit le collecteur et inscrit au JET `ACCES_BASE_ANORMAL {role, commande, objet, horodatage_journal}` toute écriture, DDL ou tentative refusée sur un objet fiscal par un autre rôle que `caisse_app` hors migration déclarée.
- Version : pgaudit pour PostgreSQL 18 **[à vérifier]** (MS § 3.6 : pgaudit 19 non trouvé).

### 3.8 Empreinte du schéma (PostgreSQL et SQLite)

Chaque version du logiciel embarque l'**empreinte SHA-512 attendue** d'une description canonique du schéma fiscal : tables, colonnes, contraintes, index uniques, triggers (définition et état activé), fonctions fiscales (`prosrc` et `prosecdef`), event triggers, privilèges (`relacl`), propriétaires. Calcul au démarrage, toutes les heures sur le serveur et avant chaque clôture ou archive. Écart → JET `ANOMALIE_INTEGRITE {nature: SCHEMA, attendu, obtenu, differences}`, **blocage** des écritures fiscales (§ 7) jusqu'à intervention (`INTERVENTION_TECHNIQUE`). Sur SQLite, l'empreinte porte sur le contenu de `sqlite_schema` (texte `sql` normalisé), `PRAGMA application_id` et `user_version`.

**Mise en œuvre côté serveur** : `DepotPg::controler_demarrage` (`tilo-store-pg`, module `demarrage`) contrôle en lecture seule les paramètres du § 3.2 règle 3, le rôle de connexion et ses droits, l'état des triggers (partitions comprises), le registre monotone comparé à la chaîne (INV-INALT-02) et l'empreinte du schéma. Chaque anomalie est typée et porte sa `nature` et sa suite : `CONFIGURATION` (paramètre ou rôle) refuse le démarrage, `SCHEMA` et `INVARIANT` bloquent les écritures fiscales. L'appelant inscrit le JET et applique la suite. L'empreinte couvre `fiscal` et `referentiel` ; elle exclut les partitions, créées au fil du temps (leurs triggers et leurs droits sont contrôlés à part), et le nom du propriétaire, propre à l'installation. Elle vaut pour PostgreSQL 18 et se recalcule avec chaque migration de ces schémas (test `demarrage::schema_attendu`).

### 3.9 DDL PostgreSQL (complète MS § 3.6 et CL § 14.1, mêmes conventions)

```sql
-- ===================== Registres monotones (§ 2.5) =====================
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
  IF TG_TABLE_NAME = 'tete_chaine'
     AND current_setting('caisse.blocage', true) = NEW.source_id
     AND NEW.dernier_seq = OLD.dernier_seq AND NEW.dernier_hash = OLD.dernier_hash THEN
    RETURN NEW;                                    -- seul changement admis hors avancement : bloquee
  END IF;
  IF current_setting('caisse.avance_tete', true) IS DISTINCT FROM
     (NEW.source_id || ':' || (SELECT max(seq) FROM fiscal.chaine_index
                               WHERE source_id = NEW.source_id)) THEN
    RAISE EXCEPTION 'registre monotone % : mise à jour hors avancement de chaîne', TG_TABLE_NAME;
  END IF;
  IF TG_TABLE_NAME = 'tete_chaine' AND
     (NEW.dernier_seq <> OLD.dernier_seq + 1 OR NEW.bloquee <> OLD.bloquee) THEN
    RAISE EXCEPTION 'tete_chaine : avance d''un pas seulement';
  END IF;
  IF TG_TABLE_NAME = 'tete_compteur' AND NEW.dernier_num_doc <> OLD.dernier_num_doc + 1 THEN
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

-- ===================== Contre-passation : projections complétées (§ 4.8) =====================
ALTER TABLE fiscal.ticket                          -- intégré directement au DDL de MS avant production
  ADD COLUMN type_correction TEXT CHECK (type_correction IN
       ('ANNULATION_TOTALE','RETOUR_PARTIEL','RETOUR_ECHANGE','CORRECTION_REGLEMENT','REEMISSION')),
  ADD COLUMN ref_hash BYTEA CHECK (ref_hash IS NULL OR octet_length(ref_hash) = 64),
  ADD COLUMN lien_source_id TEXT, ADD COLUMN lien_seq BIGINT,   -- échange : RETOUR <-> VENTE
  ADD COLUMN responsable_id TEXT,
  ADD COLUMN motif_code TEXT,
  ADD CONSTRAINT ck_signe CHECK ((nature = 'VENTE' AND total_ttc >= 0)
                              OR (nature IN ('ANNULATION','RETOUR') AND total_ttc <= 0)),
  ADD CONSTRAINT ck_correction CHECK ((nature = 'VENTE') = (type_correction IS NULL
                                       OR type_correction = 'REEMISSION')),
  ADD CONSTRAINT ck_ref_hash CHECK ((ref_seq IS NULL) = (ref_hash IS NULL)),
  ADD CONSTRAINT ck_motif_code CHECK (nature = 'VENTE' OR motif_code IS NOT NULL);
ALTER TABLE fiscal.ticket_ligne
  ADD COLUMN ref_num INTEGER,                      -- n° de ligne de l'original (retour, annulation)
  ADD COLUMN prix_modifie BOOLEAN NOT NULL DEFAULT false,
  ADD COLUMN prix_reference BIGINT;                -- PU du référentiel si prix modifié à la volée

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

-- ===================== JET : projection complétée (§ 6.2) =====================
ALTER TABLE fiscal.jet
  ADD COLUMN code_v SMALLINT NOT NULL DEFAULT 1,   -- version du catalogue des codes
  ADD COLUMN responsable_id TEXT,
  ADD COLUMN session_seq BIGINT,
  ADD COLUMN refs JSONB NOT NULL DEFAULT '[]',     -- [{source_id, seq, hash}] enregistrements liés
  ADD COLUMN miroir_de_seq BIGINT,                 -- seq de l'enregistrement métier reflété (§ 6.3)
  ADD COLUMN date_metier DATE NOT NULL, ADD COLUMN horodatage TIMESTAMPTZ NOT NULL,
  ADD CONSTRAINT ck_code CHECK (code ~ '^[A-Z][A-Z0-9_]{2,39}$');
CREATE INDEX jet_code_idx ON fiscal.jet (code, horodatage);
CREATE INDEX jet_gravite_idx ON fiscal.jet (gravite, horodatage) WHERE gravite <> 'INFO';

-- Vue de consultation (lecture seule, rôle caisse_lecture) : JET lisible, avec la preuve
CREATE VIEW fiscal.v_jet AS
  SELECT j.source_id, j.seq, ci.num_doc AS numero_jet, j.horodatage, j.date_metier, j.code,
         j.gravite, j.operateur_id, j.responsable_id, j.details, j.refs, ci.hash,
         e.version_logicielle
    FROM fiscal.jet j
    JOIN fiscal.chaine_index ci USING (source_id, seq)
    JOIN fiscal.enregistrement e ON e.source_id = j.source_id AND e.seq = j.seq
                                AND e.classe = 'TRACE' AND e.mois = j.mois;

-- ===================== Miroirs obligatoires (§ 6.3) =====================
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

-- ===================== Référentiel : version tracée et contiguë =====================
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

-- ===================== Interdictions (rappel MS § 3.6, appliqué à TOUTES les tables) ==========
-- Généré par la migration pour chaque table et chaque partition des schémas fiscal et referentiel
-- (sauf tete_chaine / tete_compteur, couvertes ci-dessus) :
--   CREATE TRIGGER t_no_upd_del BEFORE UPDATE OR DELETE ON <t> FOR EACH ROW
--     EXECUTE FUNCTION fiscal.interdit();
--   CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON <t> FOR EACH STATEMENT
--     EXECUTE FUNCTION fiscal.interdit();
--   REVOKE UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER ON <t> FROM PUBLIC, caisse_app, caisse_lecture;
ALTER DEFAULT PRIVILEGES FOR ROLE caisse_owner IN SCHEMA fiscal, referentiel
  REVOKE UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER ON TABLES FROM PUBLIC;
ALTER DEFAULT PRIVILEGES FOR ROLE caisse_owner IN SCHEMA fiscal, referentiel
  GRANT SELECT, INSERT ON TABLES TO caisse_app;
ALTER DEFAULT PRIVILEGES FOR ROLE caisse_owner IN SCHEMA fiscal, referentiel
  GRANT SELECT ON TABLES TO caisse_lecture;

-- ===================== Paramètres =====================
ALTER ROLE caisse_app SET synchronous_commit = 'on';
ALTER ROLE caisse_app SET default_transaction_isolation = 'read committed';  -- le verrou de tête sérialise
ALTER ROLE caisse_app SET lock_timeout = '5s';     -- pas d'attente infinie sur une tête verrouillée
REVOKE SET ON PARAMETER session_replication_role FROM PUBLIC;   -- [à vérifier, § 3.2]
```

Remarques :
- Le cumul des retours est contrôlé **avant** scellement par l'application (même transaction, sous le verrou de la tête de la source émettrice) ; la vue `v_cumul_corrections` sert au serveur pour détecter les dépassements **inter-sources** (§ 4.4).
- Isolement `READ COMMITTED` suffit : toute écriture d'une source passe par le verrou de sa ligne `tete_chaine`, ce qui sérialise les transactions d'une même source ; deux sources différentes n'entrent jamais en conflit. MS § 7.2 envisageait `SERIALIZABLE` ou un verrou consultatif : remplacé (§ 11).

### 3.10 SQLite (poste) : configuration

| Réglage | Valeur | Rôle |
|---|---|---|
| `PRAGMA journal_mode` | `WAL` | lecteurs non bloquants ; validation atomique par trame de validation |
| `PRAGMA synchronous` | `FULL` | en mode WAL, `FULL` synchronise le WAL à **chaque** validation : une transaction validée survit à une coupure de courant (`NORMAL` ne le garantit pas) |
| `PRAGMA foreign_keys` | `ON` | références (signatures → enregistrement, lignes → ticket) |
| `PRAGMA recursive_triggers` | `ON` | sans lui, `INSERT OR REPLACE` supprime une ligne sans déclencher le trigger d'interdiction de `DELETE` |
| `PRAGMA trusted_schema` | `OFF` | les triggers et vues ne peuvent pas appeler de fonctions applicatives non sûres (un schéma modifié ne peut pas détourner l'application) |
| `PRAGMA cell_size_check` | `ON` | détection précoce de pages corrompues |
| `PRAGMA secure_delete` | `ON` (MS) | sans effet sur les tables fiscales (aucune suppression) ; utile pour `technique.db` |
| `PRAGMA locking_mode` | `EXCLUSIVE` **[D-INA-03]** | une fois le premier verrou d'écriture pris, aucun autre processus (ex. `sqlite3` en ligne de commande) ne peut ouvrir le fichier tant que la caisse tourne ; en WAL, supprime aussi la mémoire partagée `-shm` |
| `PRAGMA application_id` | constante du projet | identifie un fichier fiscal (refus d'ouvrir un autre fichier) |
| `PRAGMA user_version` | version du schéma | contrôle de migration |
| `SQLITE_DBCONFIG_DEFENSIVE` | activé (`rusqlite::Connection::set_db_config`) | interdit `writable_schema`, l'écriture directe dans `sqlite_schema` et les modifications « bas niveau » de la base depuis SQL |
| `SQLITE_DBCONFIG_TRUSTED_SCHEMA` | désactivé | équivalent de `trusted_schema = OFF` au niveau connexion |
| Authorizer | installé (§ 3.11) | refus des instructions interdites avant exécution |
| Droits du fichier | propriétaire = compte de service de la caisse ; `caisse-signer` sous un autre compte ; aucun droit pour l'utilisateur de session | réduit les accès directs (sans les empêcher pour root) |
| Point de contrôle | `wal_checkpoint(TRUNCATE)` à l'arrêt propre | WAL borné |

### 3.11 SQLite : authorizer (couche 2 du poste)

L'application installe un authorizer (`rusqlite`, fonctionnalité Cargo `hooks`) sur **toutes** ses connexions au fichier fiscal :
- refuse `SQLITE_UPDATE` et `SQLITE_DELETE` sur toute table fiscale ;
- refuse `SQLITE_DROP_*`, `SQLITE_ALTER_TABLE`, `SQLITE_CREATE_TRIGGER`, `SQLITE_DROP_TRIGGER`, `SQLITE_PRAGMA` en écriture (sauf liste blanche à l'ouverture), `SQLITE_ATTACH`, `SQLITE_DETACH` ;
- n'autorise `SQLITE_INSERT` que sur les tables fiscales et pendant une transaction ouverte par `FiscalStore` ;
- les migrations utilisent une connexion **distincte**, ouverte par le binaire de migration signé, qui inscrit `MIGRATION_SCHEMA` au JET.

Réalisé dans `tilo-store-local` (`schema::garde`) : refus d'`UPDATE` / `DELETE` sur les tables fiscales, de tout DDL, d'`ATTACH` / `DETACH` et des `PRAGMA` qui affaibliraient les triggers ; levée pour le seul `VACUUM INTO` de la sauvegarde. Reste à faire : restriction des `INSERT`, liste blanche complète des `PRAGMA`, connexion de migration distincte (la garde est posée après les migrations, sur la même connexion).

### 3.12 DDL SQLite (complète MS § 3.7)

```sql
-- Report de tête d'un segment (fichier par exercice, MS § 3.7) : une seule ligne, insérée à la création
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

-- Projections complétées (mêmes colonnes que PostgreSQL § 3.9)
-- ticket : + type_correction, ref_hash, lien_seq, responsable_id, motif_code,
--          CHECK signe et cohérence (identiques à PG)
-- ticket_ligne : + ref_num, prix_modifie, prix_reference
-- jet : + code_v, responsable_id, session_seq, refs (TEXT JSON), miroir_de_seq,
--       date_metier, horodatage_ms

-- Référentiel local versionné (ajout seul)
CREATE TABLE ref_version (domaine TEXT NOT NULL, objet_id BLOB NOT NULL, version INTEGER NOT NULL,
  contenu BLOB NOT NULL, hash_contenu BLOB NOT NULL CHECK (length(hash_contenu) = 64),
  PRIMARY KEY (domaine, objet_id, version)) STRICT, WITHOUT ROWID;
CREATE TABLE ref_jeu (jeu_hash BLOB PRIMARY KEY CHECK (length(jeu_hash) = 64),
  recu_le_ms INTEGER NOT NULL, applique_seq INTEGER,            -- seq du JET REFERENTIEL_APPLIQUE
  membres BLOB NOT NULL) STRICT;                                 -- liste canonique (domaine, id, version)

-- Interdictions : générées par la migration pour CHAQUE table du fichier fiscal
-- (source, certificat, politique, enregistrement, signature, ticket, ticket_ligne, ticket_tva,
--  ticket_remise, reglement, justificatif_provisoire, paiement_tentative, impression, jet,
--  session_caisse, cloture, cloture_ventilation, cloture_inclusion, cloture_plage, accuse,
--  segment_genese, ref_version, ref_jeu) :
--   CREATE TRIGGER <t>_no_upd BEFORE UPDATE ON <t> BEGIN SELECT RAISE(ABORT, 'append-only (LEG-INALT-01)'); END;
--   CREATE TRIGGER <t>_no_del BEFORE DELETE ON <t> BEGIN SELECT RAISE(ABORT, 'append-only (LEG-INALT-01)'); END;
-- Exception unique : ref_jeu.applique_seq est renseigné à l'INSERT (la ligne n'est insérée
-- qu'au moment de l'application du jeu, dans la transaction du JET REFERENTIEL_APPLIQUE).
-- SQLite n'a pas de TRUNCATE : « DELETE FROM t » sans WHERE est soumis aux triggers DELETE
-- (l'optimisation de troncature est désactivée dès qu'un trigger DELETE existe).
```

### 3.13 Vérification d'intégrité au démarrage (poste ; serveur analogue)

Avant toute opération fiscale, dans l'ordre (échec → état `BLOQUE`, § 7) :
1. Ouverture avec la configuration du § 3.10 ; contrôle `application_id`, `user_version`.
2. `PRAGMA quick_check` à chaque démarrage ; `PRAGMA integrity_check` complet après un arrêt anormal (absence du drapeau `arret_propre`) et une fois par semaine ; `PRAGMA foreign_key_check`.
3. Empreinte du schéma (§ 3.8) : triggers d'interdiction et de contiguïté présents et identiques.
4. Chaîne : depuis le dernier Z (au moins les 1 000 derniers enregistrements, MS § 6.5) : contiguïté, `prev_hash`, hash recalculé, deux signatures, recoupement projection ↔ canon.
5. Anti-retour arrière : tête locale ≥ dernier ACK serveur (`accuse`) ; tête locale = ou + 1 (signature orpheline, § 5.12) par rapport à l'état de `caisse-signer` ; compteur TPM NV cohérent.
6. Premier enregistrement scellé : JET `DEMARRAGE {arret_anormal, verifications…}` (et, si besoin, `SIGNATURE_ORPHELINE`, `VERSION_LOGICIEL`), puis `VERIFICATION_INTEGRITE {portee: DEMARRAGE, resultat}`.

Côté serveur : mêmes contrôles sur PostgreSQL (configuration § 3.2, empreinte du catalogue, registres monotones = `max(chaine_index)` pour chaque source, têtes ≥ dernier ancrage et ≥ têtes acquittées connues).

### 3.14 Rappel : la preuve reste cryptographique

Un administrateur du poste (root) peut supprimer les triggers SQLite et réécrire le fichier ; un superutilisateur PostgreSQL peut désactiver triggers et event triggers, ou modifier les fichiers de données. Aucune de ces actions ne permet de produire une chaîne **valide** sans les deux clés de la source (ML-DSA-87 non extractible du conteneur, ECDSA P-384 non extractible du TPM, MS § 5.4), et les enregistrements déjà contre-signés, ancrés (RFC 3161) ou archivés en WORM restent la référence. Les couches 1 à 6 garantissent que ces actions sont **anormales, visibles et bloquantes** ; la couche 7 garantit qu'elles sont **prouvables**.

---
## 4. Contre-passation

### 4.1 Périmètre fiscal : où commence l'enregistrement inaltérable ?

Doctrine : BOI § 50 vise « toutes les données liées à une transaction, y compris tout justificatif émis avant, au moment ou après le paiement » et les « traces des modifications et corrections » ; BOI § 130 précise que la sécurisation vise « l'enregistrement de toute saisie et modification, quel que soit l'utilisateur » ; LNE exig. 3 : données enregistrées dès qu'un justificatif peut être émis ; LNE exig. 9 : distinguer justificatifs avant et après paiement. Leçon Dolibarr : un journal limité aux événements finaux ne trace pas les opérations provisoires.

Décision (`LEG-DATA-03`) :

| État | Fiscal ? | Stockage | Traçabilité |
|---|---|---|---|
| **Panier en cours** (aucun justificatif émis) | non : ce n'est pas encore une transaction | `technique.db` (`commande_ouverte`), mutable | toute **suppression** ou **diminution** de ligne est tracée au JET `LIGNE_SUPPRIMEE` ; tout **abandon** au JET `VENTE_ABANDONNEE` ; tout **prix modifié à la volée** et toute **remise au-delà du seuil** au JET dans la transaction du ticket (§ 6.4). Les ajouts figurent dans le ticket final |
| **Commande ouverte / table / vente en attente** sans justificatif | non | `technique.db` ; jamais effacée par un Z, reportée sur la journée suivante (CL § 5.3) | idem ; une ligne **déjà envoyée en préparation** (cuisine, bar) puis supprimée est tracée **immédiatement** (pas d'agrégation) |
| **Addition / pré-note remise au client** (avant paiement) | **oui** | enregistrement `JUSTIFICATIF_PROVISOIRE` (MS § 3.4.2), scellé **avant** impression | toute modification ultérieure de la commande produit un nouveau `JUSTIFICATIF_PROVISOIRE` qui référence le précédent ; le ticket final référence le ou les provisoires |
| **Ticket validé** (paiement enregistré) | **oui** | `TICKET` scellé | toute correction est une **contre-passation** (§ 4.2) |
| Facture | oui | `FACTURE` (MS § 3.4.3) ; une facture erronée se corrige par une **facture d'avoir** (série `FACTURE`), jamais par modification ; elle ne change pas les tickets ni le CA (CL § 3.1) | JET `CONTRE_PASSATION` pour une facture d'avoir |

Agrégation des suppressions de panier **[D-INA-12]** : pour limiter le volume (≈ 6 Ko par enregistrement signé, MS § 11.1), les suppressions de lignes d'un panier **jamais présenté au client** sont regroupées en **un seul** JET `LIGNE_SUPPRIMEE {lignes:[…]}` scellé dans la transaction du ticket ou de l'abandon ; une coupure de courant avant validation perd ces suppressions (le panier n'a jamais été fiscal). Les suppressions sur une commande ayant fait l'objet d'un justificatif provisoire ou d'un envoi en préparation sont tracées **immédiatement**, une par action. **[à vérifier auprès du certificateur : suffisance de cette granularité au regard de BOI § 130]**.

### 4.2 Typologie des documents correctifs

Tous sont des enregistrements `TICKET` (sauf mention), numérotés dans le **même compteur** que les ventes (`num_doc(TICKET)` de la source émettrice) : la série des justificatifs est continue, ventes et corrections mêlées.

| Cas | Document | `nature` / `type_correction` | Contenu | Règlements | Droit requis |
|---|---|---|---|---|---|
| Erreur sur un ticket **avant validation** | aucun (panier) | — | — | — | caissier ; JET `LIGNE_SUPPRIMEE` |
| **Annulation totale** d'un ticket validé | ticket d'annulation | `ANNULATION` / `ANNULATION_TOTALE` | inverse **exact** de l'original : mêmes lignes (`ref_num`), quantités opposées, mêmes PU, taux, remises, TVA ; `total_ttc = −total_ttc(original)` | remboursement par le(s) moyen(s) d'origine ou autre moyen motivé (règlements négatifs) | responsable si hors journée de l'original ou au-delà du seuil [D-INA-06] |
| **Annulation partielle / retour** de marchandise | ticket de retour | `RETOUR` / `RETOUR_PARTIEL` | lignes de l'original retournées (`ref_num`), quantités négatives, PU, remise au prorata et taux **recopiés de l'original** | remboursement (négatif) ou bon d'avoir (`AVOIR_EMIS`, négatif) | caissier habilité « retours » ; responsable au-delà du seuil |
| **Avoir** (bon d'achat remis au client) | ticket de retour réglé par `AVOIR_EMIS` | `RETOUR` / `RETOUR_PARTIEL` | idem retour | `AVOIR_EMIS` ; utilisation ultérieure = règlement `AVOIR_UTILISE` d'une `VENTE` (CL § 3.2) ; le bon est identifié par le numéro du ticket de retour (pas de compteur distinct) | idem retour |
| **Remboursement** | règlement négatif du ticket de correction | — | — | moyen réel (espèces, CB avec référence TPE) ; un remboursement CB passe par une `PAIEMENT_TENTATIVE` comme un encaissement | — |
| **Échange** | deux tickets liés | `RETOUR` / `RETOUR_ECHANGE` puis `VENTE` | le retour et la vente se citent (`lien`) ; jamais un ticket mixte de signe indéterminé (CL § 3.2) | solde réglé sur la `VENTE` (ou remboursé sur le `RETOUR`) | idem retour |
| **Correction de moyen de paiement** | annulation + ré-émission (voie retenue par CL § 3.2) | `ANNULATION` / `CORRECTION_REGLEMENT` puis `VENTE` / `REEMISSION` (`ref` = original) | la ré-émission recopie les lignes de l'original, avec le bon moyen ; une **nature** dédiée à CA nul reste l'option ouverte CL **D-CLO-05** (défaut proposé : non au MVP), sans effet sur cette valeur de `type_correction` | — | responsable |
| **Réémission** après une annulation erronée | nouvelle vente | `VENTE` / `REEMISSION` (`ref` = l'annulation) | copie de l'original | normal | responsable |
| **Facture d'avoir** | `FACTURE` négative | — | référence la facture d'origine et, le cas échéant, le ticket de correction | — | back-office habilité |
| **Erreur sur un mouvement d'espèces** | `MOUVEMENT_ESPECES` inverse | `nature` identique, montant opposé, `ref` | — | — | responsable |
| **Erreur sur un comptage / une session close** | aucune correction de la session | mention au comptage de la session suivante ou mouvement motivé (CL § 11) | — | — | — |
| **Clôture erronée** | aucune | la clôture reste ; JET `ANOMALIE_INTEGRITE` signé par un responsable (CL § 11) | — | — | — |

### 4.3 Règles (vérifiées avant scellement et à l'ingestion ; INV-05 renforcé, INV-INALT-05/06)

1. **Référence obligatoire** à l'original : `ref = {source_id, seq, numero, hash}` ; l'original doit exister, être un `TICKET` de nature `VENTE` (ou `REEMISSION`), du **même assujetti**, en mode `REEL`. Pour un retour : chaque ligne porte `ref_num` (numéro de ligne de l'original).
2. **Signes** : `ANNULATION` et `RETOUR` ont `total_ttc ≤ 0`, quantités ≤ 0 ; `VENTE` ≥ 0 (CL § 3.2) ; une ligne de retour a un **PU positif** et une **quantité négative** (les totaux de ligne sont négatifs).
3. **Recopie depuis l'original** : libellé, PU, taux de TVA, remise par unité, article et version sont recopiés **du canon scellé de l'original**, jamais du référentiel courant (un changement de prix ou de taux après la vente est sans effet sur le retour) ; la TVA du retour est calculée par la règle d'arrondi unique de `tilo-domain` sur les valeurs recopiées ; pour une annulation totale, la TVA par taux est l'opposé exact de celle de l'original.
4. **Cumul** : pour chaque ligne d'origine, `Σ quantités corrigées ≥ −quantité vendue` ; pour le ticket, `Σ total_ttc des corrections ≥ −total_ttc(original)` ; **au plus une** `ANNULATION` par ticket, et aucune correction après une annulation totale.
5. **Interdiction de corriger une correction** : pas d'annulation d'une `ANNULATION` ni d'un `RETOUR` (le type Rust ne l'expose pas, § 10.3) ; une annulation erronée se corrige par une `REEMISSION`.
6. **Motif obligatoire** : `motif_code` dans une liste fermée versionnée (`ERREUR_SAISIE`, `ERREUR_MOYEN_PAIEMENT`, `RETOUR_CLIENT`, `PRODUIT_DEFECTUEUX`, `GESTE_COMMERCIAL`, `ANNULATION_CLIENT`, `AUTRE`) + texte libre (obligatoire si `AUTRE`, 200 caractères, NFC).
7. **Droits** : rôle `CORRECTION` pour le caissier ; **responsable** (autre personne que l'opérateur, authentifiée sur le poste) pour : annulation hors de la journée commerciale de l'original, correction d'une période close, correction de moyen de paiement, montant au-delà du seuil (paramètre fiscal, [D-INA-06]). L'identité du responsable est dans le canon (`responsable`).
8. **Délai** : aucun délai **fiscal** ; un délai **commercial** de retour est paramétrable (non fiscal) ; au-delà, responsable requis. Une correction est toujours possible tant que l'original est accessible (en ligne, sur le serveur ou par l'archive).
9. **Original purgé ou absent du poste** : le poste interroge le serveur (`GET /v1/enregistrements/{source}/{seq}`, canon + signatures, vérifiés localement) ; hors ligne et original absent du segment local : correction **refusée** (pas de retour « à l'aveugle »). **Retour sans ticket d'origine** (client sans justificatif) : **interdit par défaut** [D-INA-04] ; s'il est autorisé, ce sera une nature distincte, sans `ref`, avec responsable obligatoire et rubrique séparée au Z.
10. **Période** : la correction est datée et comptée dans la période **ouverte** (date métier de la correction) ; l'original n'est jamais retiré de son Z (CL § 3.2, LEG-CLOT-05).
11. **Paiement électronique** : un remboursement CB exige une `PAIEMENT_TENTATIVE` (sens remboursement) acceptée avant le scellement du ticket de correction (MS § 6.4).
12. **Mode** : une correction réelle ne peut référencer qu'un original réel ; la formation n'a aucune passerelle vers le réel (CL § 12).

### 4.4 Cumul des retours en multi-poste

Un poste hors ligne ne connaît pas les retours faits sur un autre poste. Règles :
- Le poste qui émet la correction vérifie le cumul **sur tout ce qu'il connaît** (sa chaîne + corrections reçues du serveur lors de la dernière synchronisation, cache `technique.db`) ; en ligne, il interroge le serveur (`GET /v1/tickets/{source}/{seq}/corrections`) avant de sceller.
- Le serveur recalcule le cumul **inter-sources** à l'ingestion (`v_cumul_corrections`). Un dépassement **n'est pas** un motif de quarantaine (l'enregistrement est authentique et signé : le rejeter bloquerait la chaîne du poste) : JET serveur `RETOUR_EXCEDENTAIRE` (`ALERTE`), signalé au back-office et au Z d'établissement **[D-INA-11]**.

### 4.5 Impact sur les grands totaux et les clôtures

Sans changement par rapport à CL § 3.1-3.2 : la correction entre, avec son signe, dans le CA et le GT de **sa** période, dans le perpétuel signé, et en **valeur absolue** dans `perpetuel.abs_ttc` (qui révèle les couples vente/annulation). Le Z affiche le nombre et le montant des corrections par `type_correction` et la rubrique « dont corrections de tickets de périodes antérieures ». Compteurs ajoutés à la clôture, intégrés dans CL § 8.2 et § 14.1 le 2026-12-18 (I-INA-22) : `corrections_par_type` (nombre et TTC par `type_correction`), `prix_modifies`, `remises_seuil`, `ventes_abandonnees_ttc` (indicatif), `retours_excedentaires` (clôtures d'établissement). Les miroirs JET n'entrent dans aucun total (CL § 3.1).

### 4.6 Mentions à l'impression (rendues depuis le canon scellé)

| Document | Mentions (en plus des mentions communes du ticket, MS § 8.5) |
|---|---|
| Annulation | en tête, double hauteur : « **ANNULATION** » ; « Annule le ticket n° `<numero>` du `<date heure>` » ; motif ; opérateur et responsable ; totaux négatifs ; moyen de remboursement |
| Retour | « **RETOUR** » ; « Ticket d'origine n° … du … » ; pour chaque ligne : « (ligne n° k de l'original) » ; totaux négatifs |
| Avoir | « **BON D'AVOIR n° `<numero du ticket de retour>`** », montant, conditions d'utilisation (paramètre commercial), QR de vérification |
| Échange | « **ÉCHANGE** — retour n° … / vente n° … » sur les deux tickets |
| Correction de moyen de paiement | « **CORRECTION DE RÈGLEMENT** — annule le ticket n° … ; remplacé par le ticket n° … » |
| Réémission | « **RÉÉMISSION** du ticket n° … (annulé par le ticket n° …) » |
| Duplicata d'un de ces documents | règles du § 8 |
| Formation | mentions de CL § 12.2 en plus |

### 4.7 Interdits

- Toute fonction de **modification** ou de **suppression** d'un ticket validé, d'une ligne, d'un règlement, d'une session ou d'une clôture, quel que soit le rôle (administrateur compris ; leçons uniCenta « Edit Sales », OSPOS, Dolibarr).
- Toute correction qui **modifie la donnée d'origine** ou casse volontairement l'empreinte (leçon TiBillet).
- Un ticket **mixte** (positif et négatif) ; une `VENTE` négative ; un `RETOUR` positif.
- La correction **dans une période close** (INV-06) ; la « réouverture » d'une journée.
- Le retour **à un autre prix ou à un autre taux** que l'original.
- L'annulation d'une annulation ; deux annulations d'un même ticket.
- Le « ticket d'annulation » non référencé (sauf option D-INA-04).
- La remise à zéro, la renumérotation, l'effacement de commandes ouvertes par le Z.

### 4.8 Compléments au canon `TICKET` (MS § 3.4.1, `canon_v = 1` non encore figé)

| Champ | Type | Règle |
|---|---|---|
| `ref` | `{source_id, seq, numero, hash}` | `hash` **ajouté** : la référence fige le contenu de l'original |
| `type_correction` | énumération § 4.2 | obligatoire si `nature ≠ VENTE` ; `REEMISSION` possible sur une `VENTE` |
| `lien` | `{source_id, seq, numero, hash}` | échange : la **`VENTE`** cite le `RETOUR` (le retour est scellé en premier, la vente juste après, dans la même transaction ; une référence ne peut viser qu'un enregistrement antérieur) |
| `motif_code`, `motif` | énumération + texte | § 4.3 règle 6 |
| `responsable` | `{id, nom_affiche}` | § 4.3 règle 7 |
| `lignes[].ref_num` | entier | obligatoire si correction |
| `lignes[].prix_reference` | centimes | présent si le prix appliqué diffère du référentiel (prix modifié à la volée) |
| `origine_periode_close` | booléen | vrai si l'original appartient à une période close (affichage au Z) |

---

## 5. Numérotation sans trou

### 5.1 Pourquoi pas de `SEQUENCE` / `SERIAL`

| Propriété requise | `SEQUENCE` PostgreSQL | Compteur dérivé de la tête, alloué dans la transaction |
|---|---|---|
| Pas de trou après `ROLLBACK` | **non** : `nextval` n'est jamais annulé | oui : rien n'est persisté hors du commit |
| Pas de trou après arrêt brutal | **non** : les valeurs en cache (`CACHE`) et celles déjà consommées sont perdues ; un arrêt peut aussi faire sauter des valeurs journalisées par lots | oui : le compteur est relu depuis les données validées |
| Fonctionne hors ligne (poste) | **non** : la séquence est sur le serveur | oui : chaque poste dérive son compteur de sa propre chaîne |
| Ordre = ordre de validation | **non** : deux transactions peuvent valider dans l'ordre inverse de leurs `nextval` | oui : verrou exclusif par source |
| Le compteur est couvert par le hash | indépendant | oui : `seq` et `num_doc` sont dans le cadre haché (MS § 4.3), `prev_hash` lie au précédent |
| Remise à zéro impossible | **non** : `ALTER SEQUENCE … RESTART` (propriétaire) | le compteur n'est pas un objet réglable ; il est **la** chaîne |

### 5.2 Liste des compteurs

Tous les compteurs fiscaux sont des `num_doc` par (source, `type_enr`) ou le `seq` de la source. Ils démarrent à 1 à la genèse de la source et ne sont jamais réinitialisés (un nouveau segment SQLite ou une nouvelle partition **reporte** les compteurs).

| Compteur | Portée | Définition | Nom dans l'expression de besoin |
|---|---|---|---|
| `seq` | source | position dans la chaîne, tous types confondus | — (« compteur continu ») |
| `num_doc(TICKET)` | source | n° de justificatif : ventes, annulations, retours, notes (forme `NOTE`) | `ticket_seq` |
| `num_doc(FACTURE)` | source | série chronologique continue des factures (et factures d'avoir) | — |
| `num_doc(JUSTIFICATIF_PROVISOIRE)` | source | n° d'addition / pré-note | — |
| `num_doc(IMPRESSION)` | source | n° d'impression (originaux, duplicatas, envois, échecs) | — |
| `rang_duplicata` | (document, source émettrice) | rang du duplicata d'un document donné, émis par une source donnée : 1, 2, 3… (§ 8.2) | « compteur de duplicatas par ticket » |
| `num_doc(JET)` | source | n° d'événement du JET | `jet_seq` |
| `num_doc(CLOTURE)` | source | n° de clôture tous niveaux ; `numero_niveau` (J, M, A) par niveau dans le canon (CL § 8) | `cloture_z_seq` (= `numero_niveau` J) |
| `num_doc(SESSION_OUVERTURE)` | source | n° de session de caisse | — |
| `num_doc(MOUVEMENT_ESPECES)`, `num_doc(COMPTAGE)`, `num_doc(SESSION_FERMETURE)` | source | n° de mouvement, de comptage, de fermeture | — |
| `num_doc(PAIEMENT_TENTATIVE)` | source | n° de tentative de paiement | — |
| `num_doc(LOT_INGESTION)` | `SRV-<etab>` | n° de lot d'ingestion (ACK) | — |
| `num_doc(ARCHIVE)`, `num_doc(ANCRAGE)`, `num_doc(POLITIQUE)` | `SRV-A` | n° d'archive, d'ancrage, de politique | — |
| `num_doc(EXPORT)`, `num_doc(EREPORTING_LOT)`, `num_doc(EINV_TRANSMISSION)` | source émettrice | n° d'export, de lot e-reporting, de transmission | — |
| version de référentiel | (table, objet) | `version` 1, 2, 3… (§ 2.3) | — |

Le numéro de ticket est **par source** (par poste) : deux postes d'un même établissement ont chacun leur série (CLAUDE.md règle 8). Aucun compteur n'est partagé entre sources : pas de contention, pas de dépendance au réseau.

### 5.3 Format affiché

| Objet | Format imprimé | Exemple |
|---|---|---|
| Ticket (toutes natures) | `<etab>-<poste>-<num_doc>` (MS § 3.2), `num_doc` sur 8 chiffres minimum **[D-INA-10]** | `E01-P03-00012345` |
| Facture | `<etab>-<poste>-FAC-<num_doc>` | `E01-P03-FAC-00000412` |
| Addition provisoire | `<etab>-<poste>-PRO-<num_doc>` | |
| Clôture | `<etab>-<poste>-Z<numero_niveau>` / `M<…>` / `A<…>` ; établissement : `<etab>-SRV-Z<…>` | `E01-P03-Z000187` |
| Session | `<etab>-<poste>-S<num_doc>` | |
| Duplicata | « DUPLICATA n° `<rang>` » + identifiant d'impression `<etab>-<poste>-I<num_doc>` | `DUPLICATA n° 2 — E01-P03-I00034567` |
| Événement JET (affichage, export) | `<source_id>#J<num_doc>` | `P-E01-P03#J0000815` |
| Formation | préfixe **`F-`** devant tout numéro, sources `F-<etab>-<poste>` (CL § 12.1 ; préfixe proposé par CL **D-CLO-10**, MS emploie encore `E-*` tant que la décision n'est pas prise) | `F-E01-P03-00000042` |
| Poste virtuel web | `<etab>-W<site>-<num_doc>` | `E01-WBOUTIQUE-00009876` |

Le numéro imprimé est **dérivé** de `(source_id, num_doc)` : il n'est pas stocké comme valeur autonome susceptible de diverger (la colonne `numero` des projections est vérifiée par le recoupement canon ↔ projection, INV-09).

### 5.4 Allocation sur le poste (SQLite)

```text
sceller_dans_tx(tx, type_enr, corps):                    -- tx ouverte par BEGIN IMMEDIATE
  1. tête ← SELECT seq, hash FROM enregistrement WHERE source_id = ? ORDER BY seq DESC LIMIT 1
            (à défaut : segment_genese.seq_depart / hash_depart)
     cpt  ← SELECT num_doc, hash FROM enregistrement WHERE source_id = ? AND type_enr = ?
            ORDER BY num_doc DESC LIMIT 1 (à défaut : segment_genese.compteurs_depart[type])
  2. alloc ← {seq: tête.seq + 1, num_doc: cpt.num_doc + 1, prev_hash: tête.hash, prev_type_hash: cpt.hash}
  3. canon ← canonicalise_v1(corps) ; h ← hash(en-tête(alloc), canon)        (MS § 4.3)
  4. sigs  ← caisse-signer.signer({source, seq, prev_hash, h}, [ML-DSA-87, ECDSA-P384])
             -- le signataire refuse seq ≤ dernier signé (sauf divulgation d'orphelin, § 5.12)
  5. INSERT enregistrement (le trigger de contiguïté revérifie seq, prev_hash, num_doc)
     INSERT signature ×2, projections
  6. (si type à miroir) sceller_dans_tx(tx, JET, miroir)  -- même transaction, seq suivant
COMMIT par l'appelant (synchronous = FULL) ; toute erreur ⇒ ROLLBACK de l'ensemble
```

`BEGIN IMMEDIATE` prend le verrou d'écriture de la base **avant** la lecture de la tête : aucune autre écriture ne peut s'intercaler entre la lecture et l'insertion. Avec `locking_mode = EXCLUSIVE`, aucun autre processus ne peut même ouvrir le fichier.

### 5.5 Allocation sur le serveur (PostgreSQL : postes virtuels, sources serveur, ingestion)

```text
sceller_serveur(source, type_enr, corps):
  BEGIN (READ COMMITTED)
  1. tête ← SELECT * FROM fiscal.verrouiller_tete(source)     -- SELECT … FOR UPDATE ; lock_timeout 5 s
     si tête.bloquee et type_enr ≠ JET : refus
     cpt  ← SELECT * FROM fiscal.lire_compteur(source, type_enr)
  2. alloc ← {seq: tête.dernier_seq + 1, num_doc: cpt.dernier_num_doc + 1, prev_hash: tête.dernier_hash,
              prev_type_hash: cpt.dernier_hash}
  3. canon, h ; sigs ← HSM.signer(TBS(h), [ML-DSA-87, ECDSA-P384])   -- verrou tenu pendant ~ms
  4. INSERT chaine_index (trigger de contiguïté, avance du registre), enregistrement, signature,
     projections ; miroir JET le cas échéant
  COMMIT (synchronous_commit = on) ; toute erreur ⇒ ROLLBACK

ingerer_lot(source_poste, lot):                               -- MS § 7.2, verrou consultatif remplacé
  BEGIN
  tête ← verrouiller_tete(source_poste)
  si lot.de_seq ≤ tête.dernier_seq : comparer les hashes (idempotence / fork, MS § 7.3)
  si lot.de_seq > tête.dernier_seq + 1 : 409 {attendu_seq}       -- trou : jamais comblé
  pour chaque enregistrement : vérification complète (MS § 4.3) puis INSERT (trigger de contiguïté)
  LOT_INGESTION dans SRV-<etab> : verrouiller_tete('SRV-<etab>') puis sceller_serveur(…)
  COMMIT ; ACK
```

Ordre de verrouillage fixe pour éviter les interblocages : **source du poste, puis `SRV-<etab>`, puis `SRV-A`** (jamais l'inverse). Débit d'un poste virtuel : le verrou est tenu pendant la signature HSM (`[à mesurer]`, quelques ms) ; au-delà de quelques centaines de ventes par seconde sur un même site, répartir sur plusieurs sources `WEB-<site>-<n>` (chacune sa série).

### 5.6 Démonstration de l'absence de trou

Notation : pour une source, `C` = ensemble des enregistrements **validés** (commités et durables). Invariant à démontrer : `{seq(r) : r ∈ C} = {1, …, n}` et, pour chaque type, `{num_doc(r) : r ∈ C, type(r) = t} = {1, …, n_t}`.

1. **Initialisation** : `C = ∅` à la genèse ; le registre (ou le segment) vaut 0.
2. **Allocation** : sous verrou exclusif de la source (`BEGIN IMMEDIATE` ou `FOR UPDATE`), on lit `n = max seq(C)` et on n'insère que `n + 1`. Le trigger de contiguïté refuse toute autre valeur, et la contrainte d'unicité `(source_id, seq)` refuse un doublon. Une transaction validée fait donc passer `C` de `{1..n}` à `{1..n+1}` (ou à `{1..n+k}` si elle insère k enregistrements consécutifs : ticket + miroir JET).
3. **Atomicité** : une transaction est soit entièrement validée, soit absente. Cas :
   - `ROLLBACK` (erreur de canonicalisation, invariant métier, échec de signature, contrainte, disque plein) : rien n'est écrit ; la prochaine allocation relit `n` et réutilise `n + 1`. **Aucun numéro n'est consommé hors des données validées.**
   - **Échec de signature** (signataire, TPM, HSM indisponible) : survient **avant** tout `INSERT` ⇒ `ROLLBACK` ⇒ même conclusion ; l'opération est bloquée (§ 7).
   - **Arrêt brutal / coupure de courant avant la trame de validation** : SQLite (WAL) ignore au redémarrage les trames sans trame de validation valide (sommes de contrôle du WAL) ; PostgreSQL rejoue son WAL jusqu'au dernier enregistrement de validation. La transaction est absente.
   - **Coupure après validation** : `synchronous = FULL` (SQLite) et `synchronous_commit = on` + `fsync = on` (PostgreSQL) garantissent que la validation a atteint le support stable **avant** que l'application ne la considère validée ; le justificatif n'est imprimé qu'**après** (MS § 6.2). La transaction est présente.
   - **Coupure pendant l'écriture du support** (écriture déchirée) : WAL avec sommes de contrôle (SQLite) ; `full_page_writes = on` (PostgreSQL). Une corruption non récupérable est **détectée** (`quick_check`, vérification de chaîne) et traitée par la procédure `PERTE_DONNEES` (nouvelle source), jamais par une renumérotation.
4. **Concurrence** : deux écritures concurrentes sur la même source sont sérialisées par le verrou ; la seconde lit la tête mise à jour par la première. Le `lock_timeout` fait échouer (et donc annuler) la seconde au lieu d'attendre indéfiniment : aucun trou.
5. **Hors ligne** : le poste est le seul écrivain de sa chaîne ; le serveur n'alloue jamais de numéro pour une source de poste, il **vérifie** `de_seq = dernier_seq + 1` et refuse tout trou (409) ou toute divergence (fork).
6. **Vérification indépendante** : même si un attaquant contournait les triggers, un trou ou un doublon serait détecté par `tilo-verify` (contiguïté + `prev_hash` qui lie chaque enregistrement à son prédécesseur immédiat). Un trou ne peut pas être « recousu » : il faudrait re-signer tous les enregistrements suivants avec les clés de la source, et ceux déjà contre-signés ou ancrés trahiraient la réécriture.

Ce qui **n'est pas** un trou : une signature orpheline (§ 5.12), un `seq` alloué puis annulé par `ROLLBACK` (il n'a jamais existé), un panier abandonné (il n'a jamais été numéroté : le numéro n'est alloué qu'au scellement).

### 5.7 Comportement en cas d'échec

| Échec | Effet sur la numérotation | Comportement |
|---|---|---|
| Invariant métier, canonicalisation | aucun | message à l'opérateur ; correction du panier |
| Signataire / TPM / HSM indisponible | aucun | **blocage** (§ 7), JET dès que possible |
| Disque plein | aucun | blocage des ventes sous la réserve ; Z, sync et JET restent possibles (MS § 6.5) |
| Verrou non obtenu (`lock_timeout`, `SQLITE_BUSY`) | aucun | nouvel essai automatique borné, puis erreur |
| Panne après signature, avant validation | aucun trou ; signature orpheline | § 5.12 |
| Impression échouée après validation | aucun (le ticket existe) | `IMPRESSION {ECHEC_IMPRESSION}` + JET miroir `ECHEC_IMPRESSION`. La première impression **réussie** d'un document qui n'a encore jamais été remis (ni imprimé ni envoyé) est un `ORIGINAL` ; seule la réimpression d'un document déjà remis est un duplicata (§ 8.1) |

### 5.8 Poste remplacé, réinstallé, réenrôlé

- **Remplacement** (panne, vol, TPM défaillant) ou **réinstallation** (système réinstallé, clés perdues) : **nouvelle source** `P-<etab>-<poste'>` (MS § 5.5), genèse qui engage le hash de tête de l'ancienne source connue du serveur ; compteurs repartant à 1 ; premier Z avec `report_source_precedente` (CL § 4.6) ; JET serveur `SOURCE_REMPLACEE`. Le libellé du poste peut rester identique, **pas** l'identifiant de source ni la série : le numéro imprimé change de préfixe (ex. `P03` → `P03B`) **[D-INA-10]**.
- **Réinstallation sans perte** (même disque, fichiers intacts, clés intactes) : même source ; contrôles du § 3.13 ; JET `DEMARRAGE` + `VERSION_LOGICIEL` le cas échéant.
- Une source n'est **jamais** réutilisée par un autre matériel, et un identifiant de source n'est jamais réattribué.

### 5.9 Restauration de sauvegarde : un compteur ne recule jamais

| Situation | Détection | Traitement |
|---|---|---|
| **Poste** : fichier SQLite restauré depuis une copie ancienne | `caisse-signer` (dernier `seq` signé, compteur TPM NV) > tête locale + 1 ; dernier ACK serveur > tête locale ; Z imprimés | JET `ROLLBACK_DETECTE` (local, dans le fichier restauré, **non** scellable si le signataire refuse : alors fichier d'incidents) ; **blocage** ; le serveur, au contact suivant, inscrit `ROLLBACK_DETECTE` dans `SRV-<etab>` et bloque la source (423). Résolution : si le fichier courant existe encore, on le remet en place ; sinon procédure `PERTE_DONNEES` + nouvelle source (MS § 7.5). **Jamais** de reprise de la numérotation à partir de la copie restaurée. Au poste (`noyau/succession.rs`) : source figée et consultable, puis source successeur, sauf si la base remplacée était intègre et de même tête que la sauvegarde ; `RESTAURATION {nature: SAUVEGARDE_POSTE, lecture_seule: true}` et `COMPTEURS_REPORT {nature: SOURCE_SUCCESSEUR}` dans la nouvelle chaîne |
| **Poste** : restauration volontaire d'un segment ancien en lecture seule (consultation, réimpression) | ouverture en mode lecture seule (`SQLITE_OPEN_READONLY`) | autorisée ; JET `RESTAURATION {nature: SEGMENT_POSTE, lecture_seule: true}` dans la chaîne courante |
| **Serveur** : restauration pgBackRest (PITR) | au démarrage : têtes restaurées vs **dernier ancrage** (`fiscal.ancrage`, jeton RFC 3161 et copie WORM), vs ACK présentés par les postes, vs archives déposées | état `RESTAURE` : ingestion et écritures suspendues ; JET `RESTAURATION` dans `SRV-A` (signé HSM) avec `{point_restaure, tetes_avant, dernier_ancrage}` |
| … source de **poste** dont la tête serveur a reculé | ACK du poste > tête serveur | **pas de recul** : le poste renvoie ses enregistrements depuis la tête serveur (il les conserve 13 mois, MS § 3.7) ; le serveur les réingère (contiguïté normale) ; aucune donnée perdue |
| … source **serveur ou web** dont la tête a reculé sous un numéro déjà publié (ancré, acquitté, imprimé ou envoyé au client) | tête restaurée < tête ancrée ou < plus grand `seq` connu des tiers | la source est **close** (JET `SOURCE_BLOQUEE {motif: RECUL_APRES_RESTAURATION}`), une **source successeur** est créée (genèse engageant la dernière tête connue), JET `PERTE_DONNEES` pour l'intervalle perdu, signé par un responsable ; **jamais** de réémission des numéros perdus |

La règle « une source dont la tête a reculé n'est jamais réutilisée en écriture » interdit, par construction, d'émettre deux enregistrements différents avec le même numéro.

### 5.10 Multi-poste et postes virtuels web

- Chaque poste physique, chaque site web (`WEB-<site>`), chaque niveau serveur (`SRV-<etab>`, `SRV-A`) est une source distincte avec ses compteurs.
- Le back-office qui encaisse (vente au comptoir via navigateur) est un poste virtuel `WEB-<site>` : il n'écrit jamais en base (MS § 7.6).
- Un poste virtuel ne peut pas fonctionner hors ligne : sans serveur, pas de vente web (le paiement en ligne échoue, le ticket n'est pas émis).
- La clôture d'établissement agrège des Z de sources (CL § 4.3) ; elle n'a pas de numérotation commune des tickets.

### 5.11 Mode formation

Base et fichier distincts, sources `F-<etab>-<poste>`, **mêmes** compteurs et mêmes règles d'allocation, préfixe imprimé `F-` (CL § 12.1) ; aucun compteur réel n'est consommé par une opération de formation. L'entrée et la sortie consomment chacune un `num_doc(JET)` **réel** (`ENTREE_ECOLE`, `SORTIE_ECOLE`). Les clôtures J/M/A de la base formation ont leurs propres perpétuels (CL § 12.1) ; conservation selon CL D-CLO-09 (défaut proposé : 10 ans, AR § 4.3).

### 5.12 Signatures orphelines (signé mais non validé)

Cas : `caisse-signer` a signé `(seq = n, hash = h)`, puis la validation a échoué (arrêt brutal, disque plein au commit). Le signataire, qui refuse tout `seq ≤ dernier signé` (MS § 2.3 M3/M4), bloquerait définitivement la position `n` : il faudrait sauter `n` (trou) ou désactiver la protection (fourche possible). Règle :
1. `caisse-signer` conserve dans son état protégé (fichier scellé + compteur TPM NV) le **dernier `(seq, prev_hash, hash)` signé**.
2. Une demande pour `seq = n` avec **le même `hash`** est idempotente (nouvelle signature du même message).
3. Une demande pour `seq = n` avec un **autre hash** n'est acceptée que si (a) `prev_hash` est le même (même position de chaîne), (b) la demande joint le **canon** de l'enregistrement, (c) ce canon est un JET `SIGNATURE_ORPHELINE {seq: n, hash_orphelin: h, cause}` — le signataire, qui fait partie du périmètre fiscal, vérifie lui-même ce contenu. Ce JET est scellé à la position `n` au redémarrage, avant toute autre opération.
4. Conséquences : aucun trou (la position `n` est occupée par la divulgation) ; aucune fourche cachée (le hash orphelin est publié dans la chaîne ; `tilo-verify` et le serveur refusent tout enregistrement portant ce hash : INV-INALT-13) ; un attaquant root ne peut obtenir, pour une position donnée, qu'**un** contenu arbitraire signé non publié, aussitôt divulgué.
5. Côté serveur (HSM), une signature orpheline est sans effet visible (le serveur ne publie que des enregistrements validés) ; le service de signature tient un journal technique des signatures émises (`tracing`, hors JET) pour l'expertise.

---
## 6. JET : journal des événements techniques

### 6.1 Définition, correspondance des noms, distinction avec `tracing`

Le JET est l'ensemble des enregistrements de type `JET` de toutes les sources d'un assujetti, chacun **dans la chaîne de sa source**, doublement signé, en classe `TRACE` (jamais purgé). Il répond à TECH-JET-01, LEG-DATA-02, LEG-ARCH-05, LNE exig. 9 et 15, et au JET du référentiel NF525 **[à vérifier : exigences détaillées NF525]**.

| Expression de besoin | Ce projet | Remarque |
|---|---|---|
| table `audit_events` | type d'enregistrement `JET` dans `fiscal.enregistrement` (preuve : en-tête + canon + `fiscal.signature`) ; projection lisible `fiscal.jet` ; vue de consultation `fiscal.v_jet` ; SQLite : `enregistrement` (`type_enr = 'JET'`) + projection `jet` | une table distincte des ventes perdrait l'ordre total prouvé (MS § 4.3) ; **aucune** vue ni table nommée `audit_events` n'est créée, pour ne pas suggérer un journal non scellé |
| `jet_seq` | `num_doc(JET)` de la source (+ `seq` dans la chaîne) | § 5.2 |
| horodatage | `horodatage` (UTC, ms) + `tz_min` + `date_metier` | heure serveur prouvée par la contre-signature du lot (MS § 7.4) |
| utilisateur | `operateur {id, nom_affiche}` (absent si action système) + `responsable` éventuel | minimisation RGPD [D-09] |
| détail | `details` : objet canonique **typé par code** (schéma fermé, `deny_unknown_fields`) | jamais de texte libre non borné |

**JET ≠ journalisation technique.** La journalisation `tracing` (diagnostic, performances, traces de requêtes, journaux pgaudit) n'est ni chaînée ni signée ni conservée 10 ans, peut contenir des détails techniques, et n'a **aucune** valeur probante. Règles : (1) aucun code n'écrit au JET « par commodité » ce qui relève du diagnostic, ni n'utilise `tracing` pour un événement du catalogue ; (2) un événement du catalogue passe **toujours** par `Journal::record` (§ 10.5), jamais par une macro de `tracing` ; (3) une lint de revue (et un test de l'arbre de dépendances) vérifie que `tilo-fiscal` n'utilise `tracing` qu'au niveau `debug` pour ses propres diagnostics.

### 6.2 Structure d'un enregistrement JET

**En-tête** : celui de tout enregistrement (MS § 3.3 : `source_id`, `seq`, `type_enr = JET`, `num_doc`, `hash_alg`, `canon_v`, `politique_id`, `prev_hash`, `prev_type_hash`, `hash`), deux signatures dans `signature`.

**Canon** (`JetCanonV1`, JCS, MS § 4.1) :

| Champ | Type | Règle |
|---|---|---|
| `t`, `v` | `"JET"`, 1 | |
| `code` | énumération (§ 6.4) | liste fermée |
| `code_v` | entier | version du catalogue (1 au démarrage) ; un code ajouté incrémente `code_v` sans changer `canon_v` |
| `gravite` | `INFO` / `ALERTE` / `CRITIQUE` | celle du catalogue (ou la variante prévue par le catalogue selon les détails) ; vérifiée (INV-INALT-08) |
| `horodatage`, `tz_min`, `date_metier` | | |
| `source` | `{source_id, libelle}` | |
| `operateur` | `{id, nom_affiche}` | omis pour un événement système |
| `responsable` | `{id, nom_affiche}` | présent si l'action a exigé une autorisation |
| `session` | `{source_id, seq}` | session de caisse en cours, le cas échéant |
| `refs` | `[{source_id, seq, hash, role}]` | enregistrements liés (`role` : `MIROIR_DE`, `ORIGINE`, `CORRECTION`, `DOCUMENT`, `CAUSE`…) |
| `details` | objet | schéma propre au code (§ 6.4) ; entiers, chaînes bornées, énumérations ; aucun secret, aucune donnée client nominative |
| `version_logicielle` | `semver+build_hash` | CLAUDE.md règle 10 |
| `mode` | `REEL` | (`FORMATION` dans la base formation) |

**Projection** `fiscal.jet` / `jet` : copie lisible (MS § 3.6 complétée au § 3.9) ; la preuve reste le canon.

### 6.3 Règles d'émission

1. **Même transaction** : un événement JET lié à une opération est scellé **dans la transaction de cette opération** ; si l'opération échoue, l'événement est absent (et l'échec lui-même est tracé, § 7) ; si le JET ne peut pas être écrit, l'opération échoue.
2. **Autosuffisance du JET et miroirs** : le JET doit permettre, seul, de reconstituer toutes les actions sensibles (exigence de lisibilité ; NF525 attendrait les clôtures et les annulations dans le JET **[à vérifier]** ; CL § 13 a déjà introduit `CLOTURE_EFFECTUEE` dans ce but). Lorsqu'une action sensible est déjà représentée par un enregistrement métier, un **JET miroir** est scellé juste après lui, dans la même transaction, avec `refs[{role: MIROIR_DE}]`. Miroirs obligatoires (contrôlés par le trigger `t_miroir`, § 3.9) :

| Enregistrement métier | Miroir JET | Classe de l'original |
|---|---|---|
| `SESSION_OUVERTURE` | `SESSION_OUVERTE` | TRANSACTION (purgeable) |
| `SESSION_FERMETURE` | `SESSION_FERMEE` | TRANSACTION |
| `MOUVEMENT_ESPECES` | `MOUVEMENT_ESPECES` | TRANSACTION |
| `TICKET` `ANNULATION` / `RETOUR` ; `FACTURE` d'avoir | `CONTRE_PASSATION` | TRANSACTION |
| `IMPRESSION` `DUPLICATA` | `DUPLICATA` | TRANSACTION |
| `IMPRESSION` `ECHEC_IMPRESSION` / `ECHEC_ENVOI` | `ECHEC_IMPRESSION` | TRANSACTION |
| `CLOTURE` (une ou plusieurs, cascade) | `CLOTURE_EFFECTUEE` (un seul, après la cascade, CL § 6.3) | TRACE |
| `ARCHIVE` | `ARCHIVE` (AR § 11.2 étape 6) | TRACE |
| `EXPORT` | `EXPORT` | TRACE |
| `POLITIQUE` | `CRYPTO_POLITIQUE` | TRACE |

   Ainsi la purge partielle des enregistrements de classe `TRANSACTION` (AR § 15, règle intégrée le 2026-12-18) **ne fait disparaître aucune trace** : le JET conserve à vie la référence (source, seq, hash) et l'essentiel de chaque session, mouvement, correction et duplicata. Pas de miroir pour : `TICKET` `VENTE`, `IMPRESSION` `ORIGINAL`, `PAIEMENT_TENTATIVE`, `COMPTAGE`, `JUSTIFICATIF_PROVISOIRE`, `FACTURE`, `LOT_INGESTION`, `ANCRAGE` (volume, ou trace déjà en classe `TRACE` sans valeur ajoutée).
3. **Ordre** : le miroir suit immédiatement l'enregistrement reflété (ou la cascade qu'il résume) ; INV-INALT-04.
4. **Événements de démarrage** : après le lancement d'un processus fiscal (poste, serveur), l'ordre est : `SIGNATURE_ORPHELINE` s'il existe une signature orpheline (il occupe obligatoirement la position orpheline, § 5.12), puis `DEMARRAGE`, `VERSION_LOGICIEL` si la version a changé, `VERIFICATION_INTEGRITE`, puis la recopie du fichier d'incidents (`ECHEC_ECRITURE_JOURNAL {incidents_recopies}`), avant toute autre opération.
5. **Fréquence** : les événements à haute fréquence sont **agrégés** (`SYNC_OK` : au plus un par heure et par source, plus un à chaque Z ; `ECHEC_CONNEXION` : un par tentative jusqu'au seuil, puis `COMPTE_VERROUILLE`) **[D-INA-09]**.
6. **Événements serveur concernant un poste** (trou, fork, rollback, retour excédentaire, blocage) : scellés dans `SRV-<etab>` avec `refs` vers la source concernée ; jamais dans la chaîne du poste (le serveur ne signe pas à la place d'un poste, MS § 2.1).
7. **Aucun JET dans une chaîne étrangère** : un poste n'écrit que dans sa chaîne ; le JET de formation est dans la base formation, sauf `ENTREE_ECOLE` / `SORTIE_ECOLE` (chaîne réelle).

### 6.4 Catalogue normatif des événements (`code_v = 1`)

**Portée normative** : ce catalogue est la liste fermée de référence ; CL § 13 et AR § 11.3 y renvoient depuis la révision du 2026-12-18 et n'en donnent que des extraits.

Légende — **Chaîne** : `P` = source poste, `W` = poste virtuel web, `S` = `SRV-<etab>`, `A` = `SRV-A`, `F` = base formation. **Origine** : MS / CL / AR = déjà défini dans ce document ; **nouveau** = ajouté ici. Champs communs (§ 6.2) non répétés. Gravité : `I` = INFO, `A` = ALERTE, `C` = CRITIQUE ; « I/A » = INFO par défaut, ALERTE dans le cas indiqué.

#### 6.4.1 Cycle de vie du logiciel et du poste

| Code | Déclencheur | Détails obligatoires | Grav. | Chaîne | Origine |
|---|---|---|---|---|---|
| `DEMARRAGE` | premier enregistrement après lancement du processus fiscal | `arret_anormal`, `version`, `build_hash`, `schema_empreinte_ok`, `verif {quick_check, integrity_check?, n_enr_verifies, resultat}`, `ntp {etat, ecart_ms}`, `tete_signataire {seq}` | I/A (arrêt anormal) | P, S, A | MS |
| `ARRET` | arrêt propre | `motif` (`UTILISATEUR`, `MISE_A_JOUR`, `SYSTEME`, `INTERVENTION`), `duree_service_s` | I | P, S | MS |
| `VERSION_LOGICIEL` | premier démarrage d'une version différente de celle du dernier enregistrement de la source (y compris remplacement manuel du binaire) ; dans une chaîne serveur, premier enregistrement d'une nouvelle livraison (D-STO-18) | `ancienne`, `nouvelle`, `build_hash_sha512` (SHA-512 du binaire qui constate le changement), `majeure` (bool : périmètre modifié ou majeure changée), `perimetre_fiscal_modifie` (bool : empreinte du périmètre différente de celle de la dernière `VERSION_LOGICIEL` de la chaîne, `true` si aucune), `empreinte_version_majeure` (SHA-512 du périmètre fiscal, [perimetre-fiscal.md](../certification/perimetre-fiscal.md)), `version_noyau_fiscal?` (version du noyau, [CHANGELOG-FISCAL.md](../../CHANGELOG-FISCAL.md)), `justification_ref` (certificat/attestation de la version ; `A_ETABLIR` tant qu'elle n'est pas justifiée) | I/A (majeure) | P, S, W, A (D-STO-18 : `SRV-A` change aussi de livraison) | MS (précisé) |
| `MISE_A_JOUR` | processus de mise à jour | `phase` (`DEMANDEE`, `TELECHARGEE`, `VERIFIEE`, `APPLIQUEE`, `ECHEC`, `ANNULEE`), `version_cible`, `signatures_paquet {alg_ids, key_ids, valides}`, `motif` ; autorisée seulement journée close ou sans session (CL § 5.3) | I/C (`ECHEC`) | P, S | MS (précisé) |
| `MIGRATION_SCHEMA` | migration de schéma (SQLite ou PostgreSQL) | `de`, `vers`, `sha512_script`, `signature_script_valide`, `verif_chaine_avant`, `verif_chaine_apres`, `objets_supprimes[]` (event trigger `sql_drop`), `operateurs[2]` | A | P, S | **nouveau** |
| `INTERVENTION_TECHNIQUE` | début et fin d'une intervention (maintenance, dépannage, accès distant) | `phase` (`DEBUT`, `FIN`), `intervenant {nom, societe}`, `motif`, `ref_support`, `actions[]` (liste fermée), `acces_distant` (bool) | A | P, S | **nouveau** |
| `PERIPHERIQUE_ERREUR` | erreur d'un périphérique ou du signataire | `peripherique` (`SIGNATAIRE`, `TPM`, `HSM`, `IMPRIMANTE`, `TIROIR`, `TPE`, `AFFICHEUR`, `BALANCE`, `SCANNER`), `erreur`, `bloquant` | A/C (bloquant) | P, S | MS |
| `ERREUR_CRITIQUE` | erreur non récupérable de la couche fiscale (panique interceptée, état incohérent, erreur interne du moteur) | `composant`, `code_erreur`, `resume` (≤ 200 car., sans donnée personnelle), `sha512_rapport` (rapport détaillé dans `tracing`) | C | P, S, W, A | **nouveau** |

#### 6.4.2 Authentification et habilitations

| Code | Déclencheur | Détails obligatoires | Grav. | Chaîne | Origine |
|---|---|---|---|---|---|
| `CONNEXION` | ouverture d'une session utilisateur (poste ou back-office) | `methode` (`PIN`, `BADGE`, `MOT_DE_PASSE`, `WEBAUTHN`, `CODE_SECOURS`, `JETON_SERVICE`, `SSO`), `role_effectif`, `terminal` | I | P, S | MS |
| `DECONNEXION` | fin de session utilisateur | `motif` (`MANUELLE`, `INACTIVITE`, `CHANGEMENT_OPERATEUR`, `ARRET`) | I | P, S | MS |
| `ECHEC_CONNEXION` | échec d'authentification | `methode`, `identifiant` (pseudonyme de l'utilisateur s'il existe, sinon `INCONNU` ; jamais la saisie brute), `echecs_consecutifs` | I/A (≥ seuil) | P, S | MS |
| `COMPTE_VERROUILLE` | verrouillage après N échecs ou décision d'un responsable ; déverrouillage | `utilisateur`, `action` (`VERROUILLE`, `DEVERROUILLE`), `motif`, `duree_s` | A | P, S | **nouveau** |
| `SECRET_UTILISATEUR_MODIFIE` | changement de PIN, mot de passe, badge, clé de sécurité ou codes de secours | `utilisateur`, `nature` (au back-office : `MOT_DE_PASSE`, `CLE_WEBAUTHN`, `CODES_SECOURS`), `par` (lui-même ou responsable) ; **jamais la valeur** | I | S | **nouveau** |

#### 6.4.3 Sessions de caisse, fond, espèces, tiroir

| Code | Déclencheur | Détails obligatoires | Grav. | Chaîne | Origine |
|---|---|---|---|---|---|
| `SESSION_OUVERTE` | miroir de `SESSION_OUVERTURE` | `numero_session`, `fond_total`, `fond_par_denomination`, `ecart_avec_fermeture_precedente`, `referentiel_hash` | I/A (écart de fond) | P | **nouveau** (miroir) |
| `SESSION_FERMEE` | miroir de `SESSION_FERMETURE` | `numero_session`, `attendu[]`, `compte[]`, `ecart[]` par moyen, `comptage_effectue`, `forcee_par_z` | I/A (écart > seuil ou fermeture forcée) | P | **nouveau** (miroir) |
| `MOUVEMENT_ESPECES` | miroir de `MOUVEMENT_ESPECES` (apport, prélèvement, dépense, transfert, correction) | `nature`, `montant`, `motif`, `justificatif_ref` | I/A (> seuil) | P | **nouveau** (miroir) |
| `TIROIR_SANS_VENTE` | ouverture du tiroir hors encaissement | `motif` (liste fermée : `MONNAIE`, `CONTROLE`, `FOND`, `AUTRE`), `commentaire` | I/A (> N par jour [D-INA-06]) | P | MS |

#### 6.4.4 Vente, panier, prix, remises, contre-passations

| Code | Déclencheur | Détails obligatoires | Grav. | Chaîne | Origine |
|---|---|---|---|---|---|
| `LIGNE_SUPPRIMEE` | suppression ou diminution de lignes d'un panier ou d'une commande non validée (§ 4.1) | `commande` (identifiant technique), `lignes[] {libelle, quantite_milli, pu_ttc, total_ttc, envoyee_preparation}`, `provisoire_ref?`, `agregee` (bool) | I | P, W | MS (précisé) |
| `VENTE_ABANDONNEE` | abandon d'un panier ou d'une commande non validée | `commande`, `nb_lignes`, `montant_ttc`, `motif`, `provisoire_ref?`, `tentative_ref?` | I | P, W | MS |
| `PRIX_MODIFIE` | prix unitaire saisi différent du référentiel (même transaction que le ticket) | `ticket_ref`, `ligne`, `article {id, version}`, `prix_reference`, `prix_applique`, `motif` | I/A (écart > seuil) | P, W | **nouveau** |
| `REMISE_SEUIL` | remise (ligne ou globale) au-delà du seuil paramétré (même transaction que le ticket) | `ticket_ref`, `portee` (`LIGNE`, `GLOBALE`), `taux_bp`, `montant`, `seuil`, `motif` | A | P, W | **nouveau** |
| `CONTRE_PASSATION` | miroir d'une `ANNULATION`, d'un `RETOUR` ou d'une facture d'avoir | `correction_ref`, `origine_ref` (avec hash), `nature`, `type_correction`, `montant_ttc`, `motif_code`, `motif`, `origine_periode_close` | I/A (> seuil ou période close) | P, W, S | **nouveau** (miroir) |
| `RETOUR_EXCEDENTAIRE` | cumul inter-sources des corrections > quantité vendue (§ 4.4) | `origine_ref`, `ligne`, `quantite_vendue`, `quantite_corrigee`, `corrections_refs[]` | A | S | **nouveau** |
| `RECONCILIATION_PAIEMENT` | issue donnée à une `PAIEMENT_TENTATIVE` `INITIEE` restée sans issue (MS § 6.4) | `tentative_ref`, `issue` (`ACCEPTEE`, `REFUSEE`, `INCONNUE`), `source_information` (`TPE`, `OPERATEUR`, `RELEVE`), `regularisation_ref?` | A | P, W | **nouveau** |

#### 6.4.5 Impressions et justificatifs

| Code | Déclencheur | Détails obligatoires | Grav. | Chaîne | Origine |
|---|---|---|---|---|---|
| `DUPLICATA` | miroir d'une `IMPRESSION` `DUPLICATA` (§ 8) | `impression_ref`, `document_ref` (avec hash), `type_document`, `rang`, `motif`, `canal` | I | P, W, S | **nouveau** (miroir) |
| `ECHEC_IMPRESSION` | miroir d'une `IMPRESSION` `ECHEC_IMPRESSION` / `ECHEC_ENVOI` | `document_ref`, `nature`, `canal`, `erreur` | A | P, W | **nouveau** (miroir) |
| `RAPPORT_X` | impression ou affichage d'un rapport X | `seq_fin_couvert`, `ca_ttc`, `sha512_contenu` | I | P, S | CL |

#### 6.4.6 Paramètres, référentiel, horloge

| Code | Déclencheur | Détails obligatoires | Grav. | Chaîne | Origine |
|---|---|---|---|---|---|
| `PARAM_MODIFIE` | nouvelle version d'une donnée de référence non fiscale (§ 2.3) | `domaine`, `table`, `id`, `version`, `hash_contenu`, `resume_diff`, `auteur` | I | S, A, P (`POSTE_LOCAL`) | MS (précisé) |
| `PARAM_FISCAL_MODIFIE` | nouvelle version d'une donnée de référence fiscale (TVA, arrondi, coupure, exercice, mentions, droits fiscaux, seuils de ce document) | idem + `effet_au` (date métier), `validateurs[2]` | A | S, A | MS (précisé) |
| `REFERENTIEL_APPLIQUE` | application d'un jeu de référentiel sur un poste ou un poste virtuel | `hash_jeu`, `nb_versions`, `jeu_precedent` | I | P, W | MS |
| `EXERCICE_DEFINI` | définition ou modification d'un exercice | `exercice_id`, `debut`, `fin`, `version` | I | A | CL |
| `HORLOGE_ANOMALIE` | écart d'horloge poste/serveur > 5 min, recul détecté, NTP indisponible ; **recul sous le dernier enregistrement de la chaîne** (TECH-HORO-01 : écriture refusée, caisse bloquée ; une fois par épisode, daté du dernier horodatage de la chaîne pour qu'elle reste chronologique, l'heure constatée valant `horodatage + ecart_ms`) | `ecart_ms` (heure constatée − référence, négatif pour un recul), `reference` (`SERVEUR`, `NTP`, `CHAINE`), `action` (`ALERTE`, `BLOCAGE`) | A | P, S | MS |
| `HEURE_CORRIGEE` | correction de l'heure confirmée par un responsable | `avant`, `apres`, `source` (`NTP`, `SERVEUR`, `MANUELLE`), `ecart_ms` | A | P, S | MS |

#### 6.4.7 Mode formation

| Code | Déclencheur | Détails obligatoires | Grav. | Chaîne | Origine |
|---|---|---|---|---|---|
| `ENTREE_ECOLE` | entrée en mode formation | `source_formation`, `responsable` (obligatoire) | I | P (réelle) | MS, CL |
| `SORTIE_ECOLE` | sortie du mode formation | `source_formation`, `nb_tickets_formation`, `tete_formation {seq, hash}` | I | P (réelle) | MS, CL |

#### 6.4.8 Réseau, synchronisation, cohérence des chaînes

| Code | Déclencheur | Détails obligatoires | Grav. | Chaîne | Origine |
|---|---|---|---|---|---|
| `HORS_LIGNE` | perte de connexion au serveur au-delà de 60 s | `depuis`, `nb_en_attente` | I | P | MS |
| `EN_LIGNE` | retour de la connexion | `duree_hors_ligne_s`, `nb_en_attente` | I/A (> seuil D-05) | P | MS |
| `SYNC_OK` | synchronisation réussie (agrégée, § 6.3 règle 5) | `lots`, `seq_de`, `seq_a`, `dernier_ack {lot_seq, hash}` | I | P | MS |
| `SYNC_ECHEC` | échec de synchronisation | `code` (409, 422, 423, réseau, TLS), `attendu_seq?`, `motif` | A | P | MS |
| `TROU_DETECTE` | lot avec `de_seq > dernier_seq + 1` | `source`, `attendu`, `recu` | A | S | MS |
| `FORK_DETECTE` | deux contenus pour un même `seq` | `source`, `seq`, `hash_accepte`, `hash_recu`, `quarantaine_id` | C | S | MS |
| `ROLLBACK_DETECTE` | tête en recul (poste restauré, serveur restauré, signataire en avance) | `source`, `tete_constatee`, `tete_attendue`, `preuve` (`ACK`, `SIGNATAIRE`, `TPM_NV`, `ANCRAGE`) | C | P, S | MS |
| `PERTE_DONNEES` | constat de perte d'enregistrements (MS § 7.5, § 5.9) | `source`, `dernier_seq_connu`, `intervalle_perdu`, `estimations` (Z imprimés, relevés TPE), `responsable` | C | S | MS |
| `SOURCE_BLOQUEE` | blocage d'une source (fork, révocation, rollback, recul après restauration, anomalie) | `source`, `motif`, `evenement_ref` | C | S, A | **nouveau** |
| `SOURCE_DEBLOQUEE` | levée du blocage après résolution | `source`, `decision`, `responsables[2]`, `evenement_ref` | A | S, A | **nouveau** |
| `SOURCE_REMPLACEE` | création d'une source successeur | `ancienne`, `nouvelle`, `tete_ancienne {seq, hash}`, `motif` | A | S | MS § 5.5 (absent de la liste § 3.4.6) |

#### 6.4.9 Intégrité

| Code | Déclencheur | Détails obligatoires | Grav. | Chaîne | Origine |
|---|---|---|---|---|---|
| `VERIFICATION_INTEGRITE` | contrôle effectué (démarrage, périodique, avant Z, avant archive, à la demande) | `portee`, `seq_de`, `seq_a`, `n_enr`, `schema_empreinte`, `resultat` (`OK`, `ANOMALIE`) | I/C | P, S | **nouveau** |
| `ANOMALIE_INTEGRITE` | toute anomalie : hash, signature, rupture de chaîne, contiguïté, projection ≠ canon, invariant, schéma, configuration, certificat | `nature` (`HASH`, `SIGNATURE`, `RUPTURE_CHAINE`, `CONTIGUITE`, `PROJECTION`, `INVARIANT`, `SCHEMA`, `CONFIGURATION`, `CERTIFICAT`), `invariant_id?`, `source`, `seq?`, `detail` ; **aucune correction automatique** | C | P, S, A | MS (précisé) |
| `ECHEC_ECRITURE_JOURNAL` | échec d'écriture d'un enregistrement fiscal (§ 7) ; écrit dès que possible | `operation_bloquee`, `erreur`, `depuis`, `incidents_recopies[] {horodatage, sha512}` | C | P, S, W | MS |
| `DISQUE_SATURE` | seuils d'espace disque | `libre_octets`, `seuil`, `action` (`ALERTE`, `REFUS_VENTES`, `LEST_LIBERE`) | A/C | P, S | MS |
| `SIGNATURE_ORPHELINE` | divulgation d'une signature émise mais non validée (§ 5.12) | `seq`, `hash_orphelin`, `cause` | A | P, S | **nouveau** |
| `ACCES_BASE_ANORMAL` | écriture, DDL ou tentative refusée sur un objet fiscal par un rôle autre que `caisse_app` hors migration (pgaudit, § 3.7) ; fichier SQLite ouvert ou modifié hors application (détecté) | `role`, `commande`, `objet`, `horodatage_journal`, `refusee` | C | S, P | **nouveau** |

#### 6.4.10 Clôtures (CL § 13, inchangés ; CL renvoie à ce catalogue depuis le 2026-12-18)

| Code | Déclencheur | Détails obligatoires | Grav. | Chaîne | Origine |
|---|---|---|---|---|---|
| `CLOTURE_EFFECTUEE` | miroir des clôtures scellées dans la transaction | `clotures[] {seq, niveau, numero_niveau, hash}`, `declenchement` | I | P, W, S, A | CL |
| `CLOTURE_DIFFEREE` | prérequis non rempli | `niveau`, `date_metier`, `motif`, `tentative_n` | A | P, W, S | CL |
| `CLOTURE_ECHEC` | échec de clôture | `niveau`, `date_metier`, `erreur` | C | P, W, S | CL |
| `CLOTURE_RAPPEL` | rappel de clôture manuelle | `heure_z_auto` | I | P | CL |
| `CLOTURE_ETAB_INCOMPLETE` | clôture d'établissement avec sources manquantes | `date_metier`, `sources_manquantes[]` | A | S | CL |
| `CLOTURE_RATTRAPAGE` | Z tardif inclus en rattrapage | `z`, `cloture_etab_seq` | A | S | CL |
| `CLOTURE_GROUPEE_DEMANDEE` | clôture groupée demandée | `sources_contactees`, `reponses` | I | S | CL |
| `COMPTEURS_REPORT` | report des perpétuels (remplacement, changement de système) | `nature`, `source_precedente?`, `perpetuel_reporte`, `declare_par` | A | P, S | CL |

#### 6.4.11 Archivage, export, purge (AR § 11.3, inchangés sauf mention ; AR renvoie à ce catalogue depuis le 2026-12-18)

| Code | Déclencheur | Détails obligatoires | Grav. | Chaîne | Origine |
|---|---|---|---|---|---|
| `ARCHIVE_DEMANDEE` | demande d'archive | nature, période, couverture, déclencheur | I | A | AR |
| `ARCHIVE` | miroir de l'enregistrement `ARCHIVE` | nom, nature, `zip_sha512`, `manifeste_sha512` | I | A | MS, AR |
| `ARCHIVE_DEPOSEE` | dépôt réussi | destination, type, uri, `version_id`, `retain_until`, mode de verrou | I | A | MS, AR |
| `ARCHIVE_VERIFIEE` | vérification d'un dépôt | destination, nature de vérification, résultat, `sha512_rapport` | I/C | A | MS, AR |
| `ARCHIVE_ECHEC` | échec à une étape | étape, destination, erreur, tentative | C | A | MS, AR |
| `ARCHIVE_RETENTION` | prolongation, *legal hold* | archive, destination, ancienne et nouvelle valeur, motif, validateurs | A | A | AR |
| `ARCHIVE_MIGREE` | migration de format par ajout | archive d'origine, nouvelle, formats, équivalence | A | A | AR |
| `REHORODATAGE` | renouvellement ERS RFC 4998 | archives, racine, TSA, rang | I | A | MS, AR |
| `EXPORT` | miroir de l'enregistrement `EXPORT` | `nom`, `finalite`, `format`, `periode {du?, au}`, `manifeste_sha512`, `auteur {compte, role, origine, second_facteur}` (canon `EXPORT` v1 : `tilo_fiscal::attestation_export`, avec en plus le périmètre `sources[] {source_id, seq_fin, hash_fin}`, les nombres d'enregistrements et de fichiers, l'instant de l'instantané et la version logicielle) | I | P, S, A | MS, AR (précisé : miroir) |
| `PURGE_DEMANDEE` | demande de purge validée | exercice, archives, validateurs | A | A | AR (absent de MS § 3.4.6) |
| `PURGE` | purge exécutée (serveur) ou suppression d'un segment de poste | archives, partitions ou segment, nombre de lignes, racine de Merkle | A | A, P | MS, AR |
| `CLE_RESTITUTION_REMISE` | remise d'une clé de restitution (archive chiffrée) | archive, destinataire, motif, validateurs | A | A | AR |
| `ANCRAGE_ECHEC` | échec de l'ancrage quotidien (TSA indisponible) | jour, TSA, erreur, tentative | A | A | **nouveau** |

#### 6.4.12 Clés, cryptographie, restauration

| Code | Déclencheur | Détails obligatoires | Grav. | Chaîne | Origine |
|---|---|---|---|---|---|
| `CLE_ENROLEMENT` | enrôlement d'une source | `source`, `key_ids {pq, cl}`, `empreinte_attestation` | I | P, S | MS |
| `CLE_ROTATION` | rotation des clés (4 signatures) | `anciennes {pq, cl}`, `nouvelles {pq, cl}` | A | P, S, W, A | MS |
| `CLE_REVOQUEE` | révocation | `key_id`, `motif`, `revoque_le` | C | S, A | MS |
| `CERTIFICAT_ECHEANCE` | certificat de scellement expirant dans moins de 30 jours | `key_id`, `valide_au` | A | P, S, A | **nouveau** |
| `CRYPTO_POLITIQUE` | miroir de `POLITIQUE` ; tout changement cryptographique (ADR 0001 règle 5) | `politique_id`, `precedente`, `adr`, `justification_evaluee` | A | A | MS |
| `RESTAURATION` | restauration de sauvegarde (serveur) ou d'un segment en lecture seule (poste) | `nature` (`SAUVEGARDE_PG`, `SAUVEGARDE_POSTE`, `SEGMENT_POSTE`), `point_restaure`, `tetes_avant[]`, `dernier_ancrage`, `decision`, `lecture_seule` | C/I (lecture seule) | A, P | MS (précisé) |

### 6.5 Doublons et incohérences relevés dans les documents existants

| # | Constat | Résolution proposée |
|---|---|---|
| J-01 | `EXPORT` est à la fois un type d'enregistrement (MS § 3.4.9) et un code JET (MS § 3.4.6, AR § 11.3), sans règle d'émission | le code JET `EXPORT` est le **miroir** de l'enregistrement (§ 6.3) |
| J-02 | `ARCHIVE` : même situation ; AR § 11.2 émet les deux | confirmé comme miroir |
| J-03 | `PURGE_DEMANDEE` utilisé en MS § 10.4 mais absent de la liste MS § 3.4.6 (déjà signalé AR § 22) | ajouté au catalogue |
| J-04 | `SOURCE_REMPLACEE` utilisé en MS § 5.5 mais absent de MS § 3.4.6 | ajouté |
| J-05 | `VERSION_LOGICIEL` et `MISE_A_JOUR` sans frontière définie | `MISE_A_JOUR` = processus (phases) ; `VERSION_LOGICIEL` = constat, au démarrage, d'un changement de version (émis même sans `MISE_A_JOUR`, ce qui détecte un remplacement manuel du binaire) |
| J-06 | `PERIPHERIQUE_ERREUR` et `ECHEC_ECRITURE_JOURNAL` tous deux cités pour le signataire indisponible (MS § 6.5) | `PERIPHERIQUE_ERREUR {peripherique: SIGNATAIRE}` décrit la cause ; `ECHEC_ECRITURE_JOURNAL` décrit l'opération bloquée ; les deux sont émis |
| J-07 | « Rupture de chaîne », « erreur d'intégrité » (CLAUDE.md, besoin) sans code propre | `ANOMALIE_INTEGRITE` avec `nature = RUPTURE_CHAINE` (un seul code, nature typée) |
| J-08 | Sessions, mouvements d'espèces, annulations, duplicatas : présents comme enregistrements, absents du JET | miroirs (§ 6.3) |
| J-09 | `ENTREE_ECOLE` / `SORTIE_ECOLE` vs vocabulaire « formation » (CL I-01) | codes conservés (CL I-01) ; libellés affichés « Entrée / sortie du mode formation » |
| J-10 | `HORLOGE_ANOMALIE` (MS § 6.5) et seuil de blocage hors ligne (CL D-CLO-07) | `HORLOGE_ANOMALIE {action: BLOCAGE}` quand le seuil D-CLO-07 est dépassé |
| J-11 | `fiscal.jet.gravite` : CHECK `INFO/ALERTE/CRITIQUE` (MS) cohérent | inchangé ; la gravité est contrôlée par rapport au catalogue (INV-INALT-08) |
| J-12 | Le besoin cite « ouverture/fermeture de session » au sens **utilisateur** et **caisse** | les deux sont couverts : `CONNEXION`/`DECONNEXION` (utilisateur) et `SESSION_OUVERTE`/`SESSION_FERMEE` (caisse) |
| J-13 | CL § 13 plaçait l'opérateur dans les `details` de `RAPPORT_X` et `CLOTURE_GROUPEE_DEMANDEE` | l'opérateur est le champ commun `operateur` (§ 6.2) ; CL harmonisé le 2026-12-18 |
| J-14 | Type `EtatSource` défini deux fois : état de journée (CL § 15) et état de scellement (§ 10.5) | CL renomme le sien `EtatJournee` (2026-12-18) ; `EtatSource::Bloquee` prime sur tout état de journée |

### 6.6 Chaînage et signature

Aucune règle propre au JET : chaque événement est un enregistrement de la chaîne de sa source (MS § 4.3), doublement signé ML-DSA-87 + ECDSA P-384 selon la politique déclarée, contre-signé par lot à l'ingestion, couvert par l'ancrage quotidien et par les archives. `prev_type_hash` fournit en plus une **chaîne secondaire du JET** par source (utile si le certificateur exige un journal chaîné distinct **[à vérifier NF525/LNE]**). Les événements serveur sont signés par le HSM (`SRV-*`).

### 6.7 Rétention

Classe `TRACE` : **jamais purgé** (en ligne pour toute la vie de la base, miroirs compris : AR § 15) et présent dans chaque archive (AR § 4.2, `jet.csv` d'AR § 6.3) ; au moins 10 ans après la fin de l'exercice (LEG-CONS-01) dans les archives WORM. Sur le poste, le JET suit les segments (MS § 3.7) : un segment n'est supprimé qu'après acquittement serveur et clôture d'exercice contre-signée. Les détails du JET ne contiennent aucune donnée personnelle autre que l'identifiant et le nom d'affichage de l'opérateur (RGPD, rétention WORM irréversible : MS R7).

### 6.8 Consultation (lecture seule)

- **Back-office** : écran « Journal des événements » (rôle `caisse_lecture`, vue `fiscal.v_jet`) : filtres par source, période, code, gravité, opérateur ; pour chaque événement, lien vers les enregistrements `refs` et bouton « vérifier » (recalcul du hash et des signatures côté serveur avec l'implémentation indépendante). **Aucune action** d'édition, de masquage ou d'acquittement sur le JET : l'acquittement d'une alerte est un état technique (`technique.alerte`), et la décision prise est, le cas échéant, un nouvel événement.
- **Poste** : consultation des 30 derniers jours du JET local (responsable), en lecture seule.
- **Administration fiscale** (TECH-ACCES-01, LNE exig. 19) : rôle `caisse_lecture`, vue `fiscal.v_jet`, export (§ 6.9), `tilo-verify jet` (vérification de la chaîne et du catalogue), notice en français décrivant chaque code.
- Les alertes `ALERTE` et `CRITIQUE` sont poussées au tableau de bord et par notification (courriel / webhook interne) ; une `CRITIQUE` non suivie d'une résolution sous 24 h est relancée.

### 6.9 Export

- Le JET d'une période fait partie de **chaque** archive (`donnees/enregistrements.jsonl` + `csv/jet.csv`, AR § 6.3) avec `code_v` et le **dictionnaire des codes** (`schemas/jet-codes-v1.json` + description en français dans la notice) ; colonnes et fichiers intégrés dans AR § 6.2-6.4 le 2026-12-18 (I-INA-27).
- Export de contrôle à la demande : format `JET-CONTROLE/1` (CSV RFC 4180 : `source_id ; seq ; numero_jet ; horodatage ; date_metier ; code ; libelle_code ; gravite ; operateur ; responsable ; refs ; details_json ; hash`) + JSONL canonique, enveloppe de scellement d'AR § 9 ; tracé par un enregistrement `EXPORT` et son miroir.
- `tilo-verify jet <archive|base>` : contiguïté, signatures, schéma de `details` par code et `code_v`, gravités, miroirs présents (INV-INALT-04), chronologie (INV-INALT-09).

---

## 7. Règle « l'échec d'écriture du JET bloque l'opération »

### 7.1 Principe

Une opération sensible et sa trace forment un **tout** : si la trace ne peut pas être scellée durablement, l'opération n'a pas lieu (leçon Dolibarr : « ne jamais cesser silencieusement d'écrire le journal » ; MS § 6.3). Comme l'enregistrement métier et le JET sont dans la **même chaîne** et la **même transaction**, un échec du JET est un échec de l'opération.

### 7.2 Opérations bloquées

| Opération | Bloquée si le JET ne peut pas être écrit ? | Raison |
|---|---|---|
| Validation d'une vente, d'une facture, d'un justificatif provisoire | **oui** (ticket et JET éventuels dans la même transaction ; échec de la chaîne = échec de tout) | LEG-DATA-03 |
| Annulation, retour, échange, avoir, correction de règlement | **oui** | miroir `CONTRE_PASSATION` |
| Ouverture du tiroir (vente ou hors vente) | **oui** : le tiroir n'est commandé qu'**après** validation de l'enregistrement qui le justifie | `TIROIR_SANS_VENTE` |
| Ouverture / fermeture de session, mouvement d'espèces | **oui** | miroirs |
| Impression d'un duplicata | **oui** (impression après validation de `IMPRESSION` + `DUPLICATA`) | LNE exig. 9 |
| Impression d'un original | non bloquante en soi (le ticket est déjà validé) ; l'échec de l'enregistrement `IMPRESSION` met la source en état `BLOQUE` pour la suite | |
| Clôture J/M/A | **oui** (CL § 6.3) ; une clôture impossible bloque ensuite les ventes du jour suivant | LEG-CLOT-01 |
| Connexion d'un utilisateur | **oui**, sauf le profil « diagnostic » (§ 7.4) | traçabilité des accès |
| Changement de paramètre, de référentiel, de droits, d'heure | **oui** (version + JET dans la même transaction, § 2.3) | TECH-VERS-02 |
| Entrée / sortie du mode formation | **oui** | LEG-SECU-04 |
| Mise à jour logicielle, migration | **oui** (pas de mise à jour sans `MISE_A_JOUR` / `MIGRATION_SCHEMA`) | LEG-VERS |
| Archivage, export, purge | **oui** | LEG-ARCH-05 |
| Synchronisation (envoi des enregistrements déjà scellés) | **non** : elle n'écrit rien dans la chaîne locale ; elle reste **active** (elle met les données à l'abri sur le serveur) ; `SYNC_OK` est différé | |
| Consultation, rapport X affiché sans impression | non | non scellé |

### 7.3 Mode dégradé : il n'y en a pas pour l'encaissement

- Aucun « mode secours » ne permet d'encaisser sans chaîne (CLAUDE.md : interdits). La vente reste un panier non fiscal ; l'opérateur peut réessayer, pas « passer outre ».
- **Fichier d'incidents** (`incidents.ring`, 4 Mo pré-alloués, MS § 6.3) : chaque échec y est inscrit immédiatement (horodatage, opération, erreur), chaque entrée chaînée SHA-512 à la précédente et, si le signataire répond encore, signée. Au retour à la normale, les entrées sont recopiées dans un JET `ECHEC_ECRITURE_JOURNAL {incidents_recopies}` **avant toute autre opération** ; le fichier est ensuite marqué « recopié jusqu'à l'entrée n » (jamais tronqué avant recopie).
- **Paiement électronique déjà accepté** au moment de l'échec : la `PAIEMENT_TENTATIVE INITIEE` (scellée avant l'appel au TPE) impose la réconciliation au redémarrage (`RECONCILIATION_PAIEMENT`), puis un ticket ou un remboursement par écriture nouvelle (MS § 6.4).

### 7.4 État `BLOQUE` de la source

Entrée : échec de scellement, échec de l'empreinte de schéma, anomalie d'intégrité, rollback détecté, signataire indisponible, disque sous la réserve (ventes seulement). Dans cet état :
- écran rouge permanent, cause en clair, tiroir verrouillé, aucune impression fiscale ;
- actions possibles : nouvel essai, consultation, envoi des enregistrements déjà scellés, **profil diagnostic** (technicien authentifié localement : lecture des journaux `tracing`, test des périphériques sans tiroir, export des incidents) — ce profil **n'écrit rien** dans la chaîne et ne contourne aucun contrôle ; son usage est consigné dans le fichier d'incidents puis au JET (`INTERVENTION_TECHNIQUE`) dès le retour à la normale ;
- sortie : automatique dès qu'un scellement de test réussit (`VERIFICATION_INTEGRITE` OK, puis recopie des incidents) ; pour une anomalie d'intégrité, un rollback ou un fork : **décision humaine** tracée (`SOURCE_DEBLOQUEE` côté serveur), jamais automatique.

### 7.5 Alertes

| Niveau | Canal | Délai |
|---|---|---|
| Poste | écran rouge + signal sonore ; afficheur client « Caisse indisponible » | immédiat |
| Serveur (le poste est joignable) | le poste signale son état `BLOQUE` au serveur (requête de santé signée, hors chaîne) → alerte back-office | < 1 min |
| Serveur (le poste est muet) | aucune synchronisation ni signal de santé depuis le seuil D-05 → alerte « source silencieuse » (un blocage peut empêcher toute communication) | 15 min / 24 h (MS § 5.4.4) |
| Escalade | notification au responsable de l'établissement et à l'éditeur (mode SaaS) pour toute `CRITIQUE` | immédiat |

---

## 8. Duplicata

### 8.1 Définitions

- **Original** : première remise réussie d'un justificatif (impression, envoi électronique, affichage d'un QR de justificatif dématérialisé). Enregistrement `IMPRESSION {nature: ORIGINAL | ENVOI_ELECTRONIQUE}`.
- **Duplicata** : toute nouvelle remise d'un justificatif déjà remis, quel que soit le canal (réimpression, renvoi par courriel, nouvel affichage du QR). Une **première** remise après un échec d'impression n'est pas un duplicata (§ 5.7).
- Documents concernés : ticket (toutes natures), note, facture, justificatif provisoire, ticket Z / M / A (CL § 8.3 règle 1), bon d'avoir.

### 8.2 Règles

1. **Contenu** : rendu **exclusivement depuis le canon scellé** du document (`TicketCanonV1`, `ClotureCanonV1`…), jamais depuis les projections, le référentiel courant ni des valeurs recalculées (LEG-SECU-02). Mêmes lignes, mêmes montants, même numéro, même date et heure d'origine, même hash (16 premiers caractères) et même QR que l'original.
2. **Mentions ajoutées** (rendues par `RegimeFiscal::receipt_mentions`, MS § 12.2) :
   - en tête **et** en pied, double hauteur : « **DUPLICATA n° k** » ;
   - « Réimprimé le `<date heure>` par `<opérateur>` — poste `<source>` » ;
   - « Original n° `<numero>` émis le `<date heure d'origine>` » ;
   - identifiant de l'impression : `<etab>-<poste>-I<num_doc>` ;
   - sur une imprimante thermique, la mention est répétée entre les blocs (pas de filigrane réel, comme pour « SIMULATION », CL § 12.2) ; sur PDF et courriel, filigrane « DUPLICATA » en plus.
3. **Rang** `k` : compteur par **(document, source émettrice)**, contigu (1, 2, 3…), calculé sous le verrou de la source émettrice : `k = 1 + nombre de duplicatas de ce document déjà scellés par cette source`. Un duplicata peut être émis par la source d'origine ou, en ligne, par le back-office (`WEB-*` / `SRV-<etab>`) ; chaque émetteur tient son propre rang, et l'identifiant d'impression assure l'unicité globale. `tilo-verify` et le back-office affichent le **total** des duplicatas d'un document toutes sources confondues **[D-INA-07]**.
4. **Motif obligatoire** (liste fermée : `DEMANDE_CLIENT`, `PERTE`, `GARANTIE`, `COMPTABILITE`, `CONTROLE`, `AUTRE` + texte) ; droit `DUPLICATA` ; responsable requis à partir du 2ᵉ duplicata d'un même document par une même source **[D-INA-06]**.
5. **Transaction** : `BEGIN` → `IMPRESSION {nature: DUPLICATA, document_ref (avec hash), rang_duplicata, canal, motif}` → JET `DUPLICATA` (miroir) → `COMMIT` → **seulement ensuite** rendu et impression. Échec de l'impression physique après commit : `IMPRESSION {ECHEC_IMPRESSION}` + miroir ; le duplicata reste compté (il a été demandé et tracé) ; une nouvelle tentative est un nouveau duplicata (rang suivant) **[D-INA-07]**.
6. **Document d'une période close ou purgée** : autorisé (le duplicata n'est pas une transaction ; exempté d'INV-06, MS § 6.1) ; si le canon n'est plus en ligne, il est relu depuis l'archive WORM et vérifié avant rendu.
7. **Duplicata d'un Z** : même règle ; le X n'est jamais un duplicata (il n'est pas scellé ; son impression est tracée par `RAPPORT_X`).
8. **Formation** : mentions de formation **en plus** (CL § 12.2) ; numérotation `F-`.

### 8.3 Traçabilité

Chaque duplicata laisse : un enregistrement `IMPRESSION` (classe `TRANSACTION`, archivé), son miroir JET `DUPLICATA` (classe `TRACE`, jamais purgé), un compteur `duplicatas` dans le Z de la période de réimpression (CL § 3.1), et le rang dans le justificatif lui-même. Invariant INV-INALT-07.

---
## 9. Transactions, invariants et tests

### 9.1 Transactions types (poste ; le serveur suit le même schéma sous `verrouiller_tete`)

| Opération | Enregistrements scellés dans **une** transaction, dans l'ordre | Après `COMMIT` seulement |
|---|---|---|
| Vente | [`JET LIGNE_SUPPRIMEE` agrégé] → `TICKET VENTE` → [`JET PRIX_MODIFIE`]* → [`JET REMISE_SEUIL`]* | tiroir, affichage, impression, puis `IMPRESSION ORIGINAL` (transaction suivante) |
| Annulation ou retour | `TICKET ANNULATION` (ou `RETOUR`) → `JET CONTRE_PASSATION` | remboursement espèces (tiroir), impression |
| Échange | `TICKET RETOUR` → `JET CONTRE_PASSATION` → `TICKET VENTE` (`lien`) | idem |
| Duplicata | `IMPRESSION DUPLICATA` → `JET DUPLICATA` | impression |
| Tiroir hors vente | `JET TIROIR_SANS_VENTE` | ouverture du tiroir |
| Ouverture de session | `SESSION_OUVERTURE` → `JET SESSION_OUVERTE` | — |
| Mouvement d'espèces | `MOUVEMENT_ESPECES` → `JET MOUVEMENT_ESPECES` | tiroir |
| Z | (CL § 6.3) [`SESSION_FERMETURE` → `JET SESSION_FERMEE`] → `CLOTURE` Z [→ M → A] → `JET CLOTURE_EFFECTUEE` | impression |
| Changement de paramètre (serveur) | version de référentiel + `JET PARAM_*` (`SRV-<etab>`) | diffusion du jeu aux postes |

### 9.2 Invariants `INV-INALT-*` (vérifiés à l'écriture quand c'est possible, à l'ingestion, par la tâche périodique du serveur et par `tilo-verify`)

| ID | Invariant | Où |
|---|---|---|
| INV-INALT-01 | **Immutabilité** : pour tout enregistrement, hash recalculé = hash stocké ; projection re-canonicalisée = canon (INV-09) ; un enregistrement présent dans une archive ou couvert par un lot contre-signé ou un ancrage a, en base, exactement le même hash | ingestion, périodique, verify |
| INV-INALT-02 | **Registre = chaîne** : `tete_chaine.dernier_seq = max(chaine_index.seq)` et `dernier_hash` = hash correspondant ; idem `tete_compteur` par type ; sur le poste, tête locale ≥ dernier ACK | démarrage, périodique |
| INV-INALT-03 | **Contiguïté** : `seq` 1..n sans trou ni doublon et `prev_hash` chaîné (INV-01) ; `num_doc` 1..n par type (INV-02) ; continuité entre segments SQLite (`segment_genese`) et entre archives (AR) ; versions de référentiel 1..n par objet | écriture (trigger), ingestion, verify |
| INV-INALT-04 | **Miroirs** : chaque enregistrement de la liste § 6.3 est suivi, dans la même transaction et avant tout enregistrement étranger à l'opération, de son JET miroir qui le cite (`refs[MIROIR_DE]` avec son hash) ; aucun JET miroir sans original | écriture (trigger différé), verify |
| INV-INALT-05 | **Contre-passation** : `ref` existe, est antérieure, de nature `VENTE`, hash égal ; signes ; lignes `ref_num` existantes ; PU, taux, libellé, article égaux à ceux de la ligne d'origine ; Σ par ligne ≥ −vendu ; au plus une `ANNULATION` par original et rien après elle ; annulation = inverse exact ; motif et (si exigé) responsable présents (complète INV-05) | écriture (local), ingestion (inter-sources : alerte), verify |
| INV-INALT-06 | **Pas de correction de correction** : aucune `ref` ne vise une `ANNULATION` ou un `RETOUR` (sauf `REEMISSION` visant une annulation) | écriture, verify |
| INV-INALT-07 | **Duplicata** : `document_ref` existe avec le même hash ; `rang_duplicata` contigu par (document, source émettrice) ; un duplicata n'existe que si une remise réussie antérieure existe (`IMPRESSION ORIGINAL` ou `ENVOI_ELECTRONIQUE`) | écriture, verify |
| INV-INALT-08 | **Catalogue JET** : `code` connu dans `code_v` ; `details` conforme au schéma du code ; gravité conforme à la règle du catalogue ; chaîne d'émission autorisée pour ce code (§ 6.4) | écriture, ingestion, verify |
| INV-INALT-09 | **Temps** : `horodatage_n ≥ horodatage_{n−1} − tolérance` sauf `HEURE_CORRIGEE` intercalé (MS § 4.3 point 6), sur **tous** les enregistrements horodatés de la source et pas seulement le JET (TECH-HORO-01 : refus au poste, rejet à l'ingestion, `HORODATAGE_RECULE` dans `tilo-verify` ; règle pure `tilo_fiscal::chaine::chronologie`) ; `date_metier` non décroissante hors exemptions INV-06 (`JET` — miroirs compris —, `IMPRESSION`, `CLOTURE` de cascade : CL INV-CLO-12 et report CL I-09) | écriture, verify |
| INV-INALT-10 | **Pas de recul** : tête serveur ≥ tout ACK émis et ≥ dernière tête ancrée ; une source ayant reculé n'a plus aucun enregistrement après son `SOURCE_BLOQUEE {RECUL_APRES_RESTAURATION}` (sauf JET) | démarrage serveur, verify |
| INV-INALT-11 | **Référentiel tracé** : chaque version de référentiel a son JET `PARAM_*` de même `hash_contenu` ; chaque ticket cite des `article_version` existantes, et le jeu appliqué (`REFERENTIEL_APPLIQUE`) précède le ticket dans la chaîne du poste | ingestion, verify |
| INV-INALT-12 | **Schéma** : empreinte du schéma = empreinte attendue pour la version ; triggers fiscaux présents et activés (`tgenabled = 'O'`) | démarrage, périodique |
| INV-INALT-13 | **Orphelins** : aucun enregistrement n'a pour hash un `hash_orphelin` divulgué ; un `SIGNATURE_ORPHELINE` occupe la position orpheline (`seq` déclaré = son propre `seq`) | ingestion, verify |
| INV-INALT-14 | **Version** : tout changement de `version_logicielle` entre deux enregistrements consécutifs d'une source est porté par un `VERSION_LOGICIEL` (premier enregistrement de la nouvelle version, après `DEMARRAGE`) | verify |
| INV-INALT-15 | **Démarrage** : tout `DEMARRAGE` sans `ARRET` précédent depuis le `DEMARRAGE` antérieur porte `arret_anormal = true` | verify |
| INV-INALT-16 | **Formation** : aucun enregistrement `mode = FORMATION` ni source `F-*` dans la base réelle ; chaque `ENTREE_ECOLE` est suivi d'un `SORTIE_ECOLE` avant toute vente réelle (complète INV-10) | ingestion, verify |

Toute violation → `ANOMALIE_INTEGRITE {invariant_id}` (serveur), **aucune correction automatique** ; INV-INALT-05 inter-sources → `RETOUR_EXCEDENTAIRE`.

### 9.3 Tests de propriétés (`proptest`, `tilo-fiscal` et `caisse-store-*`)

- Pour toute suite aléatoire d'opérations (ventes, corrections, duplicatas, sessions, Z) entrecoupée d'erreurs injectées (échec de signature, `ROLLBACK`, `SQLITE_BUSY`, disque plein) : `seq` et `num_doc` restent contigus ; tous les invariants INV-INALT tiennent ; aucun enregistrement sans miroir.
- Pour tout ticket et tout ensemble de retours générés : le cumul ne dépasse jamais la vente ; l'annulation totale est l'inverse exact ; aucune combinaison ne produit un ticket mixte.
- Canon JET : pour tout `JetEvent` généré, `parse(canonicalize(e)) = e` et le schéma de `details` est respecté ; un champ inconnu est refusé.
- Le type `Seq` ne peut pas décroître ni sauter (pas d'API publique autre que `succ`) : tests de compilation (`trybuild`) des usages interdits (muter un `TicketScelle`, annuler une `Annulation`, construire une `Allocation` hors transaction).

### 9.4 Suite « attaquant » (complète MS § 13.3 et CL § 17.4) — chaque cas doit être détecté, avec un message précis

| # | Falsification | Détection attendue |
|---|---|---|
| T-01 | `UPDATE` direct d'un montant en PostgreSQL par `caisse_app` | refus (privilège) ; tentative journalisée (`log_min_error_statement`) → `ACCES_BASE_ANORMAL` |
| T-02 | idem par un superutilisateur après `ALTER TABLE … DISABLE TRIGGER` ou `session_replication_role = replica` | empreinte de schéma (si trigger désactivé) ; pgaudit → `ACCES_BASE_ANORMAL` ; INV-INALT-01 (hash ≠ canon ou projection ≠ canon) ; contre-signature du lot et archive divergentes |
| T-03 | modification d'un montant dans SQLite via `sqlite3` après `DROP TRIGGER` | empreinte `sqlite_schema` au démarrage → blocage ; INV-INALT-01 ; serveur : hash ≠ hash déjà acquitté → `FORK_DETECTE` |
| T-04 | suppression d'une ligne (`DELETE`) d'un ticket au milieu de la chaîne (poste et serveur) | INV-INALT-01 (projection ≠ canon) ; suppression de l'enregistrement complet → trou (INV-INALT-03) |
| T-05 | suppression du dernier enregistrement (troncature de queue) | signataire en avance (`ROLLBACK_DETECTE`), ACK serveur, Z imprimé |
| T-06 | réordonnancement de deux enregistrements (échange des `seq`) | `prev_hash` incohérent, hash recalculé faux |
| T-07 | insertion d'un enregistrement forgé au milieu | signatures invalides ; contiguïté |
| T-08 | restauration d'une ancienne copie de la base du poste | `ROLLBACK_DETECTE` (signataire, TPM NV, ACK) ; serveur 423 |
| T-09 | restauration d'une ancienne sauvegarde PostgreSQL | état `RESTAURE`, têtes < ancrage → sources serveur closes, postes renvoient |
| T-10 | rejeu d'un lot déjà accepté | idempotence (ACK d'origine), aucun doublon |
| T-11 | rejeu d'un lot modifié (même `seq`, autre contenu) | `FORK_DETECTE`, quarantaine |
| T-12 | horloge du poste reculée d'une heure puis vente | INV-INALT-09, TECH-HORO-01 → écriture refusée (`HORLOGE_RECULEE`), un `HORLOGE_ANOMALIE {reference: CHAINE, action: BLOCAGE}`, blocage jusqu'à ce que l'horloge dépasse le dernier horodatage (ou `HEURE_CORRIGEE`) ; date métier ≤ dernier Z refusée (INV-06) ; démarrage refusé tant que l'horloge est reculée (`tilo-poste-noyau/tests/integration/horloge.rs`) |
| T-13 | horloge avancée d'un an | `HORLOGE_ANOMALIE {BLOCAGE}` à l'ouverture de session (CL D-CLO-07) |
| T-14 | ticket d'annulation pointant vers un original modifié (référence par numéro, hash différent) | `ref.hash` ≠ hash de l'original (INV-INALT-05) |
| T-15 | retour au prix courant (supérieur au prix vendu) | INV-INALT-05 (PU ≠ ligne d'origine) |
| T-16 | double annulation d'un même ticket sur deux postes hors ligne | chaque poste accepte localement ; serveur : `RETOUR_EXCEDENTAIRE` |
| T-17 | annulation d'une annulation forgée en base | INV-INALT-06 |
| T-18 | suppression d'un JET miroir | trou dans la chaîne ; INV-INALT-04 |
| T-19 | modification directe de `fiscal.tete_chaine` (superutilisateur) pour sauter un numéro | le trigger de contiguïté refuse l'insertion suivante, ou INV-INALT-02 ; aucun trou dans `chaine_index` possible sans clé |
| T-20 | remplacement du binaire par une version modifiée | `VERSION_LOGICIEL` avec empreinte inconnue ; signature du paquet invalide (`MISE_A_JOUR`) ; version non couverte par la justification |
| T-21 | signature orpheline exploitée : présenter au serveur le contenu orphelin | INV-INALT-13 |
| T-22 | duplicata fabriqué hors logiciel (PDF retouché) | absent du JET ; rang et identifiant d'impression introuvables ; hash du QR différent |
| T-23 | modification d'un référentiel sans JET (INSERT direct d'une version) | trigger différé `referentiel.exiger_jet` ; INV-INALT-11 |
| T-24 | perte totale de `technique.db` / du schéma `technique` | aucune perte fiscale ; état recalculé (§ 2.4) |

### 9.5 Pannes (complète MS § 13.4)

- `kill -9` à **chaque** étape de `sceller_dans_tx` (avant et après signature, entre deux `INSERT`, pendant le `COMMIT`) et du miroir, sur 10 000 itérations : ni trou, ni enregistrement sans signature, ni original sans miroir, ni justificatif sans enregistrement ; les signatures orphelines sont toutes divulguées au redémarrage.
- Coupure d'alimentation simulée (machine virtuelle) pendant le `fsync` du WAL ; disque plein au `COMMIT` ; `SQLITE_BUSY` prolongé ; `lock_timeout` PostgreSQL ; HSM indisponible au milieu d'un lot d'ingestion.
- Fichier d'incidents plein (anneau) : l'entrée la plus ancienne **non recopiée** n'est jamais écrasée ; au-delà, blocage complet.

### 9.6 Scénarios fiscaux (complètent MS § 13.5 et CL § 17.3)

Annulation dans la journée ; annulation d'un ticket de la veille (période close) ; retour partiel de 2 articles sur 5 en deux fois ; échange avec solde à payer ; échange avec solde à rembourser ; avoir émis puis utilisé ; correction de moyen de paiement ; réémission après annulation erronée ; retour refusé hors ligne faute d'original ; double retour inter-postes (alerte) ; duplicata ×3 avec motif et responsable ; duplicata d'un Z ; duplicata d'un ticket purgé (relu dans l'archive) ; changement de prix puis retour (prix d'origine) ; changement de taux de TVA puis retour (taux d'origine) ; mise à jour logicielle (`MISE_A_JOUR` + `VERSION_LOGICIEL`, compteurs continus) ; poste remplacé (nouvelle série, report) ; restauration serveur (sources web closes, postes renvoient) ; formation (aucun compteur réel consommé hors `ENTREE_ECOLE` / `SORTIE_ECOLE`).

---

## 10. API Rust

Esquisses originales ; crates : `tilo-domain` (types métier), `tilo-fiscal` (canon, chaînage, JET, invariants, sans I/O), `caisse-store-local` / `caisse-store-pg` (implémentations), `caisse-signer` (signataire). Erreurs typées (`thiserror`), pas de `unwrap()` (CLAUDE.md).

### 10.1 Newtypes de numérotation

```rust
/// Position dans la chaîne d'une source (>= 1). Pas d'arithmétique publique : on ne peut
/// qu'obtenir le successeur. Aucune conversion publique depuis u64 : un Seq vient d'une
/// allocation ou d'une lecture vérifiée.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
pub struct Seq(core::num::NonZeroU64);
impl Seq {
    pub const PREMIER: Seq = Seq(core::num::NonZeroU64::MIN);
    pub fn succ(self) -> Result<Seq, CompteurError> { /* checked_add(1), borne 2^53 - 1 (canon) */ }
    pub fn get(self) -> u64 { self.0.get() }
    pub(crate) fn from_verified(v: u64) -> Result<Seq, CompteurError> { /* lecture de base vérifiée */ }
}
/// Numéro de document par (source, type). Mêmes règles que Seq.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NumDoc(core::num::NonZeroU64);
/// Rang de duplicata par (document, source émettrice).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RangDuplicata(core::num::NonZeroU32);
/// Identifiant de source validé : P-<etab>-<poste> | WEB-<site> | SRV-<etab> | SRV-A | F-<etab>-<poste>.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceId(Box<str>);
pub struct Hash512(pub [u8; 64]);

/// Référence cryptographique à un enregistrement (jamais un simple identifiant).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordRef { pub source: SourceId, pub seq: Seq, pub hash: Hash512 }

#[derive(Debug, thiserror::Error)]
pub enum CompteurError {
    #[error("dépassement de capacité du compteur (borne canonique 2^53 - 1)")] Depassement,
    #[error("valeur nulle ou négative lue en base")] Invalide,
}
```

### 10.2 Transaction fiscale et allocation (sans trou par construction)

```rust
/// Tête de chaîne lue sous verrou exclusif.
pub struct ChainHead {
    pub source: SourceId,
    pub dernier_seq: Option<Seq>,                  // None = genèse
    pub dernier_hash: Hash512,                     // genèse si None
    pub bloquee: bool,
}

/// Allocation : jeton à usage unique, non clonable, lié à la transaction qui l'a produit.
/// Elle ne peut être consommée que par FiscalTx::append, qui contrôle tx_id et l'égalité
/// seq == tête + 1. Abandonnée (drop) sans append : rien n'est consommé (la transaction sera
/// annulée, ou une nouvelle allocation renverra le même seq).
#[must_use = "une allocation non scellée annule l'opération"]
pub struct Allocation {
    tx_id: TxId,
    pub seq: Seq,
    pub num_doc: NumDoc,
    pub type_enr: TypeEnr,
    pub prev_hash: Hash512,
    pub prev_type_hash: Option<Hash512>,
}

/// Transaction d'écriture d'UNE source, ouverte sous verrou exclusif
/// (SQLite : BEGIN IMMEDIATE ; PostgreSQL : fiscal.verrouiller_tete … FOR UPDATE).
/// Drop sans commit = ROLLBACK. Aucune méthode de modification ou de suppression.
pub trait FiscalTx {
    fn head(&self) -> &ChainHead;
    fn allocate(&mut self, t: TypeEnr) -> Result<Allocation, StoreError>;
    fn append(&mut self, rec: SealedRecord) -> Result<RecordRef, StoreError>; // vérifie l'allocation
    fn commit(self) -> Result<CommitReceipt, StoreError>;                     // durable au retour
}

pub trait FiscalStore {
    type Tx<'a>: FiscalTx where Self: 'a;
    fn begin_exclusive(&mut self, source: &SourceId) -> Result<Self::Tx<'_>, StoreError>;
    fn read(&self, r: &RecordRef) -> Result<SealedRecord, StoreError>;     // vérifie le hash
    fn read_range(&self, source: &SourceId, de: Seq, a: Seq) -> Result<Vec<SealedRecord>, StoreError>;
    // Aucune méthode update / delete / truncate (MS § 12.2). La purge est une procédure séparée.
}

/// Scellement : canonicalise, hache, fait signer, construit le SealedRecord.
pub trait Sealer {
    fn seal(&self, alloc: Allocation, body: RecordBody) -> Result<SealedRecord, SealError>;
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("verrou de la source {0:?} non obtenu")] Verrou(SourceId),
    #[error("source bloquée : seul le JET est admis")] SourceBloquee,
    #[error("contiguïté violée (attendu {attendu}, reçu {recu})")] Contiguite { attendu: u64, recu: u64 },
    #[error("allocation d'une autre transaction")] AllocationEtrangere,
    #[error("miroir JET manquant pour {0:?}")] MiroirManquant(TypeEnr),
    #[error("écriture durable impossible : {0}")] Durabilite(String),
    #[error("intégrité : {0}")] Integrite(String),
}
```

### 10.3 Ticket : typestate (aucune mutation après validation, corrections typées)

```rust
mod sealed { pub trait Sealed {} }
/// Natures de ticket au niveau des types.
pub trait Nature: sealed::Sealed { const NATURE: NatureTicket; }
pub enum Vente {}
pub enum Annulation {}
pub enum Retour {}
impl sealed::Sealed for Vente {}
impl sealed::Sealed for Annulation {}
impl sealed::Sealed for Retour {}
impl Nature for Vente { const NATURE: NatureTicket = NatureTicket::Vente; }
impl Nature for Annulation { const NATURE: NatureTicket = NatureTicket::Annulation; }
impl Nature for Retour { const NATURE: NatureTicket = NatureTicket::Retour; }
/// Marqueur des natures correctives.
pub trait Correction: Nature {}
impl Correction for Annulation {}
impl Correction for Retour {}

/// Panier : seul objet mutable, NON fiscal. Chaque suppression produit un événement
/// à journaliser (LIGNE_SUPPRIMEE, agrégé ou immédiat selon l'état, § 4.1).
pub struct Panier { /* lignes, remises, état d'envoi en préparation, provisoires émis */ }
impl Panier {
    pub fn ajouter(&mut self, l: LigneSaisie) -> Result<NumLigne, PanierError>;
    pub fn supprimer(&mut self, n: NumLigne, motif: Option<Motif>) -> Result<SuppressionLigne, PanierError>;
    pub fn valider(self, reglements: Reglements, ctx: &ContexteVente)
        -> Result<TicketBrouillon<Vente>, ValidationError>; // consomme le panier
}

/// Ticket calculé, immuable, pas encore scellé (aucune méthode &mut).
pub struct TicketBrouillon<N: Nature> { canon: TicketCanonV1, evenements: Vec<JetEvent>, _n: PhantomData<N> }

/// Ticket scellé : champs privés, pas de &mut, pas de DerefMut, pas de conversion vers un
/// brouillon. Ne se construit que par FiscalTx::append (ou par une lecture vérifiée).
pub struct TicketScelle<N: Nature, M: Mode> { rec: SealedRecord, canon: TicketCanonV1, _p: PhantomData<(N, M)> }
impl<N: Nature, M: Mode> TicketScelle<N, M> {
    pub fn canon(&self) -> &TicketCanonV1 { &self.canon }
    pub fn reference(&self) -> RecordRef { /* source, seq, hash */ }
}

/// Preuve d'autorisation pour un droit D (produite par le service d'habilitation après
/// authentification de l'opérateur et, si exigé, du responsable).
pub struct Autorisation<D: Droit> { operateur: OperateurRef, responsable: Option<OperateurRef>, _d: PhantomData<D> }

/// Corrections : définies UNIQUEMENT sur un ticket de vente réel scellé.
/// TicketScelle<Annulation, _> et TicketScelle<Retour, _> n'ont pas ces méthodes :
/// annuler une annulation ne compile pas (INV-INALT-06). Le mode formation n'a pas de
/// passerelle vers le réel (M = Reel imposé).
impl TicketScelle<Vente, Reel> {
    pub fn annuler(&self, motif: Motif, auth: Autorisation<DroitCorrection>,
                   deja: &CumulCorrections, ctx: &ContexteVente)
        -> Result<TicketBrouillon<Annulation>, CorrectionError>;
    pub fn retourner(&self, lignes: &[RetourLigne], motif: Motif, auth: Autorisation<DroitCorrection>,
                     deja: &CumulCorrections, reglement: Remboursement, ctx: &ContexteVente)
        -> Result<TicketBrouillon<Retour>, CorrectionError>;
}
pub struct RetourLigne { pub ref_num: NumLigne, pub quantite_milli: QuantiteRetour /* > 0, sera négativée */ }

#[derive(Debug, thiserror::Error)]
pub enum CorrectionError {
    #[error("cumul des corrections supérieur à la quantité vendue (ligne {0})")] CumulDepasse(u32),
    #[error("ticket déjà annulé")] DejaAnnule,
    #[error("ligne {0} inexistante dans l'original")] LigneInconnue(u32),
    #[error("responsable requis : {0}")] ResponsableRequis(&'static str),
    #[error("original indisponible hors ligne")] OriginalIndisponible,
    #[error("période de l'original close et droit insuffisant")] PeriodeClose,
}
```

### 10.4 Service d'opérations fiscales (une opération = une transaction = enregistrements + JET)

```rust
pub trait OperationsFiscales {
    fn vendre(&mut self, t: TicketBrouillon<Vente>) -> Result<TicketScelle<Vente, Reel>, OperationError>;
    /// Scelle aussi le miroir CONTRE_PASSATION dans la même transaction.
    fn corriger<N: Correction>(&mut self, t: TicketBrouillon<N>) -> Result<TicketScelle<N, Reel>, OperationError>;
    fn echanger(&mut self, r: TicketBrouillon<Retour>, v: TicketBrouillon<Vente>)
        -> Result<(TicketScelle<Retour, Reel>, TicketScelle<Vente, Reel>), OperationError>;
    /// IMPRESSION + JET DUPLICATA, puis rendu après COMMIT.
    fn duplicata(&mut self, doc: &RecordRef, motif: Motif, canal: Canal, auth: Autorisation<DroitDuplicata>)
        -> Result<DuplicataScelle, OperationError>;
    fn tiroir_sans_vente(&mut self, motif: MotifTiroir, auth: Autorisation<DroitTiroir>)
        -> Result<PermisTiroir, OperationError>;
}
/// Jeton exigé par le pilote du tiroir : ne s'obtient qu'après COMMIT d'un enregistrement qui
/// justifie l'ouverture (vente avec espèces, remboursement, mouvement, TIROIR_SANS_VENTE).
pub struct PermisTiroir { justifie_par: RecordRef }
```

### 10.5 JET

```rust
/// Catalogue fermé (§ 6.4). Ajouter une variante = incrémenter CODE_V et la notice.
pub const CODE_V: u16 = 1;
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(tag = "code", content = "details", rename_all = "SCREAMING_SNAKE_CASE", deny_unknown_fields)]
#[non_exhaustive]
pub enum JetEvent {
    Demarrage(Demarrage),
    Arret(Arret),
    VersionLogiciel(VersionLogiciel),
    MiseAJour(MiseAJour),
    Connexion(Connexion),
    EchecConnexion(EchecConnexion),
    SessionOuverte(MiroirSession),
    ContrePassation(ContrePassation),
    Duplicata(DuplicataEvt),
    TiroirSansVente(TiroirSansVente),
    ParamModifie(ParamModifie),
    ParamFiscalModifie(ParamFiscalModifie),
    AnomalieIntegrite(AnomalieIntegrite),
    SignatureOrpheline(SignatureOrpheline),
    // … une variante par code du § 6.4, chacune avec sa structure de détails
}
impl JetEvent {
    pub fn code(&self) -> JetCode;
    pub fn gravite(&self) -> Gravite;             // règle du catalogue, éventuellement selon les détails
    pub fn chaines_autorisees(&self) -> &'static [NatureSource];
    pub fn miroir_de(&self) -> Option<TypeEnr>;
}
pub struct JetCommun {
    pub operateur: Option<OperateurRef>,
    pub responsable: Option<OperateurRef>,
    pub session: Option<RecordRef>,
    pub refs: Vec<(RoleRef, RecordRef)>,
}
/// Seule porte d'entrée vers le JET (jamais tracing). Écrit dans la transaction fournie.
pub trait Journal {
    fn record(&self, tx: &mut dyn FiscalTxDyn, commun: JetCommun, evt: JetEvent)
        -> Result<RecordRef, JournalError>;
}
/// Fichier d'incidents (anneau pré-alloué, chaîné SHA-512) : utilisé quand la base refuse.
pub trait IncidentRing {
    fn push(&mut self, inc: Incident) -> Result<IncidentId, RingError>;      // fsync
    fn non_recopies(&self) -> Result<Vec<Incident>, RingError>;
    fn marquer_recopies(&mut self, jusqu_a: IncidentId, jet: &RecordRef) -> Result<(), RingError>;
}
/// État de la source (§ 7.4), dérivé, jamais persisté comme vérité.
pub enum EtatSource { Operationnelle, Bloquee { depuis: Horodatage, cause: CauseBlocage } }
```

### 10.6 Signataire du poste : anti-retour et orphelins

```rust
pub struct DemandeSignature<'a> {
    pub source: &'a SourceId,
    pub seq: Seq,
    pub prev_hash: &'a Hash512,
    pub hash: &'a Hash512,
    pub tbs: &'a [Tbs],                           // un TBS par algorithme exigé (MS § 4.3)
    pub divulgation: Option<&'a [u8]>,            // canon du JET SIGNATURE_ORPHELINE (§ 5.12)
}
pub trait SignataireChaine: Send + Sync {
    fn etat(&self) -> Result<EtatSignataire, SignerError>;   // dernier (seq, prev_hash, hash) signé
    fn signer(&self, d: DemandeSignature<'_>) -> Result<Vec<SignatureBytes>, SignerRefus>;
}
#[derive(Debug, thiserror::Error)]
pub enum SignerRefus {
    #[error("seq {demande} inférieur ou égal au dernier signé {dernier}")] SeqNonCroissant { demande: u64, dernier: u64 },
    #[error("prev_hash différent du dernier signé")] PrevHashInattendu,
    #[error("position {seq} déjà signée : divulgation SIGNATURE_ORPHELINE exigée")] OrphelinNonDivulgue { seq: u64 },
    #[error("conteneur de clé indisponible : {0}")] Conteneur(String),
}
```

### 10.7 Duplicata

```rust
/// Le rendu ne prend QUE des données scellées : impossible de rendre depuis une projection.
pub trait RenduJustificatif {
    fn original(&self, doc: &SealedRecord, mentions: &[Mention]) -> Result<Justificatif, RenduError>;
    fn duplicata(&self, doc: &SealedRecord, imp: &ImpressionScellee /* nature DUPLICATA, rang */,
                 mentions: &[Mention]) -> Result<Justificatif, RenduError>;
}
```

---
## 11. Impacts sur les autres documents de conception

### 11.1 modele-stockage.md (MS)

| # | § de MS | Changement | Nature |
|---|---|---|---|
| I-INA-01 | § 3.6, § 7.2, § 7.6 | Allocation serveur : `pg_advisory_xact_lock(hashtext(…))` et isolement `SERIALIZABLE` **remplacés** par `SELECT … FOR UPDATE` sur `fiscal.tete_chaine` (`fiscal.verrouiller_tete`), isolement `READ COMMITTED`, `lock_timeout` ; nouvelles tables `tete_chaine`, `tete_compteur`, fonctions et triggers `controler_contiguite`, `avancer_tete`, `tete_monotone` (§ 3.9) ; ordre de verrouillage poste → `SRV-<etab>` → `SRV-A` | **écart** (ADR 0002 proposé) |
| I-INA-02 | § 3.6 « Droits » | `REVOKE UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER` explicites sur chaque table **et partition** ; `ALTER DEFAULT PRIVILEGES` ; aucun privilège de `caisse_app` sur les registres ; rôle `caisse_auditeur` ; `caisse_migration NOINHERIT` ; paramètres `synchronous_commit`, `lock_timeout`, `REVOKE SET ON PARAMETER` ; contrôle de configuration au démarrage | ajout |
| I-INA-03 | § 3.6 event trigger | liste complétée (§ 3.4) ; event trigger `sql_drop` ; triggers `TRUNCATE` sur chaque partition ; partitions créées 24 mois à l'avance par `caisse_migration` | ajout |
| I-INA-04 | § 3.6, § 3.7 | empreinte du schéma (§ 3.8) vérifiée au démarrage et périodiquement | ajout |
| I-INA-05 | § 3.7 | PRAGMA complétés (`cell_size_check`, `locking_mode = EXCLUSIVE` [D-INA-03], `application_id`, `user_version`, `SQLITE_DBCONFIG_DEFENSIVE`) ; authorizer ; trigger de contiguïté `enregistrement_contiguite` ; table `segment_genese` ; tables `ref_version`, `ref_jeu` ; liste exhaustive des tables protégées | ajout |
| I-INA-06 | § 3.4.1, § 3.6 `fiscal.ticket`, `ticket_ligne` | `ref.hash` ; `type_correction`, `lien`, `motif_code`, `responsable`, `lignes[].ref_num`, `lignes[].prix_reference`, `origine_periode_close` ; CHECK de signe et de cohérence ; vues `v_cumul_corrections`, `v_corrections` ; projection `justificatif_provisoire` (PG et SQLite) | ajout (avant de figer `canon_v = 1`) |
| I-INA-07 | § 3.4.6, § 3.6 `fiscal.jet` | catalogue normatif du § 6.4 (79 codes) remplace la liste « extrait » ; canon `JetCanonV1` (§ 6.2) ; colonnes `code_v`, `responsable_id`, `session_seq`, `refs`, `miroir_de_seq`, `date_metier`, `horodatage` ; vue `fiscal.v_jet` ; règle des miroirs + trigger `t_miroir` | ajout |
| I-INA-08 | § 3.4.5, § 3.6 `fiscal.impression` | précision : original = première remise réussie ; duplicata = remise suivante ; `rang_duplicata` par (document, source émettrice) ; `document_ref` avec hash ; miroir JET | précision |
| I-INA-09 | § 3.5 | tables `regle_prix_version`, `attribution_role_version` ; contiguïté des versions ; trigger `referentiel.exiger_jet` ; secrets d'authentification hors référentiel (`technique.credential`) + `SECRET_UTILISATEUR_MODIFIE` | ajout |
| I-INA-10 | § 3.6 « Technique » | tables techniques autorisées listées (§ 2.4) : `credential`, `session_http`, `panier_web`, `alerte` (+ `archive_tache` d'AR) | ajout |
| I-INA-11 | § 6.1 | invariants INV-INALT-01 à 16 (§ 9.2) | ajout |
| I-INA-12 | § 6.2 | pseudo-code d'allocation précisé (§ 5.4) ; signature orpheline (§ 5.12) ; miroirs dans la transaction | précision |
| I-INA-13 | § 6.3 | opérations bloquées (§ 7.2), état `BLOQUE`, profil diagnostic sans écriture fiscale, alertes (§ 7.5) | précision |
| I-INA-14 | § 2.3 (M3, M4), § 5.4, § 6.5 | `caisse-signer` : règle de la position orpheline (le refus strict d'un « `seq` déjà signé » rendait impossible la reprise après une panne entre signature et commit sans créer de trou) | **écart** |
| I-INA-15 | § 6.5, § 7.5, § 10.7 | restauration : source serveur ou web dont la tête a reculé sous un numéro publié = close + successeur ; état `RESTAURE` ; réingestion depuis les postes | précision |
| I-INA-16 | § 12.2 | traits `FiscalTx`, `Sealer`, `OperationsFiscales`, `Journal`, `IncidentRing`, `SignataireChaine`, `RenduJustificatif` ; newtypes `Seq`, `NumDoc`, `RangDuplicata` ; typestate du ticket ; `FiscalStore::append(SealedBatch)` remplacé par la transaction explicite `begin_exclusive` / `allocate` / `append` / `commit` | **remplacement** |
| I-INA-17 | § 1.2 | matrice : LEG-INALT-02 « Types ANNULATION, AVOIR » → natures `ANNULATION` / `RETOUR` + `type_correction` (rejoint CL I-18) | coquille |
| I-INA-18 | § 3.2 | format affiché des numéros (§ 5.3), dont `num_doc` sur 8 chiffres [D-INA-10] et préfixes `FAC`, `PRO`, `Z/M/A`, `S`, `I` | précision |
| I-INA-19 | § 13.3, § 13.4, § 13.5 | suites T-01 à T-24, pannes § 9.5, scénarios § 9.6 | ajout |
| I-INA-20 | § 14.3 | décisions D-INA-01 à 15 | ajout |

**Suivi au 2026-12-18** : reports visant MS, intégrés par la révision dédiée de MS (hors du périmètre de la présente révision). Leurs reflets dans les autres documents de conception ont été faits : I-INA-01 → CL § 6.3 et AR § 11.2 ; I-INA-13 → CL § 6.2 et AR § 11.2 ; I-INA-16 → CL § 15 et AR § 20.2-20.3 ; I-INA-17 → OC TECH-STO-02.

### 11.2 clotures-grands-totaux.md (CL)

| # | § de CL | Changement | Nature |
|---|---|---|---|
| I-INA-21 | § 6.3 | transaction serveur sous `verrouiller_tete('SRV-<etab>')` au lieu de `pg_advisory_xact_lock` ; `SESSION_FERMETURE` forcée suivie de son miroir `SESSION_FERMEE` | écart (suite d'I-INA-01) |
| I-INA-22 | § 8.2 (canon `CLOTURE`), § 14 | compteurs ajoutés : `corrections_par_type` (`ANNULATION_TOTALE`, `RETOUR_PARTIEL`, `RETOUR_ECHANGE`, `CORRECTION_REGLEMENT`, `REEMISSION`), `prix_modifies`, `remises_seuil`, `lignes_supprimees`, `ventes_abandonnees` (montant indicatif), `retours_excedentaires` (clôture d'établissement) | ajout |
| I-INA-23 | § 3.1 | ligne « JET `TIROIR_SANS_VENTE`, `LIGNE_SUPPRIMEE`, `VENTE_ABANDONNEE` » complétée par `PRIX_MODIFIE`, `REMISE_SEUIL` (compteurs, aucun effet sur les totaux) ; les miroirs JET n'entrent dans aucun total (comptés une seule fois via l'enregistrement métier) | précision |
| I-INA-24 | § 7 | INV-CLO-12 : l'exemption couvre aussi les miroirs JET émis dans la transaction d'un Z (`SESSION_FERMEE`, `CLOTURE_EFFECTUEE`) | précision |
| I-INA-25 | § 13 | codes de CL intégrés au catalogue normatif (§ 6.4.10) sans changement | — |
| I-INA-26 | § 10.1 | réimpression d'un Z : mentions du duplicata (§ 8.2) | précision |

**Suivi au 2026-12-18** : I-INA-21 à 26 intégrés dans CL (respectivement § 6.3 ; § 8.2 et § 14.1 ; § 3.1 ; § 7 ; § 13 ; § 10.1).

### 11.3 archivage.md (AR)

| # | § d'AR | Changement | Nature |
|---|---|---|---|
| I-INA-27 | § 6.2, § 6.3 | `schemas/jet-codes-v1.json` (dictionnaire des codes, schémas de `details`, gravités) et description des codes dans la notice ; colonnes `code_v`, `responsable`, `refs` dans `jet.csv` ; colonnes `type_correction`, `ref_hash`, `motif_code`, `responsable` dans `tickets.csv` ; `ref_num`, `prix_reference` dans `ticket_lignes.csv` | ajout |
| I-INA-28 | § 11.3 | `EXPORT` et `ARCHIVE` confirmés comme **miroirs** de leurs enregistrements ; `ANCRAGE_ECHEC` ajouté | précision |
| I-INA-29 | § 14 | commande `tilo-verify jet` et contrôles INV-INALT-01 à 16 (dont miroirs, orphelins, catalogue) | ajout |
| I-INA-30 | § 15 | la purge des enregistrements `TRANSACTION` laisse les miroirs JET (classe `TRACE`) : un ticket d'annulation purgé reste référencé (source, seq, hash) dans le JET en ligne | précision |
| I-INA-31 | § 22 (DDL) | `fiscal.tete_chaine` / `tete_compteur` dans la liste « jamais purgées » | ajout |

**Suivi au 2026-12-18** : I-INA-27 à 31 intégrés dans AR (respectivement § 6.2-6.4 ; § 1.1 et § 11.3 ; § 14.2 ; § 15 ; § 15 et § 22). I-INA-30 et I-INA-31 sont aussi reflétés dans CL § 11.

### 11.4 obligations-caisse.md (OC) — à traiter par une PR dédiée

TECH-JET-01 : renvoyer au catalogue normatif (§ 6.4) ; TECH-STO-02 : renvoyer à la typologie (§ 4.2) ; ajouter **TECH-NUM-01** « numérotation fiscale sans séquence de base de données, allocation transactionnelle, aucune réutilisation d'une source ayant reculé » et **TECH-JET-02** « l'échec d'écriture du JET bloque l'opération » (aujourd'hui seulement dans MS § 6.3).

**Suivi au 2026-12-18** : intégré dans OC § 7 (TECH-JET-01 et TECH-STO-02 mis à jour, TECH-NUM-01 et TECH-JET-02 ajoutés, colonne de renvoi vers les documents de conception et l'ADR 0001), sans modification des citations légales.

---

## 12. Risques, points à vérifier, décisions ouvertes, sources

### 12.1 Risques

| # | Risque | Impact | Mitigation |
|---|---|---|---|
| RI-1 | Volume des miroirs et événements JET (≈ 6 Ko chacun, ML-DSA-87) | stockage poste et serveur | miroirs limités aux actions sensibles ; agrégation `LIGNE_SUPPRIMEE` et `SYNC_OK` [D-INA-09, D-INA-12] ; estimation : +10 à 60 enregistrements par poste et par jour, dans l'hypothèse de MS § 11.2 (35 à 50 JET/jour) **[à mesurer]** ; dans l'archive, ≈ 9,5 Ko par enregistrement, soit +3 % à +17 % pour le profil A (AR § 19.1) |
| RI-2 | Contention sur la tête d'un poste virtuel web très sollicité | latence des ventes en ligne | verrou court (seule la signature HSM a lieu pendant le verrou) ; plusieurs sources `WEB-<site>-<n>` |
| RI-3 | Blocage d'exploitation (JET indisponible, empreinte de schéma divergente après une mise à jour ratée) | caisse arrêtée | tests de migration, binaire et schéma livrés ensemble, empreinte calculée par la CI, procédure `INTERVENTION_TECHNIQUE` ; aucune dérogation |
| RI-4 | Le certificateur juge insuffisante l'agrégation des suppressions de panier, ou exige un JET distinct de la chaîne des ventes | refonte partielle | `prev_type_hash` (chaîne secondaire du JET) ; option « une `LIGNE_SUPPRIMEE` par action » activable sans changer le canon ; obtenir le référentiel (D-14) avant de figer `canon_v = 1` et `code_v = 1` |
| RI-5 | Règle de la signature orpheline mal comprise en audit | question en audit | documentation dédiée dans la notice ; vecteurs de test ; INV-INALT-13 |
| RI-6 | Comportements PostgreSQL à confirmer (triggers d'instruction sur partitions, `SET ON PARAMETER`, `event_triggers`) | une couche de défense moins étanche que prévu | tests d'intégration sur la version cible ; la preuve reste cryptographique |
| RI-7 | Retours inter-postes excédentaires non bloquables hors ligne | perte commerciale (pas fiscale) | alerte serveur, interrogation en ligne avant correction, seuils |
| RI-8 | `locking_mode = EXCLUSIVE` empêche un outil externe de lire la base pendant l'exploitation | exploitation | lecture et sauvegarde par l'application (API de sauvegarde SQLite dans le processus) |

### 12.2 Points [à vérifier]

1. NF525 : contenu exigé du JET (liste d'événements, motifs, journal distinct ou non), mentions du duplicata, traitement des opérations provisoires ; LNE v1.8 en français.
2. Certificateur : acceptation de la règle de la position orpheline (§ 5.12) et de l'agrégation des suppressions de panier (§ 4.1) ; interprétation de BOI § 130 (« toute saisie »).
3. PostgreSQL 18 : clonage des triggers d'instruction `TRUNCATE` sur les partitions ; commandes couvertes par `ddl_command_start` (`GRANT`, `REVOKE`, `COMMENT`, `CREATE POLICY`…) ; paramètre `event_triggers` (PostgreSQL 17+) ; `GRANT/REVOKE SET ON PARAMETER` (PostgreSQL 15+) appliqué à `synchronous_commit` et `session_replication_role` ; conservation du verrou de `SELECT … FOR UPDATE` pris dans une fonction `SECURITY DEFINER` jusqu'à la fin de la transaction appelante (comportement attendu).
4. pgaudit pour PostgreSQL 18 (version, paquet) ; journalisation des instructions refusées.
5. rusqlite 0.44 : fonctionnalité Cargo et API de l'authorizer ; `set_db_config` (`SQLITE_DBCONFIG_DEFENSIVE`, `SQLITE_DBCONFIG_TRUSTED_SCHEMA`).
6. TPM 2.0 : endurance des compteurs NV (fréquence d'incrément du compteur anti-retour de `caisse-signer`) [D-INA-15].
7. Algorithme de dérivation des secrets d'authentification et cohérence avec l'ADR 0001 [D-INA-08].
8. Doctrine : absence de délai fiscal de correction ; mentions d'un bon d'avoir.

### 12.3 Décisions ouvertes

| ID | Décision | Proposition |
|---|---|---|
| D-INA-01 | Registre monotone `tete_chaine` + `SELECT … FOR UPDATE` au lieu du verrou consultatif de MS | **oui** (ADR 0002) |
| D-INA-02 | JET miroirs pour les actions sensibles déjà représentées par un enregistrement métier | **oui** (liste § 6.3) |
| D-INA-03 | `PRAGMA locking_mode = EXCLUSIVE` sur le poste | **oui** (sauvegarde par l'API SQLite dans le processus) |
| D-INA-04 | Retour sans ticket d'origine | **interdit** au MVP ; option ultérieure avec nature distincte et responsable |
| D-INA-05 | Délai commercial de retour par défaut | 30 jours (paramètre non fiscal) ; au-delà, responsable |
| D-INA-06 | Seuils (paramètres fiscaux versionnés) | remise > 20 % ; correction > 150 € TTC ou hors journée ; > 5 tiroirs sans vente par session ; 5 échecs de connexion ; écart de caisse > 10 € ; responsable dès le 2ᵉ duplicata d'un même document |
| D-INA-07 | Duplicata émis par une autre source que l'originale (back-office) ; nouvelle tentative après échec physique | autorisé, rang par source émettrice ; une nouvelle tentative = nouveau rang |
| D-INA-08 | Dérivation des secrets d'authentification | Argon2id (RFC 9106), crate permissive, par addendum à l'ADR 0001 ; à défaut PBKDF2-HMAC-SHA-512 |
| D-INA-09 | Agrégation de `SYNC_OK` | 1 par heure et par source + 1 à chaque Z |
| D-INA-10 | Format des numéros ; préfixe d'une source successeur | 8 chiffres minimum ; suffixe de génération (`P03` → `P03B`) |
| D-INA-11 | Retour excédentaire inter-sources | alerte serveur (pas de quarantaine) |
| D-INA-12 | Suppressions de lignes d'un panier jamais présenté | agrégées dans la transaction du ticket ou de l'abandon ; immédiates après justificatif provisoire ou envoi en préparation |
| D-INA-13 | RLS pour la confidentialité par établissement | optionnelle, désactivée au MVP ; jamais restrictive pour `caisse_lecture` de l'administration |
| D-INA-14 | Vue ou alias `audit_events` | **non** |
| D-INA-15 | Fréquence d'incrément du compteur TPM NV anti-retour | à chaque Z et à chaque ACK serveur, et au plus tous les 100 enregistrements (sous réserve du point 12.2-6) |

Décisions d'autres documents qui conditionnent celui-ci (**non tranchées ici**) : CL **D-CLO-05** (nature dédiée à la correction de règlement, § 4.2), **D-CLO-07** (seuil de `HORLOGE_ANOMALIE {BLOCAGE}`, J-10), **D-CLO-09** (conservation des données formation, § 2.2, § 5.11), **D-CLO-10** (préfixe `F-`, § 5.3) ; AR **D-A08** (copie WORM des exports `JET-CONTROLE/1` remis, § 6.9).

### 12.4 Sources

- **Documents du projet** (révision du 2026-12-18 : en plus, CL § 3.2, 8.2, 13, 15, 16, 18.3 et AR § 4.3, 6.2-6.4, 11.3, 14.2, 15, 19, 21.3) : [CLAUDE.md](../../CLAUDE.md) (règles 1 à 10, interdits, critère cryptographique, « tracing ≠ JET ») ; [ADR 0001](../adr/0001-cryptographie-post-quantique.md) ; [modele-stockage.md](modele-stockage.md) (§ 1.2, 2.3, 3.2-3.7, 4.1-4.5, 5.4-5.5, 6.1-6.5, 7.2-7.6, 8.3, 9, 10.4-10.7, 11, 12.2, 13, 14) ; [clotures-grands-totaux.md](clotures-grands-totaux.md) (§ 3.1-3.2, 4.6, 5.3, 6.1-6.3, 7, 11, 12, 13, 16) ; [archivage.md](archivage.md) (§ 1, 3, 11, 15, 22) ; [obligations-caisse.md](../legal/obligations-caisse.md) (§ 4.2-4.5 : BOI-TVA-DECLA-30-10-30 du 25/03/2026 § 50, 80, 90, 100, 120, 130, 140, 150 ; § 5.2-5.4, 5.7, 5.9 ; § 6.1 référentiel LNE v1.8 exig. 3, 4, 8, 9, 15, 18, 21 ; § 6.2 NF525 ; § 7 TECH-*).
- **Études des solutions existantes** : [dolibarr-takepos.md](../etudes/solutions-existantes/dolibarr-takepos.md) (BlockedLog limité aux événements finaux, arrêt silencieux de l'écriture — issue #39999, clé HMAC en clair — issue #41250, clôture rouvrable, chaîne sans secret) ; [odoo-pos.md](../etudes/solutions-existantes/odoo-pos.md) (hash sur données dérivées, chaînage seulement après installation et à la synchronisation, pas de JET) ; [autres-solutions-libres.md](../etudes/solutions-existantes/autres-solutions-libres.md) (uniCenta « Edit Sales », droits d'administration permettant la suppression, tickets éditables, clôture par intervalle de séquences) ; [tibillet.md](../etudes/solutions-existantes/tibillet.md) (ordre par horodatage + UUID, trous ignorés, remise à zéro destructive, correction qui casse l'empreinte, HMAC symétrique) ; [pasteque.md](../etudes/solutions-existantes/pasteque.md) (garantie fondée sur l'absence d'accès à la base, enregistrement fiscal d'échec, compteur de sessions perpétuel).
- **Documentation technique** (comportements cités, à confirmer sur la version cible, § 12.2) : PostgreSQL, *CREATE SEQUENCE* (séquences non transactionnelles, valeurs en cache perdues), *SELECT — The Locking Clause*, *Event Triggers — Firing Matrix*, *CREATE TRIGGER* (tables partitionnées), *GRANT — SET ON PARAMETER*, *session_replication_role*, *synchronous_commit* (https://www.postgresql.org/docs/current/) ; SQLite, *Write-Ahead Logging*, *PRAGMA synchronous / locking_mode / trusted_schema / cell_size_check*, *sqlite3_set_authorizer*, *SQLITE_DBCONFIG_DEFENSIVE* (https://sqlite.org/) ; pgaudit (https://github.com/pgaudit/pgaudit, licence PostgreSQL) ; RFC 8785 (JCS) ; RFC 9106 (Argon2).
- Aucun code n'a été repris de projets tiers ; les esquisses SQL et Rust de ce document sont originales.

---

## Historique des révisions

| Date | Révision | Contenu |
|---|---|---|
| 2026-12-18 | 1.0 | Version initiale (proposition) |
| 2026-12-18 | 1.1 | Intégration des reports croisés (détail ci-dessous) |

### Révision 1.1 du 2026-12-18 — reports intégrés

| Report | Origine | Section(s) modifiée(s) |
|---|---|---|
| I-INA-01 à I-INA-20 | ce document § 11.1 (vers modele-stockage.md) | § 11.1 (suivi : hors périmètre, confié à la révision de MS ; reflets dans CL, AR, OC) |
| I-INA-21 à I-INA-26 | ce document § 11.2 (vers CL) | § 11.2 (suivi) ; intégrés dans clotures-grands-totaux.md ; § 4.5 (compteurs) |
| I-INA-27 à I-INA-31 | ce document § 11.3 (vers AR) | § 11.3 (suivi) ; § 6.3, § 6.7, § 6.9 (renvois aux sections d'AR intégrées) |
| § 11.4 (vers OC) | ce document | § 11.4 (suivi) ; § 1 (lignes TECH-JET-02, TECH-NUM-01) |
| I-01, I-03 (CL) | clotures-grands-totaux.md § 16 | § 2.2 (conservation du fichier formation), § 5.3, § 5.11 (D-CLO-09, D-CLO-10) |
| I-09 (CL) | clotures-grands-totaux.md § 16 | § 9.2 (INV-INALT-09 : exemptions INV-06) |
| D-CLO-05 (CL) | clotures-grands-totaux.md § 3.2, § 18.3 | § 4.2 (correction de moyen de paiement) |
| § 13 / § 15 (CL) | clotures-grands-totaux.md | § 6.5 (J-13 : opérateur en champ commun ; J-14 : `EtatSource` / `EtatJournee`) |
| § 11.3, § 15 (AR) | archivage.md | § 6.3, § 6.4 (portée normative du catalogue), § 6.7 |
| § 19 (AR) | archivage.md | § 12.1 RI-1 (volume dans l'archive) |
| Décisions liées | CL § 18.3, AR § 21.3 | § 12.3 (décisions externes dont dépend ce document) |

**Conflits résolus** : (1) préfixe formation `F-` (ce document, CL) contre `E-*` (MS) : `F-` conservé comme option par défaut de D-CLO-10, MS signalé ; (2) conservation formation : 10 ans (option par défaut de D-CLO-09, la plus stricte) au lieu d'1 an (MS D-12) ; (3) `CORRECTION_REGLEMENT` : valeur de `type_correction` maintenue, distincte de la nature dédiée de D-CLO-05 ; (4) doublon de type `EtatSource` : résolu dans CL. Aucune décision D-* n'a été tranchée.
