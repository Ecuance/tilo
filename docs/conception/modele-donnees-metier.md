# Conception détaillée — Modèle de données métier de la caisse

- **Date** : 2026-12-18. **Révision** : r1 (proposée). **Statut** : conception, à valider.
- **Portée** : toutes les entités métier du logiciel de caisse (poste physique, poste virtuel web, serveur, back-office) et leur rattachement au **modèle de stockage fiscal**.
- **Documents qui font foi** (ce document les complète et ne les contredit pas ; en cas d'écart, ils prévalent) : [CLAUDE.md](../../CLAUDE.md) ; [ADR 0001](../adr/0001-cryptographie-post-quantique.md) ; [ADR 0002](../adr/0002-allocation-sequences-et-verrous.md) ; [modele-stockage.md](modele-stockage.md) r2 (abrégé **MS**) ; [clotures-grands-totaux.md](clotures-grands-totaux.md) (**CL**) ; [inalterabilite-jet.md](inalterabilite-jet.md) (**IN**) ; [archivage.md](archivage.md) (**AR**) ; [decisions-ouvertes.md](../decisions-ouvertes.md) (**DO**) ; [obligations-caisse.md](../legal/obligations-caisse.md) (**OC**) ; [etude-stack-ihm.md](../etudes/etude-stack-ihm.md) (**IHM**).
- **Entrées de synthèse** : analyses du code ([analyse-sources/](../etudes/analyse-sources/) : Dolibarr TakePOS **[DOL]**, Pastèque **[PAS]**, TiBillet **[TIB]**, Odoo POS **[ODO]**, autres projets — openpos, OSPOS, PosKernel, rustpos, POS Awesome **[AUT]**) et études fonctionnelles ([solutions-existantes/](../etudes/solutions-existantes/)). Les analyses de code priment sur les études fonctionnelles en cas de divergence.
- **Démarche « clean room »** : aucune ligne de code, aucun schéma ni texte de projet tiers n'est repris. Les entités, attributs et algorithmes ci-dessous sont formulés dans nos propres termes, à partir des constats fonctionnels des analyses.
- **Décisions ouvertes** : aucune n'est tranchée ici. Quand une règle en dépend, l'option par défaut est appliquée et citée sous la forme **[défaut D-xxx]**. Les nouvelles décisions identifiées sont regroupées au § 8.1 sous l'identifiant proposé **D-MET-xx** (préfixe inutilisé au 2026-12-18) ; [decisions-ouvertes.md](../decisions-ouvertes.md) n'est pas modifié.
- **Conventions** : montants en **centimes entiers** (`i64`, newtype `Centimes`) ; `rust_decimal` uniquement pour les calculs intermédiaires ; quantités en **millièmes** ; taux en **points de base** (MS § 3.2). « [à vérifier] » signale ce qui n'est pas confirmé par une source primaire ou par le certificateur.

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

0. [Synthèse](#0-synthèse)
1. [Principes](#1-principes)
2. [Domaines et entités](#2-domaines-et-entités)
3. [Diagrammes entité-association](#3-diagrammes-entité-association)
4. [Calculs normatifs](#4-calculs-normatifs)
5. [Correspondance métier ↔ tables fiscales ↔ canon](#5-correspondance-métier--tables-fiscales--canon)
6. [Organisation en crates](#6-organisation-en-crates)
7. [Erreurs des solutions existantes évitées](#7-erreurs-des-solutions-existantes-évitées)
8. [Nouvelles décisions proposées et points à vérifier](#8-nouvelles-décisions-proposées-et-points-à-vérifier)
9. [Sources](#9-sources)

---

## 0. Synthèse

| Sujet | Choix de conception |
|---|---|
| Rapport au stockage fiscal | Le métier **produit** des enregistrements fiscaux (`TICKET`, `JUSTIFICATIF_PROVISOIRE`, `FACTURE`, `PAIEMENT_TENTATIVE`, `IMPRESSION`, sessions, `JET`, `CLOTURE`…) définis par MS § 3.4 ; il ne crée **aucun** nouveau type d'enregistrement fiscal. Tout ce qui a valeur probante est **recopié** dans le canon scellé ; le reste est **référencé** (identifiant + version) |
| Catégories de données | Les trois catégories d'IN § 2.1 sont conservées : **A** fiscal (schéma `fiscal`), **B** référentiel versionné (schéma `referentiel`), **C** technique mutable hors preuve. Les données de gestion (clients, stocks, documents commerciaux, commandes web, soldes) vont dans un schéma **`metier`** de catégorie C, avec une discipline de **journal de mouvements** pour tout ce qui porte un solde (**D-MET-01**) |
| Référentiel | Toute donnée qui influence une vente (catalogue, TVA, prix, moyens de paiement, droits, établissements, postes, gabarits, plan de salle…) est une **table de versions** (MS § 3.5, IN § 2.3), avec JET `PARAM_MODIFIE` / `PARAM_FISCAL_MODIFIE` dans la même transaction. Liste étendue au § 2.0.3 (**D-MET-02**) |
| Identifiants | **UUIDv7** pour les objets du référentiel et du métier ; **(`source_id`, `seq`)** et **`num_doc`** pour l'ordre et les numéros fiscaux (MS § 3.2) ; numéros imprimés dérivés (MS § 3.2, [défaut D-INA-10]) |
| Vente | **Panier** non fiscal (mutable, `technique.db`) → **ticket** scellé immuable ; lignes **parent / enfant** (menus, modificateurs) ; remises ligne et ticket, la remise de ticket répartie **au plus fort reste** ; prix modifié = `prix_reference` + JET `PRIX_MODIFIE` |
| TVA | **Classe fiscale** du produit × **régime de consommation** (sur place, à emporter, livraison) × territoire → **taux versionné**, résolu à l'ajout de la ligne puis **figé**. Calcul par ligne, arrondi au demi-centime **en s'éloignant de zéro**, ventilation par taux par addition (MS § 3.2, CL § 3.3) |
| Paiement | Moyens paramétrables versionnés ; multi-paiement ; **rendu seulement sur les moyens `rendu_autorise`** (espèces par défaut, CL § 3.4) et dans la limite de ce qu'ils ont apporté ; cartes cadeaux, avoirs et comptes clients gérés **par mouvements** adossés aux enregistrements fiscaux |
| Hors chiffre d'affaires | Bons polyvalents, recharges, consignes, débours modélisés (champ `regime`), mais **non vendables** tant que D-CLO-04 n'est pas tranchée **[défaut D-CLO-04 : `CA` seul]** |
| Corrections | Typologie d'IN § 4.2 sans changement : annulation, retour lié ligne à ligne, échange (deux tickets liés), avoir (= retour réglé par `AVOIR_EMIS`), correction de moyen de paiement (= annulation + réémission, [défaut D-CLO-05]) |
| Restauration | Commandes ouvertes non fiscales ; **addition** = `JUSTIFICATIF_PROVISOIRE` ; envoi en préparation par poste de préparation ; partage d'addition par article (N tickets) ou par montant (1 ticket, N règlements) |
| Web | Chaque site est un **poste virtuel** `WEB-<site>` : le ticket est scellé par le serveur au moment du paiement en ligne (MS § 7.6) |
| Code | `tilo-domain` (types et règles, sans I/O) : newtypes `Centimes`, `Quantite`, `TauxTva`, `PrixUnitaire` ; typestate `Panier` → `TicketCalcule` → (dans `tilo-fiscal`) `TicketBrouillon<N>` → `TicketScelle<N, M>` (IN § 10.3) |

---

## 1. Principes

### 1.1 Trois natures de données, une seule source de vérité fiscale

| Nature | Où | Mutabilité | Valeur probante | Exemples |
|---|---|---|---|---|
| **Enregistrement fiscal** (catégorie A) | `fiscal.enregistrement` (canon) + projections (`fiscal.ticket`…) ; SQLite du poste | **immuable** (ajout seul, chaîné, doublement signé ML-DSA-87 + ECDSA P-384, ADR 0001) | oui : le **canon** fait foi, les projections en dérivent (MS § 3.1) | ticket, provisoire, facture, règlement, session, JET, clôture |
| **Référentiel** (catégorie B) | `referentiel.*_version` ; poste : `ref_version` / `ref_jeu` | **versionné** : nouvelle version, jamais d'`UPDATE` ; chaque version tracée au JET | indirecte : la version utilisée est **citée** et ses valeurs utiles **recopiées** dans le canon | article, taux de TVA, liste de prix, moyen de paiement, utilisateur, rôle, poste |
| **Données de gestion et techniques** (catégorie C) | `metier.*` (nouveau schéma, **D-MET-01**) ; `technique.*` ; poste : `technique.db` | **mutable** (avec journaux de mouvements en ajout seul pour les soldes) | aucune ; jamais lue par le moteur de totaux, l'ingestion, `tilo-verify` ni le rendu d'un justificatif (IN § 2.4) | panier, commande ouverte, client, stock, devis, commande web, solde de carte cadeau |

Règle de rattachement : **une donnée de catégorie C ne fait jamais naître seule un effet fiscal**. Tout effet sur le chiffre d'affaires, la TVA, les encaissements ou les espèces passe par un enregistrement de catégorie A, que la donnée C **référence** (`source_id`, `seq`, `hash`). Exemples : le mouvement de solde d'une carte cadeau cite le ticket qui l'a débitée ; un mouvement de stock « vente » cite la ligne de ticket ; une commande web payée cite le ticket du poste virtuel.

### 1.2 Référentiel versionné et historisé

1. Chaque objet du référentiel a un identifiant stable **UUIDv7** (`<objet>_id`) et une suite de **versions contiguës** (`version` = précédente + 1, IN § 2.3 règle 1). La version courante est une **vue**.
2. Chaque version porte `valide_depuis`, `actif`, `contenu` (JSONB, schéma propre au domaine), `hash_contenu` (SHA-512 du contenu canonique), `auteur`, `jet_source_id` / `jet_seq` (JET `PARAM_*` de la même transaction).
3. **Effet** : immédiat ou au **jour métier suivant** selon le domaine (IN § 2.3) ; les données fiscales (TVA, établissement, poste, paramètres fiscaux, exercice) ont effet au jour métier suivant et exigent une **double validation** **[défaut D-STO-10]**.
4. **Suppression** = version `actif = false` ; un objet référencé par un enregistrement fiscal n'est jamais physiquement supprimé (leçon [AUT] openpos : refus de suppression d'un article ayant un historique).
5. Le poste n'utilise qu'un **jeu de référentiel** reçu, identifié par son hash et appliqué après le JET `REFERENTIEL_APPLIQUE` (MS § 3.5 règle 3).

### 1.3 Documents fiscaux immuables

- Un document validé n'a **aucune** opération de modification ; ses corrections sont de nouveaux documents qui le référencent par `{source_id, seq, numero, hash}` (IN § 4.3).
- Le **rendu** (impression, PDF, écran, courriel) se fait exclusivement depuis le **canon scellé** (MS § 3.4.5, IN § 8) ; le gabarit utilisé est cité dans l'enregistrement `IMPRESSION` [à vérifier : champ `gabarit` à ajouter au canon `IMPRESSION`, **D-MET-14**].
- Le panier, la commande ouverte, le devis et la commande web **ne sont pas** des documents fiscaux ; ils peuvent changer jusqu'à ce qu'un justificatif soit émis (IN § 4.1).

### 1.4 Séparation des documents

| Famille | Documents | Fiscal (286 I 3° bis) | Numérotation |
|---|---|---|---|
| **Justificatifs de caisse** | ticket (`forme = TICKET`), note (`forme = NOTE`, ≥ 25 € TTC pour les services, LEG-TICKET-02), justificatif provisoire (addition), duplicata | oui | compteurs `num_doc` par (source, type), MS § 3.3 |
| **Factures** | facture établie à partir d'un ou plusieurs tickets ; facture d'avoir | oui (série `FACTURE` propre, MS § 3.4.3) ; elle n'entre pas dans le CA (CL § 3.1) | `FAC-<num_doc>` par source émettrice |
| **Documents commerciaux non fiscaux** | devis, bon de commande client, bon de livraison, commande fournisseur, bon de réception, commande web non payée | non | séries propres **non fiscales** (UUIDv7 + numéro d'affichage libre, trous admis) ; jamais imprimés avec un aspect de ticket |
| **Rapports** | rapport X (non fiscal), ticket Z (rendu d'une `CLOTURE`) | Z : oui ; X : non, mais tracé (JET `RAPPORT_X`) | — |

### 1.5 Identifiants

| Usage | Identifiant | Règle |
|---|---|---|
| Objets du référentiel et du métier | **UUIDv7** (`uuid` PostgreSQL, `BLOB(16)` SQLite) généré par l'émetteur (poste ou serveur) | jamais utilisé pour ordonner des faits fiscaux (MS § 3.2, leçon [TIB]) ; sert de clé d'idempotence de synchronisation pour les données non fiscales (leçon [ODO]) |
| Ordre fiscal | **(`source_id`, `seq`)** | une chaîne par source, sans trou (ADR 0002) |
| Numéros fiscaux | **`num_doc`** par (source, `type_enr`) ; `numero_niveau` pour les clôtures | numéro imprimé **dérivé**, 8 chiffres minimum **[défaut D-INA-10]** (MS § 3.2) |
| Référence d'un enregistrement fiscal depuis le métier | `RecordRef { source_id, seq, hash }` | le `hash` fige le contenu référencé |
| Lignes | `num` (1..n) dans le document | une ligne de ticket est identifiée par (`source_id`, `seq`, `num`) |
| Codes métier lisibles | code article, code client, n° de carte cadeau, n° de table | uniques dans leur portée, **versionnés** si référentiel |

### 1.6 Multi-entreprise, multi-établissement, multi-poste

- **Assujetti** = entreprise redevable de la TVA (un SIREN). **Une base PostgreSQL par assujetti [défaut D-STO-01]** : toutes les tables de ce document sont **dans** la base d'un assujetti ; il n'y a pas de clé `assujetti_id` sur chaque ligne. Le **multi-entreprise** (SaaS) est porté par un **annuaire des locataires** hors périmètre fiscal (schéma `plateforme` d'une base d'administration : locataire, base, état, contrat), qui ne contient aucune donnée de vente.
- **Établissement** (SIRET) : rattache postes, salles, stocks, listes de prix, paramètres de coupure ; clôtures d'établissement (CL § 4.3).
- **Poste** : `P-<etab>-<poste>` (physique), `WEB-<site>` (virtuel), avec sources successeurs et source formation `F-<etab>-<poste>` **[défaut D-CLO-10]** (MS § 3.2).
- Un utilisateur peut avoir des **attributions** dans plusieurs établissements (`attribution_role_version`, IN § 2.3).

### 1.7 Mode formation

- Base séparée (fichier `ecole-<source>.db`, sources `F-*`), même schéma, mêmes protections (IN § 2.2) ; mention « FORMATION » à l'écran et sur tous les justificatifs (CL § 12.2) ; conservation 10 ans en série d'archives séparée **[défaut D-CLO-09]** ; tiroir désactivé, synchronisation facultative **[défaut D-STO-12]**.
- Le mode formation **lit** le même jeu de référentiel que le réel, mais **n'écrit jamais** dans le métier réel : aucun mouvement de stock, de fidélité, de carte cadeau, de compte client ; aucune commande web ; aucune facture réelle ; clients fictifs seulement (base formation). C'est imposé par le type `Mode` (`Reel` / `Formation`) porté par les services métier (§ 6.3).

### 1.8 Mutabilité : vocabulaire utilisé dans les fiches

| Valeur | Sens |
|---|---|
| **immuable** | enregistrement fiscal scellé (catégorie A) ou ligne de journal de mouvements (catégorie C en ajout seul) |
| **versionné** | référentiel (catégorie B) : nouvelle version + JET |
| **mutable technique** | catégorie C : modifiable, hors preuve, reconstructible ou sans valeur probante |
| **mutable RGPD** | catégorie C contenant des données personnelles : rectifiable, effaçable ou pseudonymisable (§ 2.11) |

---
## 2. Domaines et entités

### 2.0 Conventions communes

#### 2.0.1 Format des fiches

Chaque entité est décrite par : **rôle** ; **catégorie / mutabilité** (§ 1.8) ; **fiscal** (oui : est ou devient un enregistrement scellé ; recopié : ses valeurs sont recopiées dans un canon ; référencé : seul son identifiant/version est cité ; non) ; **attributs** (nom, type Rust, type SQL, contraintes) ; **relations** ; **cycle de vie** ; **règles d'intégrité**. Les types Rust renvoient au § 6.2. Les types SQL sont ceux de PostgreSQL ; le poste SQLite suit les correspondances de MS § 3.2 (tables `STRICT`).

#### 2.0.2 Colonnes communes

| Famille | Colonnes communes | Remarques |
|---|---|---|
| Référentiel versionné (`referentiel.<x>_version`) | `<x>_id UUID`, `version INTEGER ≥ 1`, `valide_depuis TIMESTAMPTZ`, `actif BOOLEAN`, `contenu JSONB`, `hash_contenu BYTEA(64)`, `auteur TEXT`, `valideur TEXT NULL` (double validation), `jet_source_id TEXT`, `jet_seq BIGINT` ; `PRIMARY KEY (<x>_id, version)` | triggers de contiguïté et `referentiel.exiger_jet()` (MS § 3.5 règle 7) ; les attributs listés dans les fiches sont des **colonnes extraites** du contenu quand elles servent aux index, sinon des clés de `contenu` validées par un schéma Rust |
| Métier (`metier.<x>`) | `<x>_id UUID PRIMARY KEY`, `cree_le`, `cree_par`, `modifie_le`, `etat`, `rev INTEGER` (verrou optimiste) | catégorie C ; un changement d'état significatif peut produire un JET quand le catalogue le prévoit |
| Journal de mouvements (`metier.mouvement_<x>`) | `mouvement_id UUID`, `<compte>_id`, `rang BIGINT` contigu par compte, `nature`, `montant` ou `quantite_milli` signé, `solde_apres`, `enr_source_id` / `enr_seq` / `enr_hash` (enregistrement fiscal d'origine, si effet financier), `horodatage`, `auteur` | **ajout seul** imposé par trigger (bonne pratique, sans valeur probante) ; `solde_apres = solde_apres(rang − 1) + montant` ; correction par mouvement inverse (leçons [PAS] 6.2-8, [AUT] 7.1-16) |

#### 2.0.3 Tables du référentiel (extension de MS § 3.5 règle 8, **D-MET-02**)

Tables existantes (MS, IN, CL) : `article_version`, `taux_tva_version`, `moyen_paiement_version`, `utilisateur_version`, `role_version`, `attribution_role_version`, `etablissement_version`, `poste_version`, `parametre_version`, `regle_prix_version`, `exercice_version`.

Tables **proposées** par ce document (même gabarit, mêmes triggers, JET `PARAM_MODIFIE` sauf mention `PARAM_FISCAL_MODIFIE`) :

| Table | Domaine JET | Effet | Fiscal ? |
|---|---|---|---|
| `assujetti_version` | `ETABLISSEMENT` | jour métier suivant | `PARAM_FISCAL_MODIFIE` (SIREN, TVA intracom, régime de TVA, mentions) |
| `site_web_version` | `POSTE` | jour métier suivant | `PARAM_FISCAL_MODIFIE` (poste virtuel) |
| `terminal_paiement_version`, `peripherique_version` | `POSTE_LOCAL` (IN § 2.3) | immédiat | non |
| `categorie_version` | `CATALOGUE` | immédiat | non |
| `produit_version` (modèle d'article regroupant les déclinaisons) | `CATALOGUE` | immédiat | non |
| `attribut_version` (axes et valeurs de déclinaison) | `CATALOGUE` | immédiat | non |
| `code_barre_version` | `CATALOGUE` | immédiat | non |
| `composition_version` (menus et formules) | `CATALOGUE` | immédiat | non (mais la ventilation TVA en dépend, § 4.5) |
| `groupe_options_version` (modificateurs) | `CATALOGUE` | immédiat | non |
| `classe_fiscale_version` | `TVA` | jour métier suivant | `PARAM_FISCAL_MODIFIE` |
| `regle_tva_version` (position fiscale : classe × régime de consommation × territoire → taux) | `TVA` | jour métier suivant | `PARAM_FISCAL_MODIFIE` |
| `liste_prix_version` (y compris zones tarifaires) | `PRIX` | immédiat | non |
| `motif_version` (listes fermées : corrections, duplicata, mouvements d'espèces, prix modifié, remise) | `PARAMETRE` | jour métier suivant | `PARAM_FISCAL_MODIFIE` (les codes figurent dans les canons) |
| `salle_version`, `table_version` | `PARAMETRE` | immédiat | non |
| `poste_preparation_version` | `PARAMETRE` | immédiat | non |
| `gabarit_version` (modèles d'impression déclaratifs) | `PARAMETRE` | jour métier suivant | `PARAM_FISCAL_MODIFIE` si le gabarit porte des mentions obligatoires |
| `compte_comptable_version` (plan de correspondance pour le FEC) | `PARAMETRE` | immédiat | non |
| `programme_fidelite_version` | `PRIX` | immédiat | non |
| `creneau_version` (click & collect) | `PARAMETRE` | immédiat | non |

#### 2.0.4 Schéma `metier` (catégorie C, **D-MET-01**)

Le schéma `metier` rassemble les données de gestion qui ne sont ni fiscales ni du référentiel : clients, comptes et cartes (soldes), fidélité, stocks, fournisseurs, documents commerciaux, commandes web, commandes ouvertes partagées. Il suit les règles de la catégorie C (IN § 2.4) : **jamais** lu par `tilo_fiscal::totaux`, l'ingestion, `tilo-verify` ou le rendu d'un justificatif ; sa perte ne fait perdre **aucune** donnée fiscale. Les journaux de mouvements y sont en ajout seul (trigger), sans valeur probante : la preuve de chaque mouvement financier est l'enregistrement fiscal qu'il cite. Rôle d'accès `caisse_metier` distinct de `caisse_app` (aucun droit sur `fiscal` autre que la lecture) [à vérifier : intégration dans la matrice des rôles d'IN § 3.2].

---

### 2.1 Organisation

#### 2.1.1 Assujetti (entreprise)

- **Rôle** : entité juridique redevable de la TVA, titulaire des chaînes fiscales de sa base ; porte les mentions légales recopiées dans les justificatifs.
- **Catégorie** : B (`assujetti_version`, une seule ligne d'objet par base [défaut D-STO-01]). **Fiscal** : recopié (`etablissement{siren…}` du canon `TICKET`, MS § 3.4.1).

| Attribut | Rust | SQL | Contraintes |
|---|---|---|---|
| `assujetti_id` | `AssujettiId(Uuid)` | `UUID` | stable |
| `siren` | `Siren([u8; 9])` | `TEXT` | `^[0-9]{9}$`, clé de Luhn vérifiée ; identique à `fiscal.source.siren` |
| `raison_sociale`, `forme_juridique`, `capital` | `String`, `Option<Centimes>` | `TEXT`, `BIGINT` | mentions de facture |
| `tva_intracom` | `Option<NumTvaIntra>` | `TEXT` | `FR` + clé (2 car.) + SIREN ; absent si franchise |
| `regime_tva` | `RegimeTva` | `TEXT` | `REEL_NORMAL` / `REEL_SIMPLIFIE` / `FRANCHISE_BASE` ; franchise : taux 0 imposé et mention « TVA non applicable, art. 293 B du CGI » [à vérifier : rédaction exacte] |
| `rcs`, `code_naf` | `Option<String>` | `TEXT` | mentions |
| `adresse_siege` | `Adresse` | `JSONB` | |
| `devise` | `Devise` | `TEXT` | `EUR` seul (une seule unité monétaire, leçon [TIB]) |
| `mise_en_service` | `Date` | `DATE` | recopiée dans `perpetuel.mise_en_service` (MS § 3.4.8) |

- **Relations** : 1 assujetti → n établissements, n exercices (`exercice_version`), n sources (`fiscal.source.siren`).
- **Cycle de vie** : versions ; une cessation d'activité est une version `actif = false` après la dernière clôture d'exercice et l'archive finale.
- **Intégrité** : le SIREN ne change jamais dans une base (un changement de SIREN = nouvel assujetti, nouvelle base, report des perpétuels `COMPTEURS_REPORT`, CL § 4.6).

#### 2.1.2 Établissement

- **Rôle** : lieu d'exploitation (SIRET) ; périmètre des clôtures d'établissement, des stocks, des salles, des listes de prix et des paramètres de journée.
- **Catégorie** : B (`etablissement_version`, existante). **Fiscal** : recopié (SIRET, nom, adresse dans chaque ticket et Z).

| Attribut | Rust | SQL | Contraintes |
|---|---|---|---|
| `etablissement_id` | `EtablissementId(Uuid)` | `UUID` | |
| `code` | `CodeEtab` | `TEXT` | `^E[0-9]{2,4}$`, unique, **jamais réattribué** (entre dans `source_id` et les numéros imprimés) |
| `siret` | `Siret([u8; 14])` | `TEXT` | 9 premiers chiffres = SIREN de l'assujetti |
| `enseigne`, `adresse`, `telephone` | | `TEXT`, `JSONB` | |
| `territoire_tva` | `TerritoireTva` | `TEXT` | `METROPOLE`, `CORSE`, `DOM_GUADELOUPE_MARTINIQUE_REUNION`, `DOM_GUYANE_MAYOTTE` (taux propres) [à vérifier : liste et taux] |
| `fuseau` | `Fuseau` | `TEXT` | IANA ; paramètre fiscal (CL § 5.1) |
| `liste_prix_defaut_id` | `Option<ListePrixId>` | `UUID` | |
| `regime_conso_defaut` | `RegimeConsommation` | `TEXT` | voir § 2.4.3 |

- **Relations** : n postes, n sites web, n salles, n postes de préparation, n entrepôts (§ 2.13), n attributions de rôle.
- **Cycle de vie** : `OUVERT` → `FERME` (version `actif = false` après dernière clôture J-etab et M) ; heure de coupure et Z automatique dans `parametre_version` (CL § 5.1).
- **Intégrité** : changement de SIRET, d'adresse ou de fuseau = `PARAM_FISCAL_MODIFIE`, effet au jour métier suivant, double validation.

#### 2.1.3 Poste physique, source fiscale et appareil

On distingue trois notions que les solutions existantes confondent (leçon [DOL] 6.3 : « terminal » réduit à des constantes suffixées) :

| Notion | Définition | Table |
|---|---|---|
| **Poste** | emplacement logique d'encaissement d'un établissement (« caisse 3 »), avec sa configuration | `referentiel.poste_version` (existante) |
| **Source** | flux de numérotation et de chaînage, signé par une paire de clés ; un poste a une source active, des sources successeurs dans le temps et une source formation | `fiscal.source` (MS § 3.6) — catégorie A |
| **Appareil** | matériel (PC, tablette) qui héberge le poste : identifiant matériel, TPM, OS | `contenu.appareil` de `poste_version` ; enrôlement MS § 5.3 |

**Poste** (`poste_version`) — **Fiscal** : recopié (`poste{source_id, libelle}`).

| Attribut | Rust | SQL | Contraintes |
|---|---|---|---|
| `poste_id` | `PosteId(Uuid)` | `UUID` | |
| `etablissement_id` | `EtablissementId` | `UUID` | fixe pour toute la vie du poste |
| `code` | `CodePoste` | `TEXT` | `^P[0-9]{2,3}$`, unique dans l'établissement, jamais réattribué |
| `libelle` | `String` | `TEXT` | |
| `source_active` | `SourceId` | `TEXT` | `P-<etab>-<poste>` ou successeur (`…B`, [défaut D-INA-10]) ; référence `fiscal.source` |
| `source_formation` | `Option<SourceId>` | `TEXT` | `F-<etab>-<poste>` [défaut D-CLO-10] |
| `profil` | `ProfilPoste` | `TEXT` | `COMPTOIR`, `RESTAURATION`, `BORNE`, `MOBILE` (prise de commande) |
| `regime_conso_defaut`, `liste_prix_id` | | | surcharge de l'établissement |
| `moyens_acceptes` | `Vec<MoyenPaiementId>` | `JSONB` | sous-ensemble des moyens actifs |
| `appareil` | `Appareil` | `JSONB` | identifiant matériel, OS, TPM présent, empreinte de l'enrôlement |

- **Cycle de vie** : `A_ENROLER` → `ACTIF` (JET `CLE_ENROLEMENT`) → `REMPLACE` (nouvelle source successeur, JET `SOURCE_REMPLACEE`) → `RETIRE` (version inactive après dernier Z). Les états **bloqué / débloqué** de la source relèvent de `fiscal.tete_chaine.bloquee` et du JET (ADR 0002), pas du référentiel.
- **Intégrité** : un poste a au plus une source réelle active ; `poste_version.source_active` ne peut désigner qu'une source dont la genèse cite la précédente (MS § 6.5).

#### 2.1.4 Poste virtuel web (site)

- **Rôle** : point de vente en ligne (boutique, click & collect, back-office encaissant) traité comme une source signée par le serveur (MS § 7.6).
- **Catégorie** : B (`site_web_version`, proposée). **Fiscal** : recopié (`poste{source_id, libelle}`, ex. `WEB-BOUTIQUE`).

| Attribut | Rust | SQL | Contraintes |
|---|---|---|---|
| `site_id` | `SiteId(Uuid)` | `UUID` | |
| `etablissement_id` | | `UUID` | établissement de rattachement (stocks, retraits) |
| `code` | `CodeSite` | `TEXT` | `^[A-Z0-9]{2,16}$` |
| `sources` | `Vec<SourceId>` | `JSONB` | `WEB-<site>` ou `WEB-<site>-<n>` si répartition de charge (ADR 0002) |
| `url`, `nature` | | `TEXT` | `BOUTIQUE`, `CLICK_COLLECT`, `BACKOFFICE` |
| `prestataire_paiement` | | `JSONB` | référence du compte PSP (aucun SDK embarqué, IHM § 0) |

#### 2.1.5 Terminal de paiement (TPE)

- **Rôle** : terminal bancaire associé à un ou plusieurs postes. **Catégorie** : B (`terminal_paiement_version`). **Fiscal** : référencé (`terminal_ref` de `PAIEMENT_TENTATIVE`).
- **Attributs** : `terminal_id UUID`, `etablissement_id`, `libelle`, `mode` (`AUTONOME` [défaut D-TPE-01] / `INTEGRE` phase 2 [D-TPE-02]), `protocole` (`AUCUN`, `CAISSE_AP` [à vérifier]), `adresse` (TCP ou série), `postes` (n-n).
- **Intégrité** : en mode autonome, le règlement CB est saisi par l'opérateur (montant, n° d'autorisation facultatif) ; aucune `PAIEMENT_TENTATIVE` n'est exigée [à vérifier : cohérence avec MS § 6.4, qui l'exige pour un paiement électronique intégré].

#### 2.1.6 Imprimantes et périphériques

- **Rôle** : imprimante ticket ESC/POS, imprimante de préparation, tiroir, afficheur client, balance, lecteur de codes-barres, lecteur de badges (IHM § 3).
- **Catégorie** : B — côté serveur `peripherique_version` (configuration de référence), côté poste `ref_version` domaine `POSTE_LOCAL` (IN § 2.3). **Fiscal** : non, mais tracé (un tiroir reconfiguré peut s'ouvrir sans vente).

| Attribut | Rust | SQL | Contraintes |
|---|---|---|---|
| `peripherique_id` | `PeripheriqueId(Uuid)` | `UUID` | |
| `poste_id` | `Option<PosteId>` | `UUID` | nul pour une imprimante réseau partagée |
| `nature` | `NaturePeripherique` | `TEXT` | `IMPRIMANTE_TICKET`, `IMPRIMANTE_PREPARATION`, `TIROIR`, `AFFICHEUR`, `BALANCE`, `LECTEUR_CODE`, `LECTEUR_BADGE` |
| `connexion` | `Connexion` | `JSONB` | `USB{vid,pid}`, `SERIE{port,bauds}`, `TCP{hote,port}` |
| `protocole` | | `TEXT` | `ESC_POS`, balance : protocole fabricant [à vérifier, IHM § 3] |
| `largeur_car`, `page_code` | `u8` | `SMALLINT` | imprimantes |
| `balance_certifiee` | `bool` | `BOOLEAN` | métrologie légale : une pesée en vente directe exige un instrument approuvé [à vérifier] |

---

### 2.2 Utilisateurs, rôles, permissions, authentification

#### 2.2.1 Utilisateur

- **Rôle** : personne qui agit dans le logiciel (caissier, responsable, administrateur, comptable, contrôleur en lecture seule).
- **Catégorie** : B (`utilisateur_version`, existante) — **aucun secret** (IN § 2.3). **Fiscal** : recopié sous forme minimale `operateur{id, nom_affiche}` / `responsable{id, nom_affiche}` **[défaut D-STO-09 : nom d'affichage court]**.

| Attribut | Rust | SQL | Contraintes |
|---|---|---|---|
| `utilisateur_id` | `UtilisateurId(Uuid)` | `UUID` | recopié comme `operateur.id` |
| `nom_affiche` | `NomAffiche` | `TEXT` | ≤ 24 car., NFC ; prénom ou code (RGPD) |
| `nom`, `prenom`, `courriel` | `Option<String>` | `TEXT` | jamais recopiés dans un canon |
| `nature` | `NatureUtilisateur` | `TEXT` | `PERSONNE`, `SERVICE` (compte technique : synchronisation, archivage), `CONTROLEUR` (administration fiscale, lecture seule, TECH-ACCES-01) |
| `etat` | | `TEXT` | `ACTIF`, `SUSPENDU`, `DESACTIVE` (version) |
| `langue` | | `TEXT` | |

- **Cycle de vie** : création → actif → suspendu ↔ actif → désactivé. Le verrouillage après échecs est un état technique (`technique.credential`) tracé par `COMPTE_VERROUILLE`.
- **Intégrité** : un utilisateur cité par un enregistrement fiscal n'est jamais supprimé ; à l'effacement RGPD d'un salarié parti, seules les colonnes `nom`, `prenom`, `courriel` des **nouvelles** versions sont vidées, les versions anciennes restant au référentiel [à vérifier : compatibilité avec le droit à l'effacement, conservation fiscale 10 ans — **D-MET-15**].

#### 2.2.2 Rôle et droits fins

- **Rôle** : ensemble nommé de **droits** et de **plafonds**. **Catégorie** : B (`role_version`). **Fiscal** : référencé (le droit utilisé n'est pas recopié ; l'identité du responsable l'est).
- **Attributs** : `role_id`, `code`, `libelle`, `droits: BTreeSet<Droit>` (JSONB), `plafonds: Plafonds` (JSONB), `fiscal: bool` (vrai si le rôle contient un droit fiscal ; ses versions sont des `PARAM_FISCAL_MODIFIE`, IN § 2.3).

Catalogue fermé des droits (énumération Rust `Droit`, version du catalogue dans `role_version.contenu.catalogue_v`) :

| Groupe | Droits | Droit fiscal |
|---|---|---|
| Vente | `VENDRE`, `REMISE_LIGNE`, `REMISE_TICKET`, `PRIX_MODIFIER`, `PRIX_LIBRE`, `OFFRIR`, `VENTE_ABANDONNER`, `LIGNE_SUPPRIMER_APRES_ENVOI` | non |
| Corrections | `CORRECTION` (annulation, retour, échange, avoir), `RESPONSABLE` (autorise une correction hors journée, sur période close, de moyen de paiement ou au-delà du seuil, IN § 4.3 règle 7) | **oui** |
| Espèces et session | `SESSION_OUVRIR`, `SESSION_FERMER`, `MOUVEMENT_ESPECES`, `TIROIR_OUVRIR`, `COMPTAGE` | non |
| Clôtures et justificatifs | `CLOTURE_Z`, `RAPPORT_X`, `DUPLICATA`, `FACTURE_EMETTRE`, `FACTURE_AVOIR` | `CLOTURE_Z`, `FACTURE_AVOIR` : oui |
| Clients | `CLIENT_CONSULTER`, `CLIENT_GERER`, `CLIENT_DONNEES_PERSONNELLES`, `CLIENT_EFFACER`, `COMPTE_CLIENT_CREDITER`, `CARTE_CADEAU_EMETTRE` | non |
| Restauration | `TABLE_OUVRIR`, `TABLE_TRANSFERER`, `ADDITION_PARTAGER`, `ENVOI_PREPARATION` | non |
| Catalogue, stocks, achats | `CATALOGUE_GERER`, `PRIX_GERER`, `STOCK_AJUSTER`, `INVENTAIRE_VALIDER`, `RECEPTION_VALIDER`, `FOURNISSEUR_GERER` | non |
| Paramétrage | `PARAM_GERER`, `PARAM_FISCAL_PROPOSER`, `PARAM_FISCAL_VALIDER`, `UTILISATEUR_GERER`, `DROITS_GERER`, `POSTE_ENROLER` | **oui** (sauf `PARAM_GERER`) |
| Archivage et contrôle | `EXPORT_CONTROLE`, `EXPORT_COMPTABLE`, `ARCHIVE_GERER`, `PURGE_PROPOSER`, `PURGE_VALIDER`, `LECTURE_FISCALE` | **oui** |
| Technique | `FORMATION_ENTRER`, `INTERVENTION_TECHNIQUE` | `INTERVENTION_TECHNIQUE` : oui |

Plafonds (`Plafonds`) : `remise_ligne_max_bp`, `remise_ticket_max_bp`, `remise_montant_max` (centimes), `correction_max_ttc`, `mouvement_especes_max`. Un montant de remise saisi est converti en taux **arrondi vers le haut** pour le contrôle du plafond (leçon [AUT] 5.3, empêche le contournement).

#### 2.2.3 Attribution de rôle

- **Catégorie** : B (`attribution_role_version`, existante). Attributs : `attribution_id`, `utilisateur_id`, `role_id`, `portee` (`ASSUJETTI` / `ETABLISSEMENT(id)` / `POSTE(id)`), `du`, `au`.
- **Intégrité** : séparation des tâches — un utilisateur ne valide pas sa propre élévation ni sa propre proposition de paramètre fiscal (IN § 2.3, [défaut D-STO-10]).

#### 2.2.4 Autorisation ponctuelle (superviseur)

- **Rôle** : un responsable s'authentifie sur le poste pour autoriser **une** action (correction, remise au-delà du plafond, ouverture de tiroir). **Catégorie** : aucune table (objet en mémoire `Autorisation<D>`, IN § 10.3) ; **fiscal** : recopié (`responsable{id, nom_affiche}` dans le canon ou le JET).
- **Règles** : validité limitée à l'action (pas de « session superviseur » ouverte) ; responsable ≠ opérateur ; deux identités tracées (leçon [AUT] 7.1-13).

#### 2.2.5 Moyen d'authentification (credential)

- **Catégorie** : C (`technique.credential`, IN § 2.4) ; **fiscal** : non ; chaque changement → JET `SECRET_UTILISATEUR_MODIFIE` sans la valeur.

| Attribut | Rust | SQL | Contraintes |
|---|---|---|---|
| `credential_id` | `Uuid` | `UUID` | |
| `utilisateur_id` | | `UUID` | |
| `nature` | `NatureSecret` | `TEXT` | `PIN` (4 à 8 chiffres, poste), `BADGE` (identifiant NFC/RFID), `MOT_DE_PASSE` (back-office), `CLE_ACCES` (WebAuthn, option back-office) |
| `verificateur` | `Vec<u8>` | `BYTEA` | Argon2id (RFC 9106) avec sel **[défaut D-INA-08]** ; jamais la valeur |
| `echecs`, `verrouille_jusqua` | | | 5 échecs → verrouillage [défaut D-INA-06] |
| `portee_poste` | | `JSONB` | postes où le PIN est utilisable hors ligne |

- **Hors ligne** : le poste conserve un cache des vérificateurs **PIN et badge** de ses utilisateurs, chiffré AES-256-GCM (clé scellée par le TPM quand il existe), jamais exporté (leçon [ODO] 6.2-14) [à vérifier : paramètres Argon2id compatibles avec le matériel du poste, **D-MET-16**]. Un badge seul ne suffit pas pour un droit fiscal : badge + PIN [proposition, **D-MET-16**].

---
### 2.3 Catalogue

Principe : l'**article** (`article_version`, existante, référencée par `ticket_ligne.article_id / article_version`) est l'unité **vendable** (une déclinaison précise). Le **produit** regroupe des articles qui ne diffèrent que par des valeurs d'attributs. Ce qui est vendu est toujours un article ; la ligne de ticket recopie ses libellé, prix, taux, unité et catégorie (MS § 3.4.1, IN § 2.3 règle 4).

#### 2.3.1 Catégorie

- **Catégorie** : B (`categorie_version`). **Fiscal** : recopié (`lignes[].categorie` = code de la catégorie au moment de la vente ; axe `CATEGORIE` du Z, MS `cloture_ventilation`).
- **Attributs** : `categorie_id UUID`, `code TEXT` (unique, recopié), `libelle`, `parent_id UUID NULL` (arbre, profondeur ≤ 4), `ordre SMALLINT`, `couleur`, `icone`, `classe_fiscale_defaut_id`, `poste_preparation_defaut_id`, `disponibilite` (plages horaires et canaux : caisse, borne, web — idée [ODO] 6.3), `compte_comptable_id`.
- **Intégrité** : pas de cycle dans l'arbre (contrôle Rust avant insertion de version) ; un code recopié dans un ticket n'est jamais réattribué à une autre catégorie.

#### 2.3.2 Produit (modèle) et article (déclinaison vendable)

**Produit** (`produit_version`, proposé) : `produit_id`, `libelle`, `description`, `categorie_id`, `axes: Vec<AttributId>` (0 à 3 axes de déclinaison), `images`, `nature` (ci-dessous). Un produit sans axe a exactement un article.

**Article** (`article_version`, colonnes existantes `libelle`, `prix_ttc`, `taux_tva_bp`, `categorie`, `unite`, `contenu` ; compléments dans `contenu`) — **Fiscal** : recopié.

| Attribut | Rust | SQL | Contraintes |
|---|---|---|---|
| `article_id`, `version` | `ArticleRef { id: ArticleId, version: u32 }` | `UUID`, `INTEGER` | cités par la ligne de ticket |
| `produit_id` | `ProduitId` | `UUID` (contenu) | |
| `code` | `CodeArticle` | `TEXT` | unique, recopié [à vérifier : utile au canon, **D-MET-05**] |
| `libelle` | `Libelle` | `TEXT` | **obligatoire**, 1 à 80 car., NFC ; libellé ticket court optionnel `libelle_ticket` (≤ 32) ; recopié (LNE exig. 3) |
| `valeurs_attributs` | `Vec<(AttributId, ValeurId)>` | `JSONB` | une valeur par axe du produit ; combinaison unique par produit |
| `nature` | `NatureArticle` | `TEXT` | voir tableau ci-dessous |
| `classe_fiscale_id` | `ClasseFiscaleId` | `UUID` (contenu) | détermine le taux selon le régime de consommation (§ 2.4) |
| `taux_tva_bp` | `TauxTva` | `INTEGER` | colonne existante = **taux du régime par défaut**, informatif ; le taux appliqué est résolu à la vente (§ 2.4.4) |
| `prix_ttc` | `PrixUnitaire` | `BIGINT` | prix de base TTC par unité de vente, ≥ 0 (colonne existante) ; les listes de prix le surchargent (§ 2.5) |
| `unite` | `Unite` | `TEXT` | `PIECE`, `KG`, `LITRE`, `METRE`, `HEURE` ; recopiée |
| `mode_quantite` | `ModeQuantite` | `TEXT` | `ENTIERE`, `DECIMALE` (saisie), `PESEE` (balance), `DUREE` |
| `prix_libre` | `bool` | | prix saisi à chaque vente (droit `PRIX_LIBRE`) ; pas de `PRIX_MODIFIE` dans ce cas, le prix saisi étant la règle [à vérifier certificateur] |
| `prix_min` | `Option<PrixUnitaire>` | | contrôle des prix modifiés et remises |
| `cout_achat` | `Option<PrixUnitaire>` | | HT, pour les marges ; **non recopié** dans le canon (le coût n'est pas une donnée fiscale) ; la marge historique utilise le coût du **mouvement de stock** (§ 2.13), pas le coût courant (leçon [PAS]) |
| `suivi_stock` | `bool` | | |
| `contenance_milli` | `Option<Quantite>` | | décrément de stock en unité de base (ex. 25 cl de fût) — idée [TIB] |
| `consigne_article_id` | `Option<ArticleId>` | | article de consigne ajouté automatiquement (désactivé [défaut D-CLO-04]) |
| `poste_preparation_id` | `Option<…>` | | surcharge de la catégorie |
| `allergenes`, `informations` | | `JSONB` | information du consommateur, non fiscale |

**Natures d'article** (`NatureArticle`) et régime fiscal de la ligne (`regime`, CL § 3.5) :

| Nature | Description | `regime` de la ligne | Vendable aujourd'hui |
|---|---|---|---|
| `STANDARD` | bien ou service | `CA` | oui |
| `COMPOSITION` | menu ou formule (§ 2.3.5) ; ligne parent | `CA` (portée par les composants) | oui |
| `OPTION` | supplément ou modificateur payant (§ 2.3.6) | `CA` | oui |
| `BON_UNIQUE` | bon à usage unique (TVA connue à l'émission) | `CA` à l'émission ; l'utilisation est un **règlement** sans CA | oui [à vérifier : qualification par l'expert-comptable, V-06] |
| `BON_POLYVALENT` | carte cadeau multi-usage (CGI 256 ter) | `BON_POLYVALENT` (hors CA ; TVA à l'utilisation) | **non** [défaut D-CLO-04] |
| `RECHARGE` | crédit d'un compte prépayé ou d'un porte-monnaie (cashless) | `RECHARGE` | **non** [défaut D-CLO-04] |
| `CONSIGNE` | consigne remboursable | `CONSIGNE` | **non** [défaut D-CLO-04] |
| `DEBOURS` | débours refacturés à l'euro près | `DEBOURS` | **non** [défaut D-CLO-04] |

Règle : tant que D-CLO-04 n'est pas tranchée, le référentiel **refuse** l'activation d'un article de nature hors CA (contrôle à l'insertion de version) et `tilo-domain` refuse toute ligne `regime ≠ CA` (défense en profondeur, cohérente avec le `CHECK (regime = 'CA')` de `fiscal.ticket_ligne`).

- **Cycle de vie** : brouillon (non publié au référentiel, table `metier.article_brouillon` facultative) → version `actif = true` → nouvelles versions → `actif = false` (archivé). Jamais supprimé.
- **Intégrité** : libellé non vide ; `prix_ttc ≥ prix_min` ; taux cohérent avec la classe fiscale ; pour `PESEE`, unité `KG` et balance requise sur le poste.

#### 2.3.3 Attributs de déclinaison

- **Catégorie** : B (`attribut_version`). Attributs : `attribut_id`, `libelle` (« Taille »), `valeurs: Vec<{valeur_id, libelle, ordre, supplement_ttc: Option<Centimes>}>`. Le supplément sert seulement à **calculer** le prix de l'article lors de la génération des déclinaisons ; l'article porte ensuite son prix propre.
- **Fiscal** : non (le libellé de l'article recopié inclut les valeurs, ex. « T-shirt bleu L »).

#### 2.3.4 Codes-barres multiples

- **Catégorie** : B (`code_barre_version`, une version par code). **Fiscal** : non (le code lu n'est pas recopié).

| Attribut | Rust | SQL | Contraintes |
|---|---|---|---|
| `code_barre_id` | | `UUID` | |
| `type_code` | `TypeCode` | `TEXT` | `EAN13`, `EAN8`, `UPC_A`, `CODE128`, `INTERNE`, `BALANCE_POIDS`, `BALANCE_PRIX` |
| `valeur` | `String` | `TEXT` | clé de contrôle vérifiée ; **unique par (`type_code`, `valeur`)** parmi les versions actives (leçon [AUT] 7.3) |
| `article_id` | | `UUID` | n codes → 1 article |
| `quantite_milli` | `Quantite` | `BIGINT` | conditionnement (lot de 6 = 6000) ; défaut 1000 |

Codes de balance (préfixes GS1 « 2x » à usage interne) : `BALANCE_POIDS` donne un poids (grammes → `quantite_milli`), `BALANCE_PRIX` un prix total ; la règle de décodage (préfixe, positions) est dans `parametre_version`. Le traitement d'un code à prix intégré est au § 4.7 [**D-MET-08**].

#### 2.3.5 Compositions (menus, formules)

- **Rôle** : article vendu à prix global, composé de choix dans des **groupes** ; chaque composant garde **sa propre classe fiscale** (ventilation de la TVA par composant, leçons [PAS] 5.2 et [ODO] 5.2).
- **Catégorie** : B (`composition_version`, une par article de nature `COMPOSITION`). **Fiscal** : recopié par ses effets (lignes enfants ventilées, § 4.5).

| Attribut | Rust | Contraintes |
|---|---|---|
| `article_id` | `ArticleId` | article parent, nature `COMPOSITION` ; son `prix_ttc` est le prix du menu |
| `groupes[]` | `Vec<GroupeChoix>` | ordonnés ; ≥ 1 |
| `groupes[].libelle`, `min`, `max` | `String, u8, u8` | `0 ≤ min ≤ max` ; `min = max = 1` pour « un plat au choix » |
| `groupes[].choix[]` | `Vec<Choix>` | `{article_id, quantite_milli, supplement_ttc, poids_ventilation}` |
| `choix[].supplement_ttc` | `Centimes` | ≥ 0 ; ajouté au prix du menu, porté par le composant |
| `choix[].poids_ventilation` | `Centimes` | **base de ventilation** du prix du menu ; par défaut le prix à la carte du composant [**D-MET-06**] ; > 0 |
| `methode_ventilation` | `MethodeVentilation` | `PRORATA_PRIX_CARTE` (défaut), `POIDS_FIXES` |

- **Intégrité** : à l'insertion d'une version, contrôle que tout composant a une classe fiscale active et que `Σ poids > 0` pour toute combinaison minimale ; une composition ne peut pas contenir une composition (pas de menu dans un menu, profondeur 1) ; les options (§ 2.3.6) s'attachent aux composants.

#### 2.3.6 Modificateurs et options (récursifs)

- **Rôle** : choix attachés à un article ou à un composant (cuisson, sauce, supplément fromage), éventuellement imbriqués (« supplément sauce » → « sauce au choix »).
- **Catégorie** : B (`groupe_options_version`). **Fiscal** : recopié si payant (ligne enfant), sinon non recopié par défaut [**D-MET-04**].

| Attribut | Rust | Contraintes |
|---|---|---|
| `groupe_options_id` | `GroupeOptionsId` | |
| `libelle`, `min`, `max`, `gratuits` | | `gratuits` = nombre de choix offerts avant facturation |
| `options[]` | `Vec<OptionDef>` | `{option_id, libelle, article_id: Option<ArticleId>, prix_ttc: Centimes, sous_groupes: Vec<GroupeOptionsId>}` |
| `rattachement` | | articles ou catégories auxquels le groupe s'applique |

- **Règles** : une option payante **doit** référencer un article de nature `OPTION` (classe fiscale propre ; défaut : celle du parent) ; une option gratuite est une **précision** (texte pour la préparation) ; profondeur d'imbrication ≤ 3 ; aucun cycle (contrôle à l'insertion de version).

#### 2.3.7 Produits « hors chiffre d'affaires »

Bons polyvalents, recharges, consignes et débours sont modélisés (natures ci-dessus, entités de solde aux § 2.7.5 à 2.7.8) mais **non vendables [défaut D-CLO-04]**. Seul le **bon à usage unique** (TVA exigible à l'émission) est vendable dès le MVP, comme une vente ordinaire ; son utilisation est un règlement `BON_UNIQUE` sans CA [à vérifier : V-06].

---

### 2.4 Fiscalité

#### 2.4.1 Taux de TVA versionnés

- **Catégorie** : B (`taux_tva_version`, existante) ; `PARAM_FISCAL_MODIFIE`, double validation, effet au jour métier suivant ou à la date d'effet légale. **Fiscal** : recopié (`taux_tva_bp`).

| Attribut | Rust | SQL | Contraintes |
|---|---|---|---|
| `taux_id` | `TauxId(Uuid)` | `UUID` | |
| `code` | `CodeTaux` | `TEXT` | `NORMAL`, `INTERMEDIAIRE`, `REDUIT`, `PARTICULIER`, `ZERO`, `EXONERE`, `FRANCHISE` |
| `territoire` | `TerritoireTva` | `TEXT` | § 2.1.2 |
| `taux_bp` | `TauxTva` | `INTEGER` | 0..=10000 ; métropole : 2000, 1000, 550, 210 [à vérifier à chaque loi de finances] |
| `date_effet`, `date_fin` | `Date` | `DATE` | intervalles sans chevauchement par (code, territoire) |
| `mention` | `Option<String>` | `TEXT` | mention d'exonération imprimée (EXONERE, FRANCHISE) |

- **Intégrité** : un taux n'est jamais modifié ; un changement légal = nouvelle version avec `date_effet` ; la résolution se fait à la **date métier** de la vente.

#### 2.4.2 Classe fiscale du produit

- **Rôle** : catégorie de traitement TVA d'un article, indépendante du taux (« boisson non alcoolisée », « boisson alcoolisée », « alimentation à consommer plus tard », « restauration sur place », « livre », « service standard »…).
- **Catégorie** : B (`classe_fiscale_version`). Attributs : `classe_id`, `code`, `libelle`, `description_juridique` (référence CGI / BOFiP), `hors_champ: bool`.
- **Fiscal** : référencé [proposition : recopier le code de classe dans la ligne pour expliquer le taux, **D-MET-05**].

#### 2.4.3 Régime de consommation (sur place, à emporter, livraison)

- **Rôle** : contexte de vente qui modifie le taux applicable en restauration (idée [ODO] 6.1-6 « préréglages », [PAS] « zone tarifaire avec taxe de substitution »).
- **Type** : énumération `RegimeConsommation` = `SUR_PLACE`, `A_EMPORTER`, `LIVRAISON`, `SANS_OBJET` (commerce de détail). Porté par le **panier** (défaut du poste, modifiable avant validation) et éventuellement par **ligne** (un client qui emporte un dessert).
- **Fiscal** : le taux résolu est recopié ; le régime lui-même est recopié dans le canon [proposition, **D-MET-05**].

#### 2.4.4 Règle de TVA (position fiscale)

- **Catégorie** : B (`regle_tva_version`). Une version contient une **table de correspondance** complète.

| Attribut | Rust | Contraintes |
|---|---|---|
| `regle_id` | `RegleTvaId` | une règle par territoire, plus des règles spéciales (client exonéré, export) |
| `entrees[]` | `Vec<(ClasseFiscaleId, RegimeConsommation, CodeTaux)>` | **totale** : chaque classe active × régime a une entrée (contrôlé à l'insertion) |
| `portee` | | `TERRITOIRE(t)` ou `SPECIALE(code)` |

**Résolution du taux d'une ligne** (fonction pure `tilo_domain::tva::resoudre`) : (classe de l'article ou du composant, régime de la ligne ou du panier, territoire de l'établissement, règle spéciale éventuelle du client B2B, date métier) → `CodeTaux` → `TauxTva` (version en vigueur). Le résultat est **figé dans la ligne du panier** à l'ajout et recalculé seulement si le régime change avant validation (avec trace dans le panier, non fiscal). Après validation : taux recopié, jamais recalculé, et pour une correction recopié **du canon de l'original** (IN § 4.3 règle 3).

#### 2.4.5 Position fiscale du client

Un client professionnel peut relever d'une règle spéciale (exonération, autoliquidation) [à vérifier : cas réellement rencontrés en caisse ; hors MVP]. La règle est référencée par la fiche client (§ 2.11) et le libellé de mention est recopié dans la facture, pas dans le ticket.

---

### 2.5 Tarification

#### 2.5.1 Liste de prix et zones tarifaires

- **Rôle** : prix par article selon un contexte (établissement, zone — salle, terrasse, bar —, client, canal web). **Catégorie** : B (`liste_prix_version`). **Fiscal** : référencé ; le prix obtenu est recopié (`pu_ttc` / `pu_ht`) [proposition : recopier l'identifiant de liste, **D-MET-05**].

| Attribut | Rust | Contraintes |
|---|---|---|
| `liste_id` | `ListePrixId` | |
| `libelle`, `priorite` | | |
| `base_prix` | `BasePrix` | `TTC` (défaut, B2C) ou `HT` (listes professionnelles) — détermine le mode de calcul de la TVA (§ 4.3) |
| `portee` | | établissements, zones (`zone_tarifaire` : libellé + salles/tables), clients, canaux |
| `prix[]` | `Vec<(ArticleId, PrixUnitaire)>` | prix explicites ; absence = prix de base de l'article |
| `regle_tva_speciale` | `Option<RegleTvaId>` | rarement utile |

#### 2.5.2 Règle de prix (promotions, happy hours)

- **Catégorie** : B (`regle_prix_version`, existante). **Fiscal** : ses effets sont recopiés (prix ou remise de ligne) ; la règle appliquée est citée dans la ligne [proposition : `lignes[].regle_prix`, **D-MET-05**].

| Attribut | Rust | Contraintes |
|---|---|---|
| `regle_id`, `libelle` | | libellé imprimé sous la ligne |
| `type` | `TypeRegle` | `PRIX_FIXE`, `REMISE_POURCENT`, `REMISE_MONTANT`, `N_ACHETES_M_OFFERTS`, `LOT_PRIX` (3 pour 10 €), `PALIER_QUANTITE` |
| `cible` | | articles, catégories |
| `conditions` | | période (dates), **plages horaires et jours** (happy hour), établissements, zones, canaux, clients / groupes, quantité minimale |
| `cumulable`, `priorite` | `bool, i16` | non cumulable : la règle la plus favorable au client s'applique, à priorité égale |

- **Règles** : les règles sont évaluées **à l'ajout de ligne** et réévaluées à chaque modification du panier ; le résultat est figé à la validation. La plage horaire s'évalue à l'**heure locale de l'établissement** au moment de l'ajout de la ligne [à vérifier : heure de l'ajout ou de la validation, **D-MET-07**]. Une promotion se traduit en **remise de ligne** (jamais en ligne négative à taux unique, leçon [DOL] 5.2) ; une offre « N achetés M offerts » est une remise sur les lignes concernées.

---
### 2.6 Vente

#### 2.6.1 Panier (vente en cours, non fiscale)

- **Rôle** : vente en cours de saisie sur un poste (ou commande ouverte en restauration, § 2.12). Seul objet **mutable** du flux de vente.
- **Catégorie** : C (`technique.db` : `commande_ouverte`, `commande_ligne`, IN § 2.4) ; **fiscal** : non, mais ses suppressions et son abandon sont tracés au JET (`LIGNE_SUPPRIMEE`, `VENTE_ABANDONNEE`, agrégés **[défaut D-INA-12]**).

| Attribut | Rust | SQLite | Contraintes |
|---|---|---|---|
| `panier_id` | `PanierId(Uuid)` | `BLOB(16)` | UUIDv7 généré par le poste |
| `source_id` | `SourceId` | `TEXT` | poste propriétaire |
| `mode` | `Mode` | `TEXT` | `REEL` / `FORMATION` (base séparée) |
| `operateur_id` | `UtilisateurId` | `BLOB` | |
| `session` | `RecordRef` | | session de caisse ouverte (obligatoire pour encaisser) |
| `regime_conso` | `RegimeConsommation` | `TEXT` | |
| `liste_prix_id`, `zone_id` | | | contexte tarifaire |
| `client_id` | `Option<ClientId>` | | |
| `table_id`, `couverts` | | | restauration |
| `lignes` | `Vec<LignePanier>` | table `commande_ligne` | |
| `remises_ticket` | `Vec<RemiseTicket>` | `JSON` | |
| `provisoires` | `Vec<RecordRef>` | `JSON` | justificatifs provisoires émis (§ 2.12.4) |
| `journal_suppressions` | `Vec<SuppressionLigne>` | `JSON` | agrégé dans le JET à la validation ou à l'abandon |
| `reference_jeu` | `Hash512` | `BLOB(64)` | jeu de référentiel utilisé ; un changement de jeu en cours de panier réévalue les prix non figés |
| `rev` | `u32` | `INTEGER` | verrou optimiste (« l'addition a changé », idée [TIB]) |

**Ligne de panier** (`LignePanier`) : `num_panier`, `parent: Option<NumPanier>`, `role: RoleLigne` (§ 2.6.3), `article: ArticleRef`, `libelle` (figé à l'ajout), `quantite: Quantite`, `prix: PrixUnitaire` + `base_prix: BasePrix`, `prix_reference: Option<PrixUnitaire>`, `taux: TauxTva` (résolu, § 2.4.4), `regime_conso`, `remise: Option<RemiseLigne>`, `regle_prix: Option<RegleRef>`, `precisions: Vec<String>` (options gratuites, notes cuisine), `envoi: EtatEnvoi` (`NON_ENVOYEE` / `ENVOYEE{rang, horodatage}`), `motif_prix: Option<MotifCode>`.

- **Cycle de vie** :

| État | Transitions | Trace |
|---|---|---|
| `EN_SAISIE` | ajouter / modifier / supprimer des lignes, remises, client | suppressions mémorisées (agrégées) |
| `EN_ATTENTE` (mis de côté) | reprise → `EN_SAISIE` | aucune ; jamais effacé par un Z (reporté, CL § 5.3) |
| `PROVISOIRE_EMIS` | toute modification → nouveau provisoire | `JUSTIFICATIF_PROVISOIRE` scellé ; suppressions **immédiates** au JET (IN § 4.1) |
| `EN_PAIEMENT` | règlements saisis, tentatives TPE | `PAIEMENT_TENTATIVE` scellées |
| → `VALIDE` | consommé par `valider` (typestate) | `TICKET` + JET liés dans **une** transaction (IN § 9.1) |
| → `ABANDONNE` | | JET `VENTE_ABANDONNEE` (+ `LIGNE_SUPPRIMEE` agrégé) ; un panier ayant un paiement accepté ne peut pas être abandonné (réconciliation, MS § 6.4) |

- **Intégrité** : le panier ne contient que des articles actifs du jeu appliqué ; la ligne fige libellé, prix et taux **à l'ajout** (leçon [AUT] : prix relu du catalogue à chaque modification) ; toute diminution de quantité est une suppression partielle tracée.

#### 2.6.2 Ticket validé (justificatif de vente)

- **Rôle** : justificatif de vente immuable, de nature `VENTE` ou corrective (§ 2.8). **Catégorie** : A — enregistrement `TICKET` (canon MS § 3.4.1 + compléments IN § 4.8) et projections `fiscal.ticket`, `ticket_ligne`, `ticket_tva`, `ticket_remise`, `reglement`. **Fiscal** : oui. **Mutabilité** : immuable.
- **Le présent document n'ajoute aucune colonne obligatoire** au canon `TICKET` ; les champs supplémentaires proposés sont listés au § 5.3 et soumis à **D-MET-03**, **D-MET-05**, **D-MET-09** (le canon `canon_v = 1` n'est pas figé, DO § 1.1).
- **Cycle de vie** : `SCELLE` (unique état) ; ses « suites » sont d'autres enregistrements : `IMPRESSION` (original, duplicata), `FACTURE` qui le référence, corrections qui le référencent, inclusion dans un Z (couverture par intervalle de `seq`), archive.
- **Intégrité** (contrôlée par `tilo-domain` avant scellement, recontrôlée à l'ingestion et par `tilo-verify`) : invariants I-VEN-01 à I-VEN-12 du § 4.10.

#### 2.6.3 Lignes parent / enfant

Une ligne de ticket a un **rôle** :

| `role_ligne` | Usage | Montants | Taux |
|---|---|---|---|
| `ARTICLE` | vente simple | portés par la ligne | taux de l'article |
| `COMPOSITION` | en-tête d'un menu (libellé « Menu midi », quantité, prix du menu **affiché**) | **nuls** : les montants sont portés par les composants | sans objet (exclue de `tva[]`) |
| `COMPOSANT` | élément d'un menu, enfant d'une ligne `COMPOSITION` | part ventilée du prix du menu (+ supplément), § 4.5 | taux propre du composant |
| `OPTION` | supplément payant, enfant d'un `ARTICLE`, d'un `COMPOSANT` ou d'une autre `OPTION` (récursif, profondeur ≤ 3) | portés par la ligne | taux de l'article option |

Représentation dans le canon proposée (**D-MET-03**, défaut proposé : option a) : a) champs `lignes[].role` et `lignes[].parent_num` ; la ligne `COMPOSITION` a `total_* = 0`, porte `pu_ttc_affiche` et n'entre pas dans `tva[]` ; b) composants seuls, avec `groupe_libelle`. Règles : un parent précède toujours ses enfants (`parent_num < num`) ; la quantité d'un enfant est **par unité de parent** multipliée par la quantité du parent (la ligne stocke la quantité totale) ; une correction d'un menu porte sur la ligne `COMPOSITION` et entraîne **tous** ses enfants au prorata (pas de retour d'un seul composant d'un menu) [proposition].

#### 2.6.4 Remises

| Entité | Portée | Saisie | Stockage fiscal |
|---|---|---|---|
| **Remise de ligne** (`RemiseLigne`) | une ligne (et ses enfants si appliquée à un parent : répartie sur les enfants) | `POURCENT(bp)` ou `MONTANT(Centimes)` ou `OFFERT` (100 %) ; motif si au-delà du seuil | `lignes[].remise_ttc` (montant **total** de la remise sur la ligne, ≥ 0 pour une vente) ; JET `REMISE_SEUIL` au-delà du seuil [défaut D-INA-06] |
| **Remise de ticket** (`RemiseTicket`) | le ticket entier ou un sous-ensemble de lignes éligibles | `POURCENT` ou `MONTANT` ; libellé ; motif | `remises_globales[] {libelle, montant_ttc, ventilation par taux}` (MS § 3.4.1) ; répartition sur les lignes **au plus fort reste** (§ 4.4) ; part par ligne : **D-MET-09** |
| **Remise fidélité** | ticket | conversion de points en montant | comme une remise de ticket (libellé « Fidélité »), ventilée par taux [à vérifier : qualification remise vs moyen de paiement, V-06] |

Règles : les remises de ligne sont **conservées** quand une remise de ticket s'ajoute (leçon [DOL] 5.2 : la remise globale écrasait les remises de ligne) ; une remise ne rend jamais une ligne négative ; l'ordre est fixe : prix → remise de ligne → remise de ticket ; plafonds par rôle (§ 2.2.2).

#### 2.6.5 Prix modifiés à la volée

- Le prix saisi remplace le prix résolu ; la ligne recopie `prix_reference` (prix du référentiel) et `prix_modifie = true` (CHECK de `fiscal.ticket_ligne`) ; JET `PRIX_MODIFIE` dans la transaction du ticket avec motif.
- Droit `PRIX_MODIFIER` ; un prix inférieur à `prix_min` exige un responsable.
- Un article à **prix libre** n'est pas un prix modifié (pas de `prix_reference`) [à vérifier certificateur].

#### 2.6.6 Motifs

- **Catégorie** : B (`motif_version`, proposé) : listes **fermées et versionnées** par famille ; les codes sont recopiés dans les canons (`motif_code`), le texte libre aussi (≤ 200 car., NFC, obligatoire pour `AUTRE`).
- Familles : `CORRECTION` (liste d'IN § 4.3 règle 6 : `ERREUR_SAISIE`, `ERREUR_MOYEN_PAIEMENT`, `RETOUR_CLIENT`, `PRODUIT_DEFECTUEUX`, `GESTE_COMMERCIAL`, `ANNULATION_CLIENT`, `AUTRE`), `DUPLICATA`, `MOUVEMENT_ESPECES`, `PRIX_MODIFIE`, `REMISE`, `LIGNE_SUPPRIMEE`, `ECART_CAISSE`, `TIROIR_SANS_VENTE`.
- **Intégrité** : un code n'est jamais retiré d'une version tant qu'il figure dans des documents non archivés ; il est désactivé (non proposé) mais reste valide à la lecture.

---

### 2.7 Paiement

#### 2.7.1 Moyen de paiement

- **Catégorie** : B (`moyen_paiement_version`, existante). **Fiscal** : recopié (`reglements[].moyen` = code ; axe `MOYEN` du Z).

| Attribut | Rust | SQL | Contraintes |
|---|---|---|---|
| `moyen_id` | `MoyenPaiementId` | `UUID` | |
| `code` | `CodeMoyen` | `TEXT` | unique, recopié ; réservés : `ESPECES`, `CB`, `CHEQUE`, `TITRE_RESTAURANT`, `TITRE_RESTAURANT_DEMAT`, `AVOIR_EMIS`, `AVOIR_UTILISE`, `BON_UNIQUE`, `CARTE_CADEAU`, `COMPTE_CLIENT`, `PAIEMENT_EN_LIGNE`, `VIREMENT`, `MONNAIE_LOCALE`, `CASHLESS` ; codes libres préfixés `X_` |
| `libelle` | | `TEXT` | |
| `famille` | `FamilleMoyen` | `TEXT` | `ESPECES`, `ELECTRONIQUE`, `CHEQUE`, `TITRE`, `BON` (avoir, bon, carte cadeau), `COMPTE`, `EN_LIGNE`, `AUTRE` |
| `rendu_autorise` | `bool` | `BOOLEAN` | vrai pour `ESPECES` seulement par défaut (CL § 3.4) |
| `tiroir` | `bool` | | ouvre le tiroir ; entre dans la rubrique espèces |
| `tpe_integre` | `bool` | | exige une `PAIEMENT_TENTATIVE` acceptée (MS § 6.4) |
| `ref_externe` | `ExigenceRef` | `TEXT` | `AUCUNE`, `FACULTATIVE`, `OBLIGATOIRE` (n° de chèque, n° d'autorisation, n° de bon) |
| `montant_max` | `Option<Centimes>` | | plafond légal ou commercial (titre-restaurant : plafond journalier [à vérifier]) |
| `remboursement_autorise` | `bool` | | utilisable en montant négatif sur une correction |
| `compte_comptable_id` | | | FEC |
| `actif` | | | retrait au jour métier suivant (IN § 2.3) |

#### 2.7.2 Règlement (ligne de paiement d'un ticket)

- **Catégorie** : A — élément `reglements[]` du canon `TICKET` et projection `fiscal.reglement`. **Fiscal** : oui.
- **Attributs** (MS) : `num`, `moyen`, `montant` (signé : négatif pour un remboursement ou `AVOIR_EMIS`), `rendu` (≥ 0, seulement si `rendu_autorise`), `ref_externe`, `tentative_ref`. Compléments proposés (**D-MET-05**) : `instrument_id` (identifiant de la carte cadeau, du compte ou du bon débité, pseudonyme).
- **Multi-paiement** : n règlements par ticket, de moyens identiques ou différents ; chaque règlement est saisi pendant `EN_PAIEMENT` et figé à la validation.
- **Rendu** : calculé par `tilo_domain::rendu` (§ 4.6) ; le rendu est **toujours en espèces** et ne peut pas dépasser la somme des montants des règlements `rendu_autorise` (leçon [AUT] 5.4 openpos) ; un surplus apporté par un moyen sans rendu (titre-restaurant, chèque, carte cadeau) est **refusé** par défaut [**D-MET-10**].
- **Intégrité** : `Σ (montant − rendu) = total_ttc` (MS § 3.4.1) ; aucun moyen inconnu (CL § 3.4) ; signes cohérents avec la nature du ticket.

#### 2.7.3 Tentative de paiement électronique

- **Catégorie** : A (`PAIEMENT_TENTATIVE`, MS § 3.4.4). Phases `INITIEE` → `REFUSEE` / `ANNULEE` / `ABANDONNEE` / acceptée (référencée par le règlement) / `INCONNUE` (réconciliation, JET `RECONCILIATION_PAIEMENT`). En TPE autonome **[défaut D-TPE-01]**, pas de tentative : le règlement porte la référence saisie.
- **Paiement en ligne** (poste virtuel) : la tentative est créée par le serveur à l'initialisation chez le prestataire ; l'acceptation (notification signée du prestataire, vérifiée) déclenche le scellement du ticket `WEB-<site>` (§ 2.15).

#### 2.7.4 Titres-restaurant, chèques, CB

| Moyen | Règles propres |
|---|---|
| Titre-restaurant papier | `rendu_autorise = false` ; `ref_externe` facultative (n° de titre) ; éligibilité limitée aux articles des classes fiscales marquées « éligibles titre-restaurant » dans la classe [à vérifier : règles d'éligibilité en vigueur au 2027] ; plafond paramétrable ; surplus refusé [**D-MET-10**] |
| Titre-restaurant dématérialisé | via TPE (famille `TITRE`, `tpe_integre` selon le mode) ; ventilation distincte au Z |
| Chèque | `rendu_autorise = false` par défaut ; n° de chèque facultatif ; remise en banque hors caisse (bordereau = document non fiscal du back-office) |
| CB | montant exact (jamais de rendu) ; `ref_externe` = n° d'autorisation ; remboursement CB = règlement négatif avec tentative de sens remboursement (IN § 4.3 règle 11) |

#### 2.7.5 Avoirs et bons d'achat

- **Émission** : un `RETOUR` réglé par `AVOIR_EMIS` (montant négatif) ; le bon est identifié par le **numéro du ticket de retour** (pas de compteur distinct, IN § 4.2).
- **Utilisation** : règlement `AVOIR_UTILISE` d'une `VENTE`, `ref_externe` = numéro du ticket de retour.
- **Solde** : `metier.bon` (compte) + `metier.mouvement_bon` (journal) : émission (+), utilisations (−), chacun citant le ticket fiscal. Le solde restant d'un avoir partiellement utilisé reste disponible [proposition ; à vérifier : conditions commerciales]. Le contrôle « solde suffisant » est fait par le serveur en ligne ; hors ligne, voir **D-MET-12**.
- **Expiration** : traitement fiscal du solde non utilisé **[à vérifier, D-MET-13]** ; aucune expiration automatique au MVP.

#### 2.7.6 Cartes cadeaux (par mouvements)

- **Rôle** : instrument prépayé identifié (n° imprimé, QR, carte NFC), crédité à la vente et débité par des règlements `CARTE_CADEAU`.
- **Catégorie** : C (`metier.carte_cadeau` + `metier.mouvement_carte`) ; **fiscal** : chaque mouvement cite un enregistrement fiscal (ticket de vente de la carte, ticket réglé par la carte). **Mutabilité** : compte mutable technique (état), mouvements immuables.

| Attribut (`carte_cadeau`) | Rust | SQL | Contraintes |
|---|---|---|---|
| `carte_id` | `CarteId(Uuid)` | `UUID` | recopié comme `instrument_id` (D-MET-05) |
| `numero` | `NumeroCarte` | `TEXT` | unique ; 16 chiffres avec clé ; jamais un identifiant séquentiel devinable |
| `code_secret_verif` | `Option<Vec<u8>>` | `BYTEA` | Argon2id du code de grattage (défaut D-INA-08 étendu) |
| `nature` | | `TEXT` | `BON_UNIQUE` (vendable) / `BON_POLYVALENT` (non vendable, [défaut D-CLO-04]) |
| `etat` | `EtatCarte` | `TEXT` | `EMISE` → `ACTIVE` (vente scellée) → `EPUISEE` / `BLOQUEE` / `EXPIREE` |
| `client_id` | `Option<ClientId>` | | nominative ou anonyme |
| `date_validite` | `Option<Date>` | | |
| `solde` | `Centimes` | `BIGINT` | **dérivé** = `solde_apres` du dernier mouvement (cache) |

Mouvements (`mouvement_carte`) : `nature` ∈ `ACTIVATION` (+, cite la ligne de vente), `DEBIT` (−, cite le règlement), `RECREDIT` (+, correction : cite le ticket d'annulation qui rembourse sur la carte), `BLOCAGE` (0), `EXPIRATION` (−, **[D-MET-13]**). Contrainte `solde_apres ≥ 0`.

Règle de cohérence vérifiable : pour chaque carte, `Σ mouvements = Σ montants des enregistrements fiscaux cités` (contrôle périodique du serveur ; une divergence est une anomalie métier, pas une anomalie d'intégrité fiscale).

#### 2.7.7 Comptes clients (prépayé, dette)

- **Catégorie** : C (`metier.compte_client` + `metier.mouvement_compte`). Types : `PREPAYE` (crédit d'avance) et `CREANCE` (paiement différé, « en compte »).
- **Prépayé** : la recharge est une ligne `RECHARGE` hors CA → **non disponible [défaut D-CLO-04]** ; la consommation sera un règlement `COMPTE_CLIENT`.
- **Créance** : la vente est un ticket ordinaire (CA à la vente) réglé par `COMPTE_CLIENT` ; le **règlement ultérieur de la créance** est un encaissement sans vente, qui n'a pas de forme fiscale définie dans MS (un ticket `VENTE` sans ligne violerait les invariants) **[D-MET-11 ; défaut proposé : paiement en compte désactivé en caisse au MVP, créances suivies par facture dans le back-office]**.
- Mouvements : `VENTE_EN_COMPTE` (+ dette), `REGLEMENT` (− dette), `RECHARGE`, `CONSOMMATION`, `CORRECTION`, chacun citant son enregistrement fiscal ; plafond de crédit par client.

#### 2.7.8 Monnaie locale et porte-monnaie électronique (cashless) — optionnels

- **Monnaie locale papier** (complémentaire, ex. billets associatifs) : simple moyen de paiement `MONNAIE_LOCALE` (famille `AUTRE`, rendu non autorisé par défaut, rubrique propre au Z).
- **Cashless** (carte NFC ou QR, à la manière de [TIB]) : la recharge est `RECHARGE` hors CA (**non disponible [défaut D-CLO-04]**) ; la dépense est un règlement `CASHLESS` d'une vente. Le portefeuille et ses mouvements sont des comptes `metier` adossés aux tickets (même modèle que § 2.7.6) ; la leçon [TIB] 6.2 (transactions de portefeuille non chaînées) est traitée par cet adossement : **tout** mouvement de valeur passe par un ticket scellé. Fédération de lieux et monnaies multiples : hors périmètre.

---

### 2.8 Corrections

Aucune entité nouvelle : les corrections sont des `TICKET` de nature `ANNULATION` ou `RETOUR` (ou une `VENTE` de type `REEMISSION`), selon la typologie d'**IN § 4.2**, que ce document **applique sans la modifier**.

| Opération métier | Documents produits | Particularités métier |
|---|---|---|
| **Annulation** d'un ticket | `ANNULATION` / `ANNULATION_TOTALE` (inverse exact) | remboursement par les moyens d'origine (règlements négatifs) ; recrédit des cartes et bons débités (mouvements `RECREDIT`) ; mouvement de stock inverse ; points de fidélité retirés |
| **Retour lié ligne à ligne** | `RETOUR` / `RETOUR_PARTIEL`, chaque ligne avec `ref_num` | quantités négatives, PU, remise par unité et taux recopiés **du canon de l'original** ; cumul contrôlé (IN § 4.3-4.4) ; retour sans ticket **interdit [défaut D-INA-04]** ; au-delà de 30 jours, responsable **[défaut D-INA-05]** ; pour un menu : retour de la ligne `COMPOSITION` entière (§ 2.6.3) |
| **Échange** | `RETOUR` / `RETOUR_ECHANGE` puis `VENTE` (`lien`), même transaction | solde à payer réglé sur la vente, ou à rembourser sur le retour |
| **Avoir** | `RETOUR` réglé par `AVOIR_EMIS` | création du compte `metier.bon` ; impression « BON D'AVOIR n° … » (IN § 4.6) |
| **Correction de moyen de paiement** | `ANNULATION` / `CORRECTION_REGLEMENT` puis `VENTE` / `REEMISSION` **[défaut D-CLO-05 : pas de nature dédiée]** | responsable ; aucune modification de stock (les deux mouvements se compensent : on n'en émet aucun) [proposition] |
| **Facture d'avoir** | `FACTURE` négative | back-office (§ 2.14) |

Service métier : `tilo_domain::correction` prépare les lignes (recopie, prorata de remise, contrôle de cumul), `tilo-fiscal` produit le `TicketBrouillon<Annulation|Retour>` (IN § 10.3). Les effets `metier` (stock, fidélité, cartes) sont appliqués **après** le commit fiscal, de façon idempotente à partir du canon (§ 5.4).

---
### 2.9 Sessions de caisse

Les sessions sont des enregistrements fiscaux définis par **MS § 3.4.7** (`SESSION_OUVERTURE`, `MOUVEMENT_ESPECES`, `COMPTAGE`, `SESSION_FERMETURE`, projection `fiscal.session_caisse`, miroirs JET). Ce document précise seulement les structures métier de leur contenu.

| Structure (`tilo-domain`) | Contenu | Où dans le canon |
|---|---|---|
| `Denomination` | coupures et pièces EUR (500 € … 0,01 €), **constante du domaine** versionnée avec le moteur (pas de référentiel) | — |
| `ComptageCoupures` | `BTreeMap<Denomination, u32>` → total calculé ; plus les montants comptés par moyen non espèces (chèques, titres) | `detail` de `SESSION_OUVERTURE` (fond), `COMPTAGE`, `SESSION_FERMETURE` |
| `MouvementEspeces` | `nature` ∈ `APPORT` / `PRELEVEMENT` / `DEPENSE` / `TRANSFERT`, montant > 0, motif (liste `MOUVEMENT_ESPECES`), justificatif (n° de pièce), session cible pour un transfert | enregistrement `MOUVEMENT_ESPECES` |
| `EcartSession` | par moyen : attendu (moteur unique de CL § 3.4), compté, écart signé, motif obligatoire au-delà du seuil (10 € [défaut D-INA-06]) | `SESSION_FERMETURE` |

- **Cycle de vie** : `FERMEE` → ouverture (fond compté, rappel du dernier comptage — idée [PAS]) → `OUVERTE` (ventes, mouvements, comptages intermédiaires) → fermeture (comptage final, écarts) ou fermeture forcée par le Z (`comptage_effectue = false`, motif `Z`) → `FERMEE`.
- **Intégrité** : une seule session ouverte par poste (et par opérateur si le mode « tiroir par opérateur » est activé [proposition]) ; pas d'encaissement sans session ; une session close n'est jamais corrigée (mention au comptage suivant, IN § 4.2) ; un mouvement erroné se corrige par un mouvement inverse qui le référence.
- Le **tiroir sans vente** n'est pas une entité : JET `TIROIR_SANS_VENTE` avec motif.

### 2.10 Clôtures

Renvoi intégral à **CL** (canon `ClotureCanonV1`, hiérarchie J/M/A, périmètres source / établissement / assujetti, grands totaux, mode formation) et à MS § 3.4.8. Le modèle métier n'ajoute que deux points :
- l'axe `CATEGORIE` de `cloture_ventilation` est alimenté par `lignes[].categorie` **recopié** dans les tickets (jamais par la catégorie courante de l'article) ;
- les lignes `COMPOSITION` (montants nuls) sont comptées dans les compteurs de lignes mais n'apparaissent dans aucune ventilation de montant (§ 2.6.3).

---

### 2.11 Clients

#### 2.11.1 Fiche client

- **Rôle** : client identifié (particulier ou professionnel) pour la fidélité, les factures, les comptes, les commandes web.
- **Catégorie** : C, **mutable RGPD** (`metier.client`). **Fiscal** : seul un **pseudonyme** est recopié dans le ticket (`client_ref`, MS § 3.4.1) ; pour une facture, les données B2B obligatoires sont recopiées dans le canon `FACTURE` (MS § 3.4.3).

| Attribut | Rust | SQL | Contraintes |
|---|---|---|---|
| `client_id` | `ClientId(Uuid)` | `UUID` | UUIDv7 ; **le pseudonyme recopié est `client_ref = client_id`** (aléatoire, sans information) [proposition] |
| `code` | | `TEXT` | n° de carte de fidélité ou code lisible, unique |
| `type` | `TypeClient` | `TEXT` | `PARTICULIER` / `PROFESSIONNEL` |
| `nom`, `prenom`, `raison_sociale` | | `TEXT` | minimisation : seuls les champs utiles à la finalité choisie |
| `siren`, `tva_intracom` | | `TEXT` | professionnels (factures) |
| `adresse_facturation`, `courriel`, `telephone` | | `JSONB`, `TEXT` | |
| `liste_prix_id`, `regle_tva_speciale_id` | | `UUID` | tarification et position fiscale propres |
| `etat` | `EtatClient` | `TEXT` | `ACTIF`, `INACTIF`, `EFFACE` |
| `derniere_activite` | | `DATE` | base du délai de conservation RGPD |

#### 2.11.2 Consentements et RGPD

- `metier.client_consentement` (journal en ajout seul) : finalité (`FIDELITE`, `PROSPECTION_COURRIEL`, `ENVOI_TICKET_COURRIEL`…), accordé / retiré, horodatage, canal, preuve.
- **Effacement** (droit à l'effacement, fin du délai de conservation commerciale) : les champs nominatifs sont vidés et l'état passe à `EFFACE` ; le `client_id` reste (il ne permet plus d'identifier la personne) ; les tickets scellés ne contiennent que ce pseudonyme et restent intacts. Les **factures** contiennent des données d'identification d'un professionnel qui doivent être conservées 10 ans (obligation légale), ce qui prime sur l'effacement [à vérifier : **D-MET-15**].
- L'adresse d'envoi électronique d'un justificatif n'est jamais en clair dans un canon : empreinte salée **[défaut D-A11]**.

#### 2.11.3 Fidélité

- **Programme** (`programme_fidelite_version`, B) : règle d'acquisition (points par euro TTC payé, hors moyens exclus : bons, cartes cadeaux), paliers, règle de conversion (N points → remise de X €), validité.
- **Compte de fidélité** (`metier.compte_fidelite` + `metier.mouvement_fidelite`, C) : `ACQUISITION` (cite le ticket), `UTILISATION` (cite le ticket où la remise fidélité a été appliquée), `ANNULATION` (cite la correction), `EXPIRATION`, `AJUSTEMENT` (droit `CLIENT_GERER`, motif).
- Les points ne sont **jamais** un moyen de paiement : leur utilisation est une remise de ticket (§ 2.6.4) [à vérifier, V-06].

#### 2.11.4 Historique

Vue `metier.v_historique_client` : jointure des projections fiscales (`fiscal.ticket.client_ref`), des factures et des mouvements. Aucune copie du contenu des tickets dans le schéma `metier`.

---

### 2.12 Restauration

#### 2.12.1 Salles, tables, plan

| Entité | Catégorie | Attributs principaux | Fiscal |
|---|---|---|---|
| **Salle** (`salle_version`) | B | `salle_id`, `etablissement_id`, `libelle`, `ordre`, `zone_tarifaire_id`, `regime_conso_defaut` (`SUR_PLACE`), `fond_plan` | non |
| **Table** (`table_version`) | B | `table_id`, `salle_id`, `numero` (unique par salle), `places`, `forme`, `position {x, y, largeur, hauteur, rotation}`, `groupe_id` (tables regroupables) | recopiée [proposition : `table` dans le canon du provisoire et du ticket, **D-MET-05**] |
| **Table éphémère** | C (`commande_ouverte.table_libre`) | libellé saisi en service (terrasse, comptoir) | idem |

#### 2.12.2 Commande ouverte (addition en cours)

- **Rôle** : panier attaché à une table (ou à un nom, un numéro de bipeur), qui vit sur plusieurs heures et peut être servi par plusieurs serveurs.
- **Catégorie** : C (`technique.db` du poste **propriétaire** ; copie de partage `metier.commande_ouverte` côté serveur pour les autres postes de l'établissement [**D-MET-18**]). **Fiscal** : non, jusqu'au premier `JUSTIFICATIF_PROVISOIRE` ou au ticket.
- **Attributs** : ceux du panier (§ 2.6.1) + `table_id`, `couverts` (≥ 1), `serveur_id`, `ouverte_le`, `courses[]` (rangs d'envoi : entrées, plats, desserts), `poste_proprietaire`, `etat_service` (`OUVERTE`, `ADDITION_DEMANDEE`, `EN_PAIEMENT`).
- **Intégrité** : une commande ouverte appartient à **un** poste à la fois (écriture) ; une ligne envoyée en préparation puis supprimée est tracée **immédiatement** (`LIGNE_SUPPRIMEE`, droit `LIGNE_SUPPRIMER_APRES_ENVOI`) ; jamais effacée par un Z, comptée dans « commandes ouvertes reportées » (CL § 3.4.8 compteurs).

#### 2.12.3 Envoi en préparation (cuisine, bar)

- **Poste de préparation** (`poste_preparation_version`, B) : `libelle` (« Cuisine chaude », « Bar »), `imprimante_id` ou écran de cuisine, `categories` et `articles` routés (idée [TIB] « imprimante par catégorie × point de vente »).
- **Bon de préparation** (`metier.envoi_preparation`, C, journal en ajout seul) : `envoi_id`, `commande_id`, `rang` (contigu par commande), `poste_preparation_id`, `lignes[] {num_panier, libelle, quantite, precisions, course}`, `nature` (`ENVOI`, `ANNULATION` (ligne supprimée après envoi), `REIMPRESSION`, `RAPPEL` (« envoyer les plats »)).
- **Envoi différentiel** : seul l'écart entre l'état courant et le dernier état envoyé est imprimé (idée [ODO] 6.1-8) ; un bon de préparation **n'est pas** un justificatif remis au client (pas de prix, mention « BON DE PRÉPARATION — NE VAUT PAS JUSTIFICATIF ») [à vérifier : mention utile].
- **Fiscal** : non ; mais l'état « envoyée » d'une ligne conditionne la traçabilité immédiate de sa suppression (IN § 4.1).

#### 2.12.4 Addition remise au client

- `JUSTIFICATIF_PROVISOIRE` (MS § 3.4.2) scellé **avant** impression ; une modification ultérieure de la commande produit un nouveau provisoire qui cite le précédent ; le ticket final cite le ou les provisoires. Le partage d'addition produit un provisoire par part si les parts sont imprimées [proposition].

#### 2.12.5 Partage d'addition

| Mode | Résultat fiscal | Règles |
|---|---|---|
| **Par article** | **N tickets** : la commande est scindée en N sous-paniers (les lignes sont déplacées, quantités fractionnables pour un article partagé, § 4.4), chacun validé séparément | la somme des tickets = total de la commande ; chaque ticket cite le dernier provisoire de la commande ; un sous-panier non payé reste une commande ouverte |
| **À parts égales** / **par montant** | **1 ticket**, **N règlements** (un par convive, montants calculés par plus fort reste pour les parts égales, § 4.4) | défaut proposé ; si chaque convive veut **son** justificatif, voir **D-MET-17** (fractionnement des quantités de toutes les lignes) |

#### 2.12.6 Transfert de table et de commande

- **Transfert de table** (changer de table) et **fusion** de commandes : opérations sur la commande ouverte (catégorie C), sans effet fiscal tant qu'aucun justificatif n'est émis ; si un provisoire a été émis, un nouveau provisoire est émis à la prochaine remise.
- **Transfert entre postes** (changement de propriétaire) : tracé par un JET proposé `COMMANDE_TRANSFEREE` (**D-MET-19**, `code_v = 2`) dans la chaîne du poste cédant (idée [ODO] 6.3 « caisses de confiance », à condition de tracer le transfert).

---

### 2.13 Stocks

Hors périmètre fiscal ; catégorie C (`metier`) ; journaux de mouvements en ajout seul.

| Entité | Attributs principaux | Règles |
|---|---|---|
| **Entrepôt / emplacement** (`metier.entrepot`) | `entrepot_id`, `etablissement_id`, `libelle`, `vendable` | un entrepôt vendable par défaut par établissement ; le site web pointe vers un entrepôt |
| **Mouvement de stock** (`metier.mouvement_stock`) | `mouvement_id`, `article_id`, `entrepot_id`, `rang` (par article × entrepôt), `nature` (`VENTE`, `RETOUR`, `RECEPTION`, `INVENTAIRE`, `AJUSTEMENT`, `PERTE`, `CASSE`, `OFFERT_HORS_VENTE`, `TRANSFERT_SORTIE`, `TRANSFERT_ENTREE`), `quantite_milli` signée (unité de base), `quantite_apres`, `cout_unitaire` (coût moyen pondéré au moment du mouvement), `ref_fiscale` (`{source_id, seq, num}` de la ligne de ticket), `ref_document` (réception, inventaire), `motif`, `auteur` | **dérivé** des tickets pour `VENTE` / `RETOUR` (idempotent sur `ref_fiscale`) ; décrément = quantité × contenance (§ 2.3.2) ; composant d'un menu = décrément du composant, pas du menu ; jamais de mise à jour d'un mouvement |
| **Niveau de stock** (`metier.stock`) | `article_id`, `entrepot_id`, `quantite`, `seuil_alerte`, `vente_hors_stock` | **cache** = `quantite_apres` du dernier mouvement |
| **Inventaire** (`metier.inventaire`, `inventaire_ligne`) | `etat` (`OUVERT` → `COMPTE` → `VALIDE`), lignes (théorique figé à l'ouverture, compté, écart) | validation (droit `INVENTAIRE_VALIDER`) → mouvements `INVENTAIRE` d'écart ; les ventes pendant l'inventaire sont rapprochées par `rang` (inventaire-barrière, idée [AUT]) |
| **Fournisseur** (`metier.fournisseur`) | raison sociale, SIREN, TVA intracom, contacts, conditions | données professionnelles |
| **Commande fournisseur** (`metier.commande_fournisseur`, `_ligne`) | `BROUILLON` → `ENVOYEE` → `PARTIELLEMENT_RECUE` → `RECUE` / `ANNULEE` | document non fiscal |
| **Réception** (`metier.reception`, `_ligne`) | quantités reçues, coût d'achat HT, n° de bon de livraison | validation → mouvements `RECEPTION` et mise à jour du coût moyen |

En mode formation : **aucun** mouvement (§ 1.7). Hors ligne : les mouvements `VENTE` sont dérivés par le serveur à l'ingestion des tickets (le poste n'a pas besoin du stock pour vendre ; il peut afficher un niveau en cache, indicatif).

---

### 2.14 Documents commerciaux

| Document | Catégorie | Fiscal | Cycle de vie | Lien avec la caisse |
|---|---|---|---|---|
| **Facture à partir de ticket(s)** | A (`FACTURE`, MS § 3.4.3) | **oui** (série `FAC` continue par source émettrice) | `SCELLEE` ; correction = facture d'avoir | référence n tickets **sans les modifier** (`facture_ticket`) ; recopie les lignes des tickets, le client professionnel (SIREN, adresse, TVA intracom) et les mentions ; un ticket ne peut être facturé qu'une fois (contrôle serveur ; hors ligne : contrôle local + alerte serveur) [à vérifier : règle d'unicité inter-sources] ; aucun effet sur le CA (CL § 3.1) ; point d'extension facture électronique (`EINV_TRANSMISSION`) |
| **Facture d'avoir** | A | oui | | référence la facture et, le cas échéant, le ticket de correction ; JET `CONTRE_PASSATION` |
| **Devis** (`metier.devis`, `_ligne`) | C | non | `BROUILLON` → `ENVOYE` → `ACCEPTE` / `REFUSE` / `EXPIRE` → `TRANSFORME` | transformé en commande client ou chargé dans un **panier** (les prix du devis deviennent des prix de liste figés, sans `PRIX_MODIFIE` si le devis est accepté [à vérifier certificateur]) ; numérotation non fiscale |
| **Bon de commande client** (`metier.commande_client`) | C | non | `OUVERTE` → `PRETE` → `LIVREE` / `ANNULEE` | l'encaissement à la livraison produit le ticket ; **acompte** à la commande : **[D-MET-20 ; défaut proposé : non géré en caisse au MVP]** |
| **Bon de livraison** | C | non | | |

Règle d'affichage : un document non fiscal ne porte jamais de numéro au format d'un ticket ni la mention « ticket » ; il porte « DEVIS » / « BON DE COMMANDE — NE VAUT PAS FACTURE ».

---

### 2.15 E-commerce et click & collect

| Entité | Catégorie | Attributs / règles |
|---|---|---|
| **Panier web** (`technique.panier_web`) | C | non fiscal tant qu'aucun justificatif n'est émis (IN § 2.4) ; expire ; pas de JET pour l'abandon d'un panier web non payé [à vérifier : IN § 4.1 vise le panier « présenté » en caisse] |
| **Commande web** (`metier.commande_web`, `_ligne`) | C | `commande_id`, `site_id`, `client_id`, `mode_retrait` (`LIVRAISON`, `RETRAIT_MAGASIN`), `creneau_id`, `etablissement_retrait_id`, `etat`, `ticket_ref` (ticket du poste virtuel une fois payé), `tentative_ref` |
| **Créneau** (`creneau_version`, B, et `metier.creneau_reservation`) | B / C | plages de retrait par établissement, capacité, délai de préparation ; réservation = compteur par créneau (catégorie C) |

**Cycle de vie d'une commande web** :

| État | Événement | Effet fiscal |
|---|---|---|
| `PANIER` → `EN_PAIEMENT` | redirection vers le prestataire | `PAIEMENT_TENTATIVE` `INITIEE` (source `WEB-<site>`) |
| → `PAYEE` | notification d'acceptation vérifiée | **`TICKET` `VENTE` scellé par le serveur** sur `WEB-<site>` (règlement `PAIEMENT_EN_LIGNE`, `ref_externe` = référence prestataire) ; justificatif envoyé par courriel (`IMPRESSION` `ENVOI_ELECTRONIQUE`) |
| → `PAYEE_A_RETIRER` | (option) paiement au retrait | aucun ticket web ; le ticket est émis par le **poste du magasin** au retrait |
| → `EN_PREPARATION` → `PRETE` → `RETIREE` / `LIVREE` | | aucun (le retrait n'est pas une vente) |
| → `ANNULEE` | avant ou après paiement | après paiement : `ANNULATION` (ou `RETOUR` partiel pour un article manquant) émise par `WEB-<site>` ou par le poste du magasin, référençant le ticket web ; remboursement en ligne = règlement négatif `PAIEMENT_EN_LIGNE` avec tentative de remboursement |

Le site ne vend jamais en mode formation ; un site de démonstration utilise une base formation distincte.

---

### 2.16 Paramétrage

- **Paramètre** (`parametre_version`, existante, colonne `fiscal`) : `cle` (espace de noms : `journee.heure_coupure`, `cloture.heure_z_auto`, `seuil.remise_bp`, `seuil.correction_ttc`, `seuil.ecart_caisse`, `ticket.impression_auto`, `balance.prefixes`, `vente.delai_retour_jours`…), `portee` (assujetti / établissement / poste), `valeur` (JSON typé, schéma Rust par clé), `fiscal`.
- **Règles** : fiscal → `PARAM_FISCAL_MODIFIE`, double validation [défaut D-STO-10], effet au jour métier suivant, figé pendant une journée ouverte (MS § 3.5 règle 5) ; non fiscal → `PARAM_MODIFIE`, effet immédiat. Les seuils d'IN § 6.4 sont fiscaux [défaut D-INA-06]. La liste des clés est **fermée** et versionnée avec le logiciel (une clé inconnue est refusée).
- Le **jeu de référentiel** distribué au poste comprend les paramètres de sa portée ; il est identifié par son hash et appliqué par `REFERENTIEL_APPLIQUE`.

### 2.17 Impressions

| Entité | Catégorie | Rôle / attributs | Fiscal |
|---|---|---|---|
| **Gabarit** (`gabarit_version`) | B | modèle **déclaratif** (aucun script exécutable, leçon [PAS] 6.2-11) : `document` (`TICKET`, `NOTE`, `PROVISOIRE`, `FACTURE`, `Z`, `X`, `BON_AVOIR`, `BON_PREPARATION`), `support` (ESC/POS 58/80 mm, PDF/A, HTML courriel), blocs (en-tête, lignes, TVA, règlements, pied, QR), textes libres ; les **mentions obligatoires** sont des blocs non supprimables générés par le code | référencé (gabarit et version cités dans `IMPRESSION` [**D-MET-14**]) |
| **Impression** | A (`IMPRESSION`, MS § 3.4.5) | original, duplicata (rang, motif, responsable dès le 2ᵉ), envoi électronique, échecs | oui |
| **File d'impression** | C (`technique.db.file_impression`) | travaux en attente, rendus depuis le canon scellé après commit | non |
| **Journal des impressions** | vue sur `fiscal.impression` + JET `DUPLICATA` / `ECHEC_IMPRESSION` | consultation back-office | — |

Le rendu d'un document fiscal se fait **uniquement** depuis son canon : un changement de gabarit après coup ne modifie pas le **contenu** d'un duplicata (seulement sa mise en page) ; le duplicata porte « DUPLICATA n° k » (IN § 8).

### 2.18 Intégrations

| Intégration | Entités | Source des données | Trace |
|---|---|---|---|
| **Export comptable / FEC** | `compte_comptable_version` (B) : correspondance (taux → compte de vente et de TVA collectée, moyen → compte de trésorerie, catégorie → compte analytique, écarts de caisse, mouvements d'espèces) ; `metier.ecriture_export` (C, écritures générées) | **clôtures J** (`fiscal.cloture` + ventilations), jamais les tables métier (moteur unique, leçon [TIB] 6.2) | enregistrement `EXPORT` (finalité `COMPTABLE`, SHA-512 du fichier, version du plan de correspondance) + miroir JET ; écritures figées : un export ultérieur ne réécrit pas un export passé (leçon [TIB] « FEC recalculé avec le plan du moment ») [**D-MET-22**] |
| **E-reporting B2C** | `EREPORTING_LOT` (MS § 3.4.9, `SRV-A`) | agrégats journaliers par taux depuis les clôtures J d'établissement | point d'extension `caisse-ereporting` ; calendrier [à vérifier, V-19] |
| **Facturation électronique** | `EINV_TRANSMISSION` | factures scellées | statuts de transmission par ajout |
| **API** | `caisse-api-types` (DTO serde) ; REST/JSON + OpenAPI + WebSocket **[défaut D-IHM-05]** | lecture : projections ; écriture métier : services ; écriture fiscale : **uniquement** par les services `OperationsFiscales` (IN § 10.4) | jetons d'API = utilisateurs de nature `SERVICE` avec rôles ; aucune API de modification d'un document scellé |
| **Imports** | catalogue, clients (CSV) | création de **versions** du référentiel par lot (un JET `PARAM_MODIFIE` par version ou un JET de lot [à vérifier : granularité acceptable]) | |

---
## 3. Diagrammes entité-association

Conventions : les entités du schéma `fiscal` (catégorie A) sont en suffixe `_F`, celles du référentiel (B) en suffixe `_V` (table de versions), celles de la catégorie C sans suffixe. Seuls les attributs structurants sont montrés.

### 3.1 Vue d'ensemble

```mermaid
erDiagram
    ASSUJETTI_V ||--|{ ETABLISSEMENT_V : "possede"
    ETABLISSEMENT_V ||--|{ POSTE_V : "heberge"
    ETABLISSEMENT_V ||--o{ SITE_WEB_V : "rattache"
    POSTE_V ||--|{ SOURCE_F : "numerote via"
    SITE_WEB_V ||--|{ SOURCE_F : "numerote via"
    SOURCE_F ||--o{ ENREGISTREMENT_F : "chaine"
    ENREGISTREMENT_F ||--o| TICKET_F : "projete en"
    ENREGISTREMENT_F ||--o| JET_F : "projete en"
    ENREGISTREMENT_F ||--o| CLOTURE_F : "projete en"
    ENREGISTREMENT_F ||--o| SESSION_CAISSE_F : "projete en"
    TICKET_F ||--|{ TICKET_LIGNE_F : "contient"
    TICKET_F ||--|{ REGLEMENT_F : "regle par"
    TICKET_LIGNE_F }o--|| ARTICLE_V : "cite version"
    REGLEMENT_F }o--|| MOYEN_PAIEMENT_V : "cite code"
    ARTICLE_V }o--|| CLASSE_FISCALE_V : "classe"
    CLASSE_FISCALE_V ||--o{ REGLE_TVA_V : "resolue par"
    REGLE_TVA_V }o--|| TAUX_TVA_V : "donne"
    PANIER ||--o| TICKET_F : "valide en"
    CLIENT ||--o{ TICKET_F : "pseudonyme client_ref"
    CLIENT ||--o{ MOUVEMENT_CARTE : "porteur"
    MOUVEMENT_CARTE }o--|| ENREGISTREMENT_F : "adosse a"
    MOUVEMENT_STOCK }o--o| TICKET_LIGNE_F : "derive de"
    COMMANDE_WEB ||--o| TICKET_F : "payee par"
    FACTURE_F }o--|{ TICKET_F : "reference"
    UTILISATEUR_V ||--o{ TICKET_F : "operateur"
```

### 3.2 Organisation, utilisateurs, droits

```mermaid
erDiagram
    ASSUJETTI_V {
        uuid assujetti_id PK
        text siren UK
        text tva_intracom
        text regime_tva
    }
    ETABLISSEMENT_V {
        uuid etablissement_id PK
        text code UK
        text siret
        text territoire_tva
        text fuseau
    }
    POSTE_V {
        uuid poste_id PK
        uuid etablissement_id FK
        text code
        text source_active FK
        text source_formation
        text profil
    }
    SITE_WEB_V {
        uuid site_id PK
        uuid etablissement_id FK
        text code UK
    }
    SOURCE_F {
        text source_id PK
        text nature
        text source_precedente FK
    }
    TERMINAL_PAIEMENT_V {
        uuid terminal_id PK
        text mode
    }
    PERIPHERIQUE_V {
        uuid peripherique_id PK
        uuid poste_id FK
        text nature
        jsonb connexion
    }
    UTILISATEUR_V {
        uuid utilisateur_id PK
        text nom_affiche
        text nature
    }
    ROLE_V {
        uuid role_id PK
        jsonb droits
        jsonb plafonds
        bool fiscal
    }
    ATTRIBUTION_ROLE_V {
        uuid attribution_id PK
        uuid utilisateur_id FK
        uuid role_id FK
        jsonb portee
    }
    CREDENTIAL {
        uuid credential_id PK
        uuid utilisateur_id FK
        text nature
        bytea verificateur
    }
    ASSUJETTI_V ||--|{ ETABLISSEMENT_V : ""
    ETABLISSEMENT_V ||--|{ POSTE_V : ""
    ETABLISSEMENT_V ||--o{ SITE_WEB_V : ""
    ETABLISSEMENT_V ||--o{ TERMINAL_PAIEMENT_V : ""
    POSTE_V ||--o{ PERIPHERIQUE_V : ""
    POSTE_V }o--o{ TERMINAL_PAIEMENT_V : "utilise"
    POSTE_V ||--|{ SOURCE_F : "active, successeurs, formation"
    SITE_WEB_V ||--|{ SOURCE_F : "WEB-site-n"
    SOURCE_F |o--o| SOURCE_F : "precedente"
    UTILISATEUR_V ||--o{ ATTRIBUTION_ROLE_V : ""
    ROLE_V ||--o{ ATTRIBUTION_ROLE_V : ""
    UTILISATEUR_V ||--o{ CREDENTIAL : ""
```

### 3.3 Catalogue, fiscalité, tarification

```mermaid
erDiagram
    CATEGORIE_V {
        uuid categorie_id PK
        text code UK
        uuid parent_id FK
        uuid classe_fiscale_defaut_id FK
    }
    PRODUIT_V {
        uuid produit_id PK
        uuid categorie_id FK
        jsonb axes
    }
    ARTICLE_V {
        uuid article_id PK
        int version PK
        text libelle
        bigint prix_ttc
        text nature
        text unite
        uuid classe_fiscale_id FK
    }
    ATTRIBUT_V {
        uuid attribut_id PK
        jsonb valeurs
    }
    CODE_BARRE_V {
        uuid code_barre_id PK
        text type_code
        text valeur
        uuid article_id FK
    }
    COMPOSITION_V {
        uuid article_id PK
        jsonb groupes
        text methode_ventilation
    }
    GROUPE_OPTIONS_V {
        uuid groupe_options_id PK
        int min
        int max
        jsonb options
    }
    CLASSE_FISCALE_V {
        uuid classe_id PK
        text code UK
    }
    REGLE_TVA_V {
        uuid regle_id PK
        jsonb entrees
        text portee
    }
    TAUX_TVA_V {
        uuid taux_id PK
        text code
        text territoire
        int taux_bp
        date date_effet
    }
    LISTE_PRIX_V {
        uuid liste_id PK
        text base_prix
        jsonb portee
        jsonb prix
    }
    REGLE_PRIX_V {
        uuid regle_id PK
        text type
        jsonb conditions
    }
    CATEGORIE_V |o--o{ CATEGORIE_V : "parent"
    CATEGORIE_V ||--o{ PRODUIT_V : ""
    PRODUIT_V ||--|{ ARTICLE_V : "declinaisons"
    PRODUIT_V }o--o{ ATTRIBUT_V : "axes"
    ARTICLE_V ||--o{ CODE_BARRE_V : ""
    ARTICLE_V ||--o| COMPOSITION_V : "si COMPOSITION"
    COMPOSITION_V }o--|{ ARTICLE_V : "choix"
    GROUPE_OPTIONS_V }o--o{ ARTICLE_V : "rattache a"
    GROUPE_OPTIONS_V |o--o{ GROUPE_OPTIONS_V : "sous-groupes"
    ARTICLE_V }o--|| CLASSE_FISCALE_V : ""
    REGLE_TVA_V }o--|{ CLASSE_FISCALE_V : "classe x regime"
    REGLE_TVA_V }o--|{ TAUX_TVA_V : "code taux"
    LISTE_PRIX_V }o--o{ ARTICLE_V : "prix"
    REGLE_PRIX_V }o--o{ ARTICLE_V : "cible"
```

### 3.4 Vente, paiement, corrections

```mermaid
erDiagram
    PANIER {
        uuid panier_id PK
        text source_id
        text mode
        text regime_conso
        int rev
    }
    LIGNE_PANIER {
        int num_panier PK
        int parent FK
        text role
        bigint prix
        int taux_bp
        text etat_envoi
    }
    TICKET_F {
        text source_id PK
        bigint seq PK
        text numero
        text nature
        text type_correction
        bigint ref_seq FK
        bigint lien_seq FK
        bigint total_ttc
    }
    TICKET_LIGNE_F {
        int num PK
        uuid article_id
        int article_version
        bigint quantite_milli
        bigint pu_ttc
        bigint remise_ttc
        int taux_tva_bp
        int ref_num
        text regime
    }
    TICKET_TVA_F {
        int taux_tva_bp PK
        bigint base_ht
        bigint tva
    }
    TICKET_REMISE_F {
        int num PK
        bigint montant_ttc
        jsonb ventilation
    }
    REGLEMENT_F {
        int num PK
        text moyen
        bigint montant
        bigint rendu
        text ref_externe
    }
    PAIEMENT_TENTATIVE_F {
        bigint seq PK
        text phase
        bigint montant
    }
    JUSTIFICATIF_PROVISOIRE_F {
        bigint seq PK
        bigint precedent_seq FK
    }
    JET_F {
        bigint seq PK
        text code
        jsonb refs
    }
    PANIER ||--|{ LIGNE_PANIER : ""
    LIGNE_PANIER |o--o{ LIGNE_PANIER : "parent"
    PANIER ||--o{ JUSTIFICATIF_PROVISOIRE_F : "addition"
    PANIER ||--o{ PAIEMENT_TENTATIVE_F : ""
    PANIER ||--o| TICKET_F : "valider"
    TICKET_F ||--|{ TICKET_LIGNE_F : ""
    TICKET_F ||--|{ TICKET_TVA_F : ""
    TICKET_F ||--o{ TICKET_REMISE_F : ""
    TICKET_F ||--|{ REGLEMENT_F : ""
    REGLEMENT_F |o--o| PAIEMENT_TENTATIVE_F : "tentative acceptee"
    TICKET_F |o--o{ TICKET_F : "ref (correction)"
    TICKET_F |o--o| TICKET_F : "lien (echange)"
    TICKET_F }o--o{ JUSTIFICATIF_PROVISOIRE_F : "cite"
    TICKET_F ||--o{ JET_F : "miroirs et traces"
```

### 3.5 Sessions de caisse et clôtures

```mermaid
erDiagram
    SESSION_CAISSE_F {
        text source_id PK
        bigint seq PK
        text type_enr
        bigint ouverture_seq FK
        text nature
        bigint montant
        jsonb detail
    }
    TICKET_F {
        bigint seq PK
        text session_source_id FK
        bigint session_seq FK
    }
    CLOTURE_F {
        bigint seq PK
        text periode
        text perimetre
        bigint seq_debut
        bigint seq_fin
        bigint perpetuel_ttc
    }
    CLOTURE_VENTILATION_F {
        text axe PK
        text cle PK
        bigint ttc
    }
    SESSION_CAISSE_F ||--o{ SESSION_CAISSE_F : "ouverture vers mouvements, comptages, fermeture"
    SESSION_CAISSE_F ||--o{ TICKET_F : "encaisse dans"
    CLOTURE_F ||--|{ CLOTURE_VENTILATION_F : ""
    CLOTURE_F }o--o{ SESSION_CAISSE_F : "couvre par intervalle seq"
    CLOTURE_F }o--o{ CLOTURE_F : "inclusion M, A, etab"
```

### 3.6 Clients, fidélité, cartes, comptes, avoirs

```mermaid
erDiagram
    CLIENT {
        uuid client_id PK
        text type
        text etat
        date derniere_activite
    }
    CLIENT_CONSENTEMENT {
        uuid id PK
        uuid client_id FK
        text finalite
        bool accorde
    }
    COMPTE_FIDELITE {
        uuid compte_id PK
        uuid client_id FK
        uuid programme_id FK
    }
    MOUVEMENT_FIDELITE {
        uuid compte_id PK
        bigint rang PK
        text nature
        bigint points
        bigint solde_apres
        text enr_source_id
        bigint enr_seq
    }
    CARTE_CADEAU {
        uuid carte_id PK
        text numero UK
        text nature
        text etat
    }
    MOUVEMENT_CARTE {
        uuid carte_id PK
        bigint rang PK
        text nature
        bigint montant
        bigint solde_apres
        text enr_source_id
        bigint enr_seq
    }
    BON {
        uuid bon_id PK
        text numero_ticket_retour UK
    }
    MOUVEMENT_BON {
        uuid bon_id PK
        bigint rang PK
        bigint montant
        bigint solde_apres
    }
    COMPTE_CLIENT {
        uuid compte_id PK
        uuid client_id FK
        text type
        bigint plafond
    }
    MOUVEMENT_COMPTE {
        uuid compte_id PK
        bigint rang PK
        text nature
        bigint montant
    }
    PROGRAMME_FIDELITE_V {
        uuid programme_id PK
        jsonb regles
    }
    ENREGISTREMENT_F {
        text source_id PK
        bigint seq PK
    }
    CLIENT ||--o{ CLIENT_CONSENTEMENT : ""
    CLIENT ||--o{ COMPTE_FIDELITE : ""
    PROGRAMME_FIDELITE_V ||--o{ COMPTE_FIDELITE : ""
    COMPTE_FIDELITE ||--o{ MOUVEMENT_FIDELITE : ""
    CLIENT |o--o{ CARTE_CADEAU : "porteur eventuel"
    CARTE_CADEAU ||--|{ MOUVEMENT_CARTE : ""
    BON ||--|{ MOUVEMENT_BON : ""
    CLIENT ||--o{ COMPTE_CLIENT : ""
    COMPTE_CLIENT ||--o{ MOUVEMENT_COMPTE : ""
    MOUVEMENT_FIDELITE }o--|| ENREGISTREMENT_F : "adosse"
    MOUVEMENT_CARTE }o--|| ENREGISTREMENT_F : "adosse"
    MOUVEMENT_BON }o--|| ENREGISTREMENT_F : "adosse"
    MOUVEMENT_COMPTE }o--|| ENREGISTREMENT_F : "adosse"
```

### 3.7 Restauration

```mermaid
erDiagram
    SALLE_V {
        uuid salle_id PK
        uuid etablissement_id FK
        uuid zone_tarifaire_id
    }
    TABLE_V {
        uuid table_id PK
        uuid salle_id FK
        text numero
        int places
        jsonb position
    }
    COMMANDE_OUVERTE {
        uuid commande_id PK
        uuid table_id FK
        int couverts
        text poste_proprietaire
        text etat_service
    }
    COMMANDE_LIGNE {
        int num_panier PK
        text etat_envoi
        int course
    }
    POSTE_PREPARATION_V {
        uuid poste_preparation_id PK
        uuid imprimante_id FK
        jsonb categories
    }
    ENVOI_PREPARATION {
        uuid envoi_id PK
        uuid commande_id FK
        int rang
        text nature
    }
    JUSTIFICATIF_PROVISOIRE_F {
        bigint seq PK
    }
    TICKET_F {
        bigint seq PK
    }
    SALLE_V ||--|{ TABLE_V : ""
    TABLE_V ||--o{ COMMANDE_OUVERTE : "occupee par"
    COMMANDE_OUVERTE ||--|{ COMMANDE_LIGNE : ""
    COMMANDE_OUVERTE ||--o{ ENVOI_PREPARATION : ""
    POSTE_PREPARATION_V ||--o{ ENVOI_PREPARATION : "recoit"
    COMMANDE_OUVERTE ||--o{ JUSTIFICATIF_PROVISOIRE_F : "addition"
    COMMANDE_OUVERTE ||--o{ TICKET_F : "1 ou N si partage"
```

### 3.8 Stocks, achats, documents commerciaux, web

```mermaid
erDiagram
    ENTREPOT {
        uuid entrepot_id PK
        uuid etablissement_id FK
    }
    MOUVEMENT_STOCK {
        uuid article_id PK
        uuid entrepot_id PK
        bigint rang PK
        text nature
        bigint quantite_milli
        bigint quantite_apres
        text ref_fiscale
    }
    INVENTAIRE {
        uuid inventaire_id PK
        text etat
    }
    FOURNISSEUR {
        uuid fournisseur_id PK
        text siren
    }
    COMMANDE_FOURNISSEUR {
        uuid id PK
        text etat
    }
    RECEPTION {
        uuid id PK
        text bl_numero
    }
    DEVIS {
        uuid devis_id PK
        text etat
    }
    COMMANDE_CLIENT {
        uuid id PK
        text etat
    }
    COMMANDE_WEB {
        uuid commande_id PK
        uuid site_id FK
        uuid creneau_id FK
        text etat
        text ticket_ref
    }
    FACTURE_F {
        bigint seq PK
        text numero
        text client_siren
    }
    TICKET_F {
        bigint seq PK
    }
    ENTREPOT ||--o{ MOUVEMENT_STOCK : ""
    MOUVEMENT_STOCK }o--o| TICKET_F : "VENTE ou RETOUR"
    INVENTAIRE ||--o{ MOUVEMENT_STOCK : "ecarts"
    FOURNISSEUR ||--o{ COMMANDE_FOURNISSEUR : ""
    COMMANDE_FOURNISSEUR ||--o{ RECEPTION : ""
    RECEPTION ||--o{ MOUVEMENT_STOCK : "entrees"
    DEVIS |o--o| COMMANDE_CLIENT : "transforme"
    COMMANDE_CLIENT |o--o{ TICKET_F : "encaissee"
    COMMANDE_WEB |o--o| TICKET_F : "WEB-site"
    FACTURE_F }o--|{ TICKET_F : "facture_ticket"
```

---
## 4. Calculs normatifs

Tous les calculs sont des **fonctions pures** de `tilo-domain` (aucune horloge, aucune I/O, identifiants et heure injectés), utilisées à l'identique par le poste, le serveur (revalidation à l'ingestion, leçon [AUT] 7.1-1 et [PAS] 6.2-2) et `tilo-verify` (recalcul indépendant). Elles sont versionnées par **`moteur_v`** (CL § 8.2) : une évolution d'un calcul = nouvelle version du moteur, l'ancienne reste disponible pour vérifier les documents émis sous elle. Le pseudo-code ci-dessous est une esquisse originale ; les signatures exactes seront fixées à l'implémentation.

### 4.1 Représentation et arrondi unique

```rust
/// Centimes signés. Pas d'arithmétique implicite : opérations vérifiées (dépassement = erreur).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Centimes(i64);
/// Quantité en millièmes d'unité (1,5 kg = 1500). Signée (négative sur une correction).
pub struct Quantite(i64);
/// Taux de TVA en points de base (20 % = 2000), 0..=10000.
pub struct TauxTva(u16);
/// Prix unitaire en centimes par unité de vente (≥ 0), avec sa base de saisie.
pub struct PrixUnitaire(i64);
pub enum BasePrix { Ttc, Ht }

/// RÈGLE UNIQUE D'ARRONDI (MS § 3.2 « demi supérieur ») : au centime, demi-unité
/// en s'éloignant de zéro, donc symétrique : arrondir(-x) == -arrondir(x).
/// Interprétation à confirmer : D-MET-21.
pub fn arrondir(x_centimes: Decimal) -> Result<Centimes, CalculError> {
    let r = x_centimes.round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
    Centimes::try_from_decimal(r)            // échoue hors de [-(2^53-1), 2^53-1]
}
```

Règles : aucun `f32` / `f64` (lint `clippy::float_arithmetic` interdit dans `tilo-domain`) ; `Decimal` n'existe que **dans** une fonction de calcul, jamais dans une structure persistée ; les entrées de l'IHM (montant tendu, prix saisi) sont analysées depuis une **chaîne** décimale, jamais depuis un flottant (leçon [TIB] 5.4) ; borne canonique 2^53 − 1 (cohérente avec les newtypes de numérotation, MS § 12.2).

### 4.2 Montant brut d'une ligne

```rust
/// brut = arrondir(pu × q / 1000) ; un seul arrondi par ligne (leçon [PAS] 5.1 : pas d'arrondi à chaque opération).
pub fn brut(pu: PrixUnitaire, q: Quantite) -> Result<Centimes, CalculError> {
    arrondir(Decimal::from(pu.0) * Decimal::from(q.0) / Decimal::from(1000))
}

/// Remise de ligne en pourcentage : arrondie une fois, bornée au brut, même signe que la ligne.
pub fn remise_ligne(brut: Centimes, r: &RemiseLigne) -> Result<Centimes, CalculError> {
    let m = match r {
        RemiseLigne::Pourcent(bp) => arrondir(Decimal::from(brut.0) * Decimal::from(*bp) / Decimal::from(10_000))?,
        RemiseLigne::Montant(m)   => m.avec_signe_de(brut),
        RemiseLigne::Offert       => brut,
    };
    if m.abs() > brut.abs() { return Err(CalculError::RemiseSuperieureAuBrut) }
    Ok(m)
}
```

### 4.3 TVA d'une ligne (selon la base de saisie)

```rust
pub struct MontantsLigne { pub ht: Centimes, pub tva: Centimes, pub ttc: Centimes }

/// Base TTC (B2C, défaut) : le TTC net fait foi ; HT extrait ; TVA par différence
/// (garantit ht + tva == ttc, le prix affiché est respecté).
pub fn ligne_ttc(net_ttc: Centimes, t: TauxTva) -> Result<MontantsLigne, CalculError> {
    let ht = arrondir(Decimal::from(net_ttc.0) * Decimal::from(10_000)
                      / Decimal::from(10_000 + t.0 as i64))?;
    Ok(MontantsLigne { ht, tva: net_ttc.checked_sub(ht)?, ttc: net_ttc })
}

/// Base HT (listes professionnelles) : le HT net fait foi ; TVA = arrondir(HT × taux).
pub fn ligne_ht(net_ht: Centimes, t: TauxTva) -> Result<MontantsLigne, CalculError> {
    let tva = arrondir(Decimal::from(net_ht.0) * Decimal::from(t.0) / Decimal::from(10_000))?;
    Ok(MontantsLigne { ht: net_ht, tva, ttc: net_ht.checked_add(tva)? })
}
```

- La TVA est calculée **par ligne**, sur le montant **net** de la ligne (après remise de ligne **et** part de remise de ticket, § 4.4). La ventilation par taux est la **somme** des lignes (MS § 3.2 « à la ligne puis ventilation » ; CL § 3.3 : le Z additionne les `tva[]` stockés, aucun écart possible).
- `pu_ht` (base TTC) et `pu_ttc` (base HT) sont **informatifs** (arrondis du PU) et ne servent à aucun total ; la base utilisée doit figurer dans le canon pour que `tilo-verify` sache quelle formule appliquer (**D-MET-05**, champ `base_calcul`).
- Un même ticket ne mélange pas les deux bases (contrôle à la validation) [proposition].
- Franchise en base : taux 0, `ht = ttc`, `tva = 0`, mention imprimée.

### 4.4 Remise de ticket : répartition au plus fort reste

```rust
/// Répartit un montant entier R entre des poids entiers p_i ≥ 0 (Σ p > 0) :
/// part_i = floor(R × p_i / P), puis le reliquat est distribué centime par centime aux plus
/// grands restes (R × p_i mod P), égalité départagée par p_i décroissant puis indice croissant.
/// Déterministe ; Σ parts == R exactement ; aucune part n'excède p_i si R ≤ P.
pub fn plus_fort_reste(r: i64, poids: &[i64]) -> Result<Vec<i64>, CalculError> {
    let p: i128 = poids.iter().map(|&x| x as i128).sum();
    if p <= 0 || r < 0 { return Err(CalculError::RepartitionImpossible) }
    let mut parts: Vec<(usize, i64, i128)> = poids.iter().enumerate().map(|(i, &w)| {
        let num = r as i128 * w as i128;
        (i, (num / p) as i64, num % p)                    // (indice, part entière, reste)
    }).collect();
    let mut reliquat = r - parts.iter().map(|x| x.1).sum::<i64>();
    let mut ordre: Vec<usize> = (0..parts.len()).collect();
    ordre.sort_by(|&a, &b| parts[b].2.cmp(&parts[a].2)
        .then(poids[b].cmp(&poids[a])).then(a.cmp(&b)));
    for &i in ordre.iter().cycle().take(parts.len()) {    // reliquat < nombre de poids
        if reliquat == 0 { break }
        parts[i].1 += 1; reliquat -= 1;
    }
    Ok(parts.into_iter().map(|x| x.1).collect())
}

/// Remise de ticket : R = montant saisi, ou arrondir(Σ net × bp / 10000) pour un pourcentage.
/// Poids = net TTC de chaque ligne éligible (après remise de ligne). Puis TVA par ligne sur le net final.
pub fn appliquer_remise_ticket(lignes: &mut [LigneCalcul], remise: &RemiseTicket) -> Result<VentilationRemise, CalculError> {
    let eligibles = lignes.iter().filter(|l| l.eligible_remise_ticket()).collect::<Vec<_>>();
    let base: i64 = eligibles.iter().map(|l| l.net_ttc.0).sum();
    let r = remise.montant_sur(base)?;                    // erreur si r > base (ligne négative interdite)
    let parts = plus_fort_reste(r, &eligibles.iter().map(|l| l.net_ttc.0).collect::<Vec<_>>())?;
    // pour chaque ligne : part_remise_ticket = parts[k] ; montants finaux = ligne_ttc(net − part)
    // ventilation par taux de la remise = Σ (montants avant part − montants après part) par taux
    todo!("esquisse")
}
```

Conséquences :
- `remises_globales[].ventilation` (MS § 3.4.1) = pour chaque taux, la différence entre les montants de ligne **avant** et **après** la part de remise, en HT, TVA et TTC : la somme est exacte par construction.
- Les `lignes[].total_*` du canon restent les montants **avant** remise de ticket (MS : `ttc = Σ lignes − remises`) ; la part de chaque ligne est soit recopiée (`lignes[].part_remise_ticket`), soit recalculée de façon déterministe par `plus_fort_reste` et la version du moteur (**D-MET-09**, défaut proposé : recopiée, car un retour partiel doit rembourser la remise **au prorata exact** de l'original, IN § 4.2).
- Retour partiel : remise remboursée = `plus_fort_reste(part_remise_ticket_origine, [q_retour, q_restante])` sur la ligne, ce qui garantit que la somme des retours d'une ligne ne rembourse jamais plus que sa part. Le brut et chaque réduction étant répartis séparément, leurs arrondis peuvent se cumuler (2 × 5,05 €, −10 % puis −100 % : brut 505, réductions 51 + 455 = 506) : dans ce seul cas, la réduction fautive est ajustée pour que le net après chaque étape reste entre 0 et le net restant de l'original à cette étape ; une répartition déjà correcte n'est jamais modifiée (`tilo-domain`, `vente/correction.rs`, `plafonner`).
- La même fonction sert au **partage d'addition à parts égales** (poids égaux, § 2.12.5), à la **ventilation des menus** (§ 4.5) et à la répartition d'une remise de ligne parent sur ses enfants.

### 4.5 Menus et compositions

```rust
/// Ventile le prix TTC unitaire d'un menu (P) entre les composants choisis, au prorata de leurs
/// poids de ventilation (prix à la carte par défaut, D-MET-06), au plus fort reste. Chaque composant
/// garde sa classe fiscale, donc son taux. Les suppléments s'ajoutent au composant qui les porte.
pub fn ventiler_menu(p_menu: PrixUnitaire, choix: &[ChoixMenu], q_menus: QuantiteEntiere)
    -> Result<Vec<LigneComposant>, CalculError>
{
    let parts = plus_fort_reste(p_menu.0, &choix.iter().map(|c| c.poids_ventilation.0).collect::<Vec<_>>())?;
    choix.iter().zip(parts).map(|(c, part)| {
        let pu = part.checked_add(c.supplement_ttc.0)?;   // part unitaire (par menu)
        Ok(LigneComposant { article: c.article, pu_ttc: PrixUnitaire(pu), quantite: q_menus.en_milliemes(),
                            taux: c.taux_resolu, role: RoleLigne::Composant })
    }).collect()
}
```

Règles : la quantité d'un menu est **entière** ; la ligne `COMPOSITION` porte le libellé et le prix affiché, montants nuls (§ 2.6.3) ; chaque composant est une ligne ordinaire (brut = `pu × q`, TVA par § 4.3) ; invariant : `Σ brut des composants = q × (P + Σ suppléments)` ; un composant de poids nul est interdit (sinon sa TVA disparaîtrait) ; un menu mêlant 10 % et 20 % produit deux taux dans `tva[]` (leçon [PAS] 5.2, [ODO] 5.2). La base de ventilation (prix à la carte ou poids fixés) est une question fiscale à faire valider [à vérifier : V-06, **D-MET-06**].

### 4.6 Rendu de monnaie

```rust
/// Le rendu se fait toujours en espèces, uniquement sur les règlements dont le moyen a
/// rendu_autorise, et ne dépasse jamais ce que ces règlements ont apporté.
pub fn calculer_rendu(total: Centimes, saisis: &[ReglementSaisi], moyens: &Moyens)
    -> Result<Vec<Reglement>, RenduError>
{
    if total.est_negatif() {                               // correction : remboursement exact, pas de rendu
        return if somme(saisis) == total { Ok(sans_rendu(saisis)) } else { Err(RenduError::RemboursementInexact) };
    }
    let paye = somme(saisis);
    if paye < total { return Err(RenduError::ResteAPayer(total - paye)) }
    let surplus = paye - total;
    let rendable: Centimes = saisis.iter().filter(|r| moyens.rendu_autorise(r.moyen)).map(|r| r.montant).sum();
    if surplus > rendable { return Err(RenduError::SurplusNonRendable(surplus - rendable)) } // D-MET-10
    // affecte le rendu aux règlements « rendu_autorise » en partant du dernier saisi
    let mut reste = surplus;
    let mut out = sans_rendu(saisis);
    for r in out.iter_mut().rev().filter(|r| moyens.rendu_autorise(r.moyen)) {
        let x = reste.min(r.montant); r.rendu = x; reste -= x;
    }
    debug_assert!(reste.est_nul());
    Ok(out)                                                // invariant : Σ (montant − rendu) == total
}
```

Pas d'arrondi de caisse **[défaut D-CLO-06]** : le montant dû en espèces est le total exact au centime.

### 4.7 Prix au poids et à la mesure

```rust
/// Pesée : la balance fournit un poids net en grammes (tare déduite par la balance ou par l'article).
/// Unité de vente KG : quantite_milli = grammes. brut = arrondir(pu_kg × q / 1000) (§ 4.2).
pub fn ligne_pesee(pu_kg: PrixUnitaire, pesee: PeseeStable) -> Result<(Quantite, Centimes), CalculError> {
    let q = Quantite(pesee.grammes_nets()?);              // refus si pesée instable ou ≤ 0
    Ok((q, brut(pu_kg, q)?))
}
```

- **Code-barres à poids intégré** : même calcul avec le poids décodé.
- **Code-barres à prix intégré** : le prix imprimé sur l'étiquette fait foi ; défaut proposé (**D-MET-08**) : ligne de quantité 1 000 (une unité « préemballé »), `pu_ttc` = prix décodé, libellé suffixé du poids s'il est connu ; alternative : quantité recalculée depuis le prix au kilo, avec un écart d'arrondi possible entre `pu × q` et le prix étiqueté [à vérifier : mentions exigées pour les produits préemballés à poids variable].
- Unités `LITRE`, `METRE`, `HEURE` : même formule, la quantité est saisie (ou chronométrée pour `DUREE`, idée [PAS] « vente au temps »).

### 4.8 Totaux du ticket

```rust
pub fn totaliser(lignes: &[LigneCalculee], remises: &[RemiseVentilee]) -> Result<Totaux, CalculError> {
    // ttc = Σ lignes.total_ttc − Σ remises.montant_ttc  (lignes COMPOSITION : 0)
    // tva[t] = Σ lignes(t) − Σ ventilations(t), en HT, TVA, TTC ; une entrée par taux rencontré
    // totaux.ht = Σ tva[].base_ht ; totaux.tva = Σ tva[].tva ; totaux.ttc = totaux.ht + totaux.tva
    todo!("esquisse")
}
```

Aucun arrondi à ce niveau : uniquement des sommes d'entiers.

### 4.9 Récapitulatif des arrondis

| Où | Formule | Nombre d'arrondis |
|---|---|---|
| Brut de ligne | `arrondir(pu × q / 1000)` | 1 |
| Remise de ligne en % | `arrondir(brut × bp / 10000)` | 1 |
| Remise de ticket en % | `arrondir(base × bp / 10000)`, puis répartition entière | 1 + 0 |
| HT d'une ligne (base TTC) / TVA d'une ligne (base HT) | § 4.3 | 1 (avant part de remise) + 1 (après) |
| Menus, parts égales, remise parent → enfants | `plus_fort_reste` | 0 (entiers) |
| Totaux, ventilation par taux, Z | sommes | 0 |
| Rendu | soustraction | 0 |
| Arrondi de caisse | aucun [défaut D-CLO-06] | 0 |

### 4.10 Invariants (vérifiés avant scellement, à l'ingestion et par `tilo-verify`)

| ID | Invariant |
|---|---|
| I-VEN-01 | Pour chaque ligne : `total_ttc = total_ht + total_tva` ; base TTC : `total_ht = arrondir(total_ttc × 10000 / (10000 + t))` ; base HT : `total_tva = arrondir(total_ht × t / 10000)` |
| I-VEN-02 | Lignes `ARTICLE`, `COMPOSANT`, `OPTION` : `total (base) + remise = arrondir(pu × q / 1000)` ; lignes `COMPOSITION` : montants nuls |
| I-VEN-03 | `0 ≤ remise_ttc ≤ brut` pour une `VENTE` ; signes opposés pour une correction (quantité < 0, PU > 0) |
| I-VEN-04 | `totaux.ttc = Σ lignes.total_ttc − Σ remises_globales.montant_ttc` ; `totaux = Σ tva[]` |
| I-VEN-05 | Pour chaque taux : `tva[t] = Σ lignes(t) − Σ ventilations(t)` (HT, TVA, TTC) ; une seule entrée par taux |
| I-VEN-06 | `Σ (montant − rendu) = totaux.ttc` (MS § 3.4.1) |
| I-VEN-07 | `rendu > 0` seulement sur un moyen `rendu_autorise` ; `Σ rendu ≤ Σ montant` de ces moyens ; `rendu = 0` sur une correction |
| I-VEN-08 | `regime = CA` pour toute ligne **[défaut D-CLO-04]** |
| I-VEN-09 | Parent avant enfant (`parent_num < num`) ; rôle du parent compatible (§ 2.6.3) ; profondeur d'options ≤ 3 |
| I-VEN-10 | Menu : `Σ brut composants = q × (P + Σ suppléments)` (vérifiable si le prix affiché est recopié, D-MET-03) |
| I-VEN-11 | Remise de ticket : `Σ parts = montant` ; aucune ligne ne devient négative |
| I-VEN-12 | Annulation = inverse exact de l'original (lignes, `tva[]`, règlements au signe près) ; retour : PU, taux, remise unitaire recopiés de l'original (IN § 4.3) |
| I-VEN-13 | Symétrie : `arrondir(−x) = −arrondir(x)` ; pour toute vente V, `calcul(retour total de V) = −calcul(V)` (test de propriétés) |
| I-VEN-14 | Mode formation : aucune écriture dans `metier` réel (stock, fidélité, cartes, comptes) — test de chaos |

Tests de propriétés (`proptest`) : I-VEN-01 à 13 sur des paniers générés (taux mêlés, menus, remises, retours partiels successifs) ; vecteurs figés (`insta`) pour chaque `moteur_v`.

---
## 5. Correspondance métier ↔ tables fiscales ↔ canon

### 5.1 Tableau de correspondance

| Entité métier | Enregistrement (`type_enr`) | Projection (MS § 3.6) | Champs du canon (MS § 3.4, IN § 4.8, CL § 8.2) | Recopié / référencé |
|---|---|---|---|---|
| Assujetti | — | — | `etablissement.siren` (tickets, Z) | recopié |
| Établissement | — | — | `etablissement{siren, siret, nom, adresse}` | recopié |
| Poste / site web | — (source : `fiscal.source`) | `fiscal.source` | `poste{source_id, libelle}`, `source_id` de l'en-tête | recopié |
| Utilisateur (opérateur, responsable) | — | `operateur_id`, `responsable_id` | `operateur{id, nom_affiche}`, `responsable{…}` [défaut D-STO-09] | recopié (minimal) |
| Rôle, droit, autorisation | — | — | aucun (seule l'identité du responsable) | non |
| Article (déclinaison) | — | `ticket_ligne.article_id`, `article_version` | `lignes[].article_ref` ; `libelle`, `unite`, `categorie`, `pu_ttc`, `pu_ht` | recopié + référencé (version) |
| Catégorie | — | (axe `CATEGORIE` du Z) | `lignes[].categorie` (code) | recopié |
| Taux / classe / règle de TVA | — | `ticket_ligne.taux_tva_bp`, `ticket_tva` | `lignes[].taux_tva_bp`, `tva[]` ; proposés : `classe_fiscale`, `regime_conso` (D-MET-05) | taux recopié ; classe et règle référencées |
| Liste de prix, règle de prix | — | — | effets dans `pu_ttc` / `remise_ttc` ; proposés : `liste_prix`, `regle_prix` (D-MET-05) | effets recopiés |
| Prix modifié | `TICKET` + JET `PRIX_MODIFIE` | `prix_modifie`, `prix_reference` | `lignes[].prix_reference` | recopié |
| Panier / commande ouverte | aucun ; JET `LIGNE_SUPPRIMEE`, `VENTE_ABANDONNEE` | `fiscal.jet` | `details` du JET (lignes supprimées : libellé, quantité, montant) | non (tracé) |
| Addition remise | `JUSTIFICATIF_PROVISOIRE` | `fiscal.justificatif_provisoire` | lignes, totaux, `precedent` | oui |
| Ticket validé | `TICKET` | `ticket`, `ticket_ligne`, `ticket_tva`, `ticket_remise`, `reglement` | tout le canon MS § 3.4.1 | oui |
| Lignes parent / enfant | `TICKET` | `ticket_ligne` (+ colonnes proposées `role`, `parent_num`) | proposés : `lignes[].role`, `parent_num`, `pu_ttc_affiche` (D-MET-03) | oui |
| Remise de ligne | `TICKET` (+ JET `REMISE_SEUIL`) | `ticket_ligne.remise_ttc` | `lignes[].remise_ttc` | oui |
| Remise de ticket | `TICKET` | `ticket_remise` | `remises_globales[]` ; proposé : `lignes[].part_remise_ticket` (D-MET-09) | oui |
| Moyen de paiement | — | `reglement.moyen` | `reglements[].moyen` (code) | recopié (code) |
| Règlement, rendu | `TICKET` | `reglement` | `reglements[]` ; proposé : `instrument_id` (D-MET-05) | oui |
| Tentative TPE / paiement en ligne | `PAIEMENT_TENTATIVE` | `paiement_tentative` | MS § 3.4.4 | oui |
| Carte cadeau, bon d'avoir, compte client, fidélité | aucun nouveau ; règlements et lignes des tickets | — | `reglements[].ref_externe` / `instrument_id` ; remise fidélité dans `remises_globales[]` | référencé (pseudonyme) ; soldes en `metier` |
| Client | — | `ticket.client_ref` | `client_ref` (= `client_id`, pseudonyme) | référencé |
| Client professionnel facturé | `FACTURE` | `facture`, `facture_ticket` | données B2B, mentions, `tickets[]` | recopié |
| Correction (annulation, retour, échange, avoir, moyen) | `TICKET` + JET `CONTRE_PASSATION` | `ticket` (`ref_*`, `lien_*`, `type_correction`, `motif_*`) | IN § 4.8 | oui |
| Motif | — | `motif_code`, `motif` | `motif_code`, `motif` | recopié |
| Session, fond, mouvement d'espèces, comptage, écart | `SESSION_OUVERTURE`, `MOUVEMENT_ESPECES`, `COMPTAGE`, `SESSION_FERMETURE` (+ miroirs) | `session_caisse` | MS § 3.4.7 | oui |
| Tiroir sans vente | JET `TIROIR_SANS_VENTE` | `jet` | `details.motif` | tracé |
| Clôture | `CLOTURE` (+ miroir) | `cloture`, `cloture_*` | CL § 8.2 | oui |
| Impression, duplicata, envoi | `IMPRESSION` (+ miroirs) | `impression` | MS § 3.4.5 ; proposé : `gabarit` (D-MET-14) | oui |
| Paramètre, version de référentiel | JET `PARAM_MODIFIE` / `PARAM_FISCAL_MODIFIE` / `REFERENTIEL_APPLIQUE` | `jet` + `referentiel.*_version` | `{domaine, table, id, version, hash_contenu…}` | tracé |
| Export comptable, FEC | `EXPORT` (+ miroir) | `export_journal` | finalité, format, période, SHA-512 | oui |
| E-reporting, facture électronique | `EREPORTING_LOT`, `EINV_TRANSMISSION` | idem | MS § 3.4.9 | oui |
| Commande web payée | `TICKET` sur `WEB-<site>` | `ticket` | canon standard | oui ; la commande (C) référence le ticket |
| Stocks, inventaires, fournisseurs, réceptions, devis, bons de commande, salles, tables, envois en préparation | aucun | — | — | non (sauf `COMMANDE_TRANSFEREE` proposé, D-MET-19) |

### 5.2 Ce qui est recopié dans le ticket scellé (autoportance)

Le ticket scellé doit pouvoir être lu, vérifié et réimprimé **sans** le référentiel ni le métier (LNE exig. 3, leçons [PAS] 6.1-1, [DOL] 6.1-1) :

1. **Identité** : assujetti (SIREN), établissement (SIRET, nom, adresse), poste (source, libellé), opérateur (id, nom affiché), responsable éventuel, session.
2. **Temps** : horodatage (ms) et décalage, date métier, indicateur hors ligne.
3. **Lignes** : numéro, rôle et parent (D-MET-03), référence et version d'article, **libellé**, quantité, unité, PU TTC et HT, remise, part de remise de ticket (D-MET-09), taux, totaux HT / TVA / TTC, catégorie, régime (`CA`), prix de référence si modifié, référence de ligne d'origine pour une correction.
4. **Agrégats** : remises globales ventilées, `tva[]`, totaux.
5. **Règlements** : moyen (code), montant, rendu, référence externe, tentative, instrument (D-MET-05).
6. **Corrections** : nature, type, référence et lien (avec hash), motif, origine en période close.
7. **Divers** : forme (ticket ou note), pseudonyme client, mode, version logicielle.

**Jamais recopiés** : coût d'achat, marge, stock, données personnelles du client, secrets, droits du rôle, état de la commande ouverte, adresse électronique en clair (empreinte salée **[défaut D-A11]**).

### 5.3 Compléments au canon `TICKET` proposés (non obligatoires, `canon_v = 1` non figé)

| Champ proposé | Type | Utilité | Décision |
|---|---|---|---|
| `lignes[].role`, `lignes[].parent_num`, `lignes[].pu_ttc_affiche` | énumération, entier, centimes | menus, options, lecture du ticket | D-MET-03 |
| `lignes[].precisions[]` | textes | options gratuites (cuisson…) | D-MET-04 |
| `lignes[].code_article`, `classe_fiscale`, `regime_conso`, `liste_prix`, `regle_prix` ; `base_calcul` (ligne ou ticket) ; `reglements[].instrument_id` ; `table`, `couverts` | textes, UUID | explication du taux et du prix, vérification de la formule, rapprochement des soldes, restauration | D-MET-05 |
| `lignes[].part_remise_ticket` | centimes | retours au prorata exact | D-MET-09 |

Ces ajouts touchent le canon et donc, potentiellement, la liste des champs signés attendue par le certificateur : ils relèvent du lot 1 (DO § 4.1) et doivent être tranchés **avant** le gel de `canon_v = 1` (D-CERT-02).

### 5.4 Ordre des écritures et effets métier

1. **Transaction fiscale** (poste : `BEGIN IMMEDIATE` ; serveur : `verrouiller_tete`, ADR 0002) : `TICKET` (ou correction) + JET liés (`PRIX_MODIFIE`, `REMISE_SEUIL`, `LIGNE_SUPPRIMEE` agrégé, `CONTRE_PASSATION`) → commit durable.
2. **Après commit** : impression (rendu depuis le canon, enregistrement `IMPRESSION`) ; suppression de la commande ouverte (C) ; file d'effets métier.
3. **Effets métier** (C), appliqués de façon **idempotente** à partir du canon et de la clé `(source_id, seq)` : mouvements de stock, de fidélité, de carte, de bon, de compte ; mise à jour de la commande web. Hors ligne, les effets qui exigent le serveur (solde de carte cadeau, stock) sont appliqués à l'ingestion.
4. Un effet métier qui échoue **n'annule jamais** le ticket : il est rejoué ; une incohérence persistante est une alerte métier (`technique.alerte`).

Exception : le **contrôle préalable** d'un solde (carte cadeau, bon, compte) se fait **avant** la transaction fiscale (réservation côté serveur en ligne) ; hors ligne, voir **D-MET-12**.

---

## 6. Organisation en crates

### 6.1 Place de `tilo-domain` dans le workspace (MS § 12.1)

`tilo-domain` : types et règles métier **sans I/O** (pas de base, réseau, horloge, IHM, ni bibliothèque cryptographique). `tilo-fiscal` en dépend (canon, chaînage, typestate scellé, moteur de totaux). Les services métier avec I/O (stock, clients, commandes web) vivent dans des crates **hors périmètre fiscal** proposées : `caisse-metier` (services et dépôts `metier`, sans dépendance vers `caisse-store-*` en écriture fiscale) et `tilo-referentiel` (validation et publication des versions, jeux de référentiel) [proposition ; `tilo-referentiel` touche le JET et pourrait relever du périmètre fiscal — **D-MET-02**].

```text
crates/tilo-domain/src/
├── lib.rs
├── montant.rs        Centimes, Quantite, QuantiteEntiere, TauxTva, PrixUnitaire, BasePrix, Devise
├── arrondi.rs        arrondir(), plus_fort_reste()                       (§ 4.1, § 4.4)
├── tva.rs            CodeTaux, TerritoireTva, RegimeConsommation, ClasseFiscaleRef,
│                     resoudre_taux(), ligne_ttc(), ligne_ht()            (§ 2.4, § 4.3)
├── catalogue.rs      ArticleRef, InstantaneArticle (libellé, prix, taux, unité, catégorie),
│                     NatureArticle, RegimeLigne, Composition, GroupeOptions, CodeBarre (décodage)
├── tarif.rs          ListePrix, RegleArticle, evaluer_regles() — entrée : contexte + heure injectée
├── vente/
│   ├── panier.rs     Panier (typestate d'état de saisie), LignePanier, RoleLigne
│   ├── remise.rs     RemiseLigne, RemiseTicket, appliquer_remise_ticket()
│   ├── menu.rs       ventiler_menu()
│   ├── poids.rs      PeseeStable, ligne_pesee()
│   ├── calcul.rs     LigneCalculee, Totaux, totaliser(), invariants I-VEN-*
│   └── validation.rs Panier::valider() → TicketCalcule
├── paiement.rs       CodeMoyen, FamilleMoyen, ReglementSaisi, Reglement, calculer_rendu()
├── correction.rs     preparer_annulation(), preparer_retour(), CumulCorrections, prorata de remise
├── session.rs        Denomination, ComptageCoupures, MouvementEspeces, attendu_especes()
├── droits.rs         Droit, Plafonds, Portee, verifier() — pur (l'authentification est ailleurs)
├── identifiants.rs   Uuid7 (fourni par l'appelant), CodeEtab, CodePoste, SourceId, Siren, Siret
├── mode.rs           Mode (Reel / Formation) au niveau des types
└── erreur.rs         CalculError, PanierError, RenduError, CorrectionError (thiserror)
```

### 6.2 Types principaux

```rust
/// Marqueurs de mode : le mode est un paramètre de type des services (IN § 10.3 : M = Reel imposé pour les corrections).
pub trait Mode: sealed::Sealed { const MODE: ModeFiscal; }
pub enum Reel {}
pub enum Formation {}

/// Ligne figée à l'ajout : instantané du référentiel au moment de la saisie.
pub struct LignePanier {
    pub num: NumPanier,
    pub parent: Option<NumPanier>,
    pub role: RoleLigne,                    // Article | Composition | Composant | Option
    pub article: ArticleRef,                // id + version
    pub instantane: InstantaneArticle,      // libellé, unité, catégorie, classe fiscale
    pub quantite: Quantite,
    pub prix: PrixUnitaire,
    pub base: BasePrix,
    pub prix_reference: Option<PrixUnitaire>,
    pub taux: TauxTva,                      // résolu (§ 2.4.4), figé
    pub regime_conso: RegimeConsommation,
    pub remise: Option<RemiseLigne>,
    pub precisions: Vec<Precision>,
    pub envoi: EtatEnvoi,
}

/// Typestate de saisie du panier (états de § 2.6.1). Seuls Saisie et Paiement acceptent des écritures.
pub struct Panier<E: EtatPanier> { /* … */ _e: PhantomData<E> }
pub enum Saisie {}  pub enum ProvisoireEmis {}  pub enum Paiement {}

impl Panier<Saisie> {
    pub fn ajouter(&mut self, l: LigneSaisie, ctx: &ContexteTarif) -> Result<NumPanier, PanierError>;
    pub fn supprimer(&mut self, n: NumPanier, motif: Option<MotifCode>) -> Result<SuppressionLigne, PanierError>;
    pub fn remise_ticket(&mut self, r: RemiseTicket, auth: &AutorisationRemise) -> Result<(), PanierError>;
    pub fn vers_paiement(self) -> Panier<Paiement>;
}
impl Panier<Paiement> {
    pub fn regler(&mut self, r: ReglementSaisi) -> Result<(), PanierError>;
    pub fn retour_saisie(self) -> Panier<Saisie>;          // annule les règlements non électroniques saisis
    /// Consomme le panier : calcule lignes, remises, TVA, rendu ; vérifie I-VEN-01..11.
    pub fn valider(self, ctx: &ContexteVente) -> Result<TicketCalcule, ValidationError>;
}

/// Résultat pur et immuable du calcul. tilo-fiscal le transforme en TicketBrouillon<Vente>
/// (canon + JET liés), puis FiscalTx::append le scelle en TicketScelle<Vente, M> (IN § 10.2-10.3).
pub struct TicketCalcule {
    lignes: Vec<LigneCalculee>,
    remises: Vec<RemiseVentilee>,
    tva: Vec<VentilationTaux>,
    totaux: Totaux,
    reglements: Vec<Reglement>,
    evenements: Vec<EvenementVente>,       // suppressions agrégées, prix modifiés, remises au-delà du seuil
}
```

Chaîne complète des états d'une vente (correspondance avec IN § 10.3, qui fait foi pour la partie scellée) :

| Étape | Type | Crate | Mutabilité |
|---|---|---|---|
| saisie | `Panier<Saisie>` / `Panier<ProvisoireEmis>` / `Panier<Paiement>` | `tilo-domain` | `&mut` |
| calcul validé | `TicketCalcule` (« ticket validé » non encore scellé) | `tilo-domain` | immuable |
| canon prêt | `TicketBrouillon<Vente>` | `tilo-fiscal` | immuable |
| scellé | `TicketScelle<Vente, M>` | `tilo-fiscal` | immuable ; corrections seulement depuis `TicketScelle<Vente, Reel>` |

IN § 10.3 esquisse `Panier::valider → TicketBrouillon<Vente>` ; on précise ici la répartition entre crates (calcul pur dans `tilo-domain`, canon dans `tilo-fiscal`), sans changer la sémantique [à harmoniser lors de l'implémentation].

### 6.3 Règles de code

- `#![forbid(unsafe_code)]`, `#![deny(clippy::float_arithmetic, clippy::unwrap_used, clippy::expect_used, clippy::arithmetic_side_effects)]` dans `tilo-domain` ; arithmétique uniquement par méthodes vérifiées.
- Les newtypes n'exposent ni `Deref` ni conversion implicite ; `Centimes` se sérialise en entier (jamais en chaîne décimale), conformément à la canonicalisation de MS § 4.1.
- Heure et identifiants **injectés** (trait `Horloge` et `GenerateurId` fournis par l'application) pour le déterminisme et les tests (leçon [AUT] 6).
- Libellés : `Libelle` normalisé NFC, longueur bornée, caractères de contrôle refusés.

---

## 7. Erreurs des solutions existantes évitées

| # | Erreur constatée (analyse de code) | Où | Réponse du modèle |
|---|---|---|---|
| 1 | Ticket = facture ERP, brouillons fiscaux mutables | [DOL] 6.2-4 | panier non fiscal (C) / ticket scellé (A) / facture distincte (§ 1.4, § 2.6) |
| 2 | Montants en flottants, taux flottants, arrondi à chaque opération | [DOL] 5.1, [PAS] 5.1, [ODO] 5.1, [AUT] 5.1 | centimes entiers, taux en points de base, un arrondi par étape, règle unique (§ 4.1, § 4.9) |
| 3 | TVA déduite par différence absorbant toutes les erreurs ; trois chemins de calcul divergents | [DOL] 5.1, [ODO] 5.1 | formule unique par base, moteur unique partagé poste / serveur / vérificateur, versionné (§ 4) |
| 4 | Remise globale en montant à taux unique ; remise % qui écrase les remises de ligne | [DOL] 5.2 | remise de ticket répartie au plus fort reste par ligne puis par taux ; remises de ligne conservées (§ 4.4) |
| 5 | Composants de menu à prix nul : toute la TVA suit le taux du menu | [PAS] 5.2 | ventilation du prix par composant, chacun avec son taux (§ 4.5) |
| 6 | Cartes cadeaux / eWallet modélisés en remises par taux de TVA | [ODO] 5.2, 6.2-15 | cartes, bons et comptes = **moyens de paiement** ; seuls les points de fidélité sont une remise [à vérifier] (§ 2.7, § 2.11.3) |
| 7 | Rendu calculé dans l'IHM, sans contrôle ; rendu sur n'importe quel moyen | [DOL] 5.3, [TIB] 5.4 | `calculer_rendu` pur, rendu en espèces dans la limite des espèces remises, invariant signé (§ 4.6) |
| 8 | Prix relu du catalogue à chaque modification ; marges calculées sur les données actuelles | [AUT] 7.2, [PAS] | instantané figé à l'ajout ; ticket autoportant ; coût porté par le mouvement de stock (§ 2.6.1, § 2.13) |
| 9 | Soldes clients, cartes cadeaux, coupons mis à jour en place sans historique | [PAS] 6.2-8, [AUT] 7.2 | comptes à **journal de mouvements**, chaque mouvement adossé à un enregistrement fiscal (§ 2.0.2, § 2.7.6) |
| 10 | Transactions de portefeuille cashless non chaînées | [TIB] 6.2 | tout mouvement de valeur passe par un ticket scellé (§ 2.7.8) |
| 11 | Avoir rattaché au « dernier ticket du client » ; avoir total seulement | [DOL] 5.4, 6.2-13 | retour lié ligne à ligne, partiel, avec cumul contrôlé (§ 2.8, IN § 4.3) |
| 12 | Réaffectation d'une vente à une autre session ; Z recalculé sur des dates glissantes | [ODO] 6.2-7/8/10 | session citée dans le canon, clôture par intervalle de `seq` (CL), aucune réaffectation |
| 13 | Paramètre fiscal (position fiscale) modifiable ; conformité désactivable | [ODO] 6.1-10, 6.2-16 | classes, règles et taux **versionnés**, double validation ; aucune option de désactivation (§ 2.4) |
| 14 | Taxe sans date de validité ni code ; prix catalogue HT en B2C | [PAS] 2.5, 5.2 | taux versionnés datés par territoire ; base de prix TTC par défaut, HT explicite (§ 2.4.1, § 2.5.1) |
| 15 | Codes-barres : un seul par article, sans unicité ; aucun | [PAS] 2.5, [TIB] 2.5 | codes multiples typés, unicité (type, valeur), codes balance (§ 2.3.4) |
| 16 | Variantes absentes (un produit par déclinaison) | [PAS] 2.5 | produit / article / attributs (§ 2.3.2-2.3.3) |
| 17 | Permissions vérifiées seulement par l'interface ; PIN SHA-1 ou sans sel | [PAS] 6.2-9, [ODO] 6.2-14, [AUT] 7.2 | droits fins vérifiés par `tilo-domain` et le serveur ; Argon2id [défaut D-INA-08] ; secrets hors référentiel (§ 2.2) |
| 18 | Scripts téléchargés exécutés pour l'impression | [PAS] 6.2-11 | gabarits déclaratifs, mentions générées par le code (§ 2.17) |
| 19 | Compteur d'impressions muté, duplicata sans mention | [DOL] 6.2-8, [ODO] annexe | `IMPRESSION` par ajout, « DUPLICATA n° k » (§ 2.17, IN § 8) |
| 20 | Moyens de paiement limités à trois ; moyen « inconnu » hors totaux | [DOL] 6.2-11, [TIB] | liste ouverte versionnée, aucun moyen inconnu (§ 2.7.1) |
| 21 | Validation implicite dès que le paiement couvre le total | [AUT] 7.2 (PosKernel) | validation explicite (typestate `Panier<Paiement>::valider`) |
| 22 | Envoi cuisine seulement après encaissement ; pas de suivi des lignes envoyées | [AUT] 7.2 (rustpos), [PAS] 6.3 | envoi au fil de l'eau, différentiel, état d'envoi par ligne, suppression après envoi tracée immédiatement (§ 2.12.3) |
| 23 | Tarifs stockés en euros décimaux convertis à la lecture ; une seule unité monétaire non garantie | [TIB] 5.6 | centimes partout, devise unique EUR (§ 2.1.1) |
| 24 | FEC recalculé avec le plan comptable du moment | [TIB] 6.2 | export figé (`EXPORT` + version du plan de correspondance), source = clôtures (§ 2.18) |
| 25 | Article supprimé physiquement malgré l'historique | [AUT] 2.5 (rustpos) | suppression logique par version, jamais physique (§ 1.2) |
| 26 | Lignes « hors CA » déduites du produit au moment du rapport | [TIB] 6.3, [PAS] 5.5 | champ `regime` figé sur la ligne, `CA` seul tant que D-CLO-04 est ouverte (§ 2.3.2) |

---
## 8. Nouvelles décisions proposées et points à vérifier

### 8.1 Nouvelles décisions proposées (identifiants **D-MET-xx**, à reporter dans le registre par le responsable du registre)

Colonne « Lot » selon DO § 4 : 1 = bloquant pour `tilo-domain` / gel de `canon_v = 1` ; 2 = avant le premier poste fonctionnel ; 3 = avant production.

| ID proposé | Intitulé | Options | Défaut proposé | Impact | Lot | Dépendances |
|---|---|---|---|---|---|---|
| **D-MET-01** | Schéma `metier` pour les données de gestion | a) nouveau schéma `metier` (catégorie C, journaux de mouvements en ajout seul par trigger, rôle `caisse_metier`) ; b) tout dans `technique` ; c) base séparée | **a)** | S, exploitation | 2 | IN § 2.1 (pas de nouvelle catégorie) ; ADR si a) |
| **D-MET-02** | Extension des tables du référentiel (§ 2.0.3) et crate `tilo-referentiel` | a) liste du § 2.0.3, `tilo-referentiel` dans le périmètre fiscal (il émet des JET) ; b) idem hors périmètre | **a)** | C (TECH-VERS-01) | 1 | MS § 3.5, MS § 12.1 |
| **D-MET-03** | Représentation des lignes parent / enfant dans le canon | a) `role`, `parent_num`, `pu_ttc_affiche`, en-tête `COMPOSITION` à montants nuls hors `tva[]` ; b) composants seuls avec `groupe_libelle` | **a)** | C (canon) | 1 | D-CERT-02 |
| **D-MET-04** | Options gratuites (précisions) dans le canon | a) non (seulement en préparation) ; b) `lignes[].precisions[]` | **a)** | volume, lisibilité | 1 | D-MET-03 |
| **D-MET-05** | Champs de traçabilité additionnels du canon (§ 5.3) : code article, classe fiscale, régime de consommation, liste et règle de prix, `base_calcul`, `instrument_id`, table et couverts | a) tous ; b) seulement `base_calcul` et `instrument_id` (nécessaires au recalcul et au rapprochement) ; c) aucun | **b)**, le reste en `details` de JET si besoin | C (canon), volume | 1 | D-CERT-02 |
| **D-MET-06** | Base de ventilation du prix des menus | a) prorata des prix à la carte ; b) poids fixés par composition ; c) les deux (choix par composition) | **c)**, a) par défaut | C (TVA) | 1 | V-06 |
| **D-MET-07** | Heure d'évaluation des règles horaires (happy hour) | a) heure d'ajout de la ligne ; b) heure de validation | **a)** | métier, litiges | 2 | — |
| **D-MET-08** | Code-barres à prix intégré | a) quantité 1 000 et PU = prix étiqueté ; b) quantité recalculée depuis le prix au kilo | **a)** | métier, mentions | 2 | [à vérifier] préemballés |
| **D-MET-09** | Part de remise de ticket par ligne | a) recopiée (`lignes[].part_remise_ticket`) ; b) recalculée de façon déterministe (`moteur_v`) | **a)** | C (canon), retours | 1 | D-CERT-02 |
| **D-MET-10** | Surplus apporté par un moyen sans rendu (titre-restaurant, chèque, carte) | a) refus ; b) surplus abandonné par le client, ligne « écart » hors CA (exige D-CLO-04) ; c) surplus crédité sur un bon | **a)** | C, métier | 1 | D-CLO-04 |
| **D-MET-11** | Paiement en compte (créance) et encaissement ultérieur de la créance | a) désactivé en caisse au MVP (créances par facture au back-office) ; b) nouveau type d'enregistrement « encaissement de créance » (évolution de MS) ; c) ticket de nature dédiée | **a)** | C | 2 | MS § 3.4, D-CLO-04 |
| **D-MET-12** | Utilisation hors ligne de cartes cadeaux, bons et comptes | a) refus hors ligne ; b) autorisée sous un plafond par carte et par période, rapprochement à l'ingestion, alerte en cas de solde négatif | **a)** pour les cartes et comptes ; **b)** pour les bons d'avoir émis par le même poste | métier, fraude | 2 | D-STO-05 |
| **D-MET-13** | Expiration des bons, avoirs, cartes et points | a) aucune expiration automatique ; b) expiration paramétrable avec traitement fiscal défini | **a)** jusqu'à avis de l'expert-comptable | C | 3 | V-06 |
| **D-MET-14** | Gabarit cité dans l'enregistrement `IMPRESSION` | a) ajouter `gabarit {id, version, hash}` au canon ; b) non | **a)** | C (canon) | 1 | D-CERT-02 |
| **D-MET-15** | Effacement RGPD (utilisateurs, clients) face à la conservation fiscale de 10 ans | a) pseudonymisation des versions futures et de la fiche, conservation des données recopiées dans les canons (minimales) ; b) effacement complet hors canons, y compris des anciennes versions du référentiel | **a)** | C (RGPD) | 2 | D-STO-09, D-A11 |
| **D-MET-16** | Authentification hors ligne sur le poste | a) cache local des vérificateurs Argon2id chiffré AES-256-GCM, badge + PIN pour un droit fiscal ; b) PIN seul en ligne, liste blanche hors ligne | **a)** | S | 2 | D-INA-08, D-STO-16 |
| **D-MET-17** | Partage d'addition à parts égales avec un justificatif par convive | a) un ticket, N règlements (pas de justificatif individuel) ; b) N tickets par fractionnement des quantités de toutes les lignes (plus fort reste) | **a)**, b) en option | métier | 2 | — |
| **D-MET-18** | Commandes ouvertes partagées entre postes (restauration) | a) propriétaire unique, copie de partage serveur en lecture, transfert explicite ; b) édition concurrente avec verrou serveur (impossible hors ligne) | **a)** | métier, cohérence | 2 | D-MET-19 |
| **D-MET-19** | Codes JET proposés pour `code_v = 2` | `COMMANDE_TRANSFEREE` (transfert de commande entre postes), `SOLDE_AJUSTE` (ajustement manuel d'un solde de carte ou de compte), `DONNEES_CLIENT_EFFACEES` (exécution RGPD, sans données) | à valider (catalogue fermé, IN § 6.4) | C | 2 | D-INA-02, D-CERT-02 |
| **D-MET-20** | Acomptes sur commandes et devis | a) non gérés en caisse au MVP (facture d'acompte au back-office) ; b) acompte en caisse (traitement TVA des acomptes à définir) | **a)** | C | 3 | V-06 |
| **D-MET-21** | Interprétation de « demi supérieur » (MS § 3.2) | a) demi-unité en s'éloignant de zéro (symétrique) ; b) demi vers +∞ | **a)** (symétrie exigée par l'annulation inverse exacte, CL § 3.2) | C | 1 | — |
| **D-MET-22** | Granularité et gel des exports comptables (FEC) | a) écritures générées par clôture J, figées et citées par un `EXPORT` ; b) génération à la demande sur période | **a)** | C (comptable) | 3 | V-04 |
| **D-MET-23** | Pourboires (encaissés en CB et reversés au personnel) | a) non gérés au MVP ; b) ligne hors CA `regime = POURBOIRE` (exige D-CLO-04) ; c) règlement excédentaire distinct | **a)** | C, social | 3 | D-CLO-04, V-06 |

### 8.2 Points [à vérifier]

| # | Point | Qui / comment | Lien |
|---|---|---|---|
| MV-01 | Qualification fiscale des bons à usage unique vs polyvalents, des points de fidélité (remise ou moyen de paiement), des consignes, recharges, pourboires, acomptes | expert-comptable (consultation écrite) ; complète V-06 | D-CLO-04, D-MET-06, 10, 13, 20, 23 |
| MV-02 | Ventilation de la TVA d'un menu : base de répartition admise (prix à la carte, coûts, forfait) | expert-comptable, BOFiP TVA restauration | D-MET-06 |
| MV-03 | Mentions obligatoires des produits préemballés à poids variable et des pesées ; instruments de pesage approuvés en vente directe | DGCCRF, métrologie légale | D-MET-08, § 2.1.6 |
| MV-04 | Règles d'éligibilité et plafonds des titres-restaurant en vigueur en 2027 | textes en vigueur (code du travail, décrets) | § 2.7.4 |
| MV-05 | Taux de TVA par territoire (Corse, DOM) et liste des classes fiscales à prévoir | CGI, BOFiP | § 2.1.2, § 2.4 |
| MV-06 | Mention exacte de franchise en base (art. 293 B) et mentions de facture (art. 242 nonies A annexe II CGI) | CGI | § 2.1.1, § 2.14 |
| MV-07 | Acceptation par le certificateur : prix libre sans `PRIX_MODIFIE`, devis accepté chargé sans `PRIX_MODIFIE`, absence de JET pour un panier web abandonné, granularité des imports de référentiel | certificateur (V-01, V-02) | § 2.3.2, § 2.14, § 2.15, § 2.18 |
| MV-08 | Unicité de la facturation d'un ticket quand plusieurs sources peuvent facturer (hors ligne) | conception de l'ingestion ; certificateur | § 2.14 |
| MV-09 | Compatibilité de la pseudonymisation (UUID client recopié) et de la conservation des factures avec le RGPD ; durée de conservation commerciale des fiches clients | DPO / CNIL (référentiel « gestion commerciale ») | D-MET-15 |
| MV-10 | Paramètres Argon2id supportables par le matériel du poste (mémoire, temps) | banc d'essai (V-18) | D-MET-16 |
| MV-11 | Intégration du rôle `caisse_metier` dans la matrice des rôles PostgreSQL (IN § 3.2) | équipe projet | D-MET-01 |
| MV-12 | Cohérence TPE autonome / `PAIEMENT_TENTATIVE` (MS § 6.4 l'exige pour l'électronique intégré) | relecture MS § 6.4 | § 2.1.5, D-TPE-01 |
| MV-13 | Remboursement d'un retour sur une carte cadeau ou un compte (recrédit) : admissible comme « moyen d'origine » | expert-comptable | § 2.8 |
| MV-14 | Le régime de consommation recopié (D-MET-05) est-il exigé pour justifier un taux réduit en restauration lors d'un contrôle ? | expert-comptable, certificateur | D-MET-05 |

### 8.3 Incohérences ou précisions relevées dans les documents existants (pour information)

| Où | Constat | Proposition |
|---|---|---|
| MS § 3.2 / CL § 3.3 | « demi supérieur » sans précision du sens pour les montants négatifs | D-MET-21 |
| MS § 3.4.1 | les lignes n'ont pas de lien parent / enfant ; `remise_ttc` seule (pas de remise HT pour la base HT) ; pas d'indication de la base de calcul | D-MET-03, D-MET-05 |
| IN § 10.3 | `Panier::valider` renvoie directement un `TicketBrouillon` | répartition `tilo-domain` (`TicketCalcule`) / `tilo-fiscal` (§ 6.2), sémantique inchangée |
| MS § 3.5 règle 8 | liste des tables de versions limitée au catalogue de base | D-MET-02 |
| IN § 2.4 | les données de gestion (clients, stocks, documents commerciaux) n'ont pas d'emplacement désigné | D-MET-01 |

---

## 9. Sources

- Documents du projet (faisant foi) : `CLAUDE.md` ; `docs/adr/0001-cryptographie-post-quantique.md` ; `docs/adr/0002-allocation-sequences-et-verrous.md` ; `docs/conception/modele-stockage.md` r2 (§ 3.1-3.7, § 6, § 7.6, § 8, § 12) ; `docs/conception/inalterabilite-jet.md` (§ 2, § 4, § 6.4, § 8, § 10) ; `docs/conception/clotures-grands-totaux.md` (§ 3, § 8, § 12) ; `docs/conception/archivage.md` ; `docs/decisions-ouvertes.md` ; `docs/legal/obligations-caisse.md` (LEG-DATA-01 à 04, LEG-TICKET-01 à 04, LEG-EINV, TECH-STO-05/06, TECH-VERS-01/02, TECH-ARCH-03) ; `docs/etudes/etude-stack-ihm.md` (§ 3 périphériques et TPE).
- Analyses du code (synthèse, aucun contenu recopié) : `docs/etudes/analyse-sources/dolibarr-takepos.md` [DOL] ; `pasteque.md` [PAS] ; `tibillet.md` [TIB] ; `odoo-pos.md` [ODO] ; `autres-projets.md` [AUT].
- Études fonctionnelles : `docs/etudes/solutions-existantes/*.md` (périmètre fonctionnel ; corrigées par les analyses).
- Normes et textes cités : CGI art. 286 I 3° bis, 256 ter, 293 B ; BOI-TVA-DECLA-30-10-30 ; RFC 9106 (Argon2) ; GS1 (préfixes 2x à usage interne) **[à vérifier pour chaque point marqué]**.

---

## Historique des révisions

| Révision | Date | Contenu |
|---|---|---|
| r1 | 2026-12-18 | Première version : principes, 18 domaines, diagrammes, calculs normatifs, correspondance avec le stockage fiscal, organisation de `tilo-domain`, 26 erreurs évitées, 23 décisions proposées (D-MET-01 à D-MET-23), 14 points à vérifier |
| r1.1 | 2026-12-19 | Encadré de mise en cohérence en tête (écarts E-01 à E-10 de [schema-catalogue-prix.md](schema-catalogue-prix.md), décisions du lot 1 tranchées) ; renommage `caisse-*` → `tilo-*` |
