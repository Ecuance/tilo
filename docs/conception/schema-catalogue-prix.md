# Conception détaillée — Schéma de base de données du catalogue, des prix et des taxes

| Élément | Valeur |
|---|---|
| Statut | proposition de conception (mission C), à relire avant ADR |
| Date | 2026-12-18 |
| Abréviation | **CAT** (citée ainsi par [schema-referentiel.md](schema-referentiel.md)) |
| Périmètre | produits, déclinaisons, catégories, unités, codes-barres, règles de balance, classes fiscales, taux et règles de TVA, contributions (éco-participation) et consignes, listes de prix, prix versionnés, promotions et remises paramétrées, compositions, options, allergènes et informations alimentaires, médias, préréglages de vente, grilles de vente ; réplication vers le poste ; résolution normative du prix et du taux ; JET du catalogue |
| Hors périmètre | établissements, postes, sites, utilisateurs, droits, clients et groupes de clients, moyens de paiement, périphériques, paramètres, motifs, traductions, distribution des jeux : [schema-referentiel.md](schema-referentiel.md) (**REF**) ; enregistrements fiscaux scellés : MS, IN, CL |
| Documents d'entrée | [CLAUDE.md](../../CLAUDE.md) ; [modele-donnees-metier.md](modele-donnees-metier.md) (MET) ; [modele-stockage.md](modele-stockage.md) (MS) ; [inalterabilite-jet.md](inalterabilite-jet.md) (IN) ; [schema-referentiel.md](schema-referentiel.md) (REF) ; [fonctionnalites.md](../specifications/fonctionnalites.md) (FON) ; [decisions-ouvertes.md](../decisions-ouvertes.md) (DO) ; [analyse-sources/catalogue-prix.md](../etudes/analyse-sources/catalogue-prix.md) (**étude A**) ; [contraintes-catalogue-prix.md](../etudes/contraintes-catalogue-prix.md) (**étude B**) |

Démarche *clean room* : les projets de `references/` n'ont été consultés qu'à travers les études A et B ; aucun code, schéma SQL ni texte n'en est repris. Tables, fonctions et identifiants de ce document sont originaux.

Exigences citées : `LEG-*` / `TECH-*` de [obligations-caisse.md](../legal/obligations-caisse.md) ; exigences candidates `LEG-CAT-nn` / `TECH-CAT-nn` (étude B § 10, non encore reportées dans OC) ; invariants `I-CAT-nn` (§ 9) ; décisions `D-CAT-nn` (§ 12).

## Table des matières

0. [Synthèse](#0-synthèse)
1. [Écarts avec le modèle existant](#1-écarts-avec-le-modèle-existant)
2. [Principes de conception](#2-principes-de-conception)
3. [Modèle conceptuel](#3-modèle-conceptuel)
4. [Dictionnaire des données](#4-dictionnaire-des-données)
5. [DDL PostgreSQL (serveur, catalogue maître)](#5-ddl-postgresql-serveur-catalogue-maître)
6. [Poste : catalogue répliqué (SQLite) et synchronisation descendante](#6-poste--catalogue-répliqué-sqlite-et-synchronisation-descendante)
7. [Algorithme normatif de résolution du prix et du taux](#7-algorithme-normatif-de-résolution-du-prix-et-du-taux)
8. [Événements JET du catalogue](#8-événements-jet-du-catalogue)
9. [Invariants I-CAT](#9-invariants-i-cat)
10. [Cas de test et scénarios](#10-cas-de-test-et-scénarios)
11. [Interfaces avec schema-referentiel et les autres documents](#11-interfaces-avec-schema-referentiel-et-les-autres-documents)
12. [Décisions ouvertes D-CAT](#12-décisions-ouvertes-d-cat)
13. [Points à vérifier et couverture des exigences](#13-points-à-vérifier-et-couverture-des-exigences)

---

## 0. Synthèse

Le catalogue est une donnée de **référence** (catégorie B, IN § 2.3) : mutable par **versions** en ajout seul, jamais par `UPDATE` ; non scellé lui-même, mais **tracé** (chaque version cite son JET `PARAM_*`, `referentiel.exiger_jet()`) et **jamais nécessaire** pour relire ou vérifier un ticket, qui recopie les valeurs utilisées (MS § 3.5 règle 4). Toute modification de prix ou de taux est un changement de paramètre inscrit au JET (TECH-CAT-04).

| # | Choix | Conséquence |
|---|---|---|
| 1 | **Trois axes séparés** (étude A § 10.1) : *quoi* (article + classe fiscale), *à quel prix* (listes de prix puis promotions), *à quel taux* (règle de TVA puis taux daté par territoire) | aucun taux ni prix stocké sur l'article ; un changement légal de taux ne crée aucune version d'article (TECH-CAT-01) |
| 2 | **Gabarit commun REF** : `referentiel.objet`, colonnes communes de `referentiel._version_commune` (`version`, `valide_depuis`, `effet_au`, `actif`, `extensions`, `hash_contenu`, `auteur`, `valideur`, `proposition_id`, `jet_*`), générateur `referentiel.installer_version()`, double validation par propositions pour la fiscalité (REF § 1.2 à 1.6) | catalogue et référentiel ont exactement les mêmes mécanismes (D-REF-05) |
| 3 | **Séries datées** : les prix, taux, règles de TVA, références juridiques, contributions et consignes portent, dans chaque version, une **chronologie de périodes** `[début, fin)` à partir de l'effet de la version | prix et taux **programmés** à l'avance (CP-02), rétroactivité impossible par construction, historique interrogeable (prix de référence 30 jours, LEG-CAT-11) |
| 4 | **Contraintes d'exclusion** `btree_gist` (`EXCLUDE … periode WITH &&`) sur les périodes d'une même version | aucun chevauchement de prix, de taux ni d'entrée de règle de TVA, garanti par la base, sans table mutable |
| 5 | **Unicité par la version 1** : clés naturelles **figées** (`referentiel.colonnes_figees`) et index unique partiel `WHERE version = 1` (convention REF § 1.3) | un code article, un code-barres, une série de prix (liste × article) ou de taux (code × territoire) existe une seule fois et n'est jamais réattribué |
| 6 | **Prix versionnés par ligne** (liste × article), en-tête de liste séparé (CP-01) ; prix d'établissement, canal, zone, préréglage, groupe de clients par **listes à portée** (CP-03) ; liste `BASE` unique et TTC (CP-05) | un seul mécanisme de résolution ; une liste de 2 000 articles ne produit pas 2 000 versions pour un prix modifié |
| 7 | **Matrice de TVA totale** classe × régime de consommation, par territoire et par période, contrôlée à la validation de la transaction | aucun article ne tombe silencieusement à un taux par défaut (TECH-CAT-02) ; résolution « fail closed » |
| 8 | **Moteur unique** `tilo-domain::tarif::resoudre` et `tilo-domain::tva::resoudre`, fonctions pures appelées par le poste, le serveur (postes virtuels web) et `tilo-verify` | même résultat partout ; tests de propriétés |
| 9 | **Jeu de référentiel** par établissement (REF § 4.13, `referentiel.jeu`), versions futures comprises, **authentifié par un JET serveur signé** `REFERENTIEL_PUBLIE` (proposé), transport différentiel, application atomique ; sur le poste, tables typées `r_*` du cache `referentiel.db` (D-REF-02) | le poste hors ligne bascule seul aux dates d'effet ; un delta perdu ou altéré est détecté |

---

## 1. Écarts avec le modèle existant

Ce document est aligné sur MET § 2.3 à 2.5, MS § 3.5 à 3.7, IN § 2.3 et sur les conventions de REF (§ 1 et § 5.1 à 5.3). Les écarts suivants sont **volontaires** et soumis aux décisions du § 12.

| # | Document et point | Écart | Justification | Décision |
|---|---|---|---|---|
| E-01 | MS § 3.6 : `article_version` porte `prix_ttc`, `taux_tva_bp`, `categorie TEXT` ; MET § 2.3.2 : « `prix_ttc` = prix de base, `taux_tva_bp` informatif » | `prix_ttc` et `taux_tva_bp` **disparaissent** de `article_version` ; le prix de base est une ligne de la liste `BASE` (`prix_version`) ; le taux est toujours résolu ; `categorie` devient `categorie_id` (le code est recopié depuis la version de catégorie) | un changement de prix ne doit pas créer de version d'article (CP-01) ; un taux recopié sur l'article diverge au premier changement légal (étude A, piège récurrent) ; un seul endroit où chercher un prix | D-CAT-15 |
| E-02 | MS § 3.6 : `article_version.contenu JSONB` | colonnes typées + `extensions JSONB`, comme REF | alignement sur D-REF-05 a) ; contraintes CHECK réelles | D-CAT-15 |
| E-03 | MET § 2.4.1 : `taux_tva_version` = une ligne par période (`date_effet`, `date_fin`) | une **série** par (code de taux, territoire) ; chaque version porte la chronologie de ses périodes (`taux_tva_periode`) | modèle uniforme des séries datées (§ 2.3) ; correction d'une date d'effet future sans `UPDATE` ; exclusion des chevauchements par la base | D-CAT-16 |
| E-04 | MET § 2.4.1/2.4.4, REF § 1.4 : résolution « à la **date métier** » | la **version** applicable se choisit selon REF § 1.4 (date métier, complétée par l'instant pour les changements immédiats, § 2.3) ; la **période** fiscale se lit à la **date civile locale** de l'ajout de la ligne | le fait générateur est daté civilement (CGI art. 269, LEG-CAT-01) : avec une coupure à 04:00, une vente à 01:00 le 1er janvier relève de la journée métier du 31/12 mais du nouveau taux légal | D-CAT-17 |
| E-05 | MET § 2.3.6 : `options[].prix_ttc` dans le groupe d'options | le prix d'une option payante est celui de son **article `OPTION`** résolu par les listes de prix | un seul mécanisme de prix (canaux, établissements, historique 30 jours, promotions) ; le supplément de menu (`composition_choix.supplement_ttc`) reste dans la composition comme le prévoit MET | D-CAT-23 |
| E-06 | MET § 2.3.2 : `cout_achat` dans `article_version` | coût d'achat et références fournisseur dans `metier.article_fournisseur` (catégorie C) | non recopié, non fiscal (MET le dit) ; au référentiel, chaque facture fournisseur produirait des JET et des jeux de catalogue ; la marge historique utilise le coût du mouvement de stock (MET § 2.13) | D-CAT-24 |
| E-07 | Étude B § 9.2 : catégorie UNTDID 5305 et VATEX sur la **classe fiscale** | portées par la **période de taux** (code × territoire), surchargeables par l'entrée de règle de TVA | la catégorie dépend du territoire : un produit alimentaire est `S` en métropole et `O` (hors champ) en Guyane | D-CAT-26 |
| E-08 | MS § 3.5 règle 3 / IN § 2.3 règle 3 / REF § 4.13 : le poste « reçoit un jeu identifié par son hash » ; l'authentification du jeu n'est pas décrite | le serveur scelle un JET `REFERENTIEL_PUBLIE` (nouveau code) dans `SRV-<etab>` portant la racine du jeu ; le poste vérifie ses deux signatures avant tout usage | aucun nouveau format de signature : l'authenticité du jeu repose sur un enregistrement déjà doublement signé et chaîné | D-CAT-20 |
| E-09 | MET § 2.3.4 : unicité des codes-barres « parmi les versions actives » | l'objet code-barres **est** la valeur du code (`type_code`, `valeur` figés, uniques en version 1) ; ses versions désignent l'article courant | un code ne peut désigner deux articles au même instant, par construction ; la réaffectation d'un code reste historisée | D-CAT-27 |
| E-10 | REF § 8 : paramètre `balance.prefixes_prix_integre` | remplacé par l'entité `regle_balance_version` (préfixe, positions, nature, décimales) | recommandation CP-06 (étude A) et TECH-CAT-15 : contrôle d'unicité des préfixes, tests | D-CAT-13 |

Points **alignés sans écart** : natures d'article et blocage des natures hors chiffre d'affaires (D-CLO-04) ; compositions à ventilation par composant (D-MET-06) ; modificateurs récursifs ; régime de consommation ; règle de TVA totale ; règles de prix et heure d'évaluation (D-MET-07) ; traitement de la pesée (D-MET-08) ; territoires de TVA (4 valeurs de REF, `METROPOLE`, `CORSE`, `DOM_GMR`, `DOM_GM` ; l'option à 7 valeurs de l'étude B reste ouverte, D-CAT-04) ; JET de lot (D-REF-14) ; traductions (`traduction_version` de REF § 5.16) ; unités (CAT en est propriétaire, D-REF-15 a).

---

## 2. Principes de conception

### 2.1 Catégories de données

| Catégorie (IN § 2) | Contenu | Serveur | Poste |
|---|---|---|---|
| **B — référentiel versionné** | tables `referentiel.*_version` du catalogue, leurs **tables filles**, la constante `unite_constante`, les médias | schéma `referentiel`, ajout seul (`fiscal.interdit()`, `REVOKE UPDATE, DELETE, TRUNCATE`) | `ref_version` / `ref_jeu` du fichier fiscal (preuve de réception) ; tables `r_*` de `referentiel.db` (cache dérivé vérifié) |
| **C — métier** | affectation nominative d'une liste de prix, liens fournisseurs et coûts, historique matérialisé des prix publics, indisponibilités temporaires (« rupture ») | schéma `metier` (D-MET-01) | `technique.db` |
| **A — fiscal scellé** | aucune table ; la ligne de ticket recopie les valeurs résolues (§ 7.7) | `fiscal` | fichier fiscal |

### 2.2 Gabarit des versions et tables filles

Les tables du catalogue suivent **exactement** REF § 1.2 : clé d'objet `<x>_id UUID REFERENCES referentiel.objet`, colonnes métier typées, puis `LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS`, triggers posés par `referentiel.installer_version(table, colonne_id, domaine, colonnes_figées, fiscal)` (contiguïté, registre, colonnes figées, JET, double validation, vues `<x>` et `<x>_historique`). Le `hash_contenu` est calculé en Rust par `tilo-referentiel` selon REF § 1.2 ; pour le catalogue, les **lignes des tables filles** font partie des « colonnes métier » (triées par leur clé) : une version et ses lignes filles forment un tout indivisible.

Compléments propres au catalogue :
- colonne `tx_id xid8 DEFAULT pg_current_xact_id()` sur chaque table de versions qui a des tables filles ;
- trigger `referentiel.enfant_meme_tx()` sur chaque table fille : une ligne fille ne peut être insérée que dans la **transaction** qui a inséré sa version parente (aucun ajout tardif) ;
- trigger `referentiel.periode_apres_effet()` sur chaque table de périodes (§ 2.3) ;
- triggers `fiscal.interdit()` sur toutes les tables filles (générés par `referentiel.installer_enfant()`, § 5.2).

### 2.3 Séries datées et lecture dans le temps

Deux temps distincts :
- **temps de décision** (celui de REF § 1.4) : la version *k* remplace la version *k − 1* ;
- **temps d'effet** : pour les objets programmables, une version contient une **chronologie** de périodes `[début, fin)` (`TSTZRANGE` pour le commercial, `DATERANGE` en date civile locale pour le fiscal), sans chevauchement (exclusion), avec d'éventuels trous (pas de prix dans cette liste pendant le trou).

| Série | Table de versions | Table de périodes | Clé figée de la série | Type de période |
|---|---|---|---|---|
| prix | `prix_version` | `prix_periode` | (`liste_prix_id`, `article_id`) | `TSTZRANGE` |
| contribution (éco-participation…) | `contribution_version` | `contribution_periode` | (`article_id`, `type_contribution`) | `TSTZRANGE` |
| consigne d'emballage | `emballage_consigne_version` | `consigne_periode` | `code` | `TSTZRANGE` |
| taux de TVA | `taux_tva_version` | `taux_tva_periode` | (`code_taux`, `territoire_tva`) | `DATERANGE` |
| règle de TVA | `regle_tva_version` | `regle_tva_entree` | (`portee`, `territoire_tva`, `code_speciale`) | `DATERANGE` |
| références juridiques d'une classe | `classe_fiscale_version` | `classe_fiscale_reference` | `code` | `DATERANGE` |

**Règle de publication (non-rétroactivité, I-CAT-06)** : toute période d'une nouvelle version commence au plus tôt à l'effet de cette version — `valide_depuis` pour une période `TSTZRANGE`, `effet_au` (ou date de `valide_depuis`) pour une période `DATERANGE`. Une version **restate** donc la chronologie à partir de son effet, sans pouvoir toucher le passé.

**Règle de lecture (normative, `tilo-domain::referentiel::en_vigueur`)** : pour une série et un instant *t* d'ajout de ligne (date métier *D*, date civile locale *d*) :
1. version applicable = la plus grande `version` telle que `valide_depuis ≤ t` **et** `coalesce(effet_au, date_metier(valide_depuis)) ≤ D` (règle REF § 1.4, complétée par l'instant de publication : un prix modifié à 14:00 ne s'applique pas à une ligne de 10:00 du même jour) ; sur le poste, seules les versions du jeu appliqué sont candidates ;
2. valeur = période de cette version contenant *t* (`TSTZRANGE`) ou *d* (`DATERANGE`) ; aucune période → la série est muette à cet instant.

Exemple (série `NORMAL × METROPOLE`, valeurs fictives) :

| Version | Publiée | `effet_au` | Périodes | Lecture |
|---|---|---|---|---|
| 1 | 2014 | 2014-01-01 | `[2014-01-01, ∞) → 2000` | — |
| 2 | 2027-11-20 | 2027-11-21 | `[2027-11-21, 2028-01-01) → 2000` ; `[2028-01-01, ∞) → 2100` | hausse programmée |
| 3 | 2027-12-10 | 2027-12-11 | `[2027-12-11, ∞) → 2000` | hausse annulée avant son effet |

Le 2028-01-05, la version 3 donne 2000 bp. Un poste hors ligne depuis le 2027-12-01 ne connaît que la version 2 et appliquerait 2100 bp : risque traité au § 6.6.

**Changement légal à minuit** : une date d'effet légale *L* est publiée dans une version dont `effet_au ≤ L − 1` (contrôle Rust à la proposition, I-CAT-07) ; la période commence à *L* en date civile et s'applique dès 00:00, même si la journée métier ouverte court jusqu'à la coupure. Les données fiscales restent « figées pendant une journée ouverte » au sens de MS § 3.5 règle 5 (aucune version publiée pendant la journée ne prend effet avant le jour métier suivant) ; seule une période **programmée à l'avance** bascule à minuit civil (D-CAT-17).

Les objets **non programmables** (article, catégorie, composition, groupe d'options, code-barres…) suivent REF § 1.4 sans période : `effet_au` NULL (immédiat) ou date métier future.

### 2.4 Unicité et codes figés

Convention REF § 1.3 : une clé naturelle est **figée** dans toutes les versions (`colonnes_figees`) et **unique** par un index unique partiel `WHERE version = 1`. Comme elle ne change jamais, l'unicité de la version 1 vaut pour toutes. Conséquences : un code (article, catégorie, liste, règle, classe…) n'est jamais réattribué (MET § 2.3.1) ; une série de prix ou de taux n'existe qu'une fois ; un code-barres désigne au plus un article à un instant donné (E-09).

### 2.5 Autoportance du ticket

Le ticket scellé recopie **toutes** les valeurs nécessaires à sa lecture, à son impression, au recalcul de ses totaux et à l'e-reporting (§ 7.7) ; il cite `(article_id, version)` seulement pour la traçabilité. Une correction recopie les valeurs **du canon de l'original** (IN § 4.3 règle 3). Le jeu de catalogue utilisé n'a pas besoin d'être cité : c'est le dernier `REFERENTIEL_APPLIQUE` qui précède le ticket dans la chaîne de la source (INV-INALT-11).

### 2.6 Multi-établissement et canaux

Un **catalogue maître** unique par assujetti (une base par assujetti, D-STO-01). Ce qui varie par établissement ou canal :
- la **diffusion** de l'article (`article_diffusion` : établissements, canaux) ; au MVP, la **portée d'établissements** de la version d'article (D-CAT-31, § 5.3 bis) ;
- le **prix** (listes à portée, CP-03) ;
- le **taux** (territoire de l'établissement) ;
- les **promotions** (portée de la règle de prix) ;
- le **décodage des codes de balance** (règles par établissement) ;
- l'**indisponibilité temporaire** (rupture, « 86 » en restauration) : donnée opérationnelle de catégorie C, sans JET (D-CAT-28).

Canaux (`canal`) : `CAISSE` (poste comptoir ou restauration), `BORNE` (libre-service), `PRISE_COMMANDE` (terminal mobile), `WEB` (site, poste virtuel), `PLATEFORME` (place de marché ou livraison tierce) [à vérifier : besoin réel de `PLATEFORME` au MVP].

---

## 3. Modèle conceptuel

Conventions : suffixe `_V` = table de versions (catégorie B), `_P` = table fille de périodes, `REF_` = objet défini par REF, sans suffixe = table fille ou catégorie C. Seuls les attributs structurants figurent.

### 3.1 Catalogue (quoi)

```mermaid
erDiagram
    CATEGORIE_V ||--o{ CATEGORIE_V : "parent_id"
    CATEGORIE_V ||--o{ PRODUIT_V : "categorie_id"
    CATEGORIE_V ||--o{ ARTICLE_V : "categorie_id"
    PRODUIT_V ||--|{ ARTICLE_V : "produit_id (declinaisons)"
    PRODUIT_V ||--o{ PRODUIT_AXE : "axes 0..3"
    ATTRIBUT_V ||--|{ ATTRIBUT_VALEUR : "valeurs"
    PRODUIT_AXE }o--|| ATTRIBUT_V : "attribut_id"
    ARTICLE_V ||--o{ ARTICLE_VALEUR_ATTRIBUT : "une valeur par axe"
    ARTICLE_V ||--o{ ARTICLE_DIFFUSION : "etablissements, canaux"
    ARTICLE_V ||--o{ ARTICLE_ORIGINE_VIANDE : "origines"
    ARTICLE_V ||--o{ MEDIA_LIEN : "images"
    MEDIA ||--o{ MEDIA_LIEN : "media_hash"
    ARTICLE_V }o--|| CLASSE_FISCALE_V : "classe_fiscale_id"
    ARTICLE_V }o--|| UNITE_CONSTANTE : "unite"
    ARTICLE_V }o--o| EMBALLAGE_CONSIGNE_V : "consigne_id"
    CODE_BARRE_V }o--|| ARTICLE_V : "article_id (version courante)"
    CODE_BARRE_V }o--o| REGLE_BALANCE_V : "regle_balance_id (PLU)"
    COMPOSITION_V ||--|| ARTICLE_V : "article parent COMPOSITION"
    COMPOSITION_V ||--|{ COMPOSITION_GROUPE : "groupes"
    COMPOSITION_GROUPE ||--|{ COMPOSITION_CHOIX : "choix"
    COMPOSITION_CHOIX }o--|| ARTICLE_V : "composant"
    GROUPE_OPTIONS_V ||--|{ OPTION_DEF : "options"
    OPTION_DEF }o--o| ARTICLE_V : "article OPTION si payante"
    OPTION_DEF }o--o| GROUPE_OPTIONS_V : "sous_groupe_id"
    GROUPE_OPTIONS_V ||--o{ GROUPE_OPTIONS_RATTACHEMENT : "cibles"
    CONTRIBUTION_V }o--|| ARTICLE_V : "article_id"
    CONTRIBUTION_V ||--|{ CONTRIBUTION_P : "periodes"
    EMBALLAGE_CONSIGNE_V ||--|{ CONSIGNE_P : "periodes"
    REF_TRADUCTION_V }o--|| ARTICLE_V : "objet_id"
    ARTICLE_V {
        uuid article_id PK
        int version PK
        text code "fige"
        text libelle "fr, 1..80"
        text nature
        text nature_operation "BIEN SERVICE"
        uuid classe_fiscale_id
        text unite
        text mode_quantite
        bool prix_libre
        text_array allergenes
    }
    CODE_BARRE_V {
        uuid code_barre_id PK
        text type_code "fige"
        text valeur "fige"
        uuid article_id
        bigint quantite_milli
    }
```

### 3.2 Fiscalité (à quel taux)

```mermaid
erDiagram
    CLASSE_FISCALE_V ||--|{ CLASSE_FISCALE_REFERENCE : "references juridiques datees"
    REGLE_TVA_V ||--|{ REGLE_TVA_ENTREE : "matrice totale"
    REGLE_TVA_ENTREE }o--|| CLASSE_FISCALE_V : "classe_fiscale_id"
    REGLE_TVA_ENTREE }o--|| TAUX_TVA_V : "code_taux x territoire"
    TAUX_TVA_V ||--|{ TAUX_TVA_P : "periodes"
    REF_ETABLISSEMENT_V }o--|| REGLE_TVA_V : "territoire_tva"
    REF_ASSUJETTI_V }o--o| REGLE_TVA_V : "regime FRANCHISE_BASE"
    REF_GROUPE_CLIENT_V }o--o| REGLE_TVA_V : "regle speciale (position fiscale)"
    PRESET_VENTE_V }o--|| REGLE_TVA_ENTREE : "regime_conso"
    REGLE_TVA_ENTREE {
        uuid regle_tva_id FK
        uuid classe_fiscale_id
        text regime_conso
        daterange periode
        text code_taux
    }
    TAUX_TVA_P {
        uuid taux_tva_id FK
        daterange periode
        int taux_bp
        text categorie_untdid
        text vatex
    }
```

### 3.3 Tarification (à quel prix)

```mermaid
erDiagram
    LISTE_PRIX_V ||--o{ LISTE_PRIX_PORTEE : "etablissement canal salle preset groupe"
    LISTE_PRIX_V ||--o{ PRIX_V : "liste_prix_id"
    PRIX_V }o--|| ARTICLE_V : "article_id"
    PRIX_V ||--|{ PRIX_P : "paliers x periodes"
    REF_ETABLISSEMENT_V }o--o| LISTE_PRIX_V : "liste_prix_defaut_id"
    REF_POSTE_V }o--o| LISTE_PRIX_V : "liste_prix_id"
    REF_SALLE_V }o--o| LISTE_PRIX_V : "zone tarifaire"
    REF_GROUPE_CLIENT_V }o--o| LISTE_PRIX_V : "liste_prix_id"
    PRESET_VENTE_V }o--o| LISTE_PRIX_V : "liste_prix_id"
    AFFECTATION_LISTE_PRIX }o--|| LISTE_PRIX_V : "liste NOMINATIVE"
    AFFECTATION_LISTE_PRIX }o--|| REF_CLIENT : "client_id (RGPD, effacable)"
    REGLE_PRIX_V ||--|{ REGLE_PRIX_CIBLE : "articles produits categories"
    REGLE_PRIX_V ||--o{ REGLE_PRIX_PORTEE : "etab canal preset groupe"
    REGLE_PRIX_V ||--o{ REGLE_PRIX_CRENEAU : "jours heures"
    REGLE_PRIX_V ||--o{ REGLE_PRIX_PALIER : "paliers"
    REGLE_PRIX_V ||--o{ REGLE_PRIX_REFERENCE : "prix de reference fige"
    REGLE_PRIX_V ||--o{ REGLE_PRIX_CODE : "coupons"
    REMISE_PREDEFINIE_V }o--o| REF_MOTIF_V : "motif_code"
    PRIX_PUBLIC_JOUR }o--|| ARTICLE_V : "historique 30 jours (C)"
    PRIX_P {
        uuid prix_id FK
        int version FK
        bigint palier_milli
        tstzrange periode
        bigint montant
    }
    LISTE_PRIX_V {
        uuid liste_prix_id PK
        text code
        text type_liste
        text base_prix "TTC HT"
        int priorite
    }
```

---

## 4. Dictionnaire des données

### 4.1 Entités

« Fisc. » : **F** = fiscale (`PARAM_FISCAL_MODIFIE`, double validation par proposition, `effet_au` obligatoire ≥ J + 1, REF § 1.5) ; **N** = non fiscale (`PARAM_MODIFIE`, effet immédiat ou `effet_au` facultatif). « Rec. » : **R** = valeurs recopiées dans la ligne de ticket ; **c** = cité (identifiant et version) ; **e** = effet recopié (montant de remise, ventilation) ; vide = ni l'un ni l'autre. Chaîne JET selon REF § 1.6 : portée assujetti → `SRV-A` ; portée établissement → `SRV-<etab>`.

| Table | Domaine (`referentiel.objet` / JET) | Rôle | Clé figée (unique en v1) | Fisc. | Rec. | Origine |
|---|---|---|---|---|---|---|
| `categorie_version` | `CATEGORIE` / `CATALOGUE` | arborescence (profondeur ≤ 4), axe `CATEGORIE` du Z | `code` | N | R (code) | MET § 2.3.1 |
| `produit_version` (+ `produit_axe`) | `PRODUIT` / `CATALOGUE` | modèle regroupant les déclinaisons ; 0 à 3 axes | `code` | N | | MET § 2.3.2 |
| `attribut_version` (+ `attribut_valeur`) | `ATTRIBUT` / `CATALOGUE` | axe de déclinaison (taille, couleur) et ses valeurs | `code` | N | | MET § 2.3.3 |
| `article_version` (+ `article_valeur_attribut`, `article_diffusion`, `article_origine_viande`) | `ARTICLE` / `CATALOGUE` | unité **vendable** ; porte la classe fiscale, l'unité, le mode de quantité, les informations consommateur | `code` | N | R, c | MET § 2.3.2, étude B § 9.1 |
| `unite_constante` | constante (migration) | liste **fermée** des unités, correspondance UN/ECE Rec. 20 | `code` | — | R (code) | CP-07, D-REF-15 |
| `code_barre_version` | `CODE_BARRE` / `CATALOGUE` | code lu → article et quantité de conditionnement | (`type_code`, `valeur`, `regle_balance_id`) | N | | MET § 2.3.4, E-09 |
| `regle_balance_version` | `REGLE_BALANCE` / `CATALOGUE` | décodage des codes GS1 à diffusion restreinte (poids, prix intégré) par établissement | (`etablissement_id`, `prefixe`) | N | c (dans la pesée) | CP-06, TECH-CAT-15 |
| `composition_version` (+ `composition_groupe`, `composition_choix`) | `COMPOSITION` / `CATALOGUE` | menu ou formule ; méthode de ventilation | `article_id` | N | e (lignes enfants ventilées) | MET § 2.3.5, D-MET-06 |
| `groupe_options_version` (+ `option_def`, `groupe_options_rattachement`) | `GROUPE_OPTIONS` / `CATALOGUE` | modificateurs et suppléments récursifs | `code` | N | e (ligne enfant si payante) | MET § 2.3.6 |
| `preset_vente_version` (+ `preset_portee`) | `PRESET_VENTE` / `PRIX` | préréglage « sur place / à emporter / livraison » : régime, liste, identification client | `code` | N | R (régime) | CP-04, F-TAR-01 |
| `grille_vente_version` (+ `grille_case`) | `GRILLE_VENTE` / `CATALOGUE` | grilles de boutons par établissement ou profil de poste | `code` | N | | F-CAT-02 |
| `media` / `media_lien` | `CATALOGUE` | images adressées par leur SHA-512 (binaire en stockage objet) | `media_hash` | N | | F-CAT-13 |
| `classe_fiscale_version` (+ `classe_fiscale_reference`) | `CLASSE_FISCALE` / `TVA` | catégorie de traitement TVA indépendante du taux | `code` | **F** | R (code, D-CAT-22) | MET § 2.4.2, étude B § 9.2 |
| `regle_tva_version` (+ `regle_tva_entree`) | `REGLE_TVA` / `TVA` | matrice totale classe × régime → code de taux, par territoire ou règle spéciale | (`portee`, `territoire_tva`, `code_speciale`) | **F** | | MET § 2.4.4 |
| `taux_tva_version` (+ `taux_tva_periode`) | `TAUX_TVA` / `TVA` | valeur datée d'un code de taux dans un territoire | (`code_taux`, `territoire_tva`) | **F** | R (taux, catégorie) | MET § 2.4.1, E-03 |
| `contribution_version` (+ `contribution_periode`) | `CONTRIBUTION` / `PRIX` | éco-participation et autres montants inclus « dont » | (`article_id`, `type_contribution`) | N | R (montant) | étude B § 5.1, D-CAT-06 |
| `emballage_consigne_version` (+ `consigne_periode`) | `CONSIGNE` / `PRIX` | consigne d'emballage réemployable (non vendable tant que D-CLO-04) | `code` | N | R (ligne `CONSIGNE`) | étude B § 5.2 |
| `liste_prix_version` (+ `liste_prix_portee`) | `LISTE_PRIX` / `PRIX` | en-tête de liste : type, base TTC/HT, priorité, portée | `code` | N | R (code, D-CAT-22) | MET § 2.5.1, CP-01, CP-03 |
| `prix_version` (+ `prix_periode`) | `PRIX` / `PRIX` | prix d'un article dans une liste : paliers × périodes | (`liste_prix_id`, `article_id`) | N | R (PU) | CP-01, CP-02 |
| `regle_prix_version` (+ `regle_prix_cible`, `_portee`, `_creneau`, `_palier`, `_reference`, `_code`) | `REGLE_PRIX` / `PRIX` | promotion automatique, happy hour, lot, coupon ; prix de référence figé | `code` | N | e + R (code, prix barré) | MET § 2.5.2, étude B § 3.4 |
| `remise_predefinie_version` | `REMISE_PREDEFINIE` / `PRIX` | remise manuelle paramétrée (bouton « −10 % personnel ») | `code` | N | e + R (code motif) | F-ENC-08, F-TAR-06 |
| `metier.affectation_liste_prix` | C | affectation d'une liste `NOMINATIVE` à un client ; effaçable | — | — | | TECH-CAT-22 |
| `metier.article_fournisseur` | C | référence fournisseur, conditionnement, coût d'achat HT | — | — | | E-06 |
| `metier.prix_public_jour` | C (dérivée) | plus bas prix public par jour, établissement, canal, article | — | — | | D-CAT-07 |
| `metier.indisponibilite` | C | rupture temporaire par établissement | — | — | | D-CAT-28 |

### 4.2 Énumérations fermées (dans `tilo-domain`, recopiées par des CHECK)

| Énumération | Valeurs | Remarques |
|---|---|---|
| `NatureArticle` | `STANDARD`, `COMPOSITION`, `OPTION`, `BON_UNIQUE`, `BON_POLYVALENT`, `RECHARGE`, `CONSIGNE`, `DEBOURS` | seules les quatre premières peuvent être actives tant que D-CLO-04 n'est pas tranchée (CHECK) |
| `NatureOperation` | `BIEN`, `SERVICE` | e-reporting TLB1 / TPS1 ; note ≥ 25 € (TECH-CAT-12) |
| `Unite` (`unite_constante`) | `PIECE` (C62), `KG` (KGM), `LITRE` (LTR), `METRE` (MTR), `METRE_CARRE` (MTK), `HEURE` (HUR) | quantités en millièmes ; Rec. 20 [à vérifier VC-12 : codes admis par les flux] |
| `ModeQuantite` | `ENTIERE`, `DECIMALE`, `PESEE`, `DUREE` | `PESEE` ⇒ `KG` ; `DUREE` ⇒ `HEURE` ; `ENTIERE` ⇒ `PIECE` |
| `RegimeConsommation` | `SUR_PLACE`, `A_EMPORTER`, `LIVRAISON`, `SANS_OBJET` | MET § 2.4.3 |
| `ConsommationClasse` | `IMMEDIATE`, `DIFFEREE`, `SANS_OBJET` | portée par la classe (D-CAT-02 a) |
| `TerritoireTva` | `METROPOLE`, `CORSE`, `DOM_GMR`, `DOM_GM` | valeurs de REF ; D-CAT-04 |
| `CodeTaux` | `NORMAL`, `INTERMEDIAIRE`, `REDUIT`, `PARTICULIER`, `SPECIFIQUE`, `ZERO`, `EXONERE`, `HORS_CHAMP`, `FRANCHISE`, `AUTOLIQUIDATION` | libellés de rang, la valeur dépend du territoire (Corse : `REDUIT` = 210, `PARTICULIER` = 90, `SPECIFIQUE` = 1300) ; les cinq derniers ⇒ taux 0 |
| `CategorieTvaUntdid` | `S`, `Z`, `E`, `AE`, `K`, `G`, `O` | UNTDID 5305 [à vérifier VC-12] |
| `TypeCode` | `GTIN` (14 chiffres, clé GS1 vérifiée, jamais un préfixe 02/20-29), `RCN` (numéro à diffusion restreinte fixe), `PLU_BALANCE` (référence d'article dans un code de balance), `INTERNE` (Code 128 ou texte) | étude B § 4.1 |
| `Canal` | `CAISSE`, `BORNE`, `PRISE_COMMANDE`, `WEB`, `PLATEFORME` | § 2.6 |
| `TypeListe` | `BASE`, `ETABLISSEMENT`, `CANAL`, `ZONE`, `PRESET`, `GROUPE_CLIENT`, `NOMINATIVE` | ordre de spécificité § 7.3 |
| `TypeRegle` | `PRIX_FIXE`, `REMISE_POURCENT`, `REMISE_MONTANT`, `N_ACHETES_M_OFFERTS`, `LOT_PRIX`, `PALIER_QUANTITE` | tout type non évalué par le moteur est refusé (étude A, P14) |
| `Allergene` | `GLUTEN`, `CRUSTACES`, `OEUFS`, `POISSONS`, `ARACHIDES`, `SOJA`, `LAIT`, `FRUITS_A_COQUE`, `CELERI`, `MOUTARDE`, `SESAME`, `SULFITES`, `LUPIN`, `MOLLUSQUES` | annexe II INCO (LEG-CAT-17) |
| `EspeceViande` | `BOVIN`, `PORCIN`, `OVIN`, `VOLAILLE` | LEG-CAT-18 |
| `TypeContribution` | `ECO_DEEE`, `ECO_AMEUBLEMENT`, `ECO_AUTRE_REP` | incluse dans le TTC et la base de TVA (LEG-CAT-15) |
| `MethodeVentilation` | `PRORATA_PRIX_CARTE`, `POIDS_FIXES` | D-MET-06 c) ; `PRORATA_COUT_REVIENT` réservé (D-CAT-25) |

### 4.3 Attributs principaux de l'article

| Attribut | Type SQL | Contrainte | Rec. | Source |
|---|---|---|---|---|
| `code` | `referentiel.code` | figé, unique | R (D-MET-05) | MET |
| `produit_id`, `categorie_id` | `UUID → objet` | obligatoires | catégorie : code recopié | MET |
| `libelle` | `referentiel.libelle` ≤ 80 | français, NFC, non vide | **R** | LEG-CAT-13, LNE exig. 3 |
| `libelle_ticket` | `texte_nfc` ≤ 32 | compréhensible, pas un code seul | R si présent | étude B § 3.5 |
| `nature`, `nature_operation` | `TEXT` | § 4.2 | R (nature d'opération, D-CAT-01) | MET, étude B |
| `classe_fiscale_id` | `UUID` | classe active (contrôle de la matrice) | R (code de classe, D-CAT-22) | TECH-CAT-01 |
| `unite`, `mode_quantite` | `TEXT` | cohérence (CHECK) | R (unité) | MET |
| `prix_libre`, `prix_min` | `BOOLEAN`, `centimes` | `prix_min ≥ 0` | | MET |
| `contenu_net_milli`, `unite_mesure`, `contenu_net_egoutte_milli`, `prix_mesure_exempte` | `BIGINT`, `TEXT`, `BIGINT`, `BOOLEAN` | > 0 si présent | | LEG-CAT-09 (prix à l'unité de mesure, calculé) |
| `alcool`, `titre_alcoometrique_cbp`, `groupe_boisson`, `controle_age` | `BOOLEAN`, `INTEGER` (centièmes de % vol.), `TEXT`, `BOOLEAN` | alcool ⇒ titre et contrôle d'âge ; cohérence avec la classe | | LEG-CAT-16, TECH-CAT-05 |
| `perissable` | `BOOLEAN` | | | exception L. 112-1-1 |
| `allergenes`, `traces` | `TEXT[]` | sous-ensemble des 14 codes | | LEG-CAT-17 |
| `consigne_id` | `UUID` | | ligne `CONSIGNE` si D-CLO-04 | étude B § 5.2 |
| `suivi_stock`, `contenance_milli` | `BOOLEAN`, `BIGINT` | | | MET § 2.13 |
| `poste_preparation_id` | `UUID` | surcharge du routage REF | | MET |
| `diffusion` | `TEXT` | `TOUS` ou `RESTREINTE` (lignes `article_diffusion`) | | § 2.6 |
| `extensions` | `JSONB` | description longue, valeurs nutritionnelles, mentions libres | | REF § 1.2 |

---

## 5. DDL PostgreSQL (serveur, catalogue maître)

Conventions : PostgreSQL 18, une base par assujetti, rôles `caisse_owner` / `caisse_migration` / `caisse_app` / `caisse_lecture` / `caisse_metier` (MS § 3.6, IN § 3.2, REF § 5.1). Ce DDL **complète** MS § 3.6 et REF § 5 : il **remplace** la définition de `referentiel.article_version` de MS § 3.6 (E-01, E-02) et les tables `taux_tva_version` et `regle_prix_version` annoncées par MS § 3.5 règle 8. Il est exécuté par la migration signée (`caisse.migration = on`, IN § 3.4).

### 5.1 Prérequis, domaines et constantes

```sql
-- btree_gist : module contrib de PostgreSQL (licence PostgreSQL, permissive), requis par les
-- contraintes d'exclusion mêlant égalité (uuid, integer, text) et chevauchement de périodes.
CREATE EXTENSION IF NOT EXISTS btree_gist;

-- Domaines propres au catalogue (les domaines sha512, code, texte_nfc, libelle, centimes, bp sont ceux de REF § 5.1)
CREATE DOMAIN referentiel.montant_pos    AS BIGINT  CHECK (VALUE BETWEEN 0 AND 9007199254740991);   -- ≤ 2^53 − 1 (MS § 4.1)
CREATE DOMAIN referentiel.quantite_milli AS BIGINT  CHECK (VALUE BETWEEN 0 AND 9007199254740991);
CREATE DOMAIN referentiel.territoire_tva AS TEXT    CHECK (VALUE IN ('METROPOLE','CORSE','DOM_GMR','DOM_GM'));  -- = REF
CREATE DOMAIN referentiel.regime_conso   AS TEXT    CHECK (VALUE IN ('SUR_PLACE','A_EMPORTER','LIVRAISON','SANS_OBJET'));
CREATE DOMAIN referentiel.canal          AS TEXT    CHECK (VALUE IN ('CAISSE','BORNE','PRISE_COMMANDE','WEB','PLATEFORME'));
CREATE DOMAIN referentiel.code_taux      AS TEXT    CHECK (VALUE IN ('NORMAL','INTERMEDIAIRE','REDUIT','PARTICULIER',
                                           'SPECIFIQUE','ZERO','EXONERE','HORS_CHAMP','FRANCHISE','AUTOLIQUIDATION'));
CREATE DOMAIN referentiel.couleur        AS TEXT    CHECK (VALUE ~ '^#[0-9A-F]{6}$');
CREATE DOMAIN referentiel.pays           AS TEXT    CHECK (VALUE ~ '^[A-Z]{2}$');            -- ISO 3166-1 alpha-2

-- Liste fermée des 14 allergènes (annexe II du règlement (UE) 1169/2011)
CREATE FUNCTION referentiel.allergenes_valides(a TEXT[]) RETURNS BOOLEAN LANGUAGE sql IMMUTABLE AS $$
  SELECT a <@ ARRAY['GLUTEN','CRUSTACES','OEUFS','POISSONS','ARACHIDES','SOJA','LAIT','FRUITS_A_COQUE',
                    'CELERI','MOUTARDE','SESAME','SULFITES','LUPIN','MOLLUSQUES']::TEXT[]
$$;

-- Clé de contrôle GS1 (modulo 10) d'un GTIN normalisé sur 14 chiffres
CREATE FUNCTION referentiel.gtin14_valide(v TEXT) RETURNS BOOLEAN LANGUAGE sql IMMUTABLE AS $$
  SELECT v ~ '^[0-9]{14}$'
     AND (10 - (SELECT sum(substr(v, i, 1)::INT * CASE WHEN i % 2 = 1 THEN 3 ELSE 1 END)
                  FROM generate_series(1, 13) AS i) % 10) % 10 = substr(v, 14, 1)::INT
$$;
-- Numéro à diffusion restreinte (préfixes GS1 02 et 20 à 29) : jamais un GTIN (étude B § 4.1)
-- Forme 14 chiffres d'un EAN-13 « 02… » = « 002… » ; « 2x… » = « 02x… ».
CREATE FUNCTION referentiel.est_rcn(v TEXT) RETURNS BOOLEAN LANGUAGE sql IMMUTABLE AS $$
  SELECT v ~ '^(002|02)[0-9]+$' AND length(v) = 14
$$;  -- [à vérifier VC-04 : préfixes 04 et 98-99 (coupons, usage interne) à ajouter selon la table GS1 France]

-- Unités (CAT propriétaire, D-REF-15 a ; liste fermée CP-07)
CREATE TABLE referentiel.unite_constante (
  code        TEXT PRIMARY KEY CHECK (code IN ('PIECE','KG','LITRE','METRE','METRE_CARRE','HEURE')),
  code_rec20  TEXT NOT NULL UNIQUE,                  -- UN/ECE recommandation 20
  libelle     referentiel.libelle NOT NULL,
  symbole     TEXT NOT NULL,
  decimale    BOOLEAN NOT NULL                       -- quantité décimale admise
);
INSERT INTO referentiel.unite_constante VALUES
  ('PIECE','C62','pièce','u',false), ('KG','KGM','kilogramme','kg',true), ('LITRE','LTR','litre','l',true),
  ('METRE','MTR','mètre','m',true), ('METRE_CARRE','MTK','mètre carré','m²',true), ('HEURE','HUR','heure','h',true);
-- Toute modification de cette constante = migration signée + JET MIGRATION_SCHEMA (comme REF § 5.4).
```

### 5.2 Fonctions et triggers génériques propres au catalogue

```sql
-- Une ligne fille n'est insérable que dans la transaction qui a inséré sa version parente.
-- TG_ARGV[0] = table de versions parente, TG_ARGV[1] = colonne d'identité (commune parent / fille)
CREATE FUNCTION referentiel.enfant_meme_tx() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE idval TEXT; tx xid8;
BEGIN
  EXECUTE format('SELECT ($1).%I::text', TG_ARGV[1]) INTO idval USING NEW;
  EXECUTE format('SELECT tx_id FROM referentiel.%I WHERE %I::text = $1 AND version = $2',
                 TG_ARGV[0], TG_ARGV[1]) INTO tx USING idval, NEW.version;
  IF tx IS NULL THEN
    RAISE EXCEPTION 'I-CAT-02 : version parente %.% v% introuvable', TG_ARGV[0], idval, NEW.version;
  END IF;
  IF tx <> pg_current_xact_id() THEN
    RAISE EXCEPTION 'I-CAT-02 : ajout tardif d''une ligne fille à %.% v% interdit', TG_ARGV[0], idval, NEW.version;
  END IF;
  RETURN NEW;
END $$;

-- Non-rétroactivité (I-CAT-06) : une période commence au plus tôt à l'effet de sa version.
-- TG_ARGV[0] = table parente, TG_ARGV[1] = colonne d'identité, TG_ARGV[2] = 'instant' | 'date'
CREATE FUNCTION referentiel.periode_apres_effet() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE idval TEXT; vd TIMESTAMPTZ; ea DATE; bas_instant TIMESTAMPTZ; bas_date DATE;
BEGIN
  EXECUTE format('SELECT ($1).%I::text', TG_ARGV[1]) INTO idval USING NEW;
  EXECUTE format('SELECT valide_depuis, effet_au FROM referentiel.%I WHERE %I::text = $1 AND version = $2',
                 TG_ARGV[0], TG_ARGV[1]) INTO vd, ea USING idval, NEW.version;
  IF TG_ARGV[2] = 'instant' THEN
    EXECUTE 'SELECT lower(($1).periode)' INTO bas_instant USING NEW;
    IF bas_instant < vd THEN
      RAISE EXCEPTION 'I-CAT-06 : période antérieure à la publication (%) dans %', vd, TG_TABLE_NAME;
    END IF;
  ELSE
    EXECUTE 'SELECT lower(($1).periode)' INTO bas_date USING NEW;
    IF bas_date < coalesce(ea, (vd AT TIME ZONE 'Europe/Paris')::date) THEN
      RAISE EXCEPTION 'I-CAT-06 : période antérieure à l''effet (%) dans %', ea, TG_TABLE_NAME;
    END IF;
  END IF;
  RETURN NEW;
END $$;

-- Pose des triggers d'une table fille (appelé par la migration)
CREATE FUNCTION referentiel.installer_enfant(t TEXT, parent TEXT, idcol TEXT, periode TEXT DEFAULT NULL)
RETURNS void LANGUAGE plpgsql AS $$
BEGIN
  EXECUTE format('CREATE TRIGGER t_no_upd_del BEFORE UPDATE OR DELETE ON referentiel.%I
                  FOR EACH ROW EXECUTE FUNCTION fiscal.interdit()', t);
  EXECUTE format('CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON referentiel.%I
                  FOR EACH STATEMENT EXECUTE FUNCTION fiscal.interdit()', t);
  EXECUTE format('CREATE TRIGGER t_meme_tx BEFORE INSERT ON referentiel.%I
                  FOR EACH ROW EXECUTE FUNCTION referentiel.enfant_meme_tx(%L, %L)', t, parent, idcol);
  IF periode IS NOT NULL THEN
    EXECUTE format('CREATE TRIGGER t_periode BEFORE INSERT ON referentiel.%I
                    FOR EACH ROW EXECUTE FUNCTION referentiel.periode_apres_effet(%L, %L, %L)',
                   t, parent, idcol, periode);
  END IF;
  EXECUTE format('REVOKE UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER ON referentiel.%I FROM PUBLIC, caisse_app, caisse_metier', t);
  EXECUTE format('GRANT SELECT, INSERT ON referentiel.%I TO caisse_app', t);
  EXECUTE format('GRANT SELECT ON referentiel.%I TO caisse_lecture, caisse_metier', t);
END $$;

-- Gabarit des périodes : non vides, bornées à gauche, borne gauche incluse
-- (répété en CHECK dans chaque table de périodes : CHECK (NOT isempty(periode) AND NOT lower_inf(periode)
--  AND lower_inc(periode) AND (upper_inf(periode) OR NOT upper_inc(periode))))
```

### 5.3 Catalogue : catégories, produits, attributs, articles

```sql
CREATE TABLE referentiel.categorie_version (
  categorie_id        UUID NOT NULL REFERENCES referentiel.objet,
  code                referentiel.code NOT NULL,                 -- figé ; recopié (axe CATEGORIE du Z)
  libelle             referentiel.libelle NOT NULL CHECK (length(libelle) <= 80),
  parent_id           UUID REFERENCES referentiel.objet,
  ordre               SMALLINT NOT NULL DEFAULT 0,
  couleur             referentiel.couleur,
  icone_media_hash    referentiel.sha512,
  classe_fiscale_proposee_id UUID REFERENCES referentiel.objet,  -- proposée à la création d'article, jamais lue à la vente
  compte_comptable_id UUID REFERENCES referentiel.objet,         -- REF
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (categorie_id, version),
  CHECK (parent_id IS DISTINCT FROM categorie_id)
);
CREATE UNIQUE INDEX categorie_code_unique ON referentiel.categorie_version (code) WHERE version = 1;
CREATE INDEX categorie_parent ON referentiel.categorie_version (parent_id);
SELECT referentiel.installer_version('categorie_version', 'categorie_id', 'CATEGORIE', ARRAY['code'], 'non');
-- Absence de cycle et profondeur ≤ 4 : contrôlées en Rust avant insertion et par la tâche périodique (I-CAT-10).

CREATE TABLE referentiel.attribut_version (
  attribut_id  UUID NOT NULL REFERENCES referentiel.objet,
  code         referentiel.code NOT NULL,
  libelle      referentiel.libelle NOT NULL,                   -- « Taille »
  tx_id        xid8 NOT NULL DEFAULT pg_current_xact_id(),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (attribut_id, version)
);
CREATE UNIQUE INDEX attribut_code_unique ON referentiel.attribut_version (code) WHERE version = 1;
SELECT referentiel.installer_version('attribut_version', 'attribut_id', 'ATTRIBUT', ARRAY['code'], 'non');

CREATE TABLE referentiel.attribut_valeur (
  attribut_id    UUID NOT NULL,
  version        INTEGER NOT NULL,
  valeur_id      UUID NOT NULL,                                 -- stable d'une version à l'autre
  code           referentiel.code NOT NULL,
  libelle        referentiel.libelle NOT NULL,                  -- « L », « Bleu »
  ordre          SMALLINT NOT NULL DEFAULT 0,
  supplement_ttc referentiel.centimes,                          -- aide à la génération des déclinaisons seulement
  PRIMARY KEY (attribut_id, version, valeur_id),
  UNIQUE (attribut_id, version, code),
  FOREIGN KEY (attribut_id, version) REFERENCES referentiel.attribut_version
);
SELECT referentiel.installer_enfant('attribut_valeur', 'attribut_version', 'attribut_id');

CREATE TABLE referentiel.produit_version (
  produit_id    UUID NOT NULL REFERENCES referentiel.objet,
  code          referentiel.code NOT NULL,
  libelle       referentiel.libelle NOT NULL CHECK (length(libelle) <= 80),
  categorie_id  UUID NOT NULL REFERENCES referentiel.objet,
  marque        referentiel.texte_nfc CHECK (length(marque) <= 80),
  tx_id         xid8 NOT NULL DEFAULT pg_current_xact_id(),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (produit_id, version)
);
CREATE UNIQUE INDEX produit_code_unique ON referentiel.produit_version (code) WHERE version = 1;
CREATE INDEX produit_categorie ON referentiel.produit_version (categorie_id);
SELECT referentiel.installer_version('produit_version', 'produit_id', 'PRODUIT', ARRAY['code'], 'non');

CREATE TABLE referentiel.produit_axe (
  produit_id   UUID NOT NULL,
  version      INTEGER NOT NULL,
  rang         SMALLINT NOT NULL CHECK (rang BETWEEN 1 AND 3),
  attribut_id  UUID NOT NULL REFERENCES referentiel.objet,
  PRIMARY KEY (produit_id, version, rang),
  UNIQUE (produit_id, version, attribut_id),
  FOREIGN KEY (produit_id, version) REFERENCES referentiel.produit_version
);
SELECT referentiel.installer_enfant('produit_axe', 'produit_version', 'produit_id');

CREATE TABLE referentiel.article_version (
  article_id            UUID NOT NULL REFERENCES referentiel.objet,
  code                  referentiel.code NOT NULL,               -- figé, jamais réattribué
  produit_id            UUID NOT NULL REFERENCES referentiel.objet,
  categorie_id          UUID NOT NULL REFERENCES referentiel.objet,
  libelle               referentiel.libelle NOT NULL CHECK (length(libelle) <= 80),   -- français, recopié
  libelle_ticket        referentiel.texte_nfc CHECK (length(libelle_ticket) BETWEEN 1 AND 32),
  nature                TEXT NOT NULL CHECK (nature IN ('STANDARD','COMPOSITION','OPTION','BON_UNIQUE',
                          'BON_POLYVALENT','RECHARGE','CONSIGNE','DEBOURS')),
  nature_operation      TEXT NOT NULL CHECK (nature_operation IN ('BIEN','SERVICE')),
  classe_fiscale_id     UUID NOT NULL REFERENCES referentiel.objet,
  unite                 TEXT NOT NULL REFERENCES referentiel.unite_constante,
  mode_quantite         TEXT NOT NULL CHECK (mode_quantite IN ('ENTIERE','DECIMALE','PESEE','DUREE')),
  prix_libre            BOOLEAN NOT NULL DEFAULT false,
  prix_min              referentiel.montant_pos,
  contenu_net_milli     referentiel.quantite_milli CHECK (contenu_net_milli > 0),
  unite_mesure          TEXT REFERENCES referentiel.unite_constante,   -- base du prix à l'unité de mesure
  contenu_net_egoutte_milli referentiel.quantite_milli CHECK (contenu_net_egoutte_milli > 0),
  prix_mesure_exempte   BOOLEAN NOT NULL DEFAULT false,
  alcool                BOOLEAN NOT NULL DEFAULT false,
  titre_alcoometrique_cbp INTEGER CHECK (titre_alcoometrique_cbp BETWEEN 0 AND 10000),  -- 12,5 % vol. = 1250
  groupe_boisson        TEXT CHECK (groupe_boisson IN ('GROUPE_1','GROUPE_3','GROUPE_4','GROUPE_5')),  -- [à vérifier VC-08]
  controle_age          BOOLEAN NOT NULL DEFAULT false,
  perissable            BOOLEAN NOT NULL DEFAULT false,
  allergenes            TEXT[] NOT NULL DEFAULT '{}' CHECK (referentiel.allergenes_valides(allergenes)),
  traces                TEXT[] NOT NULL DEFAULT '{}' CHECK (referentiel.allergenes_valides(traces)),
  consigne_id           UUID REFERENCES referentiel.objet,
  suivi_stock           BOOLEAN NOT NULL DEFAULT false,
  contenance_milli      referentiel.quantite_milli CHECK (contenance_milli > 0),
  poste_preparation_id  UUID REFERENCES referentiel.objet,       -- REF ; surcharge du routage
  diffusion             TEXT NOT NULL DEFAULT 'TOUS' CHECK (diffusion IN ('TOUS','RESTREINTE')),
  tx_id                 xid8 NOT NULL DEFAULT pg_current_xact_id(),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (article_id, version),
  -- Cohérence unité / mode de quantité
  CHECK (mode_quantite <> 'PESEE'   OR unite = 'KG'),
  CHECK (mode_quantite <> 'DUREE'   OR unite = 'HEURE'),
  CHECK (mode_quantite <> 'ENTIERE' OR unite = 'PIECE'),
  CHECK (nature <> 'COMPOSITION'    OR (mode_quantite = 'ENTIERE' AND NOT prix_libre)),
  CHECK ((contenu_net_milli IS NULL) = (unite_mesure IS NULL)),
  -- Alcool (TECH-CAT-05, TECH-CAT-17) ; cohérence avec la classe BOISSON_ALCOOLIQUE contrôlée en Rust (I-CAT-14)
  CHECK (NOT alcool OR (titre_alcoometrique_cbp IS NOT NULL AND controle_age)),
  CHECK (alcool OR titre_alcoometrique_cbp IS NULL),
  -- Natures hors chiffre d'affaires non activables tant que D-CLO-04 n'est pas tranchée (défense en profondeur, MET § 2.3.2)
  CHECK (NOT actif OR nature IN ('STANDARD','COMPOSITION','OPTION','BON_UNIQUE'))
);
CREATE UNIQUE INDEX article_code_unique ON referentiel.article_version (code) WHERE version = 1;
CREATE INDEX article_produit   ON referentiel.article_version (produit_id);
CREATE INDEX article_categorie ON referentiel.article_version (categorie_id);
CREATE INDEX article_classe    ON referentiel.article_version (classe_fiscale_id);
CREATE INDEX article_allergenes ON referentiel.article_version USING gin (allergenes);
SELECT referentiel.installer_version('article_version', 'article_id', 'ARTICLE', ARRAY['code'], 'non');

CREATE TABLE referentiel.article_valeur_attribut (
  article_id   UUID NOT NULL,
  version      INTEGER NOT NULL,
  attribut_id  UUID NOT NULL REFERENCES referentiel.objet,
  valeur_id    UUID NOT NULL,
  PRIMARY KEY (article_id, version, attribut_id),
  FOREIGN KEY (article_id, version) REFERENCES referentiel.article_version
);
SELECT referentiel.installer_enfant('article_valeur_attribut', 'article_version', 'article_id');
-- Une valeur par axe du produit et combinaison unique par produit : contrôle Rust (I-CAT-11).

CREATE TABLE referentiel.article_diffusion (
  article_id        UUID NOT NULL,
  version           INTEGER NOT NULL,
  rang              SMALLINT NOT NULL CHECK (rang >= 1),
  etablissement_id  UUID REFERENCES referentiel.objet,           -- NULL = tous
  canal             referentiel.canal,                            -- NULL = tous
  PRIMARY KEY (article_id, version, rang),
  UNIQUE NULLS NOT DISTINCT (article_id, version, etablissement_id, canal),
  FOREIGN KEY (article_id, version) REFERENCES referentiel.article_version
);
SELECT referentiel.installer_enfant('article_diffusion', 'article_version', 'article_id');

CREATE TABLE referentiel.article_origine_viande (
  article_id      UUID NOT NULL,
  version         INTEGER NOT NULL,
  rang            SMALLINT NOT NULL CHECK (rang >= 1),
  espece          TEXT NOT NULL CHECK (espece IN ('BOVIN','PORCIN','OVIN','VOLAILLE')),
  pays_naissance  referentiel.pays,
  pays_elevage    referentiel.pays,
  pays_abattage   referentiel.pays,
  PRIMARY KEY (article_id, version, rang),
  FOREIGN KEY (article_id, version) REFERENCES referentiel.article_version
);
SELECT referentiel.installer_enfant('article_origine_viande', 'article_version', 'article_id');
-- La mention affichée (« Origine : France » ou « Né et élevé : … ; abattu : … ») est générée en Rust (TECH-CAT-19).

-- Médias adressés par leur contenu (binaire en stockage objet) ; insertion unique, immuables par nature
CREATE TABLE referentiel.media (
  media_hash  referentiel.sha512 PRIMARY KEY,
  type_mime   TEXT NOT NULL CHECK (type_mime IN ('image/webp','image/png','image/jpeg','image/avif')),
  octets      INTEGER NOT NULL CHECK (octets BETWEEN 1 AND 5242880),
  largeur     SMALLINT NOT NULL CHECK (largeur > 0),
  hauteur     SMALLINT NOT NULL CHECK (hauteur > 0),
  depose_le   TIMESTAMPTZ NOT NULL DEFAULT now(),
  depose_par  UUID NOT NULL
);
CREATE TABLE referentiel.media_lien (                           -- fille de produit_version ou article_version
  objet_id    UUID NOT NULL REFERENCES referentiel.objet,
  version     INTEGER NOT NULL,
  rang        SMALLINT NOT NULL CHECK (rang >= 1),
  media_hash  referentiel.sha512 NOT NULL REFERENCES referentiel.media,
  role        TEXT NOT NULL CHECK (role IN ('PRINCIPALE','GALERIE','PICTOGRAMME')),
  texte_alternatif referentiel.texte_nfc CHECK (length(texte_alternatif) <= 200),   -- accessibilité (F-ACC)
  PRIMARY KEY (objet_id, version, rang)
);
-- media et media_lien : t_no_upd_del / t_no_trunc ; media_lien : contrôle Rust de l'existence de la version parente
-- dans la même transaction (objet de deux tables possibles, pas de clé étrangère composite).
```

### 5.3 bis Portée d'établissements des articles (MVP, D-CAT-31)

Besoin : un assujetti qui exploite plusieurs établissements de natures différentes (épicerie `EPIC`, pizzeria `PIZZ`) a un **catalogue maître unique** (§ 2.6) ; un article de l'épicerie tarifé dans la liste `BASE` ne doit apparaître ni à la borne ni dans la grille de la pizzeria, et ne doit pas pouvoir y être saisi.

**Modèle.** La version d'article porte une **portée d'établissements** : liste de codes d'établissement (`[A-Z0-9]{1,16}`, triés, sans doublon) ; **vide = tous les établissements**. C'est le sous-ensemble MVP de `article_diffusion` (§ 5.3) limité aux établissements ; la diffusion par canal reste à faire.

| Élément | Règle |
|---|---|
| Canon | champ `etablissements` de `ContenuArticle` (`REF_VERSION`), **omis quand il est vide** : les canons existants sont inchangés ; une portée non vide est couverte par `hash_contenu`, la racine du jeu et le JET `REFERENTIEL_PUBLIE` doublement signé (`canon_v = 1` non figé, `CANON_V_FIGE = false`) |
| Versionnement | ajout seul : réserver un article, élargir ou lever sa portée = **nouvelle version** (JET `PARAM_MODIFIE`), avec date d'effet programmable (§ 2.3) |
| Serveur (DDL) | migration `0006_portee_articles.sql` : table fille `referentiel.article_etablissement (article_id, version, etablissement)`, colonne **dérivée** du canon insérée dans la transaction de sa version (I-CAT-02), triggers d'interdiction `UPDATE` / `DELETE` / `TRUNCATE`, droits `SELECT, INSERT` |
| Règle normative | **une seule** fonction, `tilo_referentiel::modele::portee_vise(portee, etab)` ; `JeuCatalogue::article_vendable(code, etab, t, D)` l'applique à la version d'article en vigueur (§ 2.3) ; l'instantané (`InstantaneCalcule::verifier_portee`) l'applique à la sélection de l'instant, et la traduit exactement en `Diffusion::Restreinte` pour `tilo-domain` (§ 7.3 étape 0 : `NonDiffuse`) |
| Publication (§ 6.3) | le jeu d'un établissement **ne contient pas** un article dont aucune version retenue (en vigueur ou future) ne le vise, ni les séries de prix de cet article ; un article réservé à partir d'une date future reste publié jusque-là et bascule hors ligne à sa date |
| Poste | grille filtrée et saisie refusée (`HorsPortee`) par `tilo-poste-noyau` ; le cache local (`ref_version`) stocke les canons, sans changement de schéma |
| Borne | même chemin que le poste (TECH-RES-03) ; le contournement par les listes de prix (`portees_prix_articles`) est supprimé |
| Gestion | back-office (champ « Réservé aux établissements ») ; MCP : paramètre `etablissements` d'`article_creer` / `article_modifier`, et `categorie_reserver` (catégorie par code, UUID ou préfixe `EP_*`, sous-catégories comprises) pour réserver en lot, piloté par l'IA, sans validation ligne à ligne ; import JSON : champ `etablissements` de la version |

Exigences : LEG-INALT-01 (ajout seul), sécurisation du contenu du référentiel signé (CLAUDE.md règle 10 : à signaler pour la justification fiscale), TECH-RES-03.

### 5.4 Codes-barres et règles de balance

```sql
CREATE TABLE referentiel.regle_balance_version (
  regle_balance_id  UUID NOT NULL REFERENCES referentiel.objet,
  etablissement_id  UUID REFERENCES referentiel.objet,           -- NULL = tous les établissements
  libelle           referentiel.libelle NOT NULL,
  prefixe           TEXT NOT NULL CHECK (prefixe ~ '^(02|2[0-9])$'),
  nature            TEXT NOT NULL CHECK (nature IN ('POIDS','PRIX','QUANTITE')),
  pos_plu           SMALLINT NOT NULL CHECK (pos_plu BETWEEN 3 AND 12),     -- positions 1-based dans l'EAN-13
  long_plu          SMALLINT NOT NULL CHECK (long_plu BETWEEN 1 AND 6),
  pos_valeur        SMALLINT NOT NULL CHECK (pos_valeur BETWEEN 3 AND 12),
  long_valeur       SMALLINT NOT NULL CHECK (long_valeur BETWEEN 1 AND 6),
  decimales         SMALLINT NOT NULL CHECK (decimales BETWEEN 0 AND 3),
  unite_valeur      TEXT NOT NULL CHECK (unite_valeur IN ('GRAMME','CENTIME','PIECE')),
  cle_valeur        BOOLEAN NOT NULL DEFAULT false,               -- chiffre de contrôle interne de la valeur
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (regle_balance_id, version),
  CHECK (pos_plu + long_plu - 1 <= 12 AND pos_valeur + long_valeur - 1 <= 12),
  CHECK (pos_plu + long_plu <= pos_valeur OR pos_valeur + long_valeur <= pos_plu),     -- pas de recouvrement
  CHECK ((nature = 'POIDS') = (unite_valeur = 'GRAMME') AND (nature = 'PRIX') = (unite_valeur = 'CENTIME'))
);
CREATE UNIQUE INDEX regle_balance_unique ON referentiel.regle_balance_version
  (etablissement_id, prefixe) NULLS NOT DISTINCT WHERE version = 1;
SELECT referentiel.installer_version('regle_balance_version', 'regle_balance_id', 'REGLE_BALANCE',
                                     ARRAY['etablissement_id','prefixe'], 'non');
-- Un préfixe global (etablissement_id NULL) et un préfixe local identiques : refusés en Rust (I-CAT-13).

CREATE TABLE referentiel.code_barre_version (
  code_barre_id     UUID NOT NULL REFERENCES referentiel.objet,
  type_code         TEXT NOT NULL CHECK (type_code IN ('GTIN','RCN','PLU_BALANCE','INTERNE')),
  valeur            TEXT NOT NULL,
  regle_balance_id  UUID REFERENCES referentiel.objet,            -- PLU_BALANCE seulement
  symbologie        TEXT CHECK (symbologie IN ('EAN13','EAN8','UPCA','ITF14','GS1_128','GS1_DATABAR',
                      'GS1_DATAMATRIX','QR_GS1_DL','CODE128','CODE39','QR')),   -- informatif (impression d'étiquettes)
  article_id        UUID NOT NULL REFERENCES referentiel.objet,    -- article désigné par cette version
  quantite_milli    referentiel.quantite_milli NOT NULL DEFAULT 1000 CHECK (quantite_milli > 0),  -- lot de 6 = 6000
  principal         BOOLEAN NOT NULL DEFAULT false,                -- étiquetage, GTIN exporté en BT-157
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (code_barre_id, version),
  CHECK (type_code <> 'GTIN'        OR (referentiel.gtin14_valide(valeur) AND NOT referentiel.est_rcn(valeur))),
  CHECK (type_code <> 'RCN'         OR (valeur ~ '^[0-9]{14}$' AND referentiel.est_rcn(valeur))),
  CHECK (type_code <> 'PLU_BALANCE' OR (valeur ~ '^[0-9]{1,6}$' AND regle_balance_id IS NOT NULL)),
  CHECK (type_code =  'PLU_BALANCE' OR regle_balance_id IS NULL),
  CHECK (type_code <> 'INTERNE'     OR valeur ~ '^[!-~]{1,48}$')
);
CREATE UNIQUE INDEX code_barre_unique ON referentiel.code_barre_version
  (type_code, valeur, regle_balance_id) NULLS NOT DISTINCT WHERE version = 1;
CREATE INDEX code_barre_article ON referentiel.code_barre_version (article_id);
SELECT referentiel.installer_version('code_barre_version', 'code_barre_id', 'CODE_BARRE',
                                     ARRAY['type_code','valeur','regle_balance_id'], 'non');
-- Au plus un code principal actif par article : contrôle Rust (I-CAT-12).
```

### 5.5 Compositions, options, préréglages, grilles

```sql
CREATE TABLE referentiel.composition_version (
  composition_id        UUID NOT NULL REFERENCES referentiel.objet,
  article_id            UUID NOT NULL REFERENCES referentiel.objet,   -- article parent de nature COMPOSITION
  methode_ventilation   TEXT NOT NULL CHECK (methode_ventilation IN ('PRORATA_PRIX_CARTE','POIDS_FIXES')),
  justification_methode referentiel.texte_nfc CHECK (length(justification_methode) <= 500),  -- LEG-CAT-06
  tx_id                 xid8 NOT NULL DEFAULT pg_current_xact_id(),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (composition_id, version)
);
CREATE UNIQUE INDEX composition_article_unique ON referentiel.composition_version (article_id) WHERE version = 1;
SELECT referentiel.installer_version('composition_version', 'composition_id', 'COMPOSITION', ARRAY['article_id'], 'non');

CREATE TABLE referentiel.composition_groupe (
  composition_id  UUID NOT NULL,
  version         INTEGER NOT NULL,
  groupe_num      SMALLINT NOT NULL CHECK (groupe_num >= 1),
  libelle         referentiel.libelle NOT NULL,
  min_choix       SMALLINT NOT NULL CHECK (min_choix >= 0),
  max_choix       SMALLINT NOT NULL CHECK (max_choix BETWEEN 1 AND 20),
  PRIMARY KEY (composition_id, version, groupe_num),
  CHECK (min_choix <= max_choix),
  FOREIGN KEY (composition_id, version) REFERENCES referentiel.composition_version
);
SELECT referentiel.installer_enfant('composition_groupe', 'composition_version', 'composition_id');

CREATE TABLE referentiel.composition_choix (
  composition_id     UUID NOT NULL,
  version            INTEGER NOT NULL,
  groupe_num         SMALLINT NOT NULL,
  choix_num          SMALLINT NOT NULL CHECK (choix_num >= 1),
  article_id         UUID NOT NULL REFERENCES referentiel.objet,   -- composant (jamais une COMPOSITION)
  quantite_milli     referentiel.quantite_milli NOT NULL DEFAULT 1000 CHECK (quantite_milli > 0),
  supplement_ttc     referentiel.montant_pos NOT NULL DEFAULT 0,  -- ajouté au prix du menu, porté par le composant
  poids_ventilation  referentiel.montant_pos CHECK (poids_ventilation > 0),  -- obligatoire si POIDS_FIXES (Rust)
  par_defaut         BOOLEAN NOT NULL DEFAULT false,
  PRIMARY KEY (composition_id, version, groupe_num, choix_num),
  FOREIGN KEY (composition_id, version, groupe_num) REFERENCES referentiel.composition_groupe
);
SELECT referentiel.installer_enfant('composition_choix', 'composition_version', 'composition_id');
-- Contrôles Rust à la publication (I-CAT-15) : composants actifs, de nature STANDARD ou OPTION, avec classe fiscale
-- active ; Σ poids > 0 pour toute combinaison minimale ; pas de menu dans un menu ; pour PRORATA_PRIX_CARTE,
-- chaque composant a un prix résoluble dans la liste BASE.

CREATE TABLE referentiel.groupe_options_version (
  groupe_options_id  UUID NOT NULL REFERENCES referentiel.objet,
  code               referentiel.code NOT NULL,
  libelle            referentiel.libelle NOT NULL,
  min_choix          SMALLINT NOT NULL CHECK (min_choix >= 0),
  max_choix          SMALLINT NOT NULL CHECK (max_choix BETWEEN 1 AND 20),
  gratuits           SMALLINT NOT NULL DEFAULT 0 CHECK (gratuits >= 0),   -- choix offerts avant facturation
  tx_id              xid8 NOT NULL DEFAULT pg_current_xact_id(),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (groupe_options_id, version),
  CHECK (min_choix <= max_choix AND gratuits <= max_choix)
);
CREATE UNIQUE INDEX groupe_options_code_unique ON referentiel.groupe_options_version (code) WHERE version = 1;
SELECT referentiel.installer_version('groupe_options_version', 'groupe_options_id', 'GROUPE_OPTIONS', ARRAY['code'], 'non');

CREATE TABLE referentiel.option_def (
  groupe_options_id  UUID NOT NULL,
  version            INTEGER NOT NULL,
  option_num         SMALLINT NOT NULL CHECK (option_num >= 1),
  libelle            referentiel.libelle NOT NULL CHECK (length(libelle) <= 80),
  article_id         UUID REFERENCES referentiel.objet,      -- NULL = précision gratuite ; sinon article OPTION (prix par les listes)
  sous_groupe_id     UUID REFERENCES referentiel.objet,      -- imbrication ≤ 3, sans cycle (Rust, I-CAT-16)
  ordre              SMALLINT NOT NULL DEFAULT 0,
  PRIMARY KEY (groupe_options_id, version, option_num),
  FOREIGN KEY (groupe_options_id, version) REFERENCES referentiel.groupe_options_version
);
SELECT referentiel.installer_enfant('option_def', 'groupe_options_version', 'groupe_options_id');

CREATE TABLE referentiel.groupe_options_rattachement (
  groupe_options_id  UUID NOT NULL,
  version            INTEGER NOT NULL,
  rang               SMALLINT NOT NULL CHECK (rang >= 1),
  cible_type         TEXT NOT NULL CHECK (cible_type IN ('ARTICLE','CATEGORIE','CHOIX_COMPOSITION')),
  cible_id           UUID NOT NULL REFERENCES referentiel.objet,   -- article, catégorie ou composition
  groupe_num         SMALLINT,                                      -- CHOIX_COMPOSITION : groupe ciblé
  choix_num          SMALLINT,
  PRIMARY KEY (groupe_options_id, version, rang),
  CHECK ((cible_type = 'CHOIX_COMPOSITION') = (groupe_num IS NOT NULL AND choix_num IS NOT NULL)),
  FOREIGN KEY (groupe_options_id, version) REFERENCES referentiel.groupe_options_version
);
SELECT referentiel.installer_enfant('groupe_options_rattachement', 'groupe_options_version', 'groupe_options_id');

CREATE TABLE referentiel.preset_vente_version (
  preset_id               UUID NOT NULL REFERENCES referentiel.objet,
  code                    referentiel.code NOT NULL,
  libelle                 referentiel.libelle NOT NULL CHECK (length(libelle) <= 40),   -- imprimé (F-TAR-01)
  regime_conso            referentiel.regime_conso NOT NULL,
  liste_prix_id           UUID REFERENCES referentiel.objet,
  canal                   referentiel.canal,
  identification_client   TEXT NOT NULL DEFAULT 'AUCUNE' CHECK (identification_client IN ('AUCUNE','FACULTATIVE','OBLIGATOIRE')),
  couleur                 referentiel.couleur,
  tx_id                   xid8 NOT NULL DEFAULT pg_current_xact_id(),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (preset_id, version)
);
CREATE UNIQUE INDEX preset_code_unique ON referentiel.preset_vente_version (code) WHERE version = 1;
SELECT referentiel.installer_version('preset_vente_version', 'preset_id', 'PRESET_VENTE', ARRAY['code'], 'non');

CREATE TABLE referentiel.preset_portee (
  preset_id         UUID NOT NULL,
  version           INTEGER NOT NULL,
  rang              SMALLINT NOT NULL CHECK (rang >= 1),
  etablissement_id  UUID REFERENCES referentiel.objet,
  poste_id          UUID REFERENCES referentiel.objet,
  PRIMARY KEY (preset_id, version, rang),
  FOREIGN KEY (preset_id, version) REFERENCES referentiel.preset_vente_version
);
SELECT referentiel.installer_enfant('preset_portee', 'preset_vente_version', 'preset_id');

CREATE TABLE referentiel.grille_vente_version (
  grille_id         UUID NOT NULL REFERENCES referentiel.objet,
  code              referentiel.code NOT NULL,
  libelle           referentiel.libelle NOT NULL,
  etablissement_id  UUID REFERENCES referentiel.objet,
  profil_poste      TEXT CHECK (profil_poste IN ('COMPTOIR','RESTAURATION','BORNE','MOBILE')),   -- = REF poste.profil
  tx_id             xid8 NOT NULL DEFAULT pg_current_xact_id(),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (grille_id, version)
);
CREATE UNIQUE INDEX grille_code_unique ON referentiel.grille_vente_version (code) WHERE version = 1;
SELECT referentiel.installer_version('grille_vente_version', 'grille_id', 'GRILLE_VENTE', ARRAY['code'], 'non');

CREATE TABLE referentiel.grille_case (
  grille_id    UUID NOT NULL,
  version      INTEGER NOT NULL,
  page         SMALLINT NOT NULL CHECK (page BETWEEN 1 AND 50),
  ligne        SMALLINT NOT NULL CHECK (ligne BETWEEN 1 AND 20),
  colonne      SMALLINT NOT NULL CHECK (colonne BETWEEN 1 AND 20),
  type_case    TEXT NOT NULL CHECK (type_case IN ('ARTICLE','CATEGORIE','PRESET','REMISE','PAGE')),
  cible_id     UUID REFERENCES referentiel.objet,
  cible_page   SMALLINT,
  libelle_court referentiel.texte_nfc CHECK (length(libelle_court) <= 24),
  couleur      referentiel.couleur,
  PRIMARY KEY (grille_id, version, page, ligne, colonne),
  CHECK ((type_case = 'PAGE') = (cible_page IS NOT NULL AND cible_id IS NULL)),
  FOREIGN KEY (grille_id, version) REFERENCES referentiel.grille_vente_version
);
SELECT referentiel.installer_enfant('grille_case', 'grille_vente_version', 'grille_id');
```

### 5.6 Fiscalité : classes, règles, taux

Toutes ces tables sont **fiscales** (`installer_version(..., 'toujours')`) : proposition puis validation par une seconde personne, `effet_au` obligatoire et ≥ J + 1, JET `PARAM_FISCAL_MODIFIE` (REF § 1.5, D-STO-10).

```sql
CREATE TABLE referentiel.classe_fiscale_version (
  classe_fiscale_id        UUID NOT NULL REFERENCES referentiel.objet,
  code                     referentiel.code NOT NULL,            -- ex. BOISSON_ALCOOLIQUE ; figé ; recopié (D-CAT-22)
  libelle                  referentiel.libelle NOT NULL,
  nature_operation_defaut  TEXT NOT NULL CHECK (nature_operation_defaut IN ('BIEN','SERVICE')),
  consommation             TEXT NOT NULL CHECK (consommation IN ('IMMEDIATE','DIFFEREE','SANS_OBJET')),  -- D-CAT-02 a
  alcool                   BOOLEAN NOT NULL DEFAULT false,       -- classe réservée aux articles alcool = true
  regime_marge             BOOLEAN NOT NULL DEFAULT false,       -- hors MVP (étude B § 2.6)
  hors_champ               BOOLEAN NOT NULL DEFAULT false,
  tx_id                    xid8 NOT NULL DEFAULT pg_current_xact_id(),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (classe_fiscale_id, version),
  CHECK (effet_au IS NOT NULL),
  CHECK (NOT regime_marge OR NOT actif)                          -- non activable avant avis (D-CAT-29)
);
CREATE UNIQUE INDEX classe_fiscale_code_unique ON referentiel.classe_fiscale_version (code) WHERE version = 1;
SELECT referentiel.installer_version('classe_fiscale_version', 'classe_fiscale_id', 'CLASSE_FISCALE', ARRAY['code'], 'toujours');

CREATE TABLE referentiel.classe_fiscale_reference (
  classe_fiscale_id    UUID NOT NULL,
  version              INTEGER NOT NULL,
  periode              DATERANGE NOT NULL,
  reference_juridique  referentiel.texte_nfc NOT NULL CHECK (length(reference_juridique) BETWEEN 3 AND 300),
                       -- « CGI art. 278-0 bis » jusqu'au 31/12/2026, référence CIBS ensuite [à vérifier VC-01]
  PRIMARY KEY (classe_fiscale_id, version, periode),
  CHECK (NOT isempty(periode) AND NOT lower_inf(periode) AND lower_inc(periode)),
  EXCLUDE USING gist (classe_fiscale_id WITH =, version WITH =, periode WITH &&),
  FOREIGN KEY (classe_fiscale_id, version) REFERENCES referentiel.classe_fiscale_version
);
SELECT referentiel.installer_enfant('classe_fiscale_reference', 'classe_fiscale_version', 'classe_fiscale_id', 'date');

CREATE TABLE referentiel.taux_tva_version (
  taux_tva_id     UUID NOT NULL REFERENCES referentiel.objet,
  code_taux       referentiel.code_taux NOT NULL,
  territoire_tva  referentiel.territoire_tva NOT NULL,
  tx_id           xid8 NOT NULL DEFAULT pg_current_xact_id(),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (taux_tva_id, version),
  CHECK (effet_au IS NOT NULL)
);
CREATE UNIQUE INDEX taux_tva_serie_unique ON referentiel.taux_tva_version (code_taux, territoire_tva) WHERE version = 1;
SELECT referentiel.installer_version('taux_tva_version', 'taux_tva_id', 'TAUX_TVA', ARRAY['code_taux','territoire_tva'], 'toujours');

CREATE TABLE referentiel.taux_tva_periode (
  taux_tva_id          UUID NOT NULL,
  version              INTEGER NOT NULL,
  periode              DATERANGE NOT NULL,                       -- date civile locale (D-CAT-17)
  taux_bp              referentiel.bp NOT NULL,                  -- 2000, 1000, 550, 210, 90, 1300, 850, 105, 0
  categorie_untdid     TEXT NOT NULL CHECK (categorie_untdid IN ('S','Z','E','AE','K','G','O')),
  vatex                TEXT CHECK (vatex ~ '^VATEX-[A-Z0-9-]{1,40}$'),
  mention              referentiel.texte_nfc CHECK (length(mention) <= 200),   -- franchise, exonération (imprimée)
  reference_juridique  referentiel.texte_nfc NOT NULL CHECK (length(reference_juridique) BETWEEN 3 AND 300),
  PRIMARY KEY (taux_tva_id, version, periode),
  CHECK (NOT isempty(periode) AND NOT lower_inf(periode) AND lower_inc(periode)),
  CHECK ((categorie_untdid = 'S') = (taux_bp > 0)),
  CHECK (categorie_untdid IN ('S','Z') OR vatex IS NOT NULL OR mention IS NOT NULL),
  EXCLUDE USING gist (taux_tva_id WITH =, version WITH =, periode WITH &&),
  FOREIGN KEY (taux_tva_id, version) REFERENCES referentiel.taux_tva_version
);
SELECT referentiel.installer_enfant('taux_tva_periode', 'taux_tva_version', 'taux_tva_id', 'date');
-- Cohérence code / valeur (I-CAT-19) : ZERO, EXONERE, HORS_CHAMP, FRANCHISE, AUTOLIQUIDATION ⇒ taux_bp = 0 ; contrôle Rust
-- et tâche périodique (la base ne voit pas code_taux depuis la table fille).

CREATE TABLE referentiel.regle_tva_version (
  regle_tva_id    UUID NOT NULL REFERENCES referentiel.objet,
  portee          TEXT NOT NULL CHECK (portee IN ('TERRITOIRE','SPECIALE')),
  territoire_tva  referentiel.territoire_tva,
  code_speciale   referentiel.code,                              -- FRANCHISE, EXPORT, AUTOLIQUIDATION, EXONERATION…
  libelle         referentiel.libelle NOT NULL,
  tx_id           xid8 NOT NULL DEFAULT pg_current_xact_id(),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (regle_tva_id, version),
  CHECK (effet_au IS NOT NULL),
  CHECK ((portee = 'TERRITOIRE' AND territoire_tva IS NOT NULL AND code_speciale IS NULL)
      OR (portee = 'SPECIALE'   AND code_speciale IS NOT NULL))
);
CREATE UNIQUE INDEX regle_tva_unique ON referentiel.regle_tva_version (portee, territoire_tva, code_speciale)
  NULLS NOT DISTINCT WHERE version = 1;
SELECT referentiel.installer_version('regle_tva_version', 'regle_tva_id', 'REGLE_TVA',
                                     ARRAY['portee','territoire_tva','code_speciale'], 'toujours');

CREATE TABLE referentiel.regle_tva_entree (
  regle_tva_id       UUID NOT NULL,
  version            INTEGER NOT NULL,
  classe_fiscale_id  UUID NOT NULL REFERENCES referentiel.objet,
  regime_conso       referentiel.regime_conso NOT NULL,
  periode            DATERANGE NOT NULL,
  code_taux          referentiel.code_taux NOT NULL,
  vatex              TEXT CHECK (vatex ~ '^VATEX-[A-Z0-9-]{1,40}$'),     -- surcharge de la période de taux
  mention            referentiel.texte_nfc CHECK (length(mention) <= 200),
  PRIMARY KEY (regle_tva_id, version, classe_fiscale_id, regime_conso, periode),
  CHECK (NOT isempty(periode) AND NOT lower_inf(periode) AND lower_inc(periode)),
  EXCLUDE USING gist (regle_tva_id WITH =, version WITH =, classe_fiscale_id WITH =,
                      regime_conso WITH =, periode WITH &&),
  FOREIGN KEY (regle_tva_id, version) REFERENCES referentiel.regle_tva_version
);
SELECT referentiel.installer_enfant('regle_tva_entree', 'regle_tva_version', 'regle_tva_id', 'date');

-- Totalité de la matrice (TECH-CAT-02, I-CAT-17) : pour chaque règle TERRITOIRE courante et active, chaque classe
-- fiscale courante et active et chaque régime, les périodes couvrent [effet de la version, +∞) sans trou.
-- Vérifiée à la fin de toute transaction qui insère une version de règle ou de classe.
CREATE FUNCTION referentiel.verifier_totalite_tva() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE manque RECORD;
BEGIN
  SELECT r.regle_tva_id, c.classe_fiscale_id, g.regime INTO manque
    FROM (SELECT DISTINCT ON (regle_tva_id) * FROM referentiel.regle_tva_version
           ORDER BY regle_tva_id, version DESC) r
    CROSS JOIN (SELECT DISTINCT ON (classe_fiscale_id) * FROM referentiel.classe_fiscale_version
                 ORDER BY classe_fiscale_id, version DESC) c
    CROSS JOIN unnest(ARRAY['SUR_PLACE','A_EMPORTER','LIVRAISON','SANS_OBJET']) AS g(regime)
   WHERE r.actif AND r.portee = 'TERRITOIRE' AND c.actif
     AND NOT coalesce((SELECT range_agg(e.periode) FROM referentiel.regle_tva_entree e
                        WHERE e.regle_tva_id = r.regle_tva_id AND e.version = r.version
                          AND e.classe_fiscale_id = c.classe_fiscale_id AND e.regime_conso = g.regime)
                      @> daterange(greatest(r.effet_au, c.effet_au), NULL, '[)'), false)
   LIMIT 1;
  IF FOUND THEN
    RAISE EXCEPTION 'I-CAT-17 : matrice de TVA incomplète (règle %, classe %, régime %)',
      manque.regle_tva_id, manque.classe_fiscale_id, manque.regime;
  END IF;
  RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER t_totalite AFTER INSERT ON referentiel.regle_tva_version
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION referentiel.verifier_totalite_tva();
CREATE CONSTRAINT TRIGGER t_totalite AFTER INSERT ON referentiel.classe_fiscale_version
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION referentiel.verifier_totalite_tva();
-- Les codes de taux cités doivent exister pour le territoire sur toute la période : contrôle Rust (I-CAT-18).
```


### 5.7 Contributions incluses et consignes

```sql
CREATE TABLE referentiel.contribution_version (
  contribution_id    UUID NOT NULL REFERENCES referentiel.objet,
  article_id         UUID NOT NULL REFERENCES referentiel.objet,
  type_contribution  TEXT NOT NULL CHECK (type_contribution IN ('ECO_DEEE','ECO_AMEUBLEMENT','ECO_AUTRE_REP')),
  filiere_rep        referentiel.code,                           -- code de filière / éco-organisme (informatif)
  tx_id              xid8 NOT NULL DEFAULT pg_current_xact_id(),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (contribution_id, version)
);
CREATE UNIQUE INDEX contribution_serie_unique ON referentiel.contribution_version (article_id, type_contribution) WHERE version = 1;
SELECT referentiel.installer_version('contribution_version', 'contribution_id', 'CONTRIBUTION',
                                     ARRAY['article_id','type_contribution'], 'non');

CREATE TABLE referentiel.contribution_periode (
  contribution_id  UUID NOT NULL,
  version          INTEGER NOT NULL,
  periode          TSTZRANGE NOT NULL,
  montant_ttc      referentiel.montant_pos NOT NULL,             -- par unité de vente, INCLUS dans le prix TTC
  PRIMARY KEY (contribution_id, version, periode),
  CHECK (NOT isempty(periode) AND NOT lower_inf(periode) AND lower_inc(periode)),
  EXCLUDE USING gist (contribution_id WITH =, version WITH =, periode WITH &&),
  FOREIGN KEY (contribution_id, version) REFERENCES referentiel.contribution_version
);
SELECT referentiel.installer_enfant('contribution_periode', 'contribution_version', 'contribution_id', 'instant');

CREATE TABLE referentiel.emballage_consigne_version (
  consigne_id          UUID NOT NULL REFERENCES referentiel.objet,
  code                 referentiel.code NOT NULL,
  libelle              referentiel.libelle NOT NULL,
  type_emballage       TEXT NOT NULL CHECK (type_emballage IN ('BOUTEILLE_VERRE','BOUTEILLE_PLASTIQUE','FUT',
                          'CAISSE','GOBELET','CONTENANT_ALIMENTAIRE','AUTRE')),
  article_consigne_id  UUID NOT NULL REFERENCES referentiel.objet,   -- article de nature CONSIGNE (ligne dédiée)
  tx_id                xid8 NOT NULL DEFAULT pg_current_xact_id(),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (consigne_id, version)
);
CREATE UNIQUE INDEX consigne_code_unique ON referentiel.emballage_consigne_version (code) WHERE version = 1;
SELECT referentiel.installer_version('emballage_consigne_version', 'consigne_id', 'CONSIGNE', ARRAY['code'], 'non');

CREATE TABLE referentiel.consigne_periode (
  consigne_id   UUID NOT NULL,
  version       INTEGER NOT NULL,
  periode       TSTZRANGE NOT NULL,
  montant_ttc   referentiel.montant_pos NOT NULL CHECK (montant_ttc > 0),
  PRIMARY KEY (consigne_id, version, periode),
  CHECK (NOT isempty(periode) AND NOT lower_inf(periode) AND lower_inc(periode)),
  EXCLUDE USING gist (consigne_id WITH =, version WITH =, periode WITH &&),
  FOREIGN KEY (consigne_id, version) REFERENCES referentiel.emballage_consigne_version
);
SELECT referentiel.installer_enfant('consigne_periode', 'emballage_consigne_version', 'consigne_id', 'instant');
-- L'article de consigne ne peut être actif tant que D-CLO-04 n'est pas tranchée (CHECK de article_version) :
-- le modèle est prêt, la vente est bloquée.
```

### 5.8 Listes de prix et prix versionnés

```sql
CREATE TABLE referentiel.liste_prix_version (
  liste_prix_id  UUID NOT NULL REFERENCES referentiel.objet,
  code           referentiel.code NOT NULL,                      -- recopié dans la ligne (D-CAT-22)
  libelle        referentiel.libelle NOT NULL,                   -- jamais le nom d'une personne (TECH-CAT-22)
  type_liste     TEXT NOT NULL CHECK (type_liste IN ('BASE','ETABLISSEMENT','CANAL','ZONE','PRESET',
                   'GROUPE_CLIENT','NOMINATIVE')),
  base_prix      TEXT NOT NULL CHECK (base_prix IN ('TTC','HT')),
  priorite       SMALLINT NOT NULL CHECK (priorite BETWEEN 0 AND 999),   -- départage à spécificité égale (§ 7.3)
  publique       BOOLEAN GENERATED ALWAYS AS (type_liste IN ('BASE','ETABLISSEMENT','CANAL','ZONE','PRESET')) STORED,
  tx_id          xid8 NOT NULL DEFAULT pg_current_xact_id(),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (liste_prix_id, version),
  CHECK (type_liste <> 'BASE' OR (base_prix = 'TTC' AND priorite = 0)),        -- CP-05
  CHECK (type_liste <> 'BASE' OR actif)                                          -- la liste BASE n'est jamais retirée
);
CREATE UNIQUE INDEX liste_prix_code_unique ON referentiel.liste_prix_version (code) WHERE version = 1;
CREATE UNIQUE INDEX liste_prix_base_unique ON referentiel.liste_prix_version (type_liste)
  WHERE version = 1 AND type_liste = 'BASE';                                    -- une seule liste BASE (I-CAT-20)
SELECT referentiel.installer_version('liste_prix_version', 'liste_prix_id', 'LISTE_PRIX', ARRAY['code','type_liste'], 'non');

CREATE TABLE referentiel.liste_prix_portee (
  liste_prix_id     UUID NOT NULL,
  version           INTEGER NOT NULL,
  rang              SMALLINT NOT NULL CHECK (rang >= 1),
  etablissement_id  UUID REFERENCES referentiel.objet,
  canal             referentiel.canal,
  salle_id          UUID REFERENCES referentiel.objet,            -- zone tarifaire (REF salle_version)
  preset_id         UUID REFERENCES referentiel.objet,
  groupe_client_id  UUID REFERENCES referentiel.objet,            -- REF groupe_client_version.groupe_id
  PRIMARY KEY (liste_prix_id, version, rang),
  UNIQUE NULLS NOT DISTINCT (liste_prix_id, version, etablissement_id, canal, salle_id, preset_id, groupe_client_id),
  FOREIGN KEY (liste_prix_id, version) REFERENCES referentiel.liste_prix_version
);
SELECT referentiel.installer_enfant('liste_prix_portee', 'liste_prix_version', 'liste_prix_id');
-- Cohérence type ↔ portée (Rust, I-CAT-21) : BASE et NOMINATIVE sans portée ; ETABLISSEMENT ⇒ etablissement_id seul ;
-- CANAL ⇒ canal (et éventuellement etablissement_id) ; ZONE ⇒ salle_id ; PRESET ⇒ preset_id ; GROUPE_CLIENT ⇒ groupe_client_id.

CREATE TABLE referentiel.prix_version (
  prix_id        UUID NOT NULL REFERENCES referentiel.objet,
  liste_prix_id  UUID NOT NULL REFERENCES referentiel.objet,
  article_id     UUID NOT NULL REFERENCES referentiel.objet,
  tx_id          xid8 NOT NULL DEFAULT pg_current_xact_id(),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (prix_id, version)
);
CREATE UNIQUE INDEX prix_serie_unique ON referentiel.prix_version (liste_prix_id, article_id) WHERE version = 1;
CREATE INDEX prix_article ON referentiel.prix_version (article_id);
SELECT referentiel.installer_version('prix_version', 'prix_id', 'PRIX', ARRAY['liste_prix_id','article_id'], 'non');

CREATE TABLE referentiel.prix_periode (
  prix_id       UUID NOT NULL,
  version       INTEGER NOT NULL,
  palier_milli  referentiel.quantite_milli NOT NULL DEFAULT 0,   -- quantité minimale de la LIGNE (D-CAT-30)
  periode       TSTZRANGE NOT NULL,
  montant       referentiel.montant_pos NOT NULL,               -- centimes par unité de vente, base de la liste
  PRIMARY KEY (prix_id, version, palier_milli, periode),
  CHECK (NOT isempty(periode) AND NOT lower_inf(periode) AND lower_inc(periode)),
  EXCLUDE USING gist (prix_id WITH =, version WITH =, palier_milli WITH =, periode WITH &&),
  FOREIGN KEY (prix_id, version) REFERENCES referentiel.prix_version
);
SELECT referentiel.installer_enfant('prix_periode', 'prix_version', 'prix_id', 'instant');
-- Un prix « retiré » d'une liste = nouvelle version sans période couvrant l'avenir (ou actif = false) :
-- la résolution passe alors à la liste suivante (§ 7.3).
```

### 5.9 Promotions et remises paramétrées

```sql
CREATE TABLE referentiel.regle_prix_version (
  regle_prix_id        UUID NOT NULL REFERENCES referentiel.objet,
  code                 referentiel.code NOT NULL,                -- recopié (D-CAT-22)
  libelle_ticket       referentiel.libelle NOT NULL CHECK (length(libelle_ticket) <= 40),  -- imprimé sous la ligne
  type_regle           TEXT NOT NULL CHECK (type_regle IN ('PRIX_FIXE','REMISE_POURCENT','REMISE_MONTANT',
                         'N_ACHETES_M_OFFERTS','LOT_PRIX','PALIER_QUANTITE')),
  valeur_bp            referentiel.bp,                            -- REMISE_POURCENT
  valeur_montant       referentiel.montant_pos,                   -- PRIX_FIXE (prix unitaire TTC), REMISE_MONTANT
  n_achetes            SMALLINT CHECK (n_achetes >= 1),
  m_offerts            SMALLINT CHECK (m_offerts >= 1),
  lot_quantite         SMALLINT CHECK (lot_quantite >= 2),
  lot_prix             referentiel.montant_pos,
  periode              TSTZRANGE NOT NULL,                        -- fenêtre de la promotion
  quantite_min_milli   referentiel.quantite_milli NOT NULL DEFAULT 0,
  cumulable            BOOLEAN NOT NULL DEFAULT false,
  priorite             SMALLINT NOT NULL DEFAULT 0 CHECK (priorite BETWEEN 0 AND 999),
  coupon_requis        BOOLEAN NOT NULL DEFAULT false,
  annonce_reduction    BOOLEAN NOT NULL DEFAULT false,            -- prix barré affiché : L. 112-1-1
  nature_annonce       TEXT CHECK (nature_annonce IN ('PROMOTION','SOLDES','LIQUIDATION','DESTOCKAGE')),
  chaine_reductions_id UUID,                                      -- réductions successives (même prix de référence)
  exception_reference  TEXT CHECK (exception_reference IN ('PERISSABLE')),  -- exception L. 112-1-1
  tx_id                xid8 NOT NULL DEFAULT pg_current_xact_id(),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (regle_prix_id, version),
  CHECK (NOT isempty(periode) AND NOT lower_inf(periode) AND lower_inc(periode)),
  CHECK (type_regle <> 'REMISE_POURCENT'     OR valeur_bp BETWEEN 1 AND 10000),
  CHECK (type_regle NOT IN ('PRIX_FIXE','REMISE_MONTANT') OR valeur_montant IS NOT NULL),
  CHECK (type_regle <> 'N_ACHETES_M_OFFERTS' OR (n_achetes IS NOT NULL AND m_offerts IS NOT NULL)),
  CHECK (type_regle <> 'LOT_PRIX'            OR (lot_quantite IS NOT NULL AND lot_prix IS NOT NULL)),
  CHECK (annonce_reduction = (nature_annonce IS NOT NULL))
);
CREATE UNIQUE INDEX regle_prix_code_unique ON referentiel.regle_prix_version (code) WHERE version = 1;
CREATE INDEX regle_prix_periode ON referentiel.regle_prix_version USING gist (periode);
SELECT referentiel.installer_version('regle_prix_version', 'regle_prix_id', 'REGLE_PRIX', ARRAY['code'], 'non');
```

Non-rétroactivité des promotions : la fenêtre `periode` d'une **nouvelle** version ne peut modifier que l'avenir. Le contrôle (« la partie de la fenêtre antérieure à `valide_depuis` est identique à celle de la version précédente ») compare deux versions : il est fait par le trigger `referentiel.regle_prix_non_retroactive()` ci-dessous.

```sql
CREATE FUNCTION referentiel.regle_prix_non_retroactive() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE prec TSTZRANGE;
BEGIN
  SELECT periode INTO prec FROM referentiel.regle_prix_version
   WHERE regle_prix_id = NEW.regle_prix_id AND version = NEW.version - 1;
  IF prec IS NULL THEN                                   -- version 1 : la promotion commence après sa publication
    IF lower(NEW.periode) < NEW.valide_depuis THEN
      RAISE EXCEPTION 'I-CAT-06 : promotion % antérieure à sa publication', NEW.code;
    END IF;
  ELSIF (NEW.periode * tstzrange(NULL, NEW.valide_depuis)) IS DISTINCT FROM (prec * tstzrange(NULL, NEW.valide_depuis)) THEN
    RAISE EXCEPTION 'I-CAT-06 : la version % de la promotion % réécrit le passé', NEW.version, NEW.code;
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER t_non_retroactive BEFORE INSERT ON referentiel.regle_prix_version
  FOR EACH ROW EXECUTE FUNCTION referentiel.regle_prix_non_retroactive();
-- Même contrôle pour les autres attributs d'une promotion déjà commencée (valeur, cible) : une promotion en cours se
-- clôt (fin = maintenant) et une nouvelle promotion est créée ; contrôle Rust (I-CAT-22).

CREATE TABLE referentiel.regle_prix_cible (
  regle_prix_id  UUID NOT NULL,
  version        INTEGER NOT NULL,
  rang           SMALLINT NOT NULL CHECK (rang >= 1),
  cible_type     TEXT NOT NULL CHECK (cible_type IN ('ARTICLE','PRODUIT','CATEGORIE')),
  cible_id       UUID NOT NULL REFERENCES referentiel.objet,
  exclusion      BOOLEAN NOT NULL DEFAULT false,                -- « toute la catégorie sauf … »
  PRIMARY KEY (regle_prix_id, version, rang),
  UNIQUE (regle_prix_id, version, cible_type, cible_id),
  FOREIGN KEY (regle_prix_id, version) REFERENCES referentiel.regle_prix_version
);
CREATE INDEX regle_prix_cible_id ON referentiel.regle_prix_cible (cible_id);
SELECT referentiel.installer_enfant('regle_prix_cible', 'regle_prix_version', 'regle_prix_id');

CREATE TABLE referentiel.regle_prix_portee (
  regle_prix_id     UUID NOT NULL,
  version           INTEGER NOT NULL,
  rang              SMALLINT NOT NULL CHECK (rang >= 1),
  etablissement_id  UUID REFERENCES referentiel.objet,
  canal             referentiel.canal,
  salle_id          UUID REFERENCES referentiel.objet,
  preset_id         UUID REFERENCES referentiel.objet,
  groupe_client_id  UUID REFERENCES referentiel.objet,
  PRIMARY KEY (regle_prix_id, version, rang),
  FOREIGN KEY (regle_prix_id, version) REFERENCES referentiel.regle_prix_version
);
SELECT referentiel.installer_enfant('regle_prix_portee', 'regle_prix_version', 'regle_prix_id');
-- Aucune ligne de portée = toutes portées.

CREATE TABLE referentiel.regle_prix_creneau (
  regle_prix_id  UUID NOT NULL,
  version        INTEGER NOT NULL,
  rang           SMALLINT NOT NULL CHECK (rang >= 1),
  jours          SMALLINT NOT NULL CHECK (jours BETWEEN 1 AND 127),   -- bit 0 = lundi … bit 6 = dimanche
  heure_debut    TIME NOT NULL,                                       -- heure locale de l'établissement
  heure_fin      TIME NOT NULL,                                       -- fin < début : créneau qui passe minuit
  PRIMARY KEY (regle_prix_id, version, rang),
  CHECK (heure_debut <> heure_fin),
  FOREIGN KEY (regle_prix_id, version) REFERENCES referentiel.regle_prix_version
);
SELECT referentiel.installer_enfant('regle_prix_creneau', 'regle_prix_version', 'regle_prix_id');

CREATE TABLE referentiel.regle_prix_palier (
  regle_prix_id  UUID NOT NULL,
  version        INTEGER NOT NULL,
  seuil_milli    referentiel.quantite_milli NOT NULL CHECK (seuil_milli > 0),
  valeur_bp      referentiel.bp,
  prix_unitaire  referentiel.montant_pos,
  PRIMARY KEY (regle_prix_id, version, seuil_milli),
  CHECK ((valeur_bp IS NULL) <> (prix_unitaire IS NULL)),
  FOREIGN KEY (regle_prix_id, version) REFERENCES referentiel.regle_prix_version
);
SELECT referentiel.installer_enfant('regle_prix_palier', 'regle_prix_version', 'regle_prix_id');

-- Prix de référence figé à la publication d'une annonce de réduction (LEG-CAT-11, TECH-CAT-11)
CREATE TABLE referentiel.regle_prix_reference (
  regle_prix_id       UUID NOT NULL,
  version             INTEGER NOT NULL,
  rang                INTEGER NOT NULL CHECK (rang >= 1),
  article_id          UUID NOT NULL REFERENCES referentiel.objet,
  etablissement_id    UUID REFERENCES referentiel.objet,          -- NULL = identique partout
  canal               referentiel.canal,
  prix_reference_ttc  referentiel.montant_pos NOT NULL,
  methode             TEXT NOT NULL CHECK (methode IN ('PLUS_BAS_30J','CHAINE','EXCEPTION_PERISSABLE')),
  fenetre             TSTZRANGE NOT NULL,                        -- 30 jours précédant la (première) réduction
  PRIMARY KEY (regle_prix_id, version, rang),
  UNIQUE NULLS NOT DISTINCT (regle_prix_id, version, article_id, etablissement_id, canal),
  CHECK (NOT isempty(fenetre) AND upper(fenetre) - lower(fenetre) = interval '30 days' OR methode <> 'PLUS_BAS_30J'),
  FOREIGN KEY (regle_prix_id, version) REFERENCES referentiel.regle_prix_version
);
SELECT referentiel.installer_enfant('regle_prix_reference', 'regle_prix_version', 'regle_prix_id');

CREATE TABLE referentiel.regle_prix_code (                         -- coupons (F-TAR-04, V2)
  regle_prix_id  UUID NOT NULL,
  version        INTEGER NOT NULL,
  code_coupon    TEXT NOT NULL CHECK (code_coupon ~ '^[A-Z0-9-]{4,32}$'),
  usage_max      INTEGER CHECK (usage_max >= 1),                   -- NULL = illimité ; consommation : § 7.4
  PRIMARY KEY (regle_prix_id, version, code_coupon),
  FOREIGN KEY (regle_prix_id, version) REFERENCES referentiel.regle_prix_version
);
SELECT referentiel.installer_enfant('regle_prix_code', 'regle_prix_version', 'regle_prix_id');

CREATE TABLE referentiel.remise_predefinie_version (
  remise_id       UUID NOT NULL REFERENCES referentiel.objet,
  code            referentiel.code NOT NULL,
  libelle         referentiel.libelle NOT NULL CHECK (length(libelle) <= 40),
  portee          TEXT NOT NULL CHECK (portee IN ('LIGNE','TICKET')),
  type_remise     TEXT NOT NULL CHECK (type_remise IN ('POURCENT','MONTANT','OFFERT','SAISIE')),
  valeur_bp       referentiel.bp,
  valeur_montant  referentiel.montant_pos,
  plafond_bp      referentiel.bp,                                 -- SAISIE : plafond de la saisie
  droit_requis    TEXT NOT NULL,                                  -- code de droit REF (REMISE_LIGNE, REMISE_TICKET, OFFRIR…)
  motif_code      referentiel.code NOT NULL,                      -- REF motif_version (familles REMISE / OFFERT)
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (remise_id, version),
  CHECK (type_remise <> 'POURCENT' OR valeur_bp BETWEEN 1 AND 10000),
  CHECK (type_remise <> 'MONTANT'  OR valeur_montant > 0),
  CHECK (type_remise <> 'SAISIE'   OR plafond_bp IS NOT NULL),
  CHECK (type_remise <> 'OFFERT'   OR portee = 'LIGNE')
);
CREATE UNIQUE INDEX remise_code_unique ON referentiel.remise_predefinie_version (code) WHERE version = 1;
SELECT referentiel.installer_version('remise_predefinie_version', 'remise_id', 'REMISE_PREDEFINIE', ARRAY['code'], 'non');
```

### 5.10 Données métier associées (catégorie C, schéma `metier`)

```sql
-- Affectation nominative d'une liste de prix (donnée personnelle, effaçable ; aucune trace dans le référentiel)
CREATE TABLE metier.affectation_liste_prix (
  affectation_id  UUID PRIMARY KEY,
  client_id       UUID NOT NULL,                                 -- REF metier.client
  liste_prix_id   UUID NOT NULL REFERENCES referentiel.objet,    -- liste de type NOMINATIVE
  du              DATE NOT NULL,
  au              DATE,
  cree_le         TIMESTAMPTZ NOT NULL DEFAULT now(),
  cree_par        UUID NOT NULL,
  rev             INTEGER NOT NULL DEFAULT 1,
  CHECK (au IS NULL OR au >= du)
);
CREATE INDEX affectation_client ON metier.affectation_liste_prix (client_id);

-- Liens fournisseurs et coûts (référence ; détail des achats : MET § 2.13)
CREATE TABLE metier.article_fournisseur (
  article_id             UUID NOT NULL REFERENCES referentiel.objet,
  fournisseur_id         UUID NOT NULL,                          -- REF metier.fournisseur
  reference_fournisseur  TEXT NOT NULL CHECK (length(reference_fournisseur) BETWEEN 1 AND 64),
  conditionnement_milli  BIGINT NOT NULL DEFAULT 1000 CHECK (conditionnement_milli > 0),
  cout_achat_ht          BIGINT CHECK (cout_achat_ht >= 0),      -- centimes, par unité de vente
  principal              BOOLEAN NOT NULL DEFAULT false,
  modifie_le             TIMESTAMPTZ NOT NULL DEFAULT now(),
  modifie_par            UUID NOT NULL,
  rev                    INTEGER NOT NULL DEFAULT 1,
  PRIMARY KEY (article_id, fournisseur_id, reference_fournisseur)
);

-- Plus bas prix public par jour (dérivé, reconstructible depuis les versions ; D-CAT-07 b)
CREATE TABLE metier.prix_public_jour (
  jour                DATE NOT NULL,                             -- date civile locale de l'établissement
  etablissement_id    UUID NOT NULL REFERENCES referentiel.objet,
  canal               referentiel.canal NOT NULL,
  article_id          UUID NOT NULL REFERENCES referentiel.objet,
  prix_liste_min_ttc  BIGINT NOT NULL CHECK (prix_liste_min_ttc >= 0),   -- listes publiques, palier 0
  prix_pratique_min_ttc BIGINT NOT NULL CHECK (prix_pratique_min_ttc >= 0), -- y compris promotions publiques sans condition
  calcule_le          TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (jour, etablissement_id, canal, article_id)
);
CREATE INDEX prix_public_article ON metier.prix_public_jour (article_id, etablissement_id, canal, jour);

-- Rupture temporaire (« 86 ») : opérationnelle, sans JET, sans effet fiscal (D-CAT-28)
CREATE TABLE metier.indisponibilite (
  etablissement_id  UUID NOT NULL REFERENCES referentiel.objet,
  article_id        UUID NOT NULL REFERENCES referentiel.objet,
  depuis            TIMESTAMPTZ NOT NULL DEFAULT now(),
  jusqu_a           TIMESTAMPTZ,
  par               UUID NOT NULL,
  PRIMARY KEY (etablissement_id, article_id)
);
```

### 5.11 Vues de consultation

```sql
-- Vues <x> (dernière version) et <x>_historique : générées par installer_version (REF § 5.2).

-- Prix effectif : intersection de chaque période avec l'intervalle de décision de sa version
CREATE VIEW referentiel.v_prix_effectif AS
SELECT s.liste_prix_id, s.article_id, s.prix_id, s.version, p.palier_milli, p.montant,
       p.periode * tstzrange(s.valide_depuis, s.remplacee_le, '[)') AS effectif
  FROM referentiel.prix_historique s
  JOIN referentiel.prix_periode p USING (prix_id, version)
 WHERE s.actif
   AND NOT isempty(p.periode * tstzrange(s.valide_depuis, s.remplacee_le, '[)'));

-- Taux effectif (dates civiles) : même principe avec effet_au
CREATE VIEW referentiel.v_taux_effectif AS
SELECT t.code_taux, t.territoire_tva, t.taux_tva_id, t.version, p.taux_bp, p.categorie_untdid, p.vatex, p.mention,
       p.periode * daterange(t.effet_au,
                             lead(t.effet_au) OVER (PARTITION BY t.taux_tva_id ORDER BY t.version), '[)') AS effectif
  FROM referentiel.taux_tva_version t
  JOIN referentiel.taux_tva_periode p USING (taux_tva_id, version)
 WHERE t.actif;

-- Articles dont la classe n'a pas d'entrée dans une règle à une date donnée (rapport de contrôle, étude B § 2.7 f)
-- : réalisé par la fonction Rust de contrôle ; la totalité est déjà garantie par t_totalite à chaque publication.
```

### 5.12 Récapitulatif : index, privilèges, partitionnement

- **Privilèges** : posés par `installer_version` et `installer_enfant` : `caisse_app` `SELECT, INSERT` ; `caisse_lecture` et `caisse_metier` `SELECT` ; `REVOKE UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER` pour tous. `unite_constante`, `media`, `media_lien` : mêmes droits et triggers `fiscal.interdit()`. Tables `metier.*` : `caisse_metier` en lecture-écriture (catégorie C).
- **Empreinte de schéma** (IN § 3.8) : toutes les tables, contraintes d'exclusion et triggers ci-dessus entrent dans l'empreinte attendue du schéma `referentiel`.
- **Index** : clés naturelles (uniques partiels `version = 1`), clés étrangères vers `objet` les plus lues (`article_id`, `categorie_id`, `liste_prix_id`), index GiST des contraintes d'exclusion (créés implicitement), GIN sur `allergenes` ; `pg_trgm` (contrib, licence PostgreSQL) facultatif pour la recherche par libellé au back-office.
- **Partitionnement** : aucun ; volumétrie estimée sur 10 ans (20 000 articles, 10 listes, 30 versions de prix par série) ≈ 6 millions de lignes de périodes, sans purge : le référentiel n'est **jamais purgé** (traçabilité des tickets pendant 10 ans au moins).

---

## 6. Poste : catalogue répliqué (SQLite) et synchronisation descendante

### 6.1 Où vit le catalogue sur le poste

Alignement sur REF § 6.1 (D-REF-02) :

| Emplacement | Contenu catalogue | Rôle |
|---|---|---|
| fichier fiscal `fiscal-<source>-<exercice>.db` | `ref_version` (octets canoniques et `hash_contenu` de **chaque** version reçue, filles comprises) ; `ref_jeu` (jeux reçus) — MS § 3.7, inchangés sauf la colonne `publication` proposée au § 6.4 | **preuve** de ce que le poste a reçu et appliqué ; ajout seul |
| `referentiel.db` | tables typées `r_*` ci-dessous, dérivées de `ref_version` | **cache** vérifié, lu par le moteur de vente ; reconstructible |
| `technique.db` | `indisponibilite` (rupture locale), index de recherche plein texte | catégorie C |

Le poste reçoit **toutes les versions utiles** de chaque série (la dernière en vigueur et les versions futures), pas seulement la dernière, pour appliquer seul les bascules programmées (REF I-REF-07).

### 6.2 DDL SQLite du catalogue (`referentiel.db`)

Conventions REF § 6.2 : `STRICT`, UUID en `BLOB(16)`, dates métier et civiles `TEXT` `YYYY-MM-DD`, instants `INTEGER` (ms UTC), booléens 0/1, montants `INTEGER` (centimes), listes `TEXT` JSON canonique. Une période `[début, fin)` est stockée en deux colonnes (`debut_ms` / `fin_ms` NULL = +∞, ou `du` / `au` en dates). Les contraintes d'exclusion n'existent pas en SQLite : elles ont été garanties par le serveur et sont **revérifiées** par `tilo-referentiel` lors de la reconstruction du cache (refus du jeu sinon, I-CAT-25).

```sql
-- Colonnes communes de chaque table r_* versionnée (REF § 6.3) :
--   <x>_id BLOB NOT NULL CHECK (length(<x>_id) = 16), version INTEGER NOT NULL CHECK (version >= 1),
--   effet_au TEXT, valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL CHECK (actif IN (0,1)),
--   hash_contenu BLOB NOT NULL CHECK (length(hash_contenu) = 64), PRIMARY KEY (<x>_id, version)

CREATE TABLE r_unite (code TEXT PRIMARY KEY, code_rec20 TEXT NOT NULL, libelle TEXT NOT NULL,
  symbole TEXT NOT NULL, decimale INTEGER NOT NULL CHECK (decimale IN (0,1))) STRICT;

CREATE TABLE r_categorie (categorie_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, libelle TEXT NOT NULL, parent_id BLOB, ordre INTEGER NOT NULL, couleur TEXT,
  icone_media_hash BLOB, PRIMARY KEY (categorie_id, version)) STRICT;

CREATE TABLE r_produit (produit_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, libelle TEXT NOT NULL, categorie_id BLOB NOT NULL,
  axes TEXT NOT NULL,                                          -- JSON [attribut_id…] (0..3)
  PRIMARY KEY (produit_id, version)) STRICT;

CREATE TABLE r_attribut (attribut_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, libelle TEXT NOT NULL,
  valeurs TEXT NOT NULL,                                       -- JSON [{valeur_id, code, libelle, ordre}]
  PRIMARY KEY (attribut_id, version)) STRICT;

CREATE TABLE r_article (article_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, produit_id BLOB NOT NULL, categorie_id BLOB NOT NULL,
  libelle TEXT NOT NULL CHECK (length(libelle) BETWEEN 1 AND 80), libelle_ticket TEXT,
  nature TEXT NOT NULL, nature_operation TEXT NOT NULL CHECK (nature_operation IN ('BIEN','SERVICE')),
  classe_fiscale_id BLOB NOT NULL, unite TEXT NOT NULL REFERENCES r_unite, mode_quantite TEXT NOT NULL,
  prix_libre INTEGER NOT NULL, prix_min INTEGER CHECK (prix_min >= 0),
  contenu_net_milli INTEGER, unite_mesure TEXT, contenu_net_egoutte_milli INTEGER, prix_mesure_exempte INTEGER NOT NULL,
  alcool INTEGER NOT NULL, titre_alcoometrique_cbp INTEGER, controle_age INTEGER NOT NULL, perissable INTEGER NOT NULL,
  allergenes TEXT NOT NULL, traces TEXT NOT NULL,              -- JSON ["GLUTEN", …]
  origines_viande TEXT NOT NULL,                               -- JSON [{espece, naissance, elevage, abattage}]
  valeurs_attributs TEXT NOT NULL,                             -- JSON [{attribut_id, valeur_id}]
  diffusion TEXT NOT NULL, diffusion_cibles TEXT NOT NULL,     -- JSON [{etablissement_id?, canal?}]
  consigne_id BLOB, suivi_stock INTEGER NOT NULL, contenance_milli INTEGER, poste_preparation_id BLOB,
  medias TEXT NOT NULL,                                        -- JSON [{rang, media_hash, role, texte_alternatif}]
  PRIMARY KEY (article_id, version)) STRICT;
CREATE INDEX r_article_code ON r_article (code);
CREATE INDEX r_article_categorie ON r_article (categorie_id);

CREATE TABLE r_code_barre (code_barre_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  type_code TEXT NOT NULL, valeur TEXT NOT NULL, regle_balance_id BLOB, article_id BLOB NOT NULL,
  quantite_milli INTEGER NOT NULL CHECK (quantite_milli > 0), principal INTEGER NOT NULL,
  PRIMARY KEY (code_barre_id, version)) STRICT;
CREATE INDEX r_code_barre_valeur ON r_code_barre (type_code, valeur);

CREATE TABLE r_regle_balance (regle_balance_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  etablissement_id BLOB, prefixe TEXT NOT NULL, nature TEXT NOT NULL, pos_plu INTEGER NOT NULL, long_plu INTEGER NOT NULL,
  pos_valeur INTEGER NOT NULL, long_valeur INTEGER NOT NULL, decimales INTEGER NOT NULL, unite_valeur TEXT NOT NULL,
  cle_valeur INTEGER NOT NULL, PRIMARY KEY (regle_balance_id, version)) STRICT;

CREATE TABLE r_composition (composition_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  article_id BLOB NOT NULL, methode_ventilation TEXT NOT NULL, PRIMARY KEY (composition_id, version)) STRICT;
CREATE TABLE r_composition_choix (composition_id BLOB NOT NULL, version INTEGER NOT NULL,
  groupe_num INTEGER NOT NULL, groupe_libelle TEXT NOT NULL, min_choix INTEGER NOT NULL, max_choix INTEGER NOT NULL,
  choix_num INTEGER NOT NULL, article_id BLOB NOT NULL, quantite_milli INTEGER NOT NULL,
  supplement_ttc INTEGER NOT NULL CHECK (supplement_ttc >= 0), poids_ventilation INTEGER, par_defaut INTEGER NOT NULL,
  PRIMARY KEY (composition_id, version, groupe_num, choix_num),
  FOREIGN KEY (composition_id, version) REFERENCES r_composition) STRICT, WITHOUT ROWID;

CREATE TABLE r_groupe_options (groupe_options_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, libelle TEXT NOT NULL, min_choix INTEGER NOT NULL, max_choix INTEGER NOT NULL, gratuits INTEGER NOT NULL,
  options TEXT NOT NULL,                                       -- JSON [{option_num, libelle, article_id?, sous_groupe_id?, ordre}]
  rattachements TEXT NOT NULL,                                 -- JSON [{cible_type, cible_id, groupe_num?, choix_num?}]
  PRIMARY KEY (groupe_options_id, version)) STRICT;

CREATE TABLE r_preset_vente (preset_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, libelle TEXT NOT NULL, regime_conso TEXT NOT NULL, liste_prix_id BLOB, canal TEXT,
  identification_client TEXT NOT NULL, couleur TEXT, portee TEXT NOT NULL,        -- JSON [{etablissement_id?, poste_id?}]
  PRIMARY KEY (preset_id, version)) STRICT;

CREATE TABLE r_grille_vente (grille_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, libelle TEXT NOT NULL, profil_poste TEXT, cases TEXT NOT NULL,   -- JSON [{page, ligne, colonne, …}]
  PRIMARY KEY (grille_id, version)) STRICT;

-- ===== Fiscalité =====
CREATE TABLE r_classe_fiscale (classe_fiscale_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT NOT NULL,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, libelle TEXT NOT NULL, nature_operation_defaut TEXT NOT NULL, consommation TEXT NOT NULL,
  alcool INTEGER NOT NULL, hors_champ INTEGER NOT NULL, PRIMARY KEY (classe_fiscale_id, version)) STRICT;
CREATE TABLE r_classe_fiscale_reference (classe_fiscale_id BLOB NOT NULL, version INTEGER NOT NULL,
  du TEXT NOT NULL, au TEXT, reference_juridique TEXT NOT NULL,
  PRIMARY KEY (classe_fiscale_id, version, du),
  FOREIGN KEY (classe_fiscale_id, version) REFERENCES r_classe_fiscale) STRICT, WITHOUT ROWID;

CREATE TABLE r_regle_tva (regle_tva_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT NOT NULL,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  portee TEXT NOT NULL, territoire_tva TEXT, code_speciale TEXT, PRIMARY KEY (regle_tva_id, version)) STRICT;
CREATE TABLE r_regle_tva_entree (regle_tva_id BLOB NOT NULL, version INTEGER NOT NULL,
  classe_fiscale_id BLOB NOT NULL, regime_conso TEXT NOT NULL, du TEXT NOT NULL, au TEXT,
  code_taux TEXT NOT NULL, vatex TEXT, mention TEXT,
  PRIMARY KEY (regle_tva_id, version, classe_fiscale_id, regime_conso, du),
  FOREIGN KEY (regle_tva_id, version) REFERENCES r_regle_tva) STRICT, WITHOUT ROWID;

CREATE TABLE r_taux_tva (taux_tva_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT NOT NULL,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code_taux TEXT NOT NULL, territoire_tva TEXT NOT NULL, PRIMARY KEY (taux_tva_id, version)) STRICT;
CREATE TABLE r_taux_tva_periode (taux_tva_id BLOB NOT NULL, version INTEGER NOT NULL, du TEXT NOT NULL, au TEXT,
  taux_bp INTEGER NOT NULL CHECK (taux_bp BETWEEN 0 AND 10000), categorie_untdid TEXT NOT NULL, vatex TEXT, mention TEXT,
  reference_juridique TEXT NOT NULL, PRIMARY KEY (taux_tva_id, version, du),
  FOREIGN KEY (taux_tva_id, version) REFERENCES r_taux_tva) STRICT, WITHOUT ROWID;

-- ===== Contributions, consignes =====
CREATE TABLE r_contribution (contribution_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  article_id BLOB NOT NULL, type_contribution TEXT NOT NULL, PRIMARY KEY (contribution_id, version)) STRICT;
CREATE TABLE r_contribution_periode (contribution_id BLOB NOT NULL, version INTEGER NOT NULL,
  debut_ms INTEGER NOT NULL, fin_ms INTEGER, montant_ttc INTEGER NOT NULL CHECK (montant_ttc >= 0),
  PRIMARY KEY (contribution_id, version, debut_ms),
  FOREIGN KEY (contribution_id, version) REFERENCES r_contribution) STRICT, WITHOUT ROWID;
CREATE TABLE r_consigne (consigne_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, libelle TEXT NOT NULL, article_consigne_id BLOB NOT NULL,
  periodes TEXT NOT NULL,                                      -- JSON [{debut_ms, fin_ms?, montant_ttc}]
  PRIMARY KEY (consigne_id, version)) STRICT;

-- ===== Tarification =====
CREATE TABLE r_liste_prix (liste_prix_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, libelle TEXT NOT NULL, type_liste TEXT NOT NULL, base_prix TEXT NOT NULL CHECK (base_prix IN ('TTC','HT')),
  priorite INTEGER NOT NULL, publique INTEGER NOT NULL,
  portee TEXT NOT NULL,                                        -- JSON [{etablissement_id?, canal?, salle_id?, preset_id?, groupe_client_id?}]
  PRIMARY KEY (liste_prix_id, version)) STRICT;
CREATE TABLE r_prix (prix_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  liste_prix_id BLOB NOT NULL, article_id BLOB NOT NULL, PRIMARY KEY (prix_id, version)) STRICT;
CREATE INDEX r_prix_cle ON r_prix (article_id, liste_prix_id, version);
CREATE TABLE r_prix_periode (prix_id BLOB NOT NULL, version INTEGER NOT NULL, palier_milli INTEGER NOT NULL,
  debut_ms INTEGER NOT NULL, fin_ms INTEGER, montant INTEGER NOT NULL CHECK (montant >= 0),
  PRIMARY KEY (prix_id, version, palier_milli, debut_ms),
  FOREIGN KEY (prix_id, version) REFERENCES r_prix) STRICT, WITHOUT ROWID;

CREATE TABLE r_regle_prix (regle_prix_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, libelle_ticket TEXT NOT NULL, type_regle TEXT NOT NULL,
  valeur_bp INTEGER, valeur_montant INTEGER, n_achetes INTEGER, m_offerts INTEGER, lot_quantite INTEGER, lot_prix INTEGER,
  debut_ms INTEGER NOT NULL, fin_ms INTEGER, quantite_min_milli INTEGER NOT NULL, cumulable INTEGER NOT NULL,
  priorite INTEGER NOT NULL, coupon_requis INTEGER NOT NULL, annonce_reduction INTEGER NOT NULL, nature_annonce TEXT,
  cibles TEXT NOT NULL, portee TEXT NOT NULL, creneaux TEXT NOT NULL, paliers TEXT NOT NULL,  -- JSON
  references_prix TEXT NOT NULL,                               -- JSON [{article_id, etablissement_id?, canal?, prix_reference_ttc}]
  codes_coupon TEXT NOT NULL,                                  -- JSON [{code_coupon, usage_max?}]
  PRIMARY KEY (regle_prix_id, version)) STRICT;
CREATE INDEX r_regle_prix_fenetre ON r_regle_prix (debut_ms, fin_ms);

CREATE TABLE r_remise_predefinie (remise_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, libelle TEXT NOT NULL, portee TEXT NOT NULL, type_remise TEXT NOT NULL,
  valeur_bp INTEGER, valeur_montant INTEGER, plafond_bp INTEGER, droit_requis TEXT NOT NULL, motif_code TEXT NOT NULL,
  PRIMARY KEY (remise_id, version)) STRICT;

-- ===== Index dérivés de recherche (technique.db, catégorie C, reconstruits à chaque jeu) =====
-- CREATE VIRTUAL TABLE recherche_article USING fts5(libelle, code, article_id UNINDEXED, tokenize = 'unicode61 remove_diacritics 2');
-- FTS5 fait partie de SQLite (domaine public).
```

Les vues `v_<x>_applicable` de REF (paramétrées par `r_meta.date_metier_courante`) suffisent pour les objets non programmables. Pour les séries datées, la lecture § 2.3 est faite par `tilo-domain::referentiel::en_vigueur` sur les lignes chargées en mémoire (le catalogue d'un établissement tient en quelques dizaines de Mo), jamais par une requête SQL ad hoc : un seul code de résolution, partagé avec le serveur et `tilo-verify`.

### 6.3 Contenu d'un jeu de catalogue

Un **jeu** (REF § 4.13, `referentiel.jeu`, périmètre `POSTE` ou `SITE`, un par établissement) contient, pour chaque objet du catalogue **pertinent pour l'établissement** :
- la version en vigueur à la date de constitution du jeu, et **toutes les versions postérieures** déjà publiées (bascules programmées, fiscales ou commerciales) ;
- les objets retirés (`actif = false`) en vigueur : un objet retiré n'est jamais « oublié » par un delta (leçon d'openpos citée par l'étude A : une pierre tombale perdue rend un article vendable à tort) ;
- filtre de pertinence : listes de prix et règles dont une portée vise l'établissement (ou sans portée), prix de ces listes, règles de balance globales ou de l'établissement, articles diffusés dans l'établissement (et leurs composants, options, catégories ancêtres), règle de TVA du territoire et règles spéciales, taux du territoire et des codes spéciaux, toutes les classes fiscales.

Les listes `NOMINATIVE` sont incluses (non nominatives par construction, TECH-CAT-22) ; leur **affectation** à un client ne l'est pas (donnée C, consultée en ligne ou via l'extrait clients facultatif de `technique.db`, REF § 6.4).

Racine du jeu : Merkle SHA-512 des `hash_contenu` triés par `(domaine, objet_id, version)` (IN § 2.3 règle 3, REF § 4.13), construction et séparation de domaine de MS § 4.4.

### 6.4 Protocole de synchronisation descendante

```text
1. Publication (serveur)
   À chaque modification du catalogue (regroupée : au plus une publication par minute et par établissement) ou à la demande :
   - calcul du jeu cible (§ 6.3) → INSERT referentiel.jeu (jeu_hash, membres, jeu_precedent, version_logicielle_min) ;
   - dans la MÊME transaction : JET REFERENTIEL_PUBLIE (chaîne SRV-<etab>, doublement signé) :
     { perimetre, etablissement, jeu_hash, jeu_precedent, nb_versions, nb_nouvelles,
       bascules_futures: [{domaine, objet_id, version, effet: date ou instant}], version_logicielle_min }.

2. Interrogation (poste ; à la connexion, toutes les 5 min, sur notification serveur, et avant l'ouverture de session)
   GET  /v1/etablissements/{etab}/referentiel/tete?perimetre=POSTE
        → 200 { jeu_hash, publication: {canon_b64, signatures[]} }        (le JET REFERENTIEL_PUBLIE scellé)
        → 304 si jeu_hash = celui du dernier REFERENTIEL_APPLIQUE du poste

3. Manifeste
   GET  /v1/referentiel/jeux/{jeu_hash}/manifeste
        → 200 { membres_b64 }  liste canonique (domaine, objet_id, version, hash_contenu), triée

4. Versions manquantes (différentiel)
   POST /v1/referentiel/versions   corps : { cles: [(domaine, objet_id, version)…] }   (≤ 2 000 clés)
        → 200 { versions: [{domaine, objet_id, version, canon_b64}] }      (≤ 8 Mo par réponse, pagination)
   Instantané complet (premier démarrage, reconstruction) = même appel avec toutes les clés du manifeste.

5. Vérification (poste, avant toute écriture) — échec à une étape ⇒ jeu refusé, ancien jeu conservé,
   JET ANOMALIE_INTEGRITE {nature: REFERENTIEL, motif, jeu_hash} dans la chaîne du poste
   a. signatures ML-DSA-87 et ECDSA P-384 du JET REFERENTIEL_PUBLIE (certificats de service, politique en vigueur) ;
      source SRV-<etab> de l'établissement du poste ; jeu_precedent connu ou instantané complet ;
   b. version_logicielle_min ≤ version du poste (sinon : jeu mis en attente, alerte « mise à jour requise ») ;
   c. pour chaque version reçue : SHA-512 du canon = hash_contenu du manifeste ; schéma Rust valide ;
   d. racine Merkle recalculée sur le manifeste = jeu_hash ; toutes les versions du manifeste présentes localement ;
   e. reconstruction des contrôles de cohérence : exclusions de périodes, totalité de la matrice de TVA,
      non-rétroactivité, références existantes (I-CAT-25).

6. Application atomique (une transaction du fichier fiscal)
   BEGIN IMMEDIATE ;
     INSERT ref_version (versions absentes uniquement ; ajout seul) ;
     allocation du seq du JET ; INSERT ref_jeu (jeu_hash, recu_le_ms, applique_seq = ce seq, membres, publication) ;
     scellement JET REFERENTIEL_APPLIQUE { hash_jeu, publication_ref {source_id, seq, hash}, nb_versions,
                                           jeu_precedent, bascules_futures_nb } ;
   COMMIT ;
   puis reconstruction de referentiel.db dans un fichier temporaire, vérification de son empreinte (r_meta),
   renommage atomique, réouverture. Une panne entre COMMIT et renommage est rattrapée au démarrage
   (empreinte ≠ jeu_hash du dernier REFERENTIEL_APPLIQUE ⇒ reconstruction, REF § 6.1).

7. Bascule dans le panier
   Un nouveau jeu n'est utilisé qu'entre deux tickets : un panier ou une commande ouverte garde les valeurs
   résolues à l'ajout de chaque ligne (D-CAT-03 a) ; une ligne ajoutée après l'application utilise le nouveau jeu.

8. Accusé
   Le JET REFERENTIEL_APPLIQUE remonte par la synchronisation montante (MS § 7) ; le serveur ajoute une ligne
   referentiel.jeu_livraison (applique_seq) — ajout seul.
```

Extension proposée de MS § 3.7 : colonne `publication BLOB NOT NULL` dans `ref_jeu` (canon et signatures du JET `REFERENTIEL_PUBLIE`), pour que la preuve « ce jeu venait bien du serveur » reste locale et vérifiable par `tilo-verify` sur une copie du poste (D-CAT-20).

### 6.5 Postes virtuels web et mode formation

- **Poste virtuel web** (`WEB-<site>`, MS § 7.6) : il résout avec le même moteur, sur le jeu de périmètre `SITE`, et scelle `REFERENTIEL_APPLIQUE` dans sa chaîne avant de l'utiliser ; aucun accès direct aux tables `referentiel.*` pour résoudre un prix (même code que le poste, pas de requête SQL divergente).
- **Formation** (CLAUDE.md règle 4) : la base formation utilise le **même** jeu (lecture seule) et scelle son propre `REFERENTIEL_APPLIQUE` dans la chaîne `F-*` ; aucune publication de catalogue n'est possible depuis le mode formation ; un catalogue de démonstration éventuel vit dans une base d'assujetti de démonstration distincte.

### 6.6 Comportement hors ligne

| Situation | Comportement |
|---|---|
| Hors ligne, bascule programmée (prix, taux) dans le jeu appliqué | appliquée seule à l'instant / la date d'effet (§ 2.3) |
| Hors ligne, version publiée au serveur mais non reçue | le poste vend avec son jeu (valeurs correctes au regard de ce qu'il sait) ; le ticket les recopie ; à l'ingestion, le serveur compare chaque ligne au résultat de la résolution sur le jeu qui était **en vigueur au serveur** à l'instant de la ligne et, en cas d'écart sur un taux, inscrit `REFERENTIEL_ECART` (proposé, § 8) pour traitement (retour + vente si nécessaire, jamais de modification) |
| Âge du jeu appliqué > paramètre `referentiel.age_max_alerte` (proposé, défaut 24 h) | alerte à l'écran ; JET `REFERENTIEL_OBSOLETE` (ALERTE) une fois par jour métier |
| Une version **fiscale** existe au serveur avec `effet_au` ≤ aujourd'hui et le poste est en ligne mais ne l'a pas appliquée | **ouverture de session refusée** tant que le jeu n'est pas appliqué (contrôle à l'ouverture, en ligne seulement) |
| Jeu refusé (§ 6.4 étape 5) | ancien jeu conservé, vente possible, JET `ANOMALIE_INTEGRITE`, alerte ; nouvel essai à l'interrogation suivante |
| Cache `referentiel.db` corrompu | reconstruction depuis `ref_version` (REF § 6.1) ; si `ref_version` est lui-même incomplet : état `BLOQUE` (IN § 7.4) jusqu'à resynchronisation |

---

## 7. Algorithme normatif de résolution du prix et du taux

Fonctions pures de `tilo-domain` (aucune I/O, aucune horloge implicite : l'instant est un paramètre), identiques sur le poste, le serveur et dans `tilo-verify`. Montants en centimes `i64`, quantités en millièmes, taux en points de base ; calculs intermédiaires en `rust_decimal` ; arrondi unique de MET § 4.1 (demi s'éloignant de zéro, D-MET-21).

### 7.1 Entrées

| Entrée | Origine | Remarque |
|---|---|---|
| jeu `J` | dernier jeu appliqué (poste) ; jeu du site (web) ; jeu en vigueur au serveur à l'instant (contrôle d'ingestion) | |
| établissement : `etablissement_id`, `territoire_tva`, `fuseau`, `liste_prix_defaut_id`, `regime_conso_defaut` | REF `etablissement_version` applicable | |
| poste : `poste_id`, `profil`, `liste_prix_id`, `regime_conso_defaut` ; canal | REF `poste_version` (canal déduit du profil ou du site) | |
| préréglage choisi, salle (zone), régime du panier, régime de la ligne | panier (catégorie C) | |
| groupe de clients, listes nominatives affectées | client identifié : REF `metier.client.groupe_client_id` → `groupe_client_version` ; `metier.affectation_liste_prix` | seuls des **identifiants de listes** entrent dans le moteur, jamais l'identité |
| règle de TVA spéciale | assujetti en franchise (REF `assujetti.regime_tva = FRANCHISE_BASE`) ; groupe de clients (`regle_tva_id` spéciale, ex-« position fiscale ») | |
| article, quantité, saisie | lecture (code-barres, bouton, recherche), balance, saisie du prix libre | |
| instant `t` de l'**ajout** de la ligne ; `D` = date métier ; `d` = date civile locale ; `h` = heure locale | horloge du poste (MS § 6.5) | D-CAT-03 a, D-MET-07 a |

### 7.2 Esquisse Rust (types seulement)

```rust
pub struct ContexteVente {
    pub etablissement: EtablissementId,
    pub territoire: TerritoireTva,
    pub fuseau: Fuseau,
    pub poste: PosteId,
    pub canal: Canal,
    pub preset: Option<PresetId>,
    pub salle: Option<SalleId>,
    pub regime_panier: Option<RegimeConsommation>,
    pub regime_defaut: RegimeConsommation,          // poste, sinon établissement
    pub liste_poste: Option<ListePrixId>,
    pub liste_etablissement: Option<ListePrixId>,
    pub groupes_client: Vec<GroupeClientId>,        // non nominatif
    pub listes_nominatives: Vec<ListePrixId>,       // issues de l'affectation, sans identité
    pub regle_tva_speciale: Option<RegleTvaId>,     // franchise de l'assujetti, groupe B2B
    pub base_ticket: BasePrix,                      // TTC sauf contexte professionnel
}

pub struct DemandeLigne {
    pub article: ArticleId,
    pub quantite: Quantite,                         // millièmes ; entière pour PIECE
    pub instant: Horodatage,                        // ajout de la ligne
    pub regime_ligne: Option<RegimeConsommation>,
    pub saisie: Saisie,
}

pub enum Saisie {
    Bouton,
    Code { type_code: TypeCode, valeur: String },
    Balance { code: String, regle: RegleBalanceRef, valeur_decodee: ValeurBalance },  // poids ou prix intégré
    Pesee(PeseeStable),                             // poids net, tare, identifiant de balance, référence alibi
    PrixLibre(Centimes),
}

pub struct PrixResolu {
    pub pu: PrixUnitaire,
    pub base: BasePrix,                             // TTC | HT
    pub origine: OriginePrix,
}
pub enum OriginePrix {
    Liste { liste: VersionRef<ListePrixId>, code_liste: CodeMetier, prix: VersionRef<PrixId>, palier: Quantite },
    Etiquette { regle: VersionRef<RegleBalanceId> },
    PrixLibre,
}

pub struct TauxResolu {
    pub taux: TauxTva,                              // points de base
    pub code_taux: CodeTaux,
    pub categorie: CategorieTvaUntdid,
    pub vatex: Option<CodeVatex>,
    pub mention: Option<String>,
    pub classe: CodeMetier,                         // code de la classe fiscale
    pub regime: RegimeConsommation,
    pub source: (VersionRef<RegleTvaId>, VersionRef<TauxTvaId>),
}

pub struct RemiseResolue {
    pub origine: OrigineRemise,                     // Regle { code, version } | Manuelle { code, motif } | PartTicket
    pub libelle: Libelle,
    pub montant: Centimes,                          // ≥ 0, ≤ brut restant
}

pub struct LigneResolue {
    pub article: VersionRef<ArticleId>,
    pub libelle: Libelle,                           // libelle_ticket ou libelle, valeurs d'attributs comprises
    pub code_article: CodeMetier,
    pub categorie: CodeMetier,
    pub unite: Unite,
    pub nature_operation: NatureOperation,
    pub quantite: Quantite,
    pub prix: PrixResolu,
    pub prix_barre: Option<PrixUnitaire>,           // prix de référence figé de la promotion annoncée
    pub remises: Vec<RemiseResolue>,
    pub taux: TauxResolu,
    pub contributions: Vec<(TypeContribution, Centimes)>,   // « dont », par unité
    pub pesee: Option<PeseeRecopiee>,
    pub role: RoleLigne,                            // Simple | Composition | Composant | Option (D-MET-03)
    pub parent: Option<u16>,
}

pub enum ResolutionError {
    ArticleInconnu, ArticleRetire, NonDiffuse, NatureNonVendable, ArticleIndisponible,
    QuantiteInvalide, PeseeInstable, ArticleSansPrix, BaseIncompatible,
    TauxIndetermine { classe: ClasseFiscaleId, regime: RegimeConsommation, territoire: TerritoireTva, date: DateCivile },
    ContributionSuperieureAuPrix, CompositionIncomplete, CycleOptions, CodeInconnu, CodeAmbigu,
}

pub trait JeuReferentiel {   // implémenté sur le cache r_* (poste) et sur les versions PostgreSQL (serveur, verify)
    fn article(&self, id: ArticleId, t: Horodatage, d: DateMetier) -> Option<&ArticleV>;
    fn code_barre(&self, type_code: TypeCode, valeur: &str, regle: Option<RegleBalanceId>) -> Option<&CodeBarreV>;
    fn listes_candidates(&self, ctx: &ContexteVente, t: Horodatage, d: DateMetier) -> Vec<&ListePrixV>;
    fn prix(&self, liste: ListePrixId, article: ArticleId, t: Horodatage, d: DateMetier) -> Option<&SeriePrix>;
    fn regles_prix(&self, t: Horodatage, d: DateMetier) -> &[RegleePrixV];
    fn regle_tva(&self, territoire: TerritoireTva, speciale: Option<RegleTvaId>, d: DateMetier) -> Option<&RegleTvaV>;
    fn taux(&self, code: CodeTaux, territoire: TerritoireTva, d: DateMetier) -> Option<&SerieTaux>;
    fn contributions(&self, article: ArticleId, t: Horodatage, d: DateMetier) -> Vec<&SerieContribution>;
}

pub fn resoudre_ligne(j: &impl JeuReferentiel, ctx: &ContexteVente, dem: &DemandeLigne)
    -> Result<LigneResolue, ResolutionError>;
pub fn appliquer_promotions(j: &impl JeuReferentiel, ctx: &ContexteVente, panier: &mut [LigneResolue])
    -> Result<(), ResolutionError>;                // réévaluée à chaque modification du panier
pub fn resoudre_composition(j: &impl JeuReferentiel, ctx: &ContexteVente, menu: &DemandeLigne,
                            choix: &[ChoixSaisi]) -> Result<Vec<LigneResolue>, ResolutionError>;
```

### 7.3 Résolution du prix unitaire (ordre de priorité)

```text
ENTRÉE : J, ctx, dem (t, D, d)

0. Article
   a ← version de dem.article en vigueur (§ 2.3 règle de lecture) ; absent ⇒ ArticleInconnu ; a.actif = faux ⇒ ArticleRetire
   a.nature ∉ {STANDARD, COMPOSITION, OPTION, BON_UNIQUE} ⇒ NatureNonVendable              (D-CLO-04)
   a.diffusion = RESTREINTE et aucune cible (etablissement ∈ {ctx.etab, *}, canal ∈ {ctx.canal, *}) ⇒ NonDiffuse
     (MVP : portée d'établissements de la version d'article, règle portee_vise, D-CAT-31 ; refus HorsPortee avant tilo-domain)
   indisponibilité locale ⇒ ArticleIndisponible (déblocage possible par un droit, sans JET : donnée C)
   quantité cohérente avec a.mode_quantite (ENTIERE ⇒ multiple de 1000 ; PESEE ⇒ Saisie::Pesee ou Balance POIDS)

1. Prix imposé par la saisie (ne consulte aucune liste)
   Saisie::Balance{nature PRIX}  ⇒ pu = prix décodé ; quantité = 1000 ; origine = Etiquette      (D-MET-08 a)
   a.prix_libre et Saisie::PrixLibre(p) ⇒ pu = p ; origine = PrixLibre ; base = TTC

2. Listes candidates, dans cet ORDRE DE SPÉCIFICITÉ (niveau décroissant), puis priorité décroissante, puis code croissant :
     niveau 7  NOMINATIVE     ∈ ctx.listes_nominatives
     niveau 6  GROUPE_CLIENT  portée.groupe_client_id ∈ ctx.groupes_client
     niveau 5  PRESET         portée.preset_id = ctx.preset          (et la liste désignée par le préréglage)
     niveau 4  ZONE           portée.salle_id = ctx.salle            (et la liste désignée par la salle, REF)
     niveau 3  CANAL          portée.canal = ctx.canal (et portée.etablissement ∈ {ctx.etab, NULL})
     niveau 2  ETABLISSEMENT  portée.etablissement_id = ctx.etab     (et liste du poste, puis de l'établissement, REF)
     niveau 1  BASE           toujours, en dernier
   Exclure : listes inactives ; listes dont base_prix ≠ ctx.base_ticket (un ticket ne mélange pas les bases, MET § 4.3).

3. Pour chaque liste L dans l'ordre :
     S ← série (L, a) ; absente ⇒ liste suivante
     V ← version de S en vigueur à t (§ 2.3) ; V.actif = faux ⇒ liste suivante
     P ← périodes de V contenant t ; aucune ⇒ liste suivante (trou)
     palier ← max{ p.palier_milli ∈ P : p.palier_milli ≤ dem.quantite } ; aucun ⇒ liste suivante
     ⇒ pu = palier.montant ; base = L.base_prix ; origine = Liste{L, S/V, palier} ; FIN
   Aucune liste ⇒ ArticleSansPrix (la vente de cet article est refusée ; I-CAT-20 exige un prix BASE pour tout
   article actif vendable non prix_libre, contrôle de publication, mais un trou programmé reste possible).

4. Pesée (MET § 4.7) : Saisie::Pesee ou Balance{POIDS} ⇒ quantité = grammes nets ; brut = arrondir(pu × q / 1000).
   Le prix au kilo résolu en 3 est le pu ; les données de pesée sont recopiées (§ 7.7).
```

Le **palier** s'applique à la quantité de la **ligne**, pas au cumul du panier (D-CAT-30) ; un prix dégressif sur le panier passe par une règle `PALIER_QUANTITE`.

### 7.4 Promotions et remises

```text
Pour chaque ligne l (réévaluation complète à chaque modification du panier ; figé à la validation) :
  candidates ← règles R du jeu telles que :
     R.actif ; t(l) ∈ R.periode ; (R.creneaux vide ou (jour, h) de t(l) dans un créneau, heure locale) ;
     portée vide ou une portée qui correspond (etab, canal, salle, preset, groupe) ;
     cible : article(l), son produit ou une catégorie ancêtre ∈ cibles non exclues, et aucune exclusion ne le vise ;
     quantité ≥ R.quantite_min_milli ; R.coupon_requis ⇒ un code de R.codes a été présenté et est valide.
  Valeur de chaque règle (remise ≥ 0, jamais une ligne négative, MET § 2.5.2) :
     PRIX_FIXE           remise = max(0, brut − arrondir(R.valeur_montant × q / 1000))
     REMISE_POURCENT     remise = arrondir(brut × R.valeur_bp / 10000)
     REMISE_MONTANT      remise = min(brut, arrondir(R.valeur_montant × q / 1000))
     PALIER_QUANTITE     palier le plus haut ≤ quantité cumulée des lignes ciblées ⇒ pourcentage ou prix unitaire
     N_ACHETES_M_OFFERTS et LOT_PRIX : calculés sur l'ensemble des lignes ciblées du panier, unités triées par prix
                         unitaire croissant (les moins chères sont offertes), remise répartie au plus fort reste
                         sur les lignes concernées (MET § 4.4)
  Sélection :
     non cumulables : la plus favorable au client (remise maximale) ; égalité ⇒ priorité décroissante ⇒ code croissant
     cumulables     : appliquées ensuite, par priorité décroissante puis code, chacune sur le net restant, arrondie à
                      chaque étape ; le total des remises ne dépasse jamais le brut
  Prix barré : si la règle retenue a annonce_reduction, prix_barre = prix_reference_ttc figé (regle_prix_reference
     pour l'article, l'établissement et le canal ; à défaut de ligne : pas de prix barré, et la publication l'interdit, I-CAT-23)
     et seulement s'il dépasse strictement le prix unitaire net de toutes les remises de promotion (LEG-CAT-11).
     Réalisé : une référence unique par article, le plus bas prix de tous les établissements visés, au poste et sur le site.
     Saisie : refusée si le prix obtenu au début n'est pas sous la référence. Avant publication : la référence d'une
     réduction pas encore commencée est recalculée ; une baisse demande une nouvelle version de la promotion.
Puis : remises manuelles de ligne (remise_predefinie, droit et plafond du rôle, motif) ; puis remise de ticket
répartie au plus fort reste (MET § 4.4).
```

Consommation des coupons (V2) : la ligne recopie le code de coupon dans sa remise ; le décompte des usages est dérivé des tickets scellés (catégorie C, idempotent), jamais un compteur que l'on décrémente sans preuve (F-TAR-04).

### 7.5 Résolution du taux de TVA

```text
classe  ← a.classe_fiscale_id (composant : classe du composant ; option payante : classe de son article OPTION)
regime  ← dem.regime_ligne ?? ctx.regime_panier ?? preset.regime_conso ?? ctx.regime_defaut ?? SANS_OBJET
regle   ← si ctx.regle_tva_speciale : cette règle SPECIALE ; sinon la règle TERRITOIRE de ctx.territoire
          (version en vigueur à D ; absente ⇒ TauxIndetermine)
entrée  ← entrée (classe, regime) de la version, dont la période contient d (date civile locale de t)
          absente ⇒ TauxIndetermine            « fail closed » : jamais de taux par défaut (étude B § 2.7 f)
taux    ← série (entrée.code_taux, ctx.territoire) ; version en vigueur à D ; période contenant d
          absente ⇒ TauxIndetermine
résultat ← { taux_bp, code_taux, categorie_untdid, vatex = entrée.vatex ?? période.vatex,
             mention = entrée.mention ?? période.mention, classe = code, regime }
```

Une règle **spéciale** (franchise, export, autoliquidation) doit elle aussi être totale pour les classes qu'elle couvre ; si elle ne couvre pas une classe, la résolution échoue (pas de repli silencieux sur la règle du territoire) [à vérifier : cas mixtes B2B, hors MVP]. Une fois la ligne ajoutée, le taux est **figé dans le panier** et recalculé uniquement si le régime de la ligne ou du panier change avant validation (MET § 2.4.4).

### 7.6 Contributions, compositions, options

- **Contributions** : pour chaque série (article, type) en vigueur à *t*, montant unitaire `c` ; contrôle `Σ c ≤ pu TTC` (sinon `ContributionSuperieureAuPrix`) ; la ligne recopie `c × q` par type (« dont éco-participation »). La contribution est **incluse** dans le prix et dans la base de TVA (LEG-CAT-15) ; une remise sur la ligne ne la diminue pas [à vérifier VC-06].
- **Composition** (MET § 4.5, D-MET-06) : prix du menu `P` résolu comme un article (§ 7.3, § 7.4) ; choix contrôlés (min/max par groupe) ; poids de ventilation = `poids_ventilation` (`POIDS_FIXES`) ou prix unitaire du composant **résolu dans le même contexte et au même instant** (`PRORATA_PRIX_CARTE`, D-CAT-25) ; ventilation au plus fort reste ; chaque composant reçoit son taux (§ 7.5, sa classe, le régime de la ligne menu) ; suppléments portés par le composant. Ligne parent `COMPOSITION` à montants nuls, lignes enfants ventilées (D-MET-03).
- **Options** : précision gratuite = texte (non recopié, D-MET-04 a) ; option payante = ligne enfant de l'article `OPTION` (prix § 7.3, taux § 7.5) ; `gratuits` premiers choix d'un groupe à prix nul (les moins chers d'abord), ce qui se traduit par une remise de 100 % de la ligne enfant, origine `OPTION_GRATUITE`.

### 7.7 Valeurs recopiées dans la ligne de ticket scellée

| Champ de `lignes[]` | Valeur | Statut dans le canon |
|---|---|---|
| `num`, `article_ref {id, version}` | | MS § 3.4.1 |
| `libelle` | libellé ticket (ou libellé) français de la version, valeurs d'attributs comprises | MS § 3.4.1 (obligatoire) |
| `quantite_milli`, `unite` | | MS § 3.4.1 |
| `pu_ttc`, `pu_ht` | PU résolu (§ 7.3) ; l'autre base est informative | MS § 3.4.1 |
| `base_calcul` | `TTC` / `HT` | D-MET-05 b (défaut) |
| `remise_ttc` | somme des remises de la ligne | MS § 3.4.1 |
| `taux_tva_bp`, `total_ht`, `total_tva`, `total_ttc` | | MS § 3.4.1 |
| `categorie` | code de la catégorie | MS § 3.4.1 |
| `regime` | `CA` | MS § 3.4.1, D-CLO-04 |
| `prix_reference` | PU du référentiel si prix modifié à la volée (JET `PRIX_MODIFIE`) | MS § 3.4.1 |
| `role`, `parent_num`, `pu_ttc_affiche` | menus et options | D-MET-03 |
| `part_remise_ticket` | | D-MET-09 |
| `nature_operation` | `BIEN` / `SERVICE` | **D-CAT-01** (obligatoire proposé) |
| `classe_fiscale`, `regime_conso`, `categorie_tva` (UNTDID), `vatex`? | explication du taux ; agrégats e-reporting sans catalogue (TECH-CAT-21) | **D-CAT-22** |
| `remises[] {origine, code, libelle, montant}` | promotion ou remise appliquée, imprimée (F-TAR-03) | **D-CAT-22** |
| `liste_prix` | code de la liste d'origine du PU | **D-CAT-22** |
| `prix_barre` | prix de référence annoncé | **D-CAT-06** |
| `contributions[] {type, montant}` | « dont éco-participation » | **D-CAT-06** |
| `pesee {poids_net_g, tare_g, pu_kg_ttc, balance_id, pesee_ref}` ou `etiquette {regle_balance, code_lu}` | métrologie (TECH-CAT-14) | **D-CAT-05** / D-MET-08 |

**Jamais recopiés** : coût d'achat, marge, identité du client ou de la liste nominative (seul son code), code-barres lu (sauf code d'étiquette à prix intégré, preuve du prix étiqueté), allergènes, médias. Pour une **correction**, toutes ces valeurs viennent du canon de l'original (IN § 4.3 règle 3), jamais d'une nouvelle résolution.

---

## 8. Événements JET du catalogue

### 8.1 Règles

1. Toute version insérée dans une table du catalogue est accompagnée, **dans la même transaction**, d'un JET `PARAM_MODIFIE` ou `PARAM_FISCAL_MODIFIE` (IN § 2.3 règle 2) que la version cite (`jet_source_id`, `jet_seq`) ; `referentiel.exiger_jet()` (version étendue aux lots, REF § 5.2, D-REF-14) refuse sinon la transaction.
2. Chaîne : portée assujetti (catalogue maître, classes, règles et taux, listes sans portée d'établissement) → `SRV-A` ; objet dont toutes les portées visent un seul établissement (liste `ETABLISSEMENT`, règle de balance locale, promotion locale) → `SRV-<etab>` (REF § 1.6).
3. Les lignes filles ne produisent pas de JET propre : elles sont couvertes par le `hash_contenu` de leur version, et le JET en donne un **résumé** (`resume_diff`).
4. Le détail (`details`) ne contient aucune donnée personnelle (listes non nominatives) ni secret ; entiers seulement (montants en centimes, taux en bp), dates RFC 3339.
5. Import en lot (F-CAT-05) : un JET de lot couvre au plus 500 versions (`details.membres[]` + racine Merkle) ; au-delà, plusieurs JET dans la même transaction (D-REF-14).

### 8.2 Correspondance tables → JET

| Table | Code | Domaine (`details.domaine`) | Effet | Validation |
|---|---|---|---|---|
| `categorie_version`, `produit_version`, `attribut_version`, `article_version`, `code_barre_version`, `regle_balance_version`, `composition_version`, `groupe_options_version`, `grille_vente_version` | `PARAM_MODIFIE` | `CATALOGUE` | immédiat ou `effet_au` | simple |
| `liste_prix_version`, `prix_version`, `regle_prix_version`, `remise_predefinie_version`, `preset_vente_version`, `contribution_version`, `emballage_consigne_version` | `PARAM_MODIFIE` | `PRIX` | périodes (programmable) | simple ; droit `PRIX_GERER` (REF § 9) |
| `classe_fiscale_version`, `regle_tva_version`, `taux_tva_version` | `PARAM_FISCAL_MODIFIE` | `TVA` | `effet_au` ≥ J + 1, périodes | **double** (proposition / décision, REF § 1.5) |
| `unite_constante` | `MIGRATION_SCHEMA` | — | migration | migration signée |

### 8.3 Contenu des événements

**`PARAM_MODIFIE` / `PARAM_FISCAL_MODIFIE`** (champs communs IN § 6.4 : `domaine`, `table`, `id`, `version`, `hash_contenu`, `resume_diff`, `auteur` ; fiscal : `effet_au`, `validateurs[2]`), compléments catalogue :

| Champ de `details` | Contenu | Présent pour |
|---|---|---|
| `cle_metier` | code de l'objet ou clé de série (ex. `{liste: "BASE", article: "CAF-001"}`, `{code_taux: "REDUIT", territoire: "CORSE"}`) | tous |
| `operation` | `CREATION`, `MODIFICATION`, `ACTIVATION`, `RETRAIT` (`actif` passe à faux), `REACTIVATION` | tous |
| `resume_diff` | liste bornée (≤ 50) de `{champ, avant, apres}` ; pour une série : `{palier, debut, fin, avant, apres}` des périodes **ajoutées, modifiées ou supprimées à partir de l'effet** | tous |
| `effet` | `{premiere_date_effet, derniere_date_effet}` : bornes des changements programmés (un contrôleur sait quand le prix est devenu applicable, CP-02) | séries |
| `prix_reference` | `[{article, etablissement?, canal?, prix_reference_ttc, methode}]` figés (≤ 50, sinon racine Merkle) | `regle_prix_version` avec annonce |
| `motif` | texte de la proposition (fiscal) ou de la modification | facultatif ; fiscal : obligatoire |

Exemple (changement de prix programmé, valeurs fictives, sérialisé en JCS dans le canon du JET) :

```json
{"domaine":"PRIX","table":"prix_version","id":"0194f3a2-…","version":7,"hash_contenu":"9c1e…",
 "operation":"MODIFICATION","cle_metier":{"liste":"BASE","article":"CAF-001"},
 "resume_diff":[{"palier":0,"debut":"2027-03-01T05:00:00.000Z","fin":null,"avant":180,"apres":190}],
 "effet":{"premiere_date_effet":"2027-03-01T05:00:00.000Z","derniere_date_effet":"2027-03-01T05:00:00.000Z"},
 "auteur":"0193…"}
```

**Événements de distribution et de vente** :

| Code | Statut | Chaîne | Gravité | `details` |
|---|---|---|---|---|
| `REFERENTIEL_PUBLIE` | **nouveau** (D-CAT-20) | `SRV-<etab>` | INFO | `perimetre`, `etablissement`, `jeu_hash`, `jeu_precedent`, `nb_versions`, `nb_nouvelles`, `bascules_futures[] {domaine, id, version, effet}` (≤ 100, sinon nombre), `version_logicielle_min`, `auteur?` `{compte, role, origine, second_facteur}` (facultatif : absent des publications antérieures au 2026-12-19) |
| `REFERENTIEL_APPLIQUE` | existant (IN § 6.4), **complété** | poste, `WEB-*`, `F-*` | INFO | `hash_jeu`, `nb_versions`, `jeu_precedent` + `publication_ref {source_id, seq, hash}`, `bascules_futures_nb` |
| `REFERENTIEL_OBSOLETE` | **nouveau** (D-CAT-21) | poste | ALERTE | `hash_jeu`, `age_s`, `seuil_s` ; au plus un par jour métier |
| `REFERENTIEL_ECART` | **nouveau** (D-CAT-21) | `SRV-<etab>` (à l'ingestion) | ALERTE | `ticket_ref {source_id, seq, hash}`, `ligne`, `nature` (`TAUX` / `PRIX`), `valeur_ticket`, `valeur_attendue`, `jeu_poste`, `jeu_serveur` |
| `ANOMALIE_INTEGRITE` | existant | poste, serveur | CRITIQUE | `nature: REFERENTIEL`, `motif` (`SIGNATURE_PUBLICATION`, `HASH_VERSION`, `MERKLE`, `MEMBRE_MANQUANT`, `COHERENCE`), `jeu_hash` ; `nature: PROJECTION` pour le cache (REF § 6.1) |
| `PRIX_MODIFIE` | existant (IN § 6.4) | poste, web | I / A | prix saisi à la volée ≠ prix résolu : `prix_reference` = PU résolu par § 7.3 |
| `REMISE_SEUIL` | existant | poste | A | remise manuelle au-delà du seuil (REF `seuil.*`) |

Ces trois nouveaux codes relèvent du catalogue JET `code_v = 1` s'ils sont validés avant son gel (D-INA-02, D-CERT-02), sinon de `code_v = 2`.

---

## 9. Invariants I-CAT

Vérifiés **à l'écriture** (base ou `tilo-referentiel`), **à la réception** par le poste, **à l'ingestion** et par la **tâche périodique** du serveur ; les invariants marqués † sont aussi vérifiés par `tilo-verify` sur une archive.

| ID | Invariant | Où |
|---|---|---|
| I-CAT-01 | Aucune ligne des tables `referentiel.*` du catalogue n'est modifiée ni supprimée (`fiscal.interdit()`, privilèges) ; un objet n'est jamais supprimé, seulement retiré (`actif = false`) (LEG-INALT-01, F-CAT-12) | base |
| I-CAT-02 | Les lignes filles d'une version sont insérées dans la transaction de cette version, jamais après (`enfant_meme_tx`) | base |
| I-CAT-03 † | `hash_contenu` = SHA-512 de la forme canonique de la version **et de ses lignes filles** ; chaque version a son JET `PARAM_*` (ou JET de lot) de même empreinte (INV-INALT-11) | Rust, ingestion, verify |
| I-CAT-04 | Les clés naturelles sont figées et uniques dès la version 1 ; un code n'est jamais réattribué à un autre objet | base |
| I-CAT-05 | Versions contiguës par objet (I-INA-09) ; `valide_depuis` non décroissant | base |
| I-CAT-06 † | Non-rétroactivité : toute période d'une version commence au plus tôt à l'effet de cette version ; une version de promotion ne réécrit pas la partie passée de sa fenêtre | base |
| I-CAT-07 | Une date d'effet légale *L* est publiée dans une version d'`effet_au ≤ L − 1` ; aucune version fiscale publiée le jour J ne prend effet avant J + 1 (MS § 3.5 règle 5) | Rust, base (REF) |
| I-CAT-08 | Aucun chevauchement de périodes dans une version pour une même clé (prix × palier, taux, entrée classe × régime, référence, contribution, consigne) | base (EXCLUDE) |
| I-CAT-09 | Toute version fiscale (classe, règle, taux) a un valideur distinct de l'auteur et une décision `VALIDEE` de même empreinte (D-STO-10) | base (REF) |
| I-CAT-10 | L'arbre des catégories est sans cycle, de profondeur ≤ 4 | Rust, tâche |
| I-CAT-11 | Un article d'un produit à axes porte une valeur par axe ; la combinaison est unique parmi les articles actifs du produit ; un produit sans axe a exactement un article actif | Rust |
| I-CAT-12 | Un code-barres désigne au plus un article à un instant ; un article a au plus un code principal actif ; un GTIN est valide (clé GS1, 14 chiffres) et n'a jamais un préfixe 02/20-29 | base, Rust |
| I-CAT-13 | Pour un établissement, au plus une règle de balance active par préfixe (règles globales comprises) | Rust |
| I-CAT-14 | `article.alcool` ⇔ classe fiscale `alcool` ; alcool ⇒ titre alcoométrique et contrôle d'âge (TECH-CAT-05) | base, Rust |
| I-CAT-15 | Une composition : composants actifs, ni `COMPOSITION` ni nature hors CA, chacun avec une classe fiscale active ; `POIDS_FIXES` ⇒ tous les poids > 0 ; `PRORATA_PRIX_CARTE` ⇒ chaque composant a un prix `BASE` ; Σ poids > 0 pour toute combinaison minimale (LEG-CAT-06) | Rust |
| I-CAT-16 | Options : une option payante référence un article `OPTION` actif ; imbrication ≤ 3, sans cycle | Rust |
| I-CAT-17 | Matrice de TVA **totale** : chaque règle de territoire active couvre chaque classe active × chaque régime sur `[effet, +∞)` (TECH-CAT-02) | base (différé) |
| I-CAT-18 | Tout code de taux cité par une entrée a, pour le territoire, une période de taux couvrant la période de l'entrée | Rust, tâche |
| I-CAT-19 | `ZERO`, `EXONERE`, `HORS_CHAMP`, `FRANCHISE`, `AUTOLIQUIDATION` ⇒ taux 0 ; taux > 0 ⇔ catégorie `S` ; catégorie ≠ `S`, `Z` ⇒ VATEX ou mention | base, Rust |
| I-CAT-20 | Une seule liste `BASE`, TTC, jamais retirée ; tout article actif vendable sans prix libre a une série dans `BASE` couvrant l'instant de publication | base, Rust |
| I-CAT-21 | La portée d'une liste est cohérente avec son type ; une liste `NOMINATIVE` n'a aucune portée et un libellé non nominatif | Rust |
| I-CAT-22 | Une promotion commencée n'est jamais modifiée sur sa valeur ou sa cible : elle est close et remplacée | Rust |
| I-CAT-23 | Une promotion avec annonce de réduction a un prix de référence figé pour chaque article ciblé (et chaque établissement / canal de sa portée), égal au plus bas prix pratiqué des 30 jours précédant la première réduction de sa chaîne, sauf exception `PERISSABLE` (LEG-CAT-11) | Rust (publication) |
| I-CAT-24 † | Toute ligne de ticket recopie les valeurs du § 7.7 ; une correction recopie celles de l'original ; aucune vérification d'un ticket ne lit le catalogue | ingestion, verify |
| I-CAT-25 | Un jeu n'est appliqué que si : JET `REFERENTIEL_PUBLIE` valide (deux signatures), toutes les versions du manifeste présentes et d'empreinte exacte, racine Merkle exacte, et I-CAT-06/08/17 revérifiés ; le JET `REFERENTIEL_APPLIQUE` précède tout ticket qui utilise le jeu (INV-INALT-11) | poste, ingestion |
| I-CAT-26 | La résolution est déterministe : mêmes jeu, contexte et demande ⇒ même `LigneResolue`, sur toutes les plates-formes | Rust (tests croisés) |
| I-CAT-27 | Aucune publication de catalogue depuis la base formation ; le mode formation n'a aucun effet sur `metier.prix_public_jour` | Rust, base |

---

## 10. Cas de test et scénarios

### 10.1 Tests de propriétés (`proptest`, `tilo-domain` et `tilo-referentiel`)

| # | Propriété |
|---|---|
| P-01 | Pour toute chronologie générée et tout instant, `en_vigueur` renvoie au plus une valeur ; elle est celle de la plus grande version d'effet ≤ instant (oracle naïf) |
| P-02 | Publier une version *k + 1* ne change jamais la valeur lue pour un instant antérieur à son effet (non-rétroactivité) |
| P-03 | `resoudre_ligne` est stable par permutation de l'ordre de chargement des listes et des règles (départage total : niveau, priorité, code) |
| P-04 | Remises : `0 ≤ Σ remises ≤ brut` ; aucune ligne négative ; `N_ACHETES_M_OFFERTS` offre les unités les moins chères |
| P-05 | Ventilation d'un menu : `Σ brut composants = q × (P + Σ suppléments)` ; aucun composant à montant nul si son poids > 0 |
| P-06 | Totalité : pour toute matrice acceptée, toute (classe active, régime, date ≥ effet) se résout ; toute matrice incomplète est refusée |
| P-07 | Codes : tout GTIN accepté a une clé valide ; aucun RCN n'est accepté comme GTIN ; décodage balance puis réencodage = identité |
| P-08 | Racine Merkle d'un jeu indépendante de l'ordre de réception ; tout membre altéré ou manquant change la racine |
| P-09 | Résolution identique entre l'implémentation sur cache `r_*` et celle sur versions PostgreSQL (tests croisés, I-CAT-26) |

### 10.2 Instantanés (`insta`)

Canon des versions (une par table) ; `details` des JET `PARAM_*` et `REFERENTIEL_*` ; `LigneResolue` des scénarios ci-dessous ; manifeste d'un jeu de démonstration.

### 10.3 Scénarios fiscaux et fonctionnels

| # | Scénario | Résultat attendu |
|---|---|---|
| S-CAT-01 | Vente d'un café (BASE 1,80 €, liste `CANAL WEB` 1,70 €) en caisse puis sur le site | 1,80 € en caisse, 1,70 € sur le site ; code de liste recopié ; même moteur |
| S-CAT-02 | Prix programmé au 01/03 05:00 UTC ; poste hors ligne depuis le 25/02 ; vente le 01/03 à 05:10 | nouveau prix appliqué sans réseau ; `REFERENTIEL_APPLIQUE` antérieur au ticket |
| S-CAT-03 | Changement légal de taux au 01/01 (fictif), publié le 20/11 ; journée métier du 31/12 ouverte jusqu'à 04:00 ; vente à 00:30 et à 23:50 | 23:50 : ancien taux ; 00:30 : nouveau taux (date civile) ; le Z du 31/12 ventile les deux taux |
| S-CAT-04 | Tentative de publier le 15/12 une version de taux `effet_au = 15/12` | refus (REF, I-CAT-07) ; aucun JET |
| S-CAT-05 | Tentative d'insérer une période de prix commençant hier | refus `I-CAT-06` |
| S-CAT-06 | Deux périodes de prix qui se chevauchent pour le même palier | refus par la contrainte d'exclusion |
| S-CAT-07 | Nouvelle classe fiscale publiée sans entrée dans la règle `CORSE` | refus au COMMIT (I-CAT-17) |
| S-CAT-08 | Menu à 15 € « plat + verre de vin » sur place, métropole ; prix carte 14 € et 5 € | ventilation 11,05 € à 10 % / 3,95 € à 20 % (plus fort reste) ; deux taux dans `tva[]` |
| S-CAT-09 | Même menu en Corse sur place | vin à 10 % (règle `CORSE`) ; un seul taux |
| S-CAT-10 | Sandwich chaud à emporter / salade sous vide à emporter | classes distinctes (immédiate 10 %, différée 5,5 %) |
| S-CAT-11 | Établissement `DOM_GM` (Guyane) | taux 0, catégorie `O`, mention hors champ ; base « hors champ » au Z |
| S-CAT-12 | Assujetti en franchise en base | règle spéciale `FRANCHISE` : taux 0, catégorie `E`, VATEX et mention CGI puis CIBS selon la date [à vérifier VC-01] |
| S-CAT-13 | Promotion annoncée −20 % ; le prix a été 9,90 € puis 8,90 € dans les 30 jours | prix de référence figé 8,90 € ; prix barré 8,90 € imprimé et recopié |
| S-CAT-14 | Seconde réduction de la même chaîne | même prix de référence que la première |
| S-CAT-15 | Happy hour 18:00-20:00 ; ligne ajoutée à 19:58, ticket validé à 20:05 | remise appliquée (heure d'ajout, D-MET-07 a) |
| S-CAT-16 | Code EAN-13 « 2… » à prix intégré, règle de l'établissement | quantité 1, PU = prix étiqueté, code lu et règle recopiés |
| S-CAT-17 | GTIN réaffecté de l'article A à l'article B | nouvelle version du code ; un ticket antérieur garde A ; un scan postérieur donne B |
| S-CAT-18 | Article retiré pendant qu'une table (commande ouverte) le contient | la ligne garde ses valeurs ; aucun nouvel ajout possible |
| S-CAT-19 | Retour d'un article dont le prix et le taux ont changé depuis | valeurs recopiées du canon de l'original (IN § 4.3) |
| S-CAT-20 | Jeu dont une version est altérée en transit | refus, `ANOMALIE_INTEGRITE {motif: HASH_VERSION}`, ancien jeu conservé |
| S-CAT-21 | Jeu avec JET `REFERENTIEL_PUBLIE` signé par une clé révoquée | refus (`SIGNATURE_PUBLICATION`) |
| S-CAT-22 | Poste hors ligne n'ayant pas reçu l'annulation d'une hausse de taux | ticket au taux connu du poste ; `REFERENTIEL_ECART` à l'ingestion ; aucune modification du ticket |
| S-CAT-23 | Article de nature `CONSIGNE` activé | refus (CHECK, D-CLO-04) |
| S-CAT-24 | Article alcoolisé vendu | rappel de contrôle de majorité ; refus à emporter dans une plage interdite de l'établissement (paramètre REF) |
| S-CAT-25 | Import CSV de 1 200 prix | 1 200 versions, 3 JET de lot, tout ou rien |
| S-CAT-26 | Mode formation : vente avec le même jeu | `REFERENTIEL_APPLIQUE` dans la chaîne `F-*`, aucun effet sur `prix_public_jour` |
| S-CAT-27 | Suppression directe d'une ligne de `prix_periode` par un administrateur SQL (hors application) | refusée par le trigger ; si un superutilisateur contourne, `hash_contenu` ≠ contenu : détecté par la tâche périodique (I-CAT-03) |

---

## 11. Interfaces avec schema-referentiel et les autres documents

### 11.1 Clés que REF référence côté catalogue (confirmation ou correction)

| Nom utilisé dans REF | Où dans REF | Statut | Précision |
|---|---|---|---|
| `produit_id` | `routage_preparation_version` (commentaire « article de vente »), diagramme `FOURNISSEUR — CAT_PRODUIT` | **confirmé, sens à corriger** | `produit_id` désigne le **produit** (modèle regroupant les déclinaisons, `produit_version`), **pas** l'article vendable. Pour router une déclinaison précise, REF devrait accepter aussi `article_id` (cible `ARTICLE`). Le lien fournisseur est porté par l'**article** (`metier.article_fournisseur.article_id`, § 5.10) |
| `categorie_id` | `routage_preparation_version`, `regle_ventilation_version.cle` | **confirmé** | `categorie_version.categorie_id` ; le canon recopie le **code** de catégorie, pas l'identifiant |
| `liste_prix_id` | `etablissement_version.liste_prix_defaut_id`, `poste_version`, `salle_version`, `groupe_client_version` | **confirmé** | `liste_prix_version.liste_prix_id`. Types attendus : établissement → `ETABLISSEMENT` ou `BASE` ; salle → `ZONE` ; groupe → `GROUPE_CLIENT` ; poste → `ETABLISSEMENT` ou `CANAL` (contrôle Rust à la publication de REF) |
| `position_fiscale_id` | `groupe_client_version` | **à corriger** en `regle_tva_id` | la « position fiscale » de MET § 2.4.4 est la table `regle_tva_version` ; un groupe de clients ne peut citer qu'une règle de `portee = 'SPECIALE'` (export, autoliquidation, exonération) |
| `taux_tva_id` | liste des impacts REF § 14.2 | **confirmé** | identifiant d'une **série** (code de taux × territoire), pas d'une valeur ; la ventilation comptable par taux doit utiliser le **taux en bp recopié** dans les tickets (comme le fait déjà `regle_ventilation_version.cle`) |
| `territoire_tva` | `etablissement_version` | **aligné** | mêmes 4 valeurs ; domaine SQL `referentiel.territoire_tva` proposé pour les deux documents (§ 5.1) ; passage éventuel à 7 valeurs : D-CAT-04 |
| `regime_conso_defaut` | établissement, poste, salle | **aligné** | domaine `referentiel.regime_conso` (+ `SANS_OBJET` pour le commerce de détail : à ajouter à la liste de REF, qui n'a que trois valeurs) |
| `unite` (D-REF-15) | REF § 4.5 | **CAT propriétaire** | `referentiel.unite_constante` (§ 5.1) ; REF n'a pas à créer `unite_constante` |
| `balance.prefixes_prix_integre` | paramètre REF § 8 | **à retirer de REF** | remplacé par `regle_balance_version` (E-10, D-CAT-13) |
| `eligibilite` (titres-restaurant) | `emetteur_titre_version` | **interface** | règles exprimées par **codes de classe fiscale** (figés, § 2.4) |
| `PRIX_LIBRE`, `PRIX_MODIFIER`, `REMISE_LIGNE`, `REMISE_TICKET`, `OFFRIR`, `CATALOGUE_GERER`, `PRIX_GERER` | droits REF § 9.1 | **utilisés** | `remise_predefinie_version.droit_requis` cite ces codes ; publication fiscale : `PARAM_FISCAL_PROPOSER` / `PARAM_FISCAL_VALIDER` |

### 11.2 Ce que le catalogue attend de REF

| Objet REF | Colonnes attendues | Usage dans CAT |
|---|---|---|
| `referentiel.objet`, `_version_commune`, `installer_version()`, `exiger_jet()` (lots), `exiger_double_validation()`, `proposition` / `proposition_decision` | REF § 5.1 à 5.3 | gabarit de toutes les tables CAT ; domaines d'objets CAT à ajouter à la liste des domaines : `CATEGORIE`, `PRODUIT`, `ATTRIBUT`, `ARTICLE`, `CODE_BARRE`, `REGLE_BALANCE`, `COMPOSITION`, `GROUPE_OPTIONS`, `PRESET_VENTE`, `GRILLE_VENTE`, `CLASSE_FISCALE`, `REGLE_TVA`, `TAUX_TVA`, `CONTRIBUTION`, `CONSIGNE`, `LISTE_PRIX`, `PRIX`, `REGLE_PRIX`, `REMISE_PREDEFINIE` |
| `assujetti_version` | `regime_tva` (`FRANCHISE_BASE` ⇒ règle spéciale `FRANCHISE`) | § 7.5 |
| `etablissement_version` | `etablissement_id`, `territoire_tva`, `fuseau`, `liste_prix_defaut_id`, `regime_conso_defaut` ; **à ajouter** (étude B § 9.3) : `licence_boissons`, `restrictions_horaires_alcool`, `surface_vente_m2` (ou paramètres d'établissement) | § 7.1, contrôle alcool (TECH-CAT-17), shrinkflation (TECH-CAT-10) |
| `poste_version` | `poste_id`, `etablissement_id`, `profil` (→ canal), `liste_prix_id`, `regime_conso_defaut` ; **à ajouter** : `preset_defaut_id`, `grille_id` | § 7.1, F-TAR-01, F-CAT-02 |
| `site_web_version` | `site_id`, `etablissement_id` (canal `WEB`) | jeu de périmètre `SITE` |
| `salle_version` | `salle_id`, `liste_prix_id`, `regime_conso_defaut` | zone tarifaire (niveau 4) |
| `groupe_client_version` | identifiant d'objet **`groupe_id`** (REF `installer_version`) ; REF emploie ailleurs `groupe_client_id` (`metier.client`) : CAT utilise `groupe_client_id` comme nom de **colonne** de référence, valeur = `groupe_client_version.groupe_id` ; `liste_prix_id` ; `regle_tva_id` (ex-`position_fiscale_id`) | § 7.3 niveau 6, § 7.5 |
| `metier.client` | `client_id`, `groupe_client_id` | affectation nominative (§ 5.10) |
| `metier.fournisseur` | `fournisseur_id` | `metier.article_fournisseur` |
| `poste_preparation_version`, `routage_preparation_version` | `poste_preparation_id` ; cible `ARTICLE` à ajouter | `article_version.poste_preparation_id` (surcharge) |
| `peripherique_version` (balance) | `peripherique_id`, `numero_approbation`, date de vérification périodique | `pesee.balance_id` recopié (D-CAT-05) |
| `motif_version` | `code` (familles `REMISE`, `OFFERT`, `PRIX_MODIFIE`) | `remise_predefinie_version.motif_code` |
| `parametre_version` | **à ajouter** : `referentiel.age_max_alerte` (défaut 24 h), `referentiel.periode_interrogation_s` (défaut 300) | § 6.6 |
| `traduction_version` | `objet_id` → objets CAT ; `champ` ∈ `libelle`, `libelle_court`, `description` | F-CAT-14 ; le canon garde le libellé français |
| `referentiel.jeu`, `jeu_livraison` | REF § 5.17 | § 6.3, § 6.4 ; jeu authentifié par `REFERENTIEL_PUBLIE` |
| `compte_comptable_version` | `compte_id` | `categorie_version.compte_comptable_id` |

### 11.3 Impacts sur les autres documents (à reporter par leurs responsables)

| Document | Impact |
|---|---|
| MS § 3.6 | `article_version` redéfinie (E-01, E-02) ; `taux_tva_version` et `regle_prix_version` définies ici ; `CREATE EXTENSION btree_gist` |
| MS § 3.7 | colonne `ref_jeu.publication` (D-CAT-20) |
| MS § 3.4.1 | compléments de ligne du § 7.7 (D-CAT-01, D-CAT-05, D-CAT-06, D-CAT-22) : lot 1 « canon v1 » |
| MET § 2.3 à 2.5 | écarts E-01 à E-07 ; préréglage et règle de balance ajoutés ; § 2.4.1 et § 2.4.4 : résolution de la période à la date civile (D-CAT-17) |
| IN § 6.4 | codes `REFERENTIEL_PUBLIE`, `REFERENTIEL_OBSOLETE`, `REFERENTIEL_ECART` ; `details` complétés de `REFERENTIEL_APPLIQUE` ; motif `REFERENTIEL` de `ANOMALIE_INTEGRITE` |
| FON F-CAT-03 | critère « aucun ticket d'une journée ouverte n'utilise un taux modifié en cours de journée » à préciser : « … modifié par une version publiée pendant la journée ; une date d'effet légale programmée s'applique à minuit civil » (D-CAT-17) |
| FON F-TAR-07 | critère « heure de validation » contradictoire avec D-MET-07 a (heure d'ajout) : à aligner |
| REF | corrections du § 11.1 (`position_fiscale_id` → `regle_tva_id`, sens de `produit_id`, cible `ARTICLE`, `SANS_OBJET`, retrait de `balance.prefixes_prix_integre`, nouveaux paramètres, domaines d'objets CAT) |
| OC | exigences LEG-CAT-01 à 19 et TECH-CAT-01 à 22 de l'étude B à intégrer après relecture ; ce document n'en crée pas de nouvelles |
| DO | inscription des D-CAT-01 à D-CAT-30 (§ 12) |

**Signalement (CLAUDE.md règle 10)** : ce document ne modifie ni le chaînage, ni la signature, ni la conservation, ni l'archivage. Il **propose** toutefois des champs supplémentaires dans le canon `TICKET` (§ 7.7) et un nouvel enregistrement JET signé (`REFERENTIEL_PUBLIE`) : à soumettre au certificateur avec la séance « canon v1 » (D-CERT-02).

---

## 12. Décisions ouvertes D-CAT

Lot (DO § 4) : 1 = avant de figer le noyau fiscal et `canon_v = 1` ; 2 = avant le premier poste fonctionnel ; 3 = avant production. D-CAT-01 à 07 reprennent l'étude B (§ 11.1) avec une recommandation ; D-CAT-08 à 14 reprennent les propositions CP-01 à CP-07 de l'étude A ; D-CAT-15 et suivantes sont propres à ce document.

| ID | Intitulé | Options | Recommandation | Origine | Lot |
|---|---|---|---|---|---|
| **D-CAT-01** | `nature_operation` dans le canon | a) obligatoire ; b) dérivée de la classe à l'export | **a)** : e-reporting TLB1/TPS1 sans catalogue (TECH-CAT-21) | étude B | 1 |
| **D-CAT-02** | Consommation immédiate / différée | a) portée par la classe (deux articles si besoin) ; b) attribut de ligne | **a)** (colonne `classe_fiscale_version.consommation`) ; b) en option restauration rapide ultérieure | étude B | 1 |
| **D-CAT-03** | Instant de résolution d'une commande ouverte qui chevauche un changement | a) ajout de chaque ligne ; b) validation | **a)**, cohérent avec D-MET-07 a **[à valider par l'expert-comptable]** | étude B | 2 |
| **D-CAT-04** | Territoires de TVA | a) 7 valeurs (une par DOM) ; b) 4 valeurs groupées (REF) | **b)** pour le MVP (aligné sur REF ; un seul fuseau n'est plus nécessaire puisque la date civile se calcule avec le fuseau de l'établissement) ; passage à a) par migration si un taux local diverge | étude B / REF | 1 |
| **D-CAT-05** | Rôle métrologique du poste en pesée | a) balance calculatrice homologuée, le poste recopie ; b) poste évalué comme dispositif de point de vente | **a)** ; recopie de `pesee{…}` dans tous les cas | étude B, lié D-FON-02, D-MET-08 | 2 |
| **D-CAT-06** | Recopie de l'éco-contribution et du prix barré dans le canon | a) oui ; b) impression seule | **a)** | étude B | 1 |
| **D-CAT-07** | Historique des prix pour L. 112-1-1 | a) calcul à la demande ; b) table matérialisée | **b)** `metier.prix_public_jour` (dérivée, reconstructible) + a) en contrôle | étude B | 2 |
| **D-CAT-08** | Granularité de version des listes de prix | a) liste entière ; b) en-tête + série par (liste × article) | **b)** (appliquée) | CP-01 | 2 |
| **D-CAT-09** | Prix et taux programmés | a) périodes datées, diffusion anticipée ; b) publication le jour J | **a)** (appliquée) ; dates d'effet dans le JET | CP-02 | 1 |
| **D-CAT-10** | Prix propre à un établissement | a) listes à portée ; b) surcharge sur l'article | **a)** (appliquée) | CP-03 | 2 |
| **D-CAT-11** | Préréglage de vente versionné | a) entité `preset_vente_version` ; b) simple énumération | **a)** (appliquée) | CP-04 | 2 |
| **D-CAT-12** | Base du prix de base | a) TTC imposé pour `BASE`, HT dans les listes professionnelles ; b) libre | **a)** (appliquée, CHECK) | CP-05 | 1 |
| **D-CAT-13** | Décodage des codes de balance | a) entité versionnée ; b) paramètre | **a)** (appliquée ; retrait du paramètre REF) | CP-06 | 2 |
| **D-CAT-14** | Unités | a) liste fermée ; b) dictionnaire extensible | **a)** `unite_constante` (migration) | CP-07, D-REF-15 | 2 |
| **D-CAT-15** | Retrait de `prix_ttc` / `taux_tva_bp` de `article_version` ; colonnes typées + `extensions` | a) retrait (E-01, E-02) ; b) conserver comme valeurs indicatives | **a)** : une seule source de vérité par valeur | ce document | 1 |
| **D-CAT-16** | Modèle des séries datées | a) chronologie complète par version + exclusion (E-03) ; b) une ligne par période avec date de fin (MET) | **a)** : corrections futures sans `UPDATE`, non-rétroactivité vérifiable | ce document | 1 |
| **D-CAT-17** | Date de lecture des périodes fiscales | a) date civile locale de l'ajout de ligne ; b) date métier | **a)** (fait générateur) **[à valider expert-comptable et certificateur]** ; précision de F-CAT-03 | ce document | 1 |
| **D-CAT-18** | Chaîne des JET du catalogue | a) règle REF § 1.6 (portée) ; b) tout en `SRV-A` | **a)** | ce document | 2 |
| **D-CAT-19** | Seuil du JET de lot | a) au-delà de 20 versions (D-REF-14) ; b) toujours un JET par version | **a)**, lots ≤ 500 | D-REF-14 | 2 |
| **D-CAT-20** | Authentification du jeu par un JET `REFERENTIEL_PUBLIE` + colonne `ref_jeu.publication` | a) oui ; b) manifeste signé hors chaîne ; c) confiance dans le canal TLS seul | **a)** : aucun nouveau format de signature ; c) insuffisant (preuve non conservée) | ce document | 1 |
| **D-CAT-21** | Codes JET `REFERENTIEL_OBSOLETE` et `REFERENTIEL_ECART` | a) ajouter ; b) se contenter d'alertes techniques | **a)** (traçabilité des écarts hors ligne) | ce document | 2 |
| **D-CAT-22** | Compléments de ligne du canon : `classe_fiscale`, `regime_conso`, `categorie_tva`, `vatex`, `liste_prix`, `remises[]` | a) tous ; b) `categorie_tva` et `remises[]` seuls ; c) aucun (D-MET-05 b) | **a)** : justification du taux réduit (V-38), e-reporting sans catalogue, promotion imprimée ; rouvre partiellement D-MET-05 | ce document | 1 |
| **D-CAT-23** | Prix des options payantes | a) via l'article `OPTION` et les listes (E-05) ; b) prix dans le groupe d'options (MET) | **a)** | ce document | 2 |
| **D-CAT-24** | Coût d'achat | a) `metier.article_fournisseur` (E-06) ; b) référentiel | **a)** ; à revoir si le régime de la marge est activé (D-CAT-29) | ce document | 2 |
| **D-CAT-25** | Poids de ventilation `PRORATA_PRIX_CARTE` | a) prix carte résolu à la vente (même contexte) ; b) figé à la publication de la composition | **a)** ; ajouter `PRORATA_COUT_REVIENT` seulement après avis (V-22) | ce document, D-MET-06 | 1 |
| **D-CAT-26** | Porteur de la catégorie UNTDID / VATEX | a) période de taux, surcharge par l'entrée (E-07) ; b) classe fiscale | **a)** | ce document | 2 |
| **D-CAT-27** | Objet code-barres = valeur du code | a) oui (E-09) ; b) objet libre + unicité « parmi les actifs » | **a)** | ce document | 2 |
| **D-CAT-28** | Rupture temporaire | a) donnée C sans JET ; b) version d'article (`actif`) | **a)** : opérationnelle, fréquente, sans effet sur les prix ni les taux | ce document | 2 |
| **D-CAT-29** | Régime de la marge (biens d'occasion) | a) hors MVP, classe non activable ; b) dès le MVP | **a)** jusqu'à avis de l'expert-comptable | étude B § 2.6 | 3 |
| **D-CAT-30** | Paliers de quantité | a) quantité de la ligne (prix de liste) + règle `PALIER_QUANTITE` pour le panier ; b) cumul du panier dans la liste | **a)** | ce document | 2 |
| **D-CAT-31** | Articles réservés à certains établissements | a) portée d'établissements sur la version d'article, dans le canon signé, règle unique `portee_vise` ; b) déduite des listes de prix ; c) filtre propre à chaque IHM | **a)**, tranchée le 2026-12-21 (délégation) ; § 5.3 bis | ce document | 2 |

---

## 13. Points à vérifier et couverture des exigences

### 13.1 Points [à vérifier]

| # | Point | Qui / où |
|---|---|---|
| VC-01 à VC-14 | repris de l'étude B § 11.2 (CIBS, BOFiP, GS1, métrologie, éco-contribution, happy hours, UNTDID…) | voir étude B |
| VCAT-01 | Le fait générateur à la date civile (D-CAT-17) et la recopie du régime de consommation (D-CAT-22) satisfont-ils le certificateur et l'expert-comptable ? | certificateur, expert-comptable (V-38) |
| VCAT-02 | Préfixes GS1 à diffusion restreinte autres que 02/20-29 (04, 98-99) à exclure des GTIN | GS1 France |
| VCAT-03 | Une remise sur un produit soumis à éco-contribution réduit-elle la contribution affichée ? | VC-06, éco-organismes |
| VCAT-04 | Besoin du canal `PLATEFORME` (livraison tierce) et traitement de ses prix | équipe produit |
| VCAT-05 | Disponibilité de `range_agg`, `NULLS NOT DISTINCT`, `xid8` / `pg_current_xact_id()` et `btree_gist` sur uuid dans la version PostgreSQL retenue (PostgreSQL ≥ 15 requis) | équipe projet |
| VCAT-06 | Volumétrie réelle des jeux (articles × listes × versions futures) et temps de reconstruction du cache sur le matériel cible | bancs `criterion` (V-18) |

### 13.2 Couverture des exigences candidates de l'étude B

| Exigence | Couverture |
|---|---|
| TECH-CAT-01, 02, 03 | § 2.3, § 5.6, § 7.5, I-CAT-06/07/08/17 |
| TECH-CAT-04 | § 8, I-CAT-03/09 |
| TECH-CAT-05, 17 | `article_version` (CHECK alcool), I-CAT-14, S-CAT-24 |
| TECH-CAT-06 | `composition_version`, § 7.6, I-CAT-15 |
| TECH-CAT-07 | § 7.7, I-CAT-24 |
| TECH-CAT-08 | montants `montant_pos` centimes, liste `BASE` TTC, prix à l'unité de mesure calculé (§ 4.3) |
| TECH-CAT-09 | `v_prix_effectif` ; rapport d'étiquettes à réimprimer = versions de prix publiées depuis la dernière impression (F-CAT-10) |
| TECH-CAT-10 | `contenu_net_milli` versionné + GTIN : détection par comparaison de versions (rapport) ; paramètre de surface (REF) |
| TECH-CAT-11 | `regle_prix_reference`, `metier.prix_public_jour`, I-CAT-23, S-CAT-13/14 |
| TECH-CAT-12 | `nature_operation` recopiée (D-CAT-01) |
| TECH-CAT-13 | libellé français obligatoire, traductions REF en complément |
| TECH-CAT-14 | `Saisie::Pesee`, recopie `pesee{}` (D-CAT-05) |
| TECH-CAT-15 | `code_barre_version`, `regle_balance_version`, `gtin14_valide`, `est_rcn`, I-CAT-12/13 |
| TECH-CAT-16 | `contribution_version`, recopie (D-CAT-06) |
| TECH-CAT-18, 19 | `allergenes` (liste fermée), agrégation par les compositions (calcul Rust, non stockée), `article_origine_viande` |
| TECH-CAT-20, 21 | catégorie UNTDID / VATEX sur les périodes de taux, `unite_constante.code_rec20`, GTIN principal ; agrégats depuis les tickets (D-CAT-22) |
| TECH-CAT-22 | listes `NOMINATIVE` non nominatives, `metier.affectation_liste_prix` effaçable |

---

## Historique des révisions

| Version | Date | Auteur | Modifications |
|---|---|---|---|
| 1.1 | 2026-12-21 | lot I | § 5.3 bis : portée d'établissements des articles (D-CAT-31), § 2.6 et § 7.3 étape 0 précisés |
| 1.0 | 2026-12-18 | mission C (conception) | création : modèle conceptuel, dictionnaire, DDL PostgreSQL et SQLite, protocole de synchronisation descendante, algorithme normatif de résolution, JET, invariants I-CAT-01 à 27, scénarios, décisions D-CAT-01 à 30 ; alignement sur schema-referentiel.md (gabarit commun, `effet_au`, registre des objets, propositions, `referentiel.db`, jeux) |
