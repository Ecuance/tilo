# Conception détaillée — Schéma des données de référence et de paramétrage

> **Statut** : proposition de conception (révision 2, 2026-12-19 ; voir l'historique). Document de la mission D « données de référence ».
> **Périmètre** : toutes les données de référence et de paramétrage nécessaires au fonctionnement de la caisse, **hors** produits, prix, taxes, promotions et menus, traités dans [schema-catalogue-prix.md](schema-catalogue-prix.md) (« CAT » ci-dessous). Ce document **ne redéfinit pas** ces objets : il les référence par leurs clés (`produit_id`, `categorie_id`, `liste_prix_id`, `taux_tva_id`, `regle_tva_id`…). Les noms exacts de ces clés sont ceux de CAT ; en cas d'écart, CAT prévaut et ce document sera aligné.
> **Documents liés** : [modele-stockage.md](modele-stockage.md) (MS), [inalterabilite-jet.md](inalterabilite-jet.md) (IN), [clotures-grands-totaux.md](clotures-grands-totaux.md) (CL), [archivage.md](archivage.md) (AR), [modele-donnees-metier.md](modele-donnees-metier.md) (MET), [fonctionnalites.md](../specifications/fonctionnalites.md) (FON), [obligations-caisse.md](../legal/obligations-caisse.md) (OC), [decisions-ouvertes.md](../decisions-ouvertes.md) (DO), [ADR 0001](../adr/0001-cryptographie-post-quantique.md).
> **Démarche clean room** : les projets de `references/` ont été consultés pour vérifier qu'aucun domaine fonctionnel n'est oublié (fonds de caisse, valeurs rapides des moyens de paiement, plans de salle, imprimantes de préparation, profils de remise, en-têtes et pieds de ticket, affichage client, devises, ressources graphiques, archives). Aucun code, schéma SQL ni texte n'en a été repris : les structures ci-dessous sont originales et dérivées des documents du projet.

## Table des matières

0. [Synthèse](#0-synthèse)
1. [Principes et conventions](#1-principes-et-conventions)
2. [Vue d'ensemble par domaine](#2-vue-densemble-par-domaine)
3. [Modèle conceptuel (diagrammes entité-association)](#3-modèle-conceptuel-diagrammes-entité-association)
4. [Dictionnaire des données](#4-dictionnaire-des-données)
5. [DDL PostgreSQL (serveur)](#5-ddl-postgresql-serveur)
6. [DDL SQLite répliqué (poste)](#6-ddl-sqlite-répliqué-poste)
7. [Données livrées par le logiciel (amorçage)](#7-données-livrées-par-le-logiciel-amorçage)
8. [Catalogue des paramètres](#8-catalogue-des-paramètres)
9. [Matrice des permissions](#9-matrice-des-permissions)
10. [Versionnement, réplication, recopie, JET : matrice par domaine](#10-versionnement-réplication-recopie-jet--matrice-par-domaine)
11. [Invariants I-REF](#11-invariants-i-ref)
12. [Décisions ouvertes D-REF](#12-décisions-ouvertes-d-ref)
13. [Liste de contrôle : données nécessaires au démarrage d'un établissement](#13-liste-de-contrôle--données-nécessaires-au-démarrage-dun-établissement)
14. [Points à vérifier et impacts sur les autres documents](#14-points-à-vérifier-et-impacts-sur-les-autres-documents)
15. [Historique des révisions](#historique-des-révisions)

---

## 0. Synthèse

| Sujet | Choix de conception |
|---|---|
| Catégories de données | Les trois catégories d'IN § 2.1 sont reprises sans changement : **A** fiscal (schéma `fiscal`, non traité ici sauf références), **B** référentiel versionné (schéma `referentiel`), **C** gestion et technique mutables (schémas `metier` [D-MET-01] et `technique`) |
| Versionnement | Toute donnée de référence qui **influence une vente, un total, un justificatif, un droit ou la sécurisation** est une table `referentiel.<x>_version` en **ajout seul** : nouvelle version contiguë, jamais d'`UPDATE`/`DELETE`, JET `PARAM_MODIFIE` ou `PARAM_FISCAL_MODIFIE` scellé dans la même transaction (MS § 3.5, IN § 2.3). Colonnes communes héritées d'une table modèle (`LIKE referentiel._version_commune`) |
| Effet dans le temps | `valide_depuis` (instant d'enregistrement) et `effet_au` (date métier d'effet, obligatoire pour les données fiscales, toujours postérieure au jour métier en cours) ; vues `<x>` (dernière version), `<x>_historique` (intervalles) et fonction `<x>_applicable(date_metier)` |
| Gouvernance | Paramètres fiscaux : **proposition** puis **validation par une seconde personne** (D-STO-10), tracées en ajout seul (`referentiel.proposition`, `referentiel.proposition_decision`) ; la version porte `auteur` ≠ `valideur` |
| Identité des objets | Registre `referentiel.objet` (une ligne par objet, UUIDv7) : il donne des clés étrangères réelles vers des objets versionnés ; les codes lisibles (établissement, poste, moyen, motif…) sont **figés** dès la version 1 et jamais réattribués |
| Données personnelles | Minimisation : le référentiel et les canons ne portent que `nom_affiche` (D-STO-09) ; l'identité civile des utilisateurs et les fiches clients sont en catégorie C **rectifiable et effaçable** (`metier.utilisateur_identite`, `metier.client`) ; secrets dans `technique.credential` (Argon2id, D-INA-08) ; identifiant de badge jamais en clair ; durées de conservation versionnées (`politique_retention_version`) |
| Poste (SQLite) | La **preuve** de ce que le poste a reçu reste `ref_version` / `ref_jeu` dans le fichier fiscal (MS § 3.7). On ajoute un fichier **dérivé** `referentiel.db` (tables typées `r_*`, reconstructibles, chaque ligne portant son `hash_contenu` vérifié contre `ref_version`) pour les lectures rapides et le fonctionnement hors ligne [D-REF-02] |
| Recopie | Ce que le contrôle doit pouvoir lire dans 10 ans sans le référentiel est **recopié** dans le canon (identité de l'assujetti et de l'établissement, poste, opérateur, codes des moyens et motifs, gabarit cité…) ; le reste est **cité** (identifiant + version + hash) |
| Hors périmètre de ce document | Produits, déclinaisons, codes-barres, catégories, taux et règles de TVA, listes de prix, promotions, menus, modificateurs, unités de vente (CAT) ; enregistrements fiscaux (MS, IN, CL, AR) |

Volumétrie indicative d'un établissement : quelques centaines de versions de référentiel hors catalogue (5 à 50 utilisateurs, 1 à 20 postes, 10 à 30 moyens de paiement, 50 à 200 tables, 20 à 60 périphériques, 10 à 30 gabarits, ~120 paramètres). Le référentiel hors catalogue tient en moins de 5 Mo sur le poste, ressources graphiques comprises.

---

## 1. Principes et conventions

### 1.1 Rappel des catégories et règle de rattachement

| Catégorie | Schéma PG | Poste | Mutabilité | Exemples (ce document) |
|---|---|---|---|---|
| **A** fiscal | `fiscal` | fichier fiscal `fiscal-<source>-<exercice>.db` | immuable, chaîné, doublement signé | `fiscal.source`, `fiscal.certificat`, `fiscal.politique` : **référencés** ici, définis par MS |
| **B** référentiel versionné | `referentiel` | `ref_version` / `ref_jeu` (preuve) + `referentiel.db` (cache typé) | ajout seul : nouvelle version + JET | assujetti, établissement, poste, utilisateur, rôle, moyen de paiement, motif, salle, table, périphérique, gabarit, paramètre, plan de comptes, TSA… |
| **C** gestion | `metier` | `technique.db` (caches) | mutable ; journaux de mouvements en ajout seul (trigger, sans valeur probante) | clients, consentements, cartes cadeaux, bons, comptes clients, fidélité, fournisseurs, entrepôts |
| **C** technique | `technique` | `technique.db` | mutable | secrets d'authentification, sessions HTTP, propositions en cours d'édition |
| **Constantes** | `referentiel` (tables `*_constante` ou listes fermées) | `referentiel.db` | **livrées par migration signée** (JET `MIGRATION_SCHEMA`), jamais modifiées par l'application ; incluses dans l'empreinte du schéma (IN § 3.8) | catalogue des droits, définitions des paramètres, coupures, devises, langues, pays |

Règle (MET § 1.1, reprise) : **une donnée de catégorie C ne fait jamais naître seule un effet fiscal**. Une donnée B ne fait naître un effet que par sa **recopie** dans un enregistrement A, à l'instant de l'opération.

### 1.2 Table de versions : colonnes communes

Chaque table `referentiel.<x>_version` comprend : la clé d'objet `<x>_id UUID` (référence `referentiel.objet`), les **colonnes métier typées** propres au domaine, puis les colonnes communes héritées de `referentiel._version_commune` :

| Colonne | Type | Rôle |
|---|---|---|
| `version` | `INTEGER ≥ 1` | contiguë par objet (I-INA-09) : précédente + 1 ; `PRIMARY KEY (<x>_id, version)` |
| `valide_depuis` | `TIMESTAMPTZ` | instant d'enregistrement de la version (heure serveur) |
| `effet_au` | `DATE NULL` | date **métier** à partir de laquelle la version s'applique ; `NULL` = effet immédiat (dès réception par le poste) ; **obligatoire** pour un domaine fiscal (jour métier suivant, IN § 2.3) |
| `actif` | `BOOLEAN` | `false` = retrait logique (la « suppression ») |
| `extensions` | `JSONB` | attributs secondaires non indexés, validés par un schéma Rust versionné (`tilo-referentiel`) ; jamais de clé inconnue |
| `hash_contenu` | `BYTEA(64)` | SHA-512 de la sérialisation canonique (`canon_v = 1`, MS § 4.1) de l'objet métier (nom de table, identifiant d'objet, colonnes métier + `extensions` + `actif` + `effet_au`), hors colonnes de traçabilité |
| `auteur` | `UUID` | utilisateur auteur |
| `valideur` | `UUID NULL` | seconde personne (double validation, D-STO-10) ; obligatoire si la table ou la version est fiscale ; `≠ auteur` |
| `proposition_id` | `UUID NULL` | proposition validée dont la version est issue |
| `jet_source_id`, `jet_seq` | `TEXT`, `BIGINT` | JET `PARAM_*` scellé dans la même transaction (trigger différé `referentiel.exiger_jet()`, MS § 3.6) |

Le `hash_contenu` est **calculé en Rust** (`tilo-referentiel`, sans I/O) ; la base ne le recalcule pas mais la tâche périodique de vérification (§ 11, I-REF-04) le recontrôle depuis les colonnes.

### 1.3 Identité des objets et codes figés

- `referentiel.objet(objet_id, domaine, cree_le, cree_par)` : une ligne par objet, insérée avec sa version 1, jamais modifiée. Toutes les tables de versions et toutes les références croisées pointent vers cette table : on obtient des **clés étrangères réelles** sans dépendre d'une version particulière.
- **Codes figés** : les codes qui entrent dans un identifiant de source, un numéro imprimé ou un canon (`etablissement.code`, `poste.code`, `site_web.code`, `moyen_paiement.code`, `motif.code`, `role.code`, `parametre.cle`) sont **identiques dans toutes les versions** (trigger `referentiel.colonnes_figees`) et **uniques** (index unique partiel sur `version = 1`). Un code retiré n'est jamais réattribué.

### 1.4 Effet dans le temps et résolution

- Le poste et le serveur résolvent une donnée à une **date métier** `D` : version applicable = la plus grande `version` telle que `coalesce(effet_au, date_metier(valide_depuis)) ≤ D`. Une version fiscale enregistrée le jour `J` porte `effet_au ≥ J + 1` (IN § 2.3) : les données fiscales sont **figées pendant une journée ouverte** (MS § 3.5 règle 5).
- Le jeu de référentiel distribué contient les versions futures déjà validées : un poste hors ligne bascule à la date d'effet sans avoir besoin du réseau (I-REF-07).
- Les vues `<x>` (dernière version, administration), `<x>_historique` (intervalle `[valide_depuis, remplacee_le[`) et la fonction `<x>_applicable(date)` sont générées par la migration pour chaque table.

### 1.5 Gouvernance des changements fiscaux

1. Un utilisateur titulaire de `PARAM_FISCAL_PROPOSER` dépose une **proposition** (`referentiel.proposition` : table cible, objet, contenu proposé, `hash_contenu`, `effet_au` demandé).
2. Une **autre** personne titulaire de `PARAM_FISCAL_VALIDER` la valide ou la rejette (`referentiel.proposition_decision`).
3. La validation insère la version (avec `auteur` = proposant, `valideur` = validateur, `proposition_id`) **et** scelle le JET `PARAM_FISCAL_MODIFIE` (`validateurs[2]`, `effet_au`) dans la même transaction. Le trigger `referentiel.exiger_double_validation` refuse toute version fiscale sans décision `VALIDEE` de même `hash_contenu`.
4. Propositions et décisions sont en ajout seul (elles prouvent la séparation des tâches) ; un brouillon en cours d'édition vit dans `technique` et n'a aucune valeur.
5. **Politique de validation (D-MCP-02, tranchée le 2026-12-21).** La double validation est un choix de conception (D-STO-10), non une obligation légale (BOI-TVA-DECLA-30-10-30 § 130). Une politique versionnée (`POLITIQUE_V`), fixée par `TILO_MCP_VALIDATION_FISCALE` dans l'environnement du serveur MCP, la module :
   - `HUMAIN` (défaut) : étapes 1 à 3 inchangées ; l'agent MCP propose, un humain décide au back-office ;
   - `AGENT_MANDATE` (activation explicite) : l'agent MCP valide **ses propres** propositions par mandat de l'exploitant (outil `propositions_valider`, `confirmer = true`). L'écriture suit exactement l'étape 3 (versions en ajout seul, JET `PARAM_FISCAL_MODIFIE` dans la même transaction) ; seul le contrôle « validateur ≠ proposeur / second facteur » est levé : `validateurs` ne contient que `MCP:<compte>` et le champ facultatif `validation` porte `mode = MANDAT`, la politique et sa version, la mention « validation par mandat (politique AGENT_MANDATE) » et l'empreinte de la proposition. Les propositions d'un humain restent soumises à la double validation ;
   - chaque changement de politique effectif au démarrage du serveur MCP est inscrit au JET (`PARAM_MODIFIE`, domaine `PARAMETRE`, table `mcp.politique_validation_fiscale`, `version` = numéro du changement, `resume_diff` : avant, après, `politique_v`, version logicielle) ; une validation par mandat réinscrit la politique si la dernière trace diffère, et échoue sans chaîne serveur ;
   - les propositions sont regroupées en **lots** (opération cohérente, par exemple « TVA restauration ») : une seule décision par lot, écrite en une transaction.

   Écart provisoire : l'implémentation MVP tient propositions et décisions dans le schéma `backoffice` (`propositions`, `decisions_propositions`) et non dans `referentiel.proposition*` ; le trigger `exiger_double_validation` n'est pas encore installé. Ce changement touche le contrôle des paramètres fiscaux : à évaluer pour la justification fiscale (CLAUDE.md règle 10).

### 1.6 Chaîne JET de rattachement

| Portée de l'objet | Chaîne du JET `PARAM_*` | Exemples |
|---|---|---|
| assujetti | `SRV-A` | assujetti, exercices, rôles, attributions de portée assujetti, moyens de paiement communs, plan de comptes, gabarits communs, paramètres de portée assujetti, sécurisation (TSA, destinations WORM, emplacements de clés), politiques de conservation |
| établissement | `SRV-<etab>` | établissement, postes, sites web rattachés, salles, tables, postes de préparation, périphériques, TPE, paramètres d'établissement et de poste |
| poste (ajustement local) | chaîne du poste (domaine `POSTE_LOCAL`, IN § 2.3) | changement de port d'une imprimante fait sur place ; remonté au serveur qui en crée la version maître [D-REF-12] |

### 1.7 Conventions de nommage et de types

- Identifiants de code et de schéma en **français** (cohérent avec MS, IN, MET) ; tables de versions suffixées `_version` ; vues sans suffixe.
- Montants : `BIGINT` en centimes (PG) / `INTEGER` (SQLite) ; taux en points de base (`_bp`) ; quantités en millièmes (`_milli`). Jamais de `REAL`/`DOUBLE`/`NUMERIC` flottant ; calculs intermédiaires en `rust_decimal`.
- Texte : NFC imposé (`CHECK (x = normalize(x, NFC))`) pour tout texte recopié dans un canon.
- Adresses : type composite JSON validé (`lignes[1..3]`, `code_postal`, `ville`, `pays` ISO 3166-1 alpha-2) ; une adresse recopiée dans un canon l'est sous sa forme canonique.
- Domaines SQL communs : `referentiel.sha512`, `referentiel.code`, `referentiel.libelle`, `referentiel.texte_nfc` (§ 5.1).
- Rust : newtypes dans `tilo-domain` (`EtablissementId`, `PosteId`, `CodeMoyen`, `Siren`, `Siret`…, MET § 6.2) ; schémas de validation et calcul de `hash_contenu` dans `tilo-referentiel` (D-MET-02).

---

## 2. Vue d'ensemble par domaine

| # | Domaine | Tables principales | Catégorie | Effet | Code JET (domaine) |
|---|---|---|---|---|---|
| D1 | Organisation | `assujetti_version`, `etablissement_version`, `poste_version`, `site_web_version`, `justification_version` ; `exercice_version` (CL, référencé) ; `fiscal.source` (MS, référencé) | B | jour métier suivant | `PARAM_FISCAL_MODIFIE` (`ETABLISSEMENT`, `POSTE`, `EXERCICE`) |
| D2 | Utilisateurs et droits | `utilisateur_version`, `role_version`, `attribution_role_version`, `droit_constante` ; `metier.utilisateur_identite` ; `technique.credential` | B / C | immédiat ; droits fiscaux : jour métier suivant | `PARAM_MODIFIE` / `PARAM_FISCAL_MODIFIE` (`UTILISATEUR`, `DROITS`) ; `SECRET_UTILISATEUR_MODIFIE` |
| D3 | Paiement | `moyen_paiement_version`, `emetteur_titre_version`, `type_carte_version`, `fond_caisse_version`, `denomination_constante`, `devise_constante` ; `metier.carte_cadeau`, `metier.bon`, `metier.compte_client` (+ mouvements) | B / C | immédiat ; retrait : jour métier suivant | `PARAM_MODIFIE` (`MOYEN_PAIEMENT`) |
| D4 | Clients | `groupe_client_version`, `programme_fidelite_version`, `politique_retention_version` ; `metier.client`, `client_adresse`, `client_consentement`, `compte_fidelite` (+ mouvements) | B / C | immédiat | `PARAM_MODIFIE` (`PRIX`, `PARAMETRE`) ; `DONNEES_CLIENT_EFFACEES` (D-MET-19) |
| D5 | Fournisseurs, stocks (référence) | `metier.fournisseur`, `metier.entrepot`, `metier.emplacement` | C | — | aucun |
| D6 | Restauration et motifs | `salle_version`, `table_version`, `poste_preparation_version`, `routage_preparation_version`, `course_version`, `motif_version` | B | immédiat ; motifs : jour métier suivant | `PARAM_MODIFIE` / `PARAM_FISCAL_MODIFIE` (motifs) (`PARAMETRE`) |
| D7 | Périphériques et TPE | `peripherique_version`, `terminal_paiement_version`, `affectation_materiel_version` | B | immédiat | `PARAM_MODIFIE` (`POSTE_LOCAL`) |
| D8 | Impression | `gabarit_version`, `mention_version`, `ressource_version` | B | jour métier suivant si mentions obligatoires | `PARAM_MODIFIE` / `PARAM_FISCAL_MODIFIE` (`PARAMETRE`) |
| D9 | Paramètres et calendrier | `parametre_definition_constante`, `parametre_version` ; `exercice_version` | B | fiscal : jour métier suivant | selon `fiscal` (`PARAMETRE`, `EXERCICE`) |
| D10 | Comptabilité | `compte_comptable_version`, `journal_comptable_version`, `regle_ventilation_version` ; `metier.ecriture_export` (MET) | B / C | immédiat (n'affecte que les exports futurs) | `PARAM_MODIFIE` (`PARAMETRE`) |
| D11 | Sécurisation | `emplacement_cle_version`, `tsa_version`, `destination_archive_version` ; `fiscal.certificat`, `fiscal.politique` (MS, référencés) | B | jour métier suivant | `PARAM_FISCAL_MODIFIE` (`SECURISATION`, nouveau, D-REF-03) |
| D12 | Traductions et localisation | `langue_constante`, `pays_constante`, `traduction_version` | B | immédiat | `PARAM_MODIFIE` (domaine de l'objet traduit) |
| D13 | Distribution | `referentiel.jeu`, `referentiel.jeu_livraison` ; poste : `ref_version`, `ref_jeu`, `referentiel.db` | B (ajout seul) | — | `REFERENTIEL_APPLIQUE` (poste) |

---

## 3. Modèle conceptuel (diagrammes entité-association)

Conventions : suffixe `_V` = table de versions (catégorie B) ; `_F` = enregistrement ou registre fiscal (catégorie A, défini par MS) ; `_C` = constante livrée par migration ; sans suffixe = catégorie C (`metier` / `technique`) ; `CAT_` = objet du catalogue défini dans CAT. Seuls les attributs structurants figurent.

### 3.1 D1 — Organisation

```mermaid
erDiagram
    ASSUJETTI_V ||--|{ ETABLISSEMENT_V : "exploite"
    ASSUJETTI_V ||--|{ EXERCICE_V : "definit"
    ASSUJETTI_V ||--o{ JUSTIFICATION_V : "detient"
    ETABLISSEMENT_V ||--|{ POSTE_V : "comprend"
    ETABLISSEMENT_V ||--o{ SITE_WEB_V : "rattache"
    POSTE_V }o--|| SOURCE_F : "source_active"
    POSTE_V }o--o| SOURCE_F : "source_formation F-"
    SITE_WEB_V ||--|{ SOURCE_F : "sources WEB-"
    SOURCE_F ||--o{ CERTIFICAT_F : "cles de scellement"
    ETABLISSEMENT_V }o--o| CAT_LISTE_PRIX : "liste_prix_defaut_id"
    POSTE_V }o--o| CAT_LISTE_PRIX : "liste_prix_id"
    ASSUJETTI_V {
        uuid assujetti_id PK
        text siren
        text raison_sociale
        text tva_intracom
        text regime_tva
        text code_naf
    }
    ETABLISSEMENT_V {
        uuid etablissement_id PK
        text code "E01 fige"
        text siret
        text enseigne
        text territoire_tva
        text fuseau
    }
    POSTE_V {
        uuid poste_id PK
        uuid etablissement_id FK
        text code "P03 fige"
        text source_active
        text source_formation
        text profil
    }
    SITE_WEB_V {
        uuid site_id PK
        text code
        text nature
    }
    JUSTIFICATION_V {
        uuid justification_id PK
        text nature "CERTIFICAT ATTESTATION"
        text numero
        text version_majeure
    }
```

### 3.2 D2 — Utilisateurs, rôles, droits, authentification

```mermaid
erDiagram
    UTILISATEUR_V ||--o| UTILISATEUR_IDENTITE : "identite civile (RGPD)"
    UTILISATEUR_V ||--o{ ATTRIBUTION_ROLE_V : "recoit"
    ROLE_V ||--o{ ATTRIBUTION_ROLE_V : "attribue"
    ROLE_V }o--o{ DROIT_C : "droits[]"
    ATTRIBUTION_ROLE_V }o--o| ETABLISSEMENT_V : "portee"
    ATTRIBUTION_ROLE_V }o--o| POSTE_V : "portee"
    UTILISATEUR_V ||--o{ CREDENTIAL : "secrets (technique)"
    PROPOSITION ||--o{ PROPOSITION_DECISION : "decision"
    UTILISATEUR_V ||--o{ PROPOSITION : "propose"
    UTILISATEUR_V {
        uuid utilisateur_id PK
        text nom_affiche "recopie"
        text nature "PERSONNE SERVICE CONTROLEUR"
        text etat
    }
    ROLE_V {
        uuid role_id PK
        text code
        text_array droits
        bigint plafonds
        bool fiscal
    }
    ATTRIBUTION_ROLE_V {
        uuid attribution_id PK
        uuid utilisateur_id FK
        uuid role_id FK
        text portee
        date du
        date au
    }
    CREDENTIAL {
        uuid credential_id PK
        text nature "PIN BADGE MOT_DE_PASSE CLE_ACCES"
        bytea verificateur "Argon2id"
    }
```

### 3.3 D3 — Paiement, espèces, instruments prépayés

```mermaid
erDiagram
    MOYEN_PAIEMENT_V }o--o| EMETTEUR_TITRE_V : "titres"
    MOYEN_PAIEMENT_V }o--o| TYPE_CARTE_V : "instrument"
    MOYEN_PAIEMENT_V }o--|| DEVISE_C : "devise"
    MOYEN_PAIEMENT_V }o--o| COMPTE_COMPTABLE_V : "tresorerie"
    DENOMINATION_C }o--|| DEVISE_C : "coupures"
    FOND_CAISSE_V }o--|| POSTE_V : "fond par defaut"
    FOND_CAISSE_V }o--o{ DENOMINATION_C : "detail"
    TYPE_CARTE_V ||--o{ CARTE_CADEAU : "type"
    CARTE_CADEAU ||--|{ MOUVEMENT_CARTE : "journal"
    BON ||--|{ MOUVEMENT_BON : "journal"
    CLIENT ||--o{ COMPTE_CLIENT : "titulaire"
    COMPTE_CLIENT ||--|{ MOUVEMENT_COMPTE : "journal"
    MOUVEMENT_CARTE }o--|| TICKET_F : "cite"
    MOUVEMENT_BON }o--|| TICKET_F : "cite"
    MOUVEMENT_COMPTE }o--|| TICKET_F : "cite"
    MOYEN_PAIEMENT_V {
        uuid moyen_id PK
        text code "fige recopie"
        text famille
        bool rendu_autorise
        bool ouvre_tiroir
        text ref_externe
    }
    CARTE_CADEAU {
        uuid carte_id PK
        text numero
        text etat
        bigint solde "cache"
    }
```

### 3.4 D4 / D5 — Clients, fidélité, RGPD, fournisseurs, entrepôts

```mermaid
erDiagram
    GROUPE_CLIENT_V ||--o{ CLIENT : "groupe"
    GROUPE_CLIENT_V }o--o| CAT_LISTE_PRIX : "liste_prix_id"
    GROUPE_CLIENT_V }o--o| CAT_REGLE_TVA : "regle_tva_id"
    CLIENT ||--o{ CLIENT_ADRESSE : "adresses"
    CLIENT ||--o{ CLIENT_CONSENTEMENT : "journal"
    CLIENT ||--o| COMPTE_FIDELITE : "fidelite"
    PROGRAMME_FIDELITE_V ||--o{ COMPTE_FIDELITE : "regles"
    COMPTE_FIDELITE ||--|{ MOUVEMENT_FIDELITE : "journal"
    POLITIQUE_RETENTION_V ||--o{ CLIENT : "duree applicable"
    ETABLISSEMENT_V ||--|{ ENTREPOT : "stocke"
    ENTREPOT ||--o{ EMPLACEMENT : "subdivise"
    FOURNISSEUR }o--o{ CAT_PRODUIT : "reference (CAT)"
    CLIENT {
        uuid client_id PK "pseudonyme recopie"
        text type "PARTICULIER PROFESSIONNEL"
        text etat "ACTIF INACTIF EFFACE"
        date derniere_activite
    }
    POLITIQUE_RETENTION_V {
        uuid politique_id PK
        text categorie_donnee
        int duree_mois
        text action
    }
```

### 3.5 D6 — Restauration et motifs

```mermaid
erDiagram
    ETABLISSEMENT_V ||--o{ SALLE_V : "salles"
    SALLE_V ||--|{ TABLE_V : "tables"
    SALLE_V }o--o| CAT_LISTE_PRIX : "zone tarifaire"
    ETABLISSEMENT_V ||--o{ POSTE_PREPARATION_V : "cuisine bar"
    POSTE_PREPARATION_V }o--o{ PERIPHERIQUE_V : "imprimantes ecrans"
    ROUTAGE_PREPARATION_V }o--|| POSTE_PREPARATION_V : "vers"
    ROUTAGE_PREPARATION_V }o--o| CAT_CATEGORIE : "categorie_id"
    ROUTAGE_PREPARATION_V }o--o| CAT_PRODUIT : "produit_id"
    ETABLISSEMENT_V ||--o{ COURSE_V : "suites"
    MOTIF_V {
        uuid motif_id PK
        text famille
        text code "fige recopie"
        bool exige_commentaire
        bool exige_responsable
    }
    TABLE_V {
        uuid table_id PK
        text numero
        int places
        jsonb position
    }
```

### 3.6 D7 / D8 — Périphériques, TPE, impression

```mermaid
erDiagram
    ETABLISSEMENT_V ||--o{ PERIPHERIQUE_V : "parc"
    ETABLISSEMENT_V ||--o{ TERMINAL_PAIEMENT_V : "parc"
    AFFECTATION_MATERIEL_V }o--|| POSTE_V : "poste"
    AFFECTATION_MATERIEL_V }o--o| PERIPHERIQUE_V : "materiel"
    AFFECTATION_MATERIEL_V }o--o| TERMINAL_PAIEMENT_V : "materiel"
    GABARIT_V }o--o{ MENTION_V : "blocs libres"
    GABARIT_V }o--o{ RESSOURCE_V : "logo"
    IMPRESSION_F }o--|| GABARIT_V : "cite id version hash (D-MET-14)"
    PERIPHERIQUE_V {
        uuid peripherique_id PK
        text nature
        jsonb connexion
        text protocole
    }
    TERMINAL_PAIEMENT_V {
        uuid terminal_id PK
        text mode "AUTONOME INTEGRE"
        text protocole "AUCUN CAISSE_AP"
        text numero_caisse
    }
    GABARIT_V {
        uuid gabarit_id PK
        text document
        text support
        jsonb blocs
    }
```

### 3.7 D9 / D10 / D11 / D12 — Paramètres, comptabilité, sécurisation, traductions

```mermaid
erDiagram
    PARAMETRE_DEFINITION_C ||--o{ PARAMETRE_V : "cle"
    PARAMETRE_V }o--o| ETABLISSEMENT_V : "portee"
    PARAMETRE_V }o--o| POSTE_V : "portee"
    JOURNAL_COMPTABLE_V ||--o{ REGLE_VENTILATION_V : "journal"
    COMPTE_COMPTABLE_V ||--o{ REGLE_VENTILATION_V : "compte"
    EXPORT_F }o--o{ REGLE_VENTILATION_V : "cite le hash du plan"
    EMPLACEMENT_CLE_V }o--|| CERTIFICAT_F : "key_id"
    TSA_V ||--o{ ARCHIVE_F : "jetons"
    DESTINATION_ARCHIVE_V ||--o{ ARCHIVE_F : "depots"
    POLITIQUE_F ||--o{ CERTIFICAT_F : "algorithmes admis"
    LANGUE_C ||--o{ TRADUCTION_V : "langue"
    TRADUCTION_V }o--|| OBJET : "objet traduit"
    PARAMETRE_V {
        uuid parametre_id PK
        text cle "fige"
        text portee
        uuid portee_id
        jsonb valeur
    }
    REGLE_VENTILATION_V {
        uuid regle_id PK
        text axe
        text cle
        uuid compte_id
    }
```

### 3.8 D13 — Distribution du référentiel

```mermaid
erDiagram
    OBJET ||--|{ VERSION_V : "versions (toutes tables)"
    JEU ||--|{ VERSION_V : "membres (domaine, id, version)"
    JEU ||--o{ JEU_LIVRAISON : "livre a"
    JEU_LIVRAISON }o--|| SOURCE_F : "poste destinataire"
    JEU_LIVRAISON }o--o| JET_F : "REFERENTIEL_APPLIQUE"
    REF_VERSION_POSTE ||--|| VERSION_V : "copie canonique"
    REF_JEU_POSTE ||--|{ REF_VERSION_POSTE : "membres"
    R_TABLES_TYPEES }o--|| REF_VERSION_POSTE : "derive, hash verifie"
```

---

## 4. Dictionnaire des données

Les colonnes communes du § 1.2 ne sont pas répétées. « Oblig. » : O = obligatoire, F = facultatif, C = conditionnel. « Rec. » : **R** = recopié dans un canon scellé, **c** = cité (identifiant/version/hash), vide = ni l'un ni l'autre. Les types sont ceux de PostgreSQL ; correspondance SQLite au § 6.

### 4.1 D1 — Organisation

**`assujetti_version`** — entité juridique redevable de la TVA ; une seule par base (D-STO-01). Effet : jour métier suivant. JET : `PARAM_FISCAL_MODIFIE` (`ETABLISSEMENT`) sur `SRV-A`.

| Colonne | Type | Oblig. | Règle / description | Rec. |
|---|---|---|---|---|
| `siren` | `TEXT` | O | `^[0-9]{9}$`, clé de Luhn ; **figé** (un autre SIREN = une autre base) ; = `fiscal.source.siren` | R |
| `raison_sociale` | `TEXT` NFC | O | dénomination légale | R [D-REF-08] |
| `nom_commercial` | `TEXT` | F | | |
| `forme_juridique` | `TEXT` | O | liste fermée (EI, EURL, SARL, SAS, SASU, SA, SNC, SCOP, ASSOCIATION, AUTRE) ; mention de facture | R (facture) |
| `capital_centimes` | `BIGINT` | C | obligatoire pour les sociétés (mention de facture) ; `≥ 0` | R (facture) |
| `rcs` | `TEXT` | C | « RCS <ville> <SIREN> » ; ou `rm` (répertoire des métiers) pour un artisan | R (facture) |
| `rm` | `TEXT` | C | | R (facture) |
| `code_naf` | `TEXT` | O | `^[0-9]{2}\.[0-9]{2}[A-Z]$` | |
| `tva_intracom` | `TEXT` | C | `^FR[0-9A-Z]{2}[0-9]{9}$`, clé contrôlée, SIREN identique ; absent si franchise en base | R |
| `regime_tva` | `TEXT` | O | `REEL_NORMAL`, `REEL_SIMPLIFIE`, `FRANCHISE_BASE` ; franchise ⇒ taux nul imposé (CAT) et mention d'exonération générée [à vérifier MV-06] | R (mention) |
| `tva_sur_debits` | `BOOLEAN` | O | option pour le paiement de la TVA d'après les débits (mention de facture de services) | R (facture) |
| `adresse_siege` | `JSONB` | O | adresse canonique | R (facture) |
| `contact` | `JSONB` | F | téléphone, courriel, site (données professionnelles) | |
| `mediateur_consommation` | `JSONB` | C | nom et site du médiateur (vente en ligne et CGV) | |
| `conditions_facture` | `JSONB` | O si factures | délai de paiement par défaut, taux des pénalités de retard, indemnité forfaitaire de recouvrement, escompte (mentions de facture B2B) [à vérifier MV-06] | R (facture) |
| `devise` | `CHAR(3)` | O | `EUR` seul (D-FON-11) | R |
| `mise_en_service` | `DATE` | O | recopiée dans `perpetuel.mise_en_service` des clôtures (MS § 3.4.8) ; figée | R (clôture) |

**`etablissement_version`** — lieu d'exploitation (SIRET), périmètre des clôtures d'établissement. Effet : jour métier suivant. JET : `PARAM_FISCAL_MODIFIE` (`ETABLISSEMENT`) sur `SRV-<etab>`.

| Colonne | Type | Oblig. | Règle / description | Rec. |
|---|---|---|---|---|
| `code` | `TEXT` | O | `^E[0-9]{2,4}$`, figé, jamais réattribué (entre dans les `source_id`) | R (via `source_id`) |
| `siret` | `TEXT` | O | `^[0-9]{14}$`, Luhn ; 9 premiers chiffres = SIREN | R |
| `enseigne` | `TEXT` NFC | O | nom imprimé | R |
| `adresse` | `JSONB` | O | adresse canonique | R |
| `telephone`, `courriel` | `TEXT` | F | coordonnées professionnelles imprimables | |
| `territoire_tva` | `TEXT` | O | `METROPOLE`, `CORSE`, `DOM_GMR` (Guadeloupe, Martinique, Réunion), `DOM_GM` (Guyane, Mayotte) : détermine les taux applicables (CAT) [à vérifier MV-05] | |
| `fuseau` | `TEXT` | O | identifiant IANA ; paramètre fiscal (CL § 5.1) | R (`tz_min`) |
| `langue` | `TEXT` | O | langue de l'interface par défaut (`fr-FR`) ; justificatifs toujours en français (I-REF-18) | |
| `liste_prix_defaut_id` | `UUID` | F | → CAT | |
| `regime_conso_defaut` | `TEXT` | O | `SUR_PLACE`, `A_EMPORTER`, `LIVRAISON`, `SANS_OBJET` (commerce de détail) ; domaine `referentiel.regime_conso` de CAT § 5.1 | |
| `entrepot_defaut_id` | `UUID` | F | → `metier.entrepot` | |
| `ouvert_le`, `ferme_le` | `DATE` | O / F | `ferme_le` seulement après la dernière clôture J-etab et M | |

**`poste_version`** — emplacement logique d'encaissement (MET § 2.1.3). Effet : jour métier suivant. JET : `PARAM_FISCAL_MODIFIE` (`POSTE`).

| Colonne | Type | Oblig. | Règle / description | Rec. |
|---|---|---|---|---|
| `etablissement_id` | `UUID` | O | figé | |
| `code` | `TEXT` | O | `^P[0-9]{2,3}$`, unique dans l'établissement, figé | R (via `source_id`) |
| `libelle` | `TEXT` NFC | O | « Caisse 3 » | R |
| `etat` | `TEXT` | O | `A_ENROLER`, `ACTIF`, `REMPLACE`, `RETIRE` | |
| `source_active` | `TEXT` | C | `P-<etab>-<poste>` ou successeur (`P03B`, D-INA-10) ; → `fiscal.source` ; obligatoire si `ACTIF` | R (`poste.source_id`) |
| `source_formation` | `TEXT` | F | `F-<etab>-<poste>` (D-CLO-10) ; base formation séparée | |
| `profil` | `TEXT` | O | `COMPTOIR`, `RESTAURATION`, `BORNE`, `MOBILE` | |
| `mode_session` | `TEXT` | O | `PAR_POSTE` (MVP) / `PAR_OPERATEUR` (V2, D-FON-13) | |
| `liste_prix_id`, `regime_conso_defaut` | | F | surcharges de l'établissement | |
| `moyens_acceptes` | `UUID[]` | O | sous-ensemble des moyens actifs ; vide interdit | |
| `appareil` | `JSONB` | C | identifiant matériel, OS, présence TPM, empreinte de l'attestation d'enrôlement (sans secret) | |

**`site_web_version`** — poste virtuel web (MS § 7.6, MET § 2.1.4). Champs : `etablissement_id`, `code` (`^[A-Z0-9]{2,16}$`, figé), `libelle` (R), `nature` (`BOUTIQUE`, `CLICK_COLLECT`, `BACKOFFICE`), `sources` (`TEXT[]`, `WEB-<site>[-n]`), `url`, `entrepot_id`, `prestataire_paiement` (référence du compte PSP et nom du secret dans le coffre, **jamais le secret**), `cgv_ressource_id` (→ `ressource_version`). Effet : jour métier suivant ; `PARAM_FISCAL_MODIFIE` (`POSTE`).

**`justification_version`** — certificat ou attestation couvrant le logiciel (OC LEG-JUST-*), source de la mention imprimée et du champ `justification_ref` du JET `VERSION_LOGICIEL`. Champs : `nature` (`CERTIFICAT` / `ATTESTATION`), `organisme` (C : certificat), `referentiel` (« LNE v1.8 », « NF525 »…), `numero`, `version_majeure` couverte (semver majeur), `date_emission`, `date_fin` (F), `document_sha512` (copie PDF dans `ressource_version`), `mention_imprimee` (texte NFC ≤ 120 car.). Effet : jour métier suivant ; `PARAM_FISCAL_MODIFIE` (`SECURISATION`). Un démarrage avec une version majeure non couverte produit `VERSION_LOGICIEL` en gravité ALERTE (I-REF-16).

**Références externes** : `exercice_version` (CL § 14.1 : `siren`, `exercice_id`, `date_debut`, `date_fin` fin de mois [D-CLO-08], double validation) ; `fiscal.source` (MS § 3.6 : `source_id`, `nature`, `etab_id` = **code** d'établissement, `genese_hash`, `source_precedente`).

### 4.2 D2 — Utilisateurs, rôles, droits, authentification

**`utilisateur_version`** — personne ou compte technique qui agit dans le logiciel ; **aucun secret, aucune identité civile** [D-REF-01]. Effet immédiat ; `PARAM_MODIFIE` (`UTILISATEUR`) sur `SRV-A`.

| Colonne | Type | Oblig. | Règle / description | Rec. |
|---|---|---|---|---|
| `nom_affiche` | `TEXT` NFC | O | ≤ 24 car., prénom ou code (D-STO-09) | R (`operateur`, `responsable`) |
| `matricule` | `TEXT` | F | code interne court, unique s'il est renseigné | |
| `nature` | `TEXT` | O | `PERSONNE`, `SERVICE` (synchronisation, archivage, API), `CONTROLEUR` (administration fiscale, lecture seule, TECH-ACCES-01), `TECHNICIEN` (intervenant externe, accès borné dans le temps) | |
| `etat` | `TEXT` | O | `ACTIF`, `SUSPENDU`, `DESACTIVE` | |
| `langue` | `TEXT` | O | langue de l'interface | |
| `etablissement_principal_id` | `UUID` | F | affichage | |
| `expire_le` | `DATE` | C | obligatoire pour `CONTROLEUR` et `TECHNICIEN` | |

**`metier.utilisateur_identite`** (C, mutable RGPD) — `utilisateur_id` (PK), `nom`, `prenom`, `courriel`, `telephone`, `societe` (technicien), `efface_le`. Jamais recopiée ni répliquée vers le poste. Effacement : colonnes vidées, `efface_le` renseigné, JET `DONNEES_CLIENT_EFFACEES` généralisé en `DONNEES_PERSONNELLES_EFFACEES` [D-REF-01, D-MET-19].

**`role_version`** — ensemble nommé de droits et de plafonds (MET § 2.2.2). `PARAM_FISCAL_MODIFIE` si `fiscal = true` (au moins un droit fiscal), sinon `PARAM_MODIFIE` (`DROITS`).

| Colonne | Type | Oblig. | Règle / description |
|---|---|---|---|
| `code` | `TEXT` | O | figé ; rôles livrés préfixés `SYS_` (§ 7) |
| `libelle` | `TEXT` | O | |
| `droits` | `TEXT[]` | O | chaque élément ∈ `droit_constante.code` (trigger) ; trié, sans doublon |
| `catalogue_v` | `SMALLINT` | O | version du catalogue des droits |
| `fiscal` | `BOOLEAN` | O | **calculé** et vérifié : vrai ssi un droit est fiscal |
| `remise_ligne_max_bp`, `remise_ticket_max_bp` | `INTEGER` | F | 0..10000 ; NULL = pas de droit de remise au-delà du seuil de l'établissement |
| `remise_montant_max`, `correction_max_ttc`, `mouvement_especes_max`, `prix_modifie_ecart_max_bp` | `BIGINT` / `INTEGER` | F | plafonds ; au-delà, autorisation d'un responsable (MET § 2.2.4) |
| `systeme` | `BOOLEAN` | O | rôle livré ; `SYS_CONTROLEUR` non modifiable (I-REF-11) |

**`attribution_role_version`** — `utilisateur_id`, `role_id`, `portee` (`ASSUJETTI` / `ETABLISSEMENT` / `POSTE`), `portee_id` (NULL ssi `ASSUJETTI`), `du`, `au` (F). Séparation des tâches : l'auteur d'une attribution ne peut être le bénéficiaire (I-REF-10). Fiscal si le rôle l'est.

**`droit_constante`** — catalogue fermé des droits (§ 9.1) : `code`, `groupe`, `fiscal`, `sensible` (exige une autorisation ponctuelle hors plafond), `libelle`, `catalogue_v`.

**`technique.credential`** (C) — `credential_id`, `utilisateur_id`, `nature` (`PIN`, `BADGE`, `MOT_DE_PASSE`, `CLE_ACCES`), `verificateur` (Argon2id encodé PHC avec sel et paramètres, D-INA-08 ; pour `CLE_ACCES` : clé publique WebAuthn), `index_badge` (HMAC-SHA-512 de l'identifiant du badge sous une clé serveur, permet la recherche sans stocker l'identifiant, D-REF-07), `echecs`, `verrouille_jusqua`, `cree_le`, `expire_le`, `revoque_le`, `portee_postes` (postes autorisés à mettre le vérificateur en cache hors ligne). Changement → JET `SECRET_UTILISATEUR_MODIFIE` sans valeur. Règles : PIN 4 à 8 chiffres (6 pour un titulaire de droit fiscal, paramètre `securite.pin_longueur_min_fiscal`) ; PIN triviaux refusés (suites, répétitions, date) ; badge seul insuffisant pour un droit fiscal (badge + PIN, D-MET-16).

**`referentiel.proposition` / `proposition_decision`** (B, ajout seul, hors `_version`) — proposition : `proposition_id`, `table_cible`, `objet_id` (NULL = création), `contenu` (JSONB canonique), `hash_contenu`, `effet_au`, `auteur`, `cree_le`, `motif` ; décision : `proposition_id`, `decision` (`VALIDEE`, `REJETEE`, `RETIREE` par l'auteur), `par`, `le`, `commentaire`. Une proposition reçoit au plus une décision.

### 4.3 D3 — Paiement, espèces, instruments

**`moyen_paiement_version`** — reprend MET § 2.7.1 en le complétant. Effet immédiat ; retrait (`actif = false`) au jour métier suivant ; `PARAM_MODIFIE` (`MOYEN_PAIEMENT`) sur `SRV-A`.

| Colonne | Type | Oblig. | Règle / description | Rec. |
|---|---|---|---|---|
| `code` | `TEXT` | O | figé ; codes réservés (MET § 2.7.1 : `ESPECES`, `CB`, `CHEQUE`, `TITRE_RESTAURANT`, `TITRE_RESTAURANT_DEMAT`, `AVOIR_EMIS`, `AVOIR_UTILISE`, `BON_UNIQUE`, `CARTE_CADEAU`, `COMPTE_CLIENT`, `PAIEMENT_EN_LIGNE`, `VIREMENT`, `MONNAIE_LOCALE`, `CASHLESS`) ; libres : `^X_[A-Z0-9_]{1,28}$` | R (`reglements[].moyen`, axe `MOYEN` du Z) |
| `libelle` | `TEXT` NFC | O | | R [D-REF-08] |
| `libelle_court` | `TEXT` | O | ≤ 12 car. (bouton, ticket 58 mm) | |
| `famille` | `TEXT` | O | `ESPECES`, `ELECTRONIQUE`, `CHEQUE`, `TITRE`, `BON`, `COMPTE`, `EN_LIGNE`, `AUTRE` | |
| `devise` | `CHAR(3)` | O | `EUR` (D-FON-11) | |
| `rendu_autorise` | `BOOLEAN` | O | vrai pour `ESPECES` seulement par défaut (CL § 3.4) ; le rendu est toujours en espèces | |
| `ouvre_tiroir` | `BOOLEAN` | O | entre dans la rubrique espèces du Z s'il est de famille `ESPECES` | |
| `compte_en_session` | `BOOLEAN` | O | compté à la fermeture de session (espèces, chèques, titres papier) | |
| `tpe_integre` | `BOOLEAN` | O | exige une `PAIEMENT_TENTATIVE` acceptée (MS § 6.4) ; faux en mode TPE autonome (D-TPE-01) | |
| `ref_externe` | `TEXT` | O | `AUCUNE`, `FACULTATIVE`, `OBLIGATOIRE` ; format attendu (`ref_format` : expression régulière bornée) | |
| `montant_min`, `montant_max` | `BIGINT` | F | plafond légal ou commercial par règlement | |
| `plafond_journalier` | `BIGINT` | F | titres-restaurant [à vérifier MV-04, D-FON-08] | |
| `surplus` | `TEXT` | O | `REFUSE` seul tant que D-MET-10 n'est pas tranchée | |
| `remboursement_autorise` | `BOOLEAN` | O | utilisable en montant négatif sur une correction | |
| `exige_client` | `BOOLEAN` | O | vrai pour `COMPTE_CLIENT` | |
| `hors_ligne` | `TEXT` | O | `AUTORISE`, `REFUSE`, `PLAFONNE` (D-MET-12) | |
| `emetteur_titre_id`, `type_carte_id` | `UUID` | C | familles `TITRE` / `BON` | |
| `valeurs_rapides` | `BIGINT[]` | F | boutons de saisie rapide (coupures, valeurs faciales usuelles) | |
| `ordre`, `couleur` | | F | présentation | |
| `compte_comptable_id` | `UUID` | F | → D10 (sinon règle de ventilation) | |

**`emetteur_titre_version`** — émetteur de titres (restaurant, culture, chèques vacances…) : `code`, `libelle`, `nature_titre`, `format` (`PAPIER` / `CARTE`), `siren` (F), `centre_remise` (référence de remise en banque ou centrale de traitement), `eligibilite` (règle d'éligibilité par classe fiscale du catalogue, référencée par code CAT). Non recopié (le code du moyen l'est).

**`type_carte_version`** — paramètres d'un type d'instrument prépayé ou de bon : `code`, `libelle`, `nature` (`BON_UNIQUE` vendable ; `BON_POLYVALENT` **non vendable** tant que D-CLO-04 n'est pas tranchée ; `AVOIR`), `validite_mois` (F ; aucune expiration automatique au MVP, D-MET-13), `montant_min`, `montant_max`, `rechargeable`, `nominative`, `format_numero` (16 chiffres avec clé), `code_secret` (bool), `produit_id` (→ CAT : article de vente de la carte).

**`fond_caisse_version`** — modèle de fond de caisse proposé à l'ouverture de session : `portee` (`ETABLISSEMENT`/`POSTE`), `portee_id`, `montant_total`, `detail` (`JSONB` : coupure → nombre), `tolerance_ecart`. Le fond **réellement compté** est dans l'enregistrement fiscal `SESSION_OUVERTURE` (MS § 3.4.7) ; le modèle n'est qu'une aide à la saisie (non recopié).

**`denomination_constante`** — coupures et pièces : `devise`, `valeur_centimes`, `nature` (`BILLET`/`PIECE`), `active` (pièces de 1 et 2 centimes conservées, D-CLO-06), `ordre`. Constante du domaine (MET § 2.9), dupliquée en table pour les écrans de comptage et les exports ; la valeur de référence reste celle compilée dans `tilo-domain` (I-REF-15).

**`devise_constante`** — ISO 4217 : `code`, `exposant` (2 pour l'euro), `libelle`, `symbole`. Seul `EUR` est utilisable (D-FON-11).

**Instruments (catégorie C, `metier`, MET § 2.7.5-2.7.7)** :

| Table | Colonnes principales | Règles |
|---|---|---|
| `carte_cadeau` | `carte_id`, `type_carte_id`, `numero` (unique, non séquentiel), `code_secret_verif` (Argon2id), `etat` (`EMISE`, `ACTIVE`, `EPUISEE`, `BLOQUEE`, `EXPIREE`), `client_id` (F), `date_validite`, `solde` (cache) | `solde` = `solde_apres` du dernier mouvement |
| `mouvement_carte` | `carte_id`, `rang` contigu, `nature` (`ACTIVATION`, `DEBIT`, `RECREDIT`, `BLOCAGE`, `EXPIRATION`, `AJUSTEMENT`), `montant` signé, `solde_apres ≥ 0`, `enr_source_id`/`enr_seq`/`enr_hash` (C : obligatoire si effet financier), `horodatage`, `auteur`, `motif_code` | ajout seul ; `AJUSTEMENT` : droit `SOLDE_AJUSTER`, JET `SOLDE_AJUSTE` (D-MET-19) |
| `bon` / `mouvement_bon` | identifiant = n° du ticket de retour émetteur ; même modèle de journal | |
| `compte_client` / `mouvement_compte` | `compte_id`, `client_id`, `type` (`PREPAYE`, `CREANCE`), `plafond_credit`, `etat` ; mouvements `VENTE_EN_COMPTE`, `REGLEMENT`, `RECHARGE`, `CONSOMMATION`, `CORRECTION` | créance désactivée en caisse au MVP (D-MET-11) ; recharge non disponible (D-CLO-04) |

### 4.4 D4 — Clients, fidélité, RGPD

**`groupe_client_version`** (B) — `code` (figé), `libelle`, `type_client` (`PARTICULIER`/`PROFESSIONNEL`/`MIXTE`), `liste_prix_id` (→ CAT), `regle_tva_id` (→ CAT `regle_tva_version`, règle de portée `SPECIALE` seulement : exportation, autoliquidation, exonération ; ex-`position_fiscale_id`, CAT § 11.1), `remise_defaut_bp` (F), `facture_obligatoire` (bool : B2B), `conditions_paiement` (F). Effet immédiat ; `PARAM_MODIFIE` (`PRIX`).

**`programme_fidelite_version`** (B) — `code`, `libelle`, `acquisition` (points par tranche de `N` centimes TTC **payés**, moyens exclus : bons, cartes cadeaux, comptes), `paliers` (JSONB), `conversion` (N points → remise de X centimes ; la remise est une **remise de ticket**, jamais un moyen de paiement, MET § 2.11.3), `validite_points_mois` (aucune expiration au MVP, D-MET-13), `etablissements` (`UUID[]`). `PARAM_MODIFIE` (`PRIX`).

**`politique_retention_version`** (B) — durée de conservation par catégorie de données personnelles : `categorie_donnee` (`CLIENT_PROSPECT`, `CLIENT_ACTIF`, `CLIENT_FIDELITE`, `CLIENT_PROFESSIONNEL`, `CONSENTEMENT`, `UTILISATEUR_IDENTITE`, `JOURNAL_CONNEXION`, `ADRESSE_ENVOI_JUSTIFICATIF`), `finalite`, `base_legale` (`CONTRAT`, `OBLIGATION_LEGALE`, `INTERET_LEGITIME`, `CONSENTEMENT`), `point_depart` (`DERNIERE_ACTIVITE`, `FIN_CONTRAT`, `RETRAIT_CONSENTEMENT`, `DEPART_SALARIE`), `duree_mois`, `action` (`EFFACER`, `PSEUDONYMISER`, `ARCHIVER_INTERMEDIAIRE`). Valeurs par défaut au § 7.6 [D-REF-10]. La conservation **fiscale** (10 ans) des canons n'est pas paramétrable ici (I-REF-20). `PARAM_MODIFIE` (`PARAMETRE`) sur `SRV-A`.

**`metier.client`** (C, mutable RGPD) — reprend MET § 2.11.1 : `client_id` (UUIDv7, **pseudonyme recopié** `client_ref`), `code` (n° de carte de fidélité, unique), `type`, `groupe_client_id`, `civilite` (F), `nom`, `prenom`, `raison_sociale`, `siren`, `siret`, `tva_intracom` (contrôlée), `courriel`, `telephone`, `langue`, `date_naissance` **absente** (minimisation : pas de finalité au MVP), `etat` (`ACTIF`, `INACTIF`, `EFFACE`), `derniere_activite`, `source_creation` (poste, web, import), `efface_le`. Un professionnel sans SIREN reçoit une facture avec la mention appropriée [à vérifier].

**`metier.client_adresse`** — `adresse_id`, `client_id`, `nature` (`FACTURATION`, `LIVRAISON`), `adresse` (JSONB canonique), `par_defaut`. Recopiée dans le canon `FACTURE` à l'émission (MS § 3.4.3), jamais référencée ensuite.

**`metier.client_consentement`** — journal en **ajout seul** : `client_id`, `rang`, `finalite` (`FIDELITE`, `PROSPECTION_COURRIEL`, `PROSPECTION_SMS`, `ENVOI_JUSTIFICATIF_COURRIEL`, `PROFILAGE`), `etat` (`ACCORDE`/`RETIRE`), `horodatage`, `canal` (`POSTE`, `WEB`, `PAPIER`), `preuve` (texte présenté + version, SHA-512), `auteur`. L'état courant est le dernier rang par finalité.

**`metier.compte_fidelite` / `mouvement_fidelite`** — MET § 2.11.3 : solde de points en cache ; mouvements `ACQUISITION`, `UTILISATION`, `ANNULATION`, `EXPIRATION`, `AJUSTEMENT`, chacun citant le ticket (sauf ajustement motivé).

### 4.5 D5 — Fournisseurs, entrepôts, emplacements (référence)

| Table (`metier`) | Colonnes | Remarque |
|---|---|---|
| `fournisseur` | `fournisseur_id`, `code`, `raison_sociale`, `siren`, `tva_intracom`, `adresse`, `contacts` (JSONB, données professionnelles), `conditions` (délai, franco, minimum), `etat` | le lien produit ↔ fournisseur (référence fournisseur, prix d'achat) est dans CAT ou le module stocks (MET § 2.13) |
| `entrepot` | `entrepot_id`, `etablissement_id`, `code`, `libelle`, `vendable`, `par_defaut` | un entrepôt vendable par défaut par établissement |
| `emplacement` | `emplacement_id`, `entrepot_id`, `code` (allée/rayon), `libelle` | facultatif (V2, F-STK-06) |

Les unités de vente et de stock (`unite` : pièce, kg, litre, mètre…) relèvent de CAT. Si CAT ne les définit pas, ce document propose une constante `unite_constante` (codes UN/ECE recommandation 20 : `C62` pièce, `KGM`, `LTR`, `MTR`, `MTK`…, dimension, facteur vers l'unité de base en millièmes) [D-REF-15].

### 4.6 D6 — Restauration et motifs

| Table | Colonnes principales | Rec. |
|---|---|---|
| `salle_version` | `etablissement_id`, `code`, `libelle`, `ordre`, `liste_prix_id` (zone tarifaire, → CAT), `regime_conso_defaut` (`SUR_PLACE`), `fond_plan_ressource_id`, `dimensions` | |
| `table_version` | `salle_id`, `numero` (unique par salle, figé), `libelle`, `places` (1..99), `forme` (`CARREE`, `RONDE`, `RECTANGLE`, `COMPTOIR`), `position` (`{x, y, largeur, hauteur, rotation}`), `groupe` (tables regroupables) | R [D-MET-05] (`table`, `couverts`) |
| `poste_preparation_version` | `etablissement_id`, `code`, `libelle` (« Cuisine chaude », « Bar »), `nature` (`IMPRIMANTE`, `ECRAN`, `LES_DEUX`), `peripheriques` (`UUID[]`), `secours_id` (poste de repli si l'imprimante est en erreur), `format_bon` (gabarit `BON_PREPARATION`) | |
| `routage_preparation_version` | `etablissement_id`, `cible` (`CATEGORIE`/`PRODUIT`), `categorie_id` ou `produit_id` (→ CAT), `poste_preparation_id`, `priorite` ; règle la plus spécifique gagnante (produit > catégorie > défaut) | |
| `course_version` | `etablissement_id`, `code`, `libelle` (« Entrées », « Plats », « Desserts »), `ordre`, `envoi_auto` | |
| `motif_version` | `famille`, `code` (figé), `libelle`, `exige_commentaire` (vrai pour `AUTRE`), `exige_responsable`, `ordre`, `actif` | R (`motif_code` + texte) |

Familles de motifs (MET § 2.6.6, complétées) : `CORRECTION` (annulation, retour, échange, avoir), `DUPLICATA`, `MOUVEMENT_ESPECES` (apport, prélèvement, dépense, transfert : sorties de caisse), `PRIX_MODIFIE`, `REMISE`, `OFFERT`, `LIGNE_SUPPRIMEE`, `VENTE_ABANDONNEE`, `ECART_CAISSE`, `TIROIR_SANS_VENTE` (codes réservés IN § 6.4.3 : `MONNAIE`, `CONTROLE`, `FOND`, `AUTRE`), `AJUSTEMENT_STOCK`, `AJUSTEMENT_SOLDE`. Les codes réservés sont livrés (§ 7.4) ; les codes ajoutés sont préfixés `X_`. Les motifs étant recopiés dans les canons, leurs versions sont **fiscales** (`PARAM_FISCAL_MODIFIE`, jour métier suivant, MET § 2.0.3) ; un code n'est jamais supprimé, seulement désactivé (I-REF-13).

### 4.7 D7 — Périphériques et TPE

**`peripherique_version`** — `etablissement_id`, `code`, `libelle`, `nature` (`IMPRIMANTE_TICKET`, `IMPRIMANTE_PREPARATION`, `IMPRIMANTE_A4`, `TIROIR`, `AFFICHEUR_CLIENT`, `ECRAN_CLIENT`, `BALANCE`, `LECTEUR_CODE`, `LECTEUR_BADGE`, `ECRAN_CUISINE`), `modele`, `numero_serie`, `connexion` (JSONB : `USB{vid,pid,serie}`, `SERIE{port,bauds,parite,bits}`, `TCP{hote,port}`, `VIA{peripherique_id}` pour un tiroir relié à l'imprimante), `protocole` (`ESC_POS`, protocole de balance documenté, `HID`…), `parametres` (JSONB, schéma par nature, ci-dessous), `etat`.

| Nature | Paramètres (`parametres`) |
|---|---|
| imprimante ticket / préparation | `largeur_mm` (58/80), `colonnes` (32/42/48), `page_code`, `coupe` (`TOTALE`/`PARTIELLE`/`AUCUNE`), `densite`, `logo` (bool), `qr` (bool), `bip` (préparation) |
| tiroir | `broche` (2/5), `impulsion_ms` (on/off), `capteur_ouverture` (bool) |
| afficheur client | `lignes` × `colonnes`, `page_code`, `message_accueil`, `message_fin` |
| balance | `protocole`, `numero_approbation` (métrologie légale), `classe`, `portee_max_g`, `portee_min_g`, `echelon_g`, `tare_autorisee` ; une pesée en vente directe exige un instrument approuvé [à vérifier MV-03, D-FON-02] ; le décodage des codes à prix ou poids intégré relève de l'entité `regle_balance_version` de CAT § 5.4 (D-CAT-13), pas d'un paramètre |
| lecteur | `prefixe`, `suffixe`, `mode` (clavier/série), `symbologies` |

**`terminal_paiement_version`** — `etablissement_id`, `code`, `libelle`, `mode` (`AUTONOME` défaut D-TPE-01, `INTEGRE` phase 2 D-TPE-02), `protocole` (`AUCUN`, `CAISSE_AP`, `NEXO` à l'étude), `protocole_version`, `connexion` (TCP ou série), `numero_caisse` (identifiant de la caisse auprès du TPE), `delai_reponse_s`, `moyens` (codes des moyens couverts : `CB`, `TITRE_RESTAURANT_DEMAT`…), `impression_ticket_cb` (`TPE`/`CAISSE`/`AUCUNE`), `numero_serie`, `contrat_commercant` (numéro de contrat, donnée non secrète ; aucune clé ni donnée de carte), `mode_test` (utilisé en formation, CL § 12.3). Cité (`terminal_ref`) par `PAIEMENT_TENTATIVE`.

**`affectation_materiel_version`** — `poste_id`, `cible` (`PERIPHERIQUE`/`TPE`), `cible_id`, `role` (`PRINCIPAL`, `SECOURS`, `PARTAGE`), `usage` (`TICKET`, `FACTURE`, `PREPARATION`, `AFFICHAGE`…), `ordre`. Un poste a au plus une imprimante ticket `PRINCIPAL` et un tiroir `PRINCIPAL` (I-REF-14). Effet immédiat ; `PARAM_MODIFIE` (`POSTE_LOCAL`).

### 4.8 D8 — Impression

**`gabarit_version`** — modèle **déclaratif** (aucun script exécutable, MET § 2.17) : `code`, `document` (`TICKET`, `NOTE`, `PROVISOIRE`, `FACTURE`, `FACTURE_AVOIR`, `Z`, `X`, `BON_AVOIR`, `CARTE_CADEAU`, `BON_PREPARATION`, `DUPLICATA`, `RAPPORT_SESSION`), `support` (`ESCPOS_58`, `ESCPOS_80`, `PDF_A4` (PDF/A-3), `HTML_COURRIEL`, `ECRAN`), `langue` (`fr-FR` pour tout document fiscal), `blocs` (JSONB : liste ordonnée de blocs typés : `EN_TETE`, `LOGO`, `MENTIONS_LEGALES`, `LIGNES`, `REMISES`, `TVA`, `TOTAUX`, `REGLEMENTS`, `CLIENT`, `TEXTE_LIBRE`, `QR_VERIFICATION`, `PIED`, `CERTIFICATION`, `FORMATION`), `mentions` (`UUID[]` → `mention_version`), `ressources` (`UUID[]`), `moteur_rendu_v` (version du moteur qui l'interprète), `porte_mentions_obligatoires` (calculé), `par_defaut`. Les blocs obligatoires (`MENTIONS_LEGALES`, `TVA`, `TOTAUX`, numéro, date, `CERTIFICATION`, `FORMATION` en base formation, `DUPLICATA`) sont **générés par le code** depuis le canon et ne peuvent être ni retirés ni réécrits (I-REF-17) ; le gabarit ne règle que leur mise en page. Cité par `IMPRESSION` (`gabarit {id, version, hash}`, D-MET-14).

**`mention_version`** — textes libres réutilisables : `code`, `nature` (`COMMERCIALE` : horaires, message ; `INFORMATION` : « ticket sur demande » LEG-TICKET-01, conditions de retour ; `LEGALE_COMPLEMENTAIRE` : mention réglementaire propre à l'activité), `documents` (`TEXT[]`), `texte` (NFC, ≤ 500 car., variables autorisées dans une liste fermée : `{enseigne}`, `{telephone}`…), `langue`, `portee`/`portee_id`. Une mention `LEGALE_COMPLEMENTAIRE` est fiscale (jour métier suivant, double validation).

**`ressource_version`** — `code`, `nature` (`LOGO`, `FOND_PLAN`, `IMAGE_AFFICHEUR`, `CGV`, `JUSTIFICATIF_PDF`), `media_type` (`image/png`, `application/pdf`), `contenu` (`BYTEA` ≤ 2 Mo), `sha512`, `largeur_px`, `hauteur_px`, `rendu_monochrome` (version tramée pour ESC/POS, précalculée et hachée).

### 4.9 D9 — Paramètres et calendrier

**`parametre_definition_constante`** — liste **fermée** des clés, livrée par migration (MET § 2.16) : `cle` (espace de noms pointé), `type_valeur` (`BOOLEEN`, `ENTIER`, `CENTIMES`, `BP`, `DUREE_S`, `HEURE`, `TEXTE`, `ENUM`, `UUID`, `JSON`), `fiscal`, `portees` (`TEXT[]` ⊂ {`ASSUJETTI`, `ETABLISSEMENT`, `POSTE`, `SITE`}), `defaut` (JSONB), `contraintes` (JSONB : min, max, valeurs, interdits comme `[02:00, 03:00[`), `unite`, `libelle`, `depuis_logiciel` (semver). Liste au § 8.

**`parametre_version`** — `cle` (figée, → définition), `portee`, `portee_id` (NULL ssi `ASSUJETTI`), `valeur` (JSONB validée par le schéma Rust de la clé). Un seul objet par (`cle`, `portee`, `portee_id`) (index unique partiel sur la version 1). Résolution : poste → site → établissement → assujetti → défaut de la définition. `fiscal` (copié de la définition) ⇒ `effet_au` obligatoire et double validation.

**Calendrier des clôtures** : paramètres CL § 5.1 (`journee.heure_coupure`, `cloture.z_auto`, `cloture.heure_z_auto`, `cloture.delai_report_z_auto`, `cloture.echeance_etab`, `cloture.rappel_z_manuel`), portée établissement, fiscaux ; **exercices** : `exercice_version` (CL) ; **numérotation** des tickets, factures et clôtures : **non paramétrable** (compteurs par source, format figé D-INA-10, `FAC-<num_doc>` par source émettrice, MS § 3.4.3) (I-REF-19).

### 4.10 D10 — Comptabilité (exports, FEC)

| Table | Colonnes | Règle |
|---|---|---|
| `compte_comptable_version` | `numero` (PCG, `^[0-9]{3,10}[A-Z0-9]*$`, figé), `libelle`, `nature` (`VENTE`, `TVA_COLLECTEE`, `TRESORERIE`, `CAISSE`, `CLIENT`, `ECART`, `ATTENTE`, `PRODUIT_DIVERS`, `CHARGE_DIVERSE`, `AUTRE`), `compte_auxiliaire` (F) | |
| `journal_comptable_version` | `code` (figé, ≤ 6 car.), `libelle`, `type` (`VENTES`, `CAISSE`, `BANQUE`, `OD`) | codes et libellés repris dans le FEC (`JournalCode`, `JournalLib`) |
| `regle_ventilation_version` | `axe` (`TAUX_TVA`, `MOYEN`, `CATEGORIE`, `MOUVEMENT_ESPECES`, `ECART_CAISSE`, `CARTE_CADEAU`, `AVOIR`, `COMPTE_CLIENT`), `cle` (code : taux en bp, code de moyen, `categorie_id`, code de motif), `etablissement_id` (F : surcharge), `compte_id`, `journal_id`, `analytique` (F), `sens` | une règle par (axe, clé, établissement) ; toute clé rencontrée dans une clôture doit avoir une règle, sinon compte d'attente et alerte (I-REF-21) |

Les écritures générées (`metier.ecriture_export`, MET § 2.18) citent le **hash du plan** (Merkle SHA-512 des `hash_contenu` des règles, comptes et journaux applicables) ; l'enregistrement fiscal `EXPORT` cite ce hash (D-MET-22). Une modification du plan n'affecte jamais un export passé.

### 4.11 D11 — Sécurisation (références, sans secret)

| Table | Colonnes | Règle |
|---|---|---|
| `emplacement_cle_version` | `key_id` (→ `fiscal.certificat`), `usage` (copié du certificat), `stockage` (`HSM_PKCS11`, `TPM`, `FICHIER_CHIFFRE`, `SIGNATAIRE_POSTE`), `uri` (URI PKCS#11 sans PIN : jeton et objet, ou handle TPM, ou chemin), `hote`, `etat` (`ACTIVE`, `RETIREE`) | **aucun secret** (PIN, graine, KEK) : ils vivent dans le HSM, le TPM ou le coffre ; changement = `PARAM_FISCAL_MODIFIE` (`SECURISATION`) ; création, rotation, révocation de clé = JET `CLE_*` (IN § 6.4.12) |
| `tsa_version` | `code`, `url`, `politique_oid`, `certificat_sha512`, `qualifiee_eidas`, `hash_alg` (`SHA-512` exigé), `priorite` (D-STO-07 : deux TSA) | |
| `destination_archive_version` | `code`, `type` (`S3_OBJECT_LOCK`, `SUPPORT_WORM`, `NAS_WORM`), `endpoint`, `region`, `conteneur` (bucket), `prefixe`, `mode_verrou` (`COMPLIANCE`), `retention_ans` (≥ 10), `hebergeur`, `pays` (`FR` par défaut), `secret_ref` (nom du secret dans le coffre, jamais sa valeur) | retrait d'une destination seulement si une autre est active (I-REF-22) |

Références MS : `fiscal.politique` (politiques de scellement et de vérification versionnées, enregistrement `POLITIQUE` + JET `CRYPTO_POLITIQUE`), `fiscal.certificat` (deux PKI parallèles, `alg_id`, `key_id` SHA-512 du SPKI), `fiscal.revocation`. Ces tables sont de catégorie A et ne sont pas redéfinies.

### 4.12 D12 — Traductions et localisation

- `langue_constante` (BCP 47 : `fr-FR`, `en-GB`, `de-DE`, `es-ES`, `it-IT`, `nl-NL`…), `pays_constante` (ISO 3166-1 alpha-2, libellé français).
- `traduction_version` : `domaine` (domaine de l'objet traduit), `objet_id` (→ `referentiel.objet`), `champ` (liste fermée par domaine : `libelle`, `libelle_court`, `description`, `texte`), `langue` (≠ `fr-FR` : le français est porté par l'objet lui-même), `texte` (NFC). Un seul objet par (`objet_id`, `champ`, `langue`). Usage : interface, afficheur client, sites web, justificatif **en complément** du français ; le libellé recopié dans un canon est toujours le libellé français de la version de l'objet (I-REF-18).
- Les chaînes de l'interface (menus, messages) sont livrées avec le logiciel (fichiers de traduction compilés), pas dans la base.
- Formats (F-ACC-06) : paramètres `locale.format_date`, `locale.separateur_decimal` fixés à la norme française pour les justificatifs ; l'interface peut suivre la langue de l'utilisateur.

### 4.13 D13 — Distribution du référentiel

- `referentiel.jeu` (ajout seul) : `jeu_hash` (racine Merkle SHA-512 des `hash_contenu` triés par `(domaine, objet_id, version)`, IN § 2.3 règle 3), `perimetre` (`POSTE`, `SITE`), `etablissement_id`, `membres` (BYTEA canonique : liste `(domaine, objet_id, version, hash_contenu)`), `nb_versions`, `jeu_precedent`, `cree_le`, `version_logicielle_min`.
- `referentiel.jeu_livraison` (ajout seul) : `jeu_hash`, `source_id` (poste destinataire), `livre_le`, `applique_seq` (seq du JET `REFERENTIEL_APPLIQUE` remonté par la synchronisation, F tant que non remonté).
- Le jeu est **différentiel** à la livraison (seules les versions absentes du poste sont transmises) mais son hash couvre l'ensemble applicable (le poste recalcule la racine et refuse un jeu incohérent, I-REF-08).

---

## 5. DDL PostgreSQL (serveur)

Conventions : mêmes que MS § 3.6 (PostgreSQL 18, une base par assujetti, rôles `caisse_owner` / `caisse_migration` / `caisse_app` / `caisse_lecture`). Le DDL ci-dessous **complète** MS § 3.6, CL § 14.1 et IN § 3.9 ; il ne modifie aucune table fiscale. Les tables `article_version`, `taux_tva_version`, `regle_prix_version` et autres objets du catalogue sont dans CAT. Les tables déjà nommées par MS (`moyen_paiement_version`, `utilisateur_version`, `role_version`, `attribution_role_version`, `etablissement_version`, `poste_version`, `parametre_version`) reçoivent ici leur définition complète : ce DDL **remplace** la ligne « idem » de MS § 3.6 pour ces tables (rien n'étant en production, aucune migration n'est nécessaire).

### 5.1 Schéma, rôle métier, domaines, table modèle, registre des objets

```sql
-- ============ Schéma métier et rôle (D-MET-01) ============
CREATE SCHEMA metier AUTHORIZATION caisse_owner;
CREATE ROLE caisse_metier LOGIN;   -- services de gestion : clients, cartes, fidélité, stocks
-- caisse_metier : SELECT sur referentiel.*, SELECT sur les projections fiscales utiles,
--                 SELECT/INSERT/UPDATE sur metier.* (sauf journaux : INSERT seul), aucun droit sur technique.credential

-- ============ Domaines communs ============
CREATE DOMAIN referentiel.sha512    AS BYTEA CHECK (octet_length(VALUE) = 64);
CREATE DOMAIN referentiel.code      AS TEXT  CHECK (VALUE ~ '^[A-Z0-9][A-Z0-9_]{0,31}$');
CREATE DOMAIN referentiel.texte_nfc AS TEXT  CHECK (VALUE = normalize(VALUE, NFC) AND VALUE !~ '[\x00-\x08\x0B-\x1F\x7F]');
CREATE DOMAIN referentiel.libelle   AS referentiel.texte_nfc CHECK (length(VALUE) BETWEEN 1 AND 120);
CREATE DOMAIN referentiel.centimes  AS BIGINT;
CREATE DOMAIN referentiel.bp        AS INTEGER CHECK (VALUE BETWEEN 0 AND 10000);
CREATE DOMAIN referentiel.portee    AS TEXT CHECK (VALUE IN ('ASSUJETTI','ETABLISSEMENT','POSTE','SITE'));

-- Adresse canonique (validée en Rust ; contrôle de forme minimal en base)
CREATE FUNCTION referentiel.adresse_valide(a JSONB) RETURNS BOOLEAN LANGUAGE sql IMMUTABLE AS $$
  SELECT jsonb_typeof(a) = 'object'
     AND jsonb_typeof(a->'lignes') = 'array' AND jsonb_array_length(a->'lignes') BETWEEN 1 AND 3
     AND (a->>'code_postal') IS NOT NULL AND (a->>'ville') IS NOT NULL
     AND (a->>'pays') ~ '^[A-Z]{2}$'
$$;

-- Contrôle de Luhn (SIREN, SIRET ; exception La Poste traitée en Rust)
CREATE FUNCTION referentiel.luhn_ok(n TEXT) RETURNS BOOLEAN LANGUAGE plpgsql IMMUTABLE AS $$
DECLARE s INT := 0; d INT; i INT; l INT := length(n);
BEGIN
  IF n !~ '^[0-9]+$' THEN RETURN false; END IF;
  FOR i IN 1..l LOOP
    d := substr(n, l - i + 1, 1)::INT;
    IF i % 2 = 0 THEN d := d * 2; IF d > 9 THEN d := d - 9; END IF; END IF;
    s := s + d;
  END LOOP;
  RETURN s % 10 = 0;
END $$;

-- ============ Registre des objets (I-REF-01) ============
CREATE TABLE referentiel.objet (
  objet_id   UUID PRIMARY KEY,                          -- UUIDv7 généré par tilo-referentiel
  domaine    TEXT NOT NULL,                             -- 'ETABLISSEMENT', 'POSTE', 'MOYEN_PAIEMENT'…
  table_version TEXT NOT NULL,                          -- 'poste_version'…
  cree_le    TIMESTAMPTZ NOT NULL DEFAULT now(),
  cree_par   UUID NOT NULL,
  UNIQUE (objet_id, domaine)
);

-- ============ Table modèle des colonnes communes (jamais alimentée) ============
CREATE TABLE referentiel._version_commune (
  version        INTEGER     NOT NULL CHECK (version >= 1),
  valide_depuis  TIMESTAMPTZ NOT NULL DEFAULT now(),
  effet_au       DATE,                                  -- NULL = immédiat
  actif          BOOLEAN     NOT NULL DEFAULT true,
  extensions     JSONB       NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(extensions) = 'object'),
  hash_contenu   referentiel.sha512 NOT NULL,
  auteur         UUID        NOT NULL,
  valideur       UUID,
  proposition_id UUID,
  jet_source_id  TEXT        NOT NULL,
  jet_seq        BIGINT      NOT NULL CHECK (jet_seq >= 1),
  CHECK (valideur IS NULL OR valideur <> auteur),
  CHECK (effet_au IS NULL OR effet_au >= (valide_depuis AT TIME ZONE 'UTC')::date)
);
REVOKE ALL ON referentiel._version_commune FROM PUBLIC, caisse_app, caisse_metier, caisse_lecture;
CREATE TRIGGER t_modele_vide BEFORE INSERT ON referentiel._version_commune
  FOR EACH STATEMENT EXECUTE FUNCTION fiscal.interdit();
```

Remarque : `CREATE TABLE … (LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS)` recopie colonnes, valeurs par défaut et contraintes `CHECK` ; les clés primaires, index et triggers sont déclarés table par table.

### 5.2 Fonctions et triggers génériques

```sql
-- Contiguïté des versions (I-INA-09) : TG_ARGV[0] = nom de la colonne d'identité
CREATE FUNCTION referentiel.verifier_contiguite() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE idcol TEXT := TG_ARGV[0]; idval TEXT; derniere INTEGER;
BEGIN
  EXECUTE format('SELECT ($1).%I::text', idcol) INTO idval USING NEW;
  EXECUTE format('SELECT max(version) FROM %I.%I WHERE %I::text = $1',
                 TG_TABLE_SCHEMA, TG_TABLE_NAME, idcol) INTO derniere USING idval;
  IF NEW.version <> coalesce(derniere, 0) + 1 THEN
    RAISE EXCEPTION 'I-INA-09 : version % non contiguë pour %.% = % (attendu %)',
      NEW.version, TG_TABLE_NAME, idcol, idval, coalesce(derniere, 0) + 1;
  END IF;
  -- La clé primaire (id, version) rejette deux insertions concurrentes de la même version.
  RETURN NEW;
END $$;

-- Colonnes figées depuis la version 1 (I-REF-02) : TG_ARGV[0] = colonne d'identité, TG_ARGV[1..] = colonnes figées
CREATE FUNCTION referentiel.colonnes_figees() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE idcol TEXT := TG_ARGV[0]; idval TEXT; col TEXT; v1 TEXT; vn TEXT; i INT;
BEGIN
  IF NEW.version = 1 THEN RETURN NEW; END IF;
  EXECUTE format('SELECT ($1).%I::text', idcol) INTO idval USING NEW;
  FOR i IN 1 .. TG_NARGS - 1 LOOP
    col := TG_ARGV[i];
    EXECUTE format('SELECT %I::text FROM %I.%I WHERE %I::text = $1 AND version = 1',
                   col, TG_TABLE_SCHEMA, TG_TABLE_NAME, idcol) INTO v1 USING idval;
    EXECUTE format('SELECT ($1).%I::text', col) INTO vn USING NEW;
    IF v1 IS DISTINCT FROM vn THEN
      RAISE EXCEPTION 'I-REF-02 : colonne figée %.% modifiée (% -> %)', TG_TABLE_NAME, col, v1, vn;
    END IF;
  END LOOP;
  RETURN NEW;
END $$;

-- L'objet doit exister dans le registre avec le bon domaine (I-REF-01) : TG_ARGV[0] = colonne, TG_ARGV[1] = domaine
CREATE FUNCTION referentiel.verifier_objet() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE idval UUID;
BEGIN
  EXECUTE format('SELECT ($1).%I', TG_ARGV[0]) INTO idval USING NEW;
  IF NOT EXISTS (SELECT 1 FROM referentiel.objet WHERE objet_id = idval AND domaine = TG_ARGV[1]) THEN
    RAISE EXCEPTION 'I-REF-01 : objet % absent du registre pour le domaine %', idval, TG_ARGV[1];
  END IF;
  RETURN NEW;
END $$;

-- Double validation des versions fiscales (D-STO-10, I-REF-05) : TG_ARGV[0] = 'toujours' | 'si_colonne_fiscal'
CREATE FUNCTION referentiel.exiger_double_validation() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE est_fiscal BOOLEAN;
BEGIN
  IF TG_ARGV[0] = 'toujours' THEN est_fiscal := true;
  ELSE EXECUTE 'SELECT ($1).fiscal' INTO est_fiscal USING NEW; END IF;
  IF NOT est_fiscal THEN RETURN NULL; END IF;
  IF NEW.valideur IS NULL OR NEW.proposition_id IS NULL OR NEW.effet_au IS NULL THEN
    RAISE EXCEPTION 'I-REF-05 : version fiscale de % sans valideur, proposition ou date d''effet', TG_TABLE_NAME;
  END IF;
  IF NOT EXISTS (
      SELECT 1 FROM referentiel.proposition p
        JOIN referentiel.proposition_decision d USING (proposition_id)
       WHERE p.proposition_id = NEW.proposition_id
         AND p.table_cible = TG_TABLE_NAME
         AND p.hash_contenu = NEW.hash_contenu
         AND p.auteur = NEW.auteur
         AND d.decision = 'VALIDEE' AND d.par = NEW.valideur) THEN
    RAISE EXCEPTION 'I-REF-05 : aucune décision VALIDEE correspondant à la version de %', TG_TABLE_NAME;
  END IF;
  RETURN NULL;
END $$;

-- Journaux de mouvements de catégorie C : ajout seul, rang contigu, solde chaîné (MET § 2.0.2)
-- TG_ARGV[0] = colonne du compte, TG_ARGV[1] = colonne du montant, TG_ARGV[2] = 'positif' si solde >= 0 exigé
CREATE FUNCTION metier.verifier_mouvement() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE cpt UUID; mnt BIGINT; dernier_rang BIGINT; dernier_solde BIGINT;
BEGIN
  EXECUTE format('SELECT ($1).%I, ($1).%I', TG_ARGV[0], TG_ARGV[1]) INTO cpt, mnt USING NEW;
  EXECUTE format('SELECT rang, solde_apres FROM %I.%I WHERE %I = $1 ORDER BY rang DESC LIMIT 1 FOR UPDATE',
                 TG_TABLE_SCHEMA, TG_TABLE_NAME, TG_ARGV[0]) INTO dernier_rang, dernier_solde USING cpt;
  IF NEW.rang <> coalesce(dernier_rang, 0) + 1 THEN
    RAISE EXCEPTION 'rang non contigu dans %.%', TG_TABLE_NAME, cpt;
  END IF;
  IF NEW.solde_apres <> coalesce(dernier_solde, 0) + mnt THEN
    RAISE EXCEPTION 'solde_apres incohérent dans %', TG_TABLE_NAME;
  END IF;
  IF TG_ARGV[2] = 'positif' AND NEW.solde_apres < 0 THEN
    RAISE EXCEPTION 'solde négatif interdit dans %', TG_TABLE_NAME;
  END IF;
  RETURN NEW;
END $$;
CREATE FUNCTION metier.ajout_seul() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN RAISE EXCEPTION 'journal %.% en ajout seul : % interdit', TG_TABLE_SCHEMA, TG_TABLE_NAME, TG_OP; END $$;

-- Générateur appelé par la migration pour chaque table de versions (exécuté sous caisse.migration = on)
CREATE FUNCTION referentiel.installer_version(t TEXT, idcol TEXT, domaine TEXT,
                                              figees TEXT[], fiscal TEXT) RETURNS void
LANGUAGE plpgsql AS $$
BEGIN
  EXECUTE format('CREATE TRIGGER t_no_upd_del BEFORE UPDATE OR DELETE ON referentiel.%I
                  FOR EACH ROW EXECUTE FUNCTION fiscal.interdit()', t);
  EXECUTE format('CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON referentiel.%I
                  FOR EACH STATEMENT EXECUTE FUNCTION fiscal.interdit()', t);
  EXECUTE format('CREATE TRIGGER t_contiguite BEFORE INSERT ON referentiel.%I
                  FOR EACH ROW EXECUTE FUNCTION referentiel.verifier_contiguite(%L)', t, idcol);
  EXECUTE format('CREATE TRIGGER t_objet BEFORE INSERT ON referentiel.%I
                  FOR EACH ROW EXECUTE FUNCTION referentiel.verifier_objet(%L, %L)', t, idcol, domaine);
  IF figees IS NOT NULL AND cardinality(figees) > 0 THEN
    EXECUTE format('CREATE TRIGGER t_figees BEFORE INSERT ON referentiel.%I
                    FOR EACH ROW EXECUTE FUNCTION referentiel.colonnes_figees(%s)', t,
                   (SELECT string_agg(quote_literal(x), ', ') FROM unnest(array_prepend(idcol, figees)) x));
  END IF;
  EXECUTE format('CREATE CONSTRAINT TRIGGER t_jet AFTER INSERT ON referentiel.%I
                  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION referentiel.exiger_jet()', t);
  IF fiscal IN ('toujours','si_colonne_fiscal') THEN
    EXECUTE format('CREATE CONSTRAINT TRIGGER t_double_validation AFTER INSERT ON referentiel.%I
                    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW
                    EXECUTE FUNCTION referentiel.exiger_double_validation(%L)', t, fiscal);
  END IF;
  -- Vues : dernière version et historique
  EXECUTE format('CREATE VIEW referentiel.%I AS SELECT DISTINCT ON (%I) * FROM referentiel.%I
                  ORDER BY %I, version DESC', regexp_replace(t, '_version$', ''), idcol, t, idcol);
  EXECUTE format('CREATE VIEW referentiel.%I AS SELECT v.*, lead(v.valide_depuis) OVER w AS remplacee_le
                  FROM referentiel.%I v WINDOW w AS (PARTITION BY v.%I ORDER BY v.version)',
                 regexp_replace(t, '_version$', '_historique'), t, idcol);
  EXECUTE format('REVOKE UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER ON referentiel.%I FROM PUBLIC, caisse_app, caisse_metier', t);
  EXECUTE format('GRANT SELECT, INSERT ON referentiel.%I TO caisse_app', t);
  EXECUTE format('GRANT SELECT ON referentiel.%I TO caisse_lecture, caisse_metier', t);
END $$;
```

La fonction `exiger_jet()` de MS § 3.6 est étendue pour accepter un **JET de lot** (import, D-REF-14) : la version est acceptée si le JET cité contient soit `details.hash_contenu` égal, soit `details.membres` contenant `{table, id, version, hash_contenu}` (test `jsonb @>`).

```sql
CREATE OR REPLACE FUNCTION referentiel.exiger_jet() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM fiscal.jet j
                  WHERE j.source_id = NEW.jet_source_id AND j.seq = NEW.jet_seq
                    AND j.code IN ('PARAM_MODIFIE','PARAM_FISCAL_MODIFIE')
                    AND (   j.details->>'hash_contenu' = encode(NEW.hash_contenu, 'hex')
                         OR j.details->'membres' @> jsonb_build_array(jsonb_build_object(
                              'table', TG_TABLE_NAME, 'version', NEW.version,
                              'hash_contenu', encode(NEW.hash_contenu, 'hex'))))) THEN
    RAISE EXCEPTION 'version de % sans JET PARAM_* correspondant (MS § 3.5 règle 7)', TG_TABLE_NAME;
  END IF;
  RETURN NULL;
END $$;
```

### 5.3 Gouvernance (propositions)

```sql
CREATE TABLE referentiel.proposition (
  proposition_id UUID PRIMARY KEY,
  table_cible    TEXT NOT NULL,
  objet_id       UUID REFERENCES referentiel.objet,      -- NULL : création d'objet
  contenu        JSONB NOT NULL,                          -- objet métier canonique proposé
  hash_contenu   referentiel.sha512 NOT NULL,
  effet_au       DATE NOT NULL,
  motif          referentiel.texte_nfc NOT NULL CHECK (length(motif) BETWEEN 3 AND 500),
  auteur         UUID NOT NULL,
  cree_le        TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE TABLE referentiel.proposition_decision (
  proposition_id UUID PRIMARY KEY REFERENCES referentiel.proposition,  -- au plus une décision
  decision       TEXT NOT NULL CHECK (decision IN ('VALIDEE','REJETEE','RETIREE')),
  par            UUID NOT NULL,
  le             TIMESTAMPTZ NOT NULL DEFAULT now(),
  commentaire    referentiel.texte_nfc
);
-- Séparation des tâches : le validateur n'est pas l'auteur ; seul l'auteur retire
CREATE FUNCTION referentiel.verifier_decision() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE a UUID;
BEGIN
  SELECT auteur INTO a FROM referentiel.proposition WHERE proposition_id = NEW.proposition_id;
  IF NEW.decision IN ('VALIDEE','REJETEE') AND NEW.par = a THEN
    RAISE EXCEPTION 'I-REF-10 : l''auteur ne peut pas valider ni rejeter sa propre proposition';
  END IF;
  IF NEW.decision = 'RETIREE' AND NEW.par <> a THEN
    RAISE EXCEPTION 'seul l''auteur retire une proposition';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER t_decision BEFORE INSERT ON referentiel.proposition_decision
  FOR EACH ROW EXECUTE FUNCTION referentiel.verifier_decision();
-- + triggers t_no_upd_del / t_no_trunc (fiscal.interdit) sur les deux tables
```

Le contrôle « le validateur détient `PARAM_FISCAL_VALIDER` à la date de la décision » est fait en Rust (résolution des attributions applicables) et revérifié par la tâche périodique (I-REF-10).

### 5.4 Constantes livrées par migration

```sql
CREATE TABLE referentiel.droit_constante (
  code        referentiel.code PRIMARY KEY,
  groupe      TEXT NOT NULL,
  fiscal      BOOLEAN NOT NULL,
  sensible    BOOLEAN NOT NULL,                -- exige une autorisation ponctuelle hors plafond
  libelle     referentiel.libelle NOT NULL,
  catalogue_v SMALLINT NOT NULL CHECK (catalogue_v >= 1)
);
CREATE TABLE referentiel.parametre_definition_constante (
  cle          TEXT PRIMARY KEY CHECK (cle ~ '^[a-z][a-z0-9_]*(\.[a-z0-9_]+)+$'),
  type_valeur  TEXT NOT NULL CHECK (type_valeur IN ('BOOLEEN','ENTIER','CENTIMES','BP','DUREE_S','HEURE',
                                                    'TEXTE','ENUM','UUID','JSON')),
  fiscal       BOOLEAN NOT NULL,
  portees      TEXT[] NOT NULL CHECK (portees <@ ARRAY['ASSUJETTI','ETABLISSEMENT','POSTE','SITE']
                                      AND cardinality(portees) >= 1),
  defaut       JSONB NOT NULL,
  contraintes  JSONB NOT NULL DEFAULT '{}'::jsonb,
  unite        TEXT,
  libelle      referentiel.libelle NOT NULL,
  depuis_logiciel TEXT NOT NULL
);
CREATE TABLE referentiel.devise_constante (
  code CHAR(3) PRIMARY KEY CHECK (code ~ '^[A-Z]{3}$'),
  exposant SMALLINT NOT NULL CHECK (exposant BETWEEN 0 AND 4),
  libelle referentiel.libelle NOT NULL, symbole TEXT NOT NULL,
  utilisable BOOLEAN NOT NULL                      -- EUR seul (D-FON-11)
);
CREATE TABLE referentiel.denomination_constante (
  devise CHAR(3) NOT NULL REFERENCES referentiel.devise_constante,
  valeur_centimes BIGINT NOT NULL CHECK (valeur_centimes > 0),
  nature TEXT NOT NULL CHECK (nature IN ('BILLET','PIECE')),
  ordre SMALLINT NOT NULL,
  PRIMARY KEY (devise, valeur_centimes)
);
CREATE TABLE referentiel.langue_constante (
  code TEXT PRIMARY KEY CHECK (code ~ '^[a-z]{2,3}-[A-Z]{2}$'),
  libelle referentiel.libelle NOT NULL
);
CREATE TABLE referentiel.pays_constante (
  code CHAR(2) PRIMARY KEY CHECK (code ~ '^[A-Z]{2}$'),
  libelle referentiel.libelle NOT NULL,
  ue BOOLEAN NOT NULL
);
-- Sur chacune : triggers t_no_upd_del / t_no_trunc ; INSERT réservé à caisse_migration (aucun GRANT INSERT à caisse_app) ;
-- incluses dans l'empreinte du schéma (IN § 3.8) : contenu haché, écart = ANOMALIE_INTEGRITE {nature: SCHEMA}.
```

### 5.5 D1 — Organisation

```sql
CREATE TABLE referentiel.assujetti_version (
  assujetti_id    UUID NOT NULL REFERENCES referentiel.objet,
  siren           TEXT NOT NULL CHECK (siren ~ '^[0-9]{9}$' AND referentiel.luhn_ok(siren)),
  raison_sociale  referentiel.libelle NOT NULL,
  nom_commercial  referentiel.libelle,
  forme_juridique TEXT NOT NULL CHECK (forme_juridique IN ('EI','EURL','SARL','SAS','SASU','SA','SNC',
                                                           'SCOP','SCI','ASSOCIATION','AUTRE')),
  capital_centimes BIGINT CHECK (capital_centimes >= 0),
  rcs             referentiel.texte_nfc,
  rm              referentiel.texte_nfc,
  code_naf        TEXT NOT NULL CHECK (code_naf ~ '^[0-9]{2}\.[0-9]{2}[A-Z]$'),
  tva_intracom    TEXT CHECK (tva_intracom ~ '^FR[0-9A-Z]{2}[0-9]{9}$'),
  regime_tva      TEXT NOT NULL CHECK (regime_tva IN ('REEL_NORMAL','REEL_SIMPLIFIE','FRANCHISE_BASE')),
  tva_sur_debits  BOOLEAN NOT NULL DEFAULT false,
  adresse_siege   JSONB NOT NULL CHECK (referentiel.adresse_valide(adresse_siege)),
  contact         JSONB NOT NULL DEFAULT '{}'::jsonb,
  mediateur_consommation JSONB,
  conditions_facture JSONB NOT NULL DEFAULT '{}'::jsonb,
  devise          CHAR(3) NOT NULL DEFAULT 'EUR' REFERENCES referentiel.devise_constante,
  mise_en_service DATE NOT NULL,
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (assujetti_id, version),
  CHECK (tva_intracom IS NULL OR substr(tva_intracom, 5) = siren),
  CHECK ((regime_tva = 'FRANCHISE_BASE') OR tva_intracom IS NOT NULL),
  CHECK (forme_juridique IN ('EI','ASSOCIATION','AUTRE') OR capital_centimes IS NOT NULL),
  CHECK (effet_au IS NOT NULL)                                         -- fiscal
);
CREATE UNIQUE INDEX assujetti_unique ON referentiel.assujetti_version ((true)) WHERE version = 1;  -- un seul par base
SELECT referentiel.installer_version('assujetti_version', 'assujetti_id', 'ASSUJETTI',
                                     ARRAY['siren','mise_en_service'], 'toujours');

CREATE TABLE referentiel.etablissement_version (
  etablissement_id UUID NOT NULL REFERENCES referentiel.objet,
  code            TEXT NOT NULL CHECK (code ~ '^E[0-9]{2,4}$'),
  siret           TEXT NOT NULL CHECK (siret ~ '^[0-9]{14}$'),
  enseigne        referentiel.libelle NOT NULL,
  adresse         JSONB NOT NULL CHECK (referentiel.adresse_valide(adresse)),
  telephone       TEXT CHECK (telephone ~ '^\+?[0-9 .]{6,20}$'),
  courriel        TEXT CHECK (courriel ~ '^[^@\s]+@[^@\s]+$'),
  territoire_tva  TEXT NOT NULL CHECK (territoire_tva IN ('METROPOLE','CORSE','DOM_GMR','DOM_GM')),
  fuseau          TEXT NOT NULL,                                   -- IANA, validé en Rust (tzdb figée)
  langue          TEXT NOT NULL DEFAULT 'fr-FR' REFERENCES referentiel.langue_constante,
  liste_prix_defaut_id UUID REFERENCES referentiel.objet,          -- → CAT
  regime_conso_defaut TEXT NOT NULL CHECK (regime_conso_defaut IN ('SUR_PLACE','A_EMPORTER','LIVRAISON','SANS_OBJET')),  -- = referentiel.regime_conso (CAT § 5.1)
  entrepot_defaut_id UUID,                                         -- → metier.entrepot (catégorie C : pas de FK)
  ouvert_le       DATE NOT NULL,
  ferme_le        DATE CHECK (ferme_le IS NULL OR ferme_le >= ouvert_le),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (etablissement_id, version),
  CHECK (referentiel.luhn_ok(siret) OR substr(siret, 1, 9) = '356000000'),   -- exception La Poste
  CHECK (effet_au IS NOT NULL)
);
CREATE UNIQUE INDEX etablissement_code_unique  ON referentiel.etablissement_version (code)  WHERE version = 1;
CREATE UNIQUE INDEX etablissement_siret_unique ON referentiel.etablissement_version (siret) WHERE version = 1;
SELECT referentiel.installer_version('etablissement_version', 'etablissement_id', 'ETABLISSEMENT',
                                     ARRAY['code','siret'], 'toujours');
-- SIRET figé : un autre SIRET (déménagement) = un nouvel établissement (I-REF-03)
-- Trigger complémentaire : substr(siret,1,9) = siren de l'assujetti (I-REF-03)

CREATE TABLE referentiel.poste_version (
  poste_id        UUID NOT NULL REFERENCES referentiel.objet,
  etablissement_id UUID NOT NULL REFERENCES referentiel.objet,
  code            TEXT NOT NULL CHECK (code ~ '^P[0-9]{2,3}$'),
  libelle         referentiel.libelle NOT NULL,
  etat            TEXT NOT NULL CHECK (etat IN ('A_ENROLER','ACTIF','REMPLACE','RETIRE')),
  source_active   TEXT REFERENCES fiscal.source,
  source_formation TEXT CHECK (source_formation ~ '^F-'),          -- source de la base formation (pas de FK inter-bases)
  profil          TEXT NOT NULL CHECK (profil IN ('COMPTOIR','RESTAURATION','BORNE','MOBILE')),
  mode_session    TEXT NOT NULL DEFAULT 'PAR_POSTE' CHECK (mode_session IN ('PAR_POSTE','PAR_OPERATEUR')),
  liste_prix_id   UUID REFERENCES referentiel.objet,
  regime_conso_defaut TEXT CHECK (regime_conso_defaut IN ('SUR_PLACE','A_EMPORTER','LIVRAISON','SANS_OBJET')),
  moyens_acceptes UUID[] NOT NULL CHECK (cardinality(moyens_acceptes) >= 1),
  appareil        JSONB NOT NULL DEFAULT '{}'::jsonb,
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (poste_id, version),
  CHECK (etat <> 'ACTIF' OR source_active IS NOT NULL),
  CHECK (source_active IS NULL OR source_active ~ '^P-E[0-9]{2,4}-P[0-9]{2,3}[B-Z]?$'),
  CHECK (effet_au IS NOT NULL)
);
CREATE UNIQUE INDEX poste_code_unique ON referentiel.poste_version (etablissement_id, code) WHERE version = 1;
CREATE INDEX poste_etab ON referentiel.poste_version (etablissement_id);
SELECT referentiel.installer_version('poste_version', 'poste_id', 'POSTE',
                                     ARRAY['etablissement_id','code'], 'toujours');
-- Trigger complémentaire (I-REF-06) : source_active appartient au même établissement (fiscal.source.etab_id = code
-- de l'établissement) et, si elle change, sa genèse cite la précédente (fiscal.source.source_precedente).

CREATE TABLE referentiel.site_web_version (
  site_id         UUID NOT NULL REFERENCES referentiel.objet,
  etablissement_id UUID NOT NULL REFERENCES referentiel.objet,
  code            TEXT NOT NULL CHECK (code ~ '^[A-Z0-9]{2,16}$'),
  libelle         referentiel.libelle NOT NULL,
  nature          TEXT NOT NULL CHECK (nature IN ('BOUTIQUE','CLICK_COLLECT','BACKOFFICE')),
  sources         TEXT[] NOT NULL CHECK (cardinality(sources) >= 1),
  url             TEXT,
  entrepot_id     UUID,
  prestataire_paiement JSONB NOT NULL DEFAULT '{}'::jsonb,   -- {nom, compte, secret_ref} : jamais le secret
  cgv_ressource_id UUID REFERENCES referentiel.objet,
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (site_id, version),
  CHECK (effet_au IS NOT NULL),
  CHECK (NOT (prestataire_paiement ?| ARRAY['secret','cle','api_key','password']))
);
CREATE UNIQUE INDEX site_code_unique ON referentiel.site_web_version (code) WHERE version = 1;
SELECT referentiel.installer_version('site_web_version', 'site_id', 'SITE_WEB', ARRAY['etablissement_id','code'], 'toujours');

CREATE TABLE referentiel.justification_version (
  justification_id UUID NOT NULL REFERENCES referentiel.objet,
  nature          TEXT NOT NULL CHECK (nature IN ('CERTIFICAT','ATTESTATION')),
  organisme       referentiel.libelle,
  referentiel_norme referentiel.libelle NOT NULL,       -- « LNE v1.8 », « NF525 »
  numero          referentiel.texte_nfc NOT NULL,
  version_majeure TEXT NOT NULL CHECK (version_majeure ~ '^[0-9]+$'),
  date_emission   DATE NOT NULL,
  date_fin        DATE,
  document_sha512 referentiel.sha512 NOT NULL,
  mention_imprimee referentiel.texte_nfc NOT NULL CHECK (length(mention_imprimee) <= 120),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (justification_id, version),
  CHECK (nature = 'ATTESTATION' OR organisme IS NOT NULL),
  CHECK (effet_au IS NOT NULL)
);
SELECT referentiel.installer_version('justification_version', 'justification_id', 'JUSTIFICATION',
                                     ARRAY['nature','numero'], 'toujours');
```

### 5.6 D2 — Utilisateurs, rôles, attributions, secrets

```sql
CREATE TABLE referentiel.utilisateur_version (
  utilisateur_id  UUID NOT NULL REFERENCES referentiel.objet,
  nom_affiche     referentiel.texte_nfc NOT NULL CHECK (length(nom_affiche) BETWEEN 1 AND 24),
  matricule       TEXT CHECK (matricule ~ '^[A-Z0-9_-]{1,16}$'),
  nature          TEXT NOT NULL CHECK (nature IN ('PERSONNE','SERVICE','CONTROLEUR','TECHNICIEN')),
  etat            TEXT NOT NULL CHECK (etat IN ('ACTIF','SUSPENDU','DESACTIVE')),
  langue          TEXT NOT NULL DEFAULT 'fr-FR' REFERENCES referentiel.langue_constante,
  etablissement_principal_id UUID REFERENCES referentiel.objet,
  expire_le       DATE,
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (utilisateur_id, version),
  CHECK (nature NOT IN ('CONTROLEUR','TECHNICIEN') OR expire_le IS NOT NULL),
  CHECK (NOT (extensions ?| ARRAY['nom','prenom','courriel','telephone','pin','mot_de_passe']))  -- I-REF-09
);
CREATE UNIQUE INDEX utilisateur_matricule ON referentiel.utilisateur_version (matricule)
  WHERE version = 1 AND matricule IS NOT NULL;
SELECT referentiel.installer_version('utilisateur_version', 'utilisateur_id', 'UTILISATEUR', ARRAY['nature'], 'non');

CREATE TABLE metier.utilisateur_identite (            -- catégorie C, mutable RGPD (D-REF-01)
  utilisateur_id  UUID PRIMARY KEY REFERENCES referentiel.objet,
  nom             TEXT, prenom TEXT, courriel TEXT, telephone TEXT, societe TEXT,
  modifie_le      TIMESTAMPTZ NOT NULL DEFAULT now(),
  efface_le       TIMESTAMPTZ,
  CHECK (efface_le IS NULL OR (nom IS NULL AND prenom IS NULL AND courriel IS NULL AND telephone IS NULL))
);

CREATE TABLE referentiel.role_version (
  role_id         UUID NOT NULL REFERENCES referentiel.objet,
  code            referentiel.code NOT NULL,
  libelle         referentiel.libelle NOT NULL,
  droits          TEXT[] NOT NULL,
  catalogue_v     SMALLINT NOT NULL,
  fiscal          BOOLEAN NOT NULL,
  remise_ligne_max_bp  referentiel.bp,
  remise_ticket_max_bp referentiel.bp,
  remise_montant_max   BIGINT CHECK (remise_montant_max >= 0),
  correction_max_ttc   BIGINT CHECK (correction_max_ttc >= 0),
  mouvement_especes_max BIGINT CHECK (mouvement_especes_max >= 0),
  prix_modifie_ecart_max_bp referentiel.bp,
  systeme         BOOLEAN NOT NULL DEFAULT false,
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (role_id, version),
  CHECK (NOT fiscal OR effet_au IS NOT NULL)
);
CREATE UNIQUE INDEX role_code_unique ON referentiel.role_version (code) WHERE version = 1;
SELECT referentiel.installer_version('role_version', 'role_id', 'ROLE', ARRAY['code','systeme'], 'si_colonne_fiscal');
-- Trigger complémentaire (I-REF-11) : droits ⊂ droit_constante.code, triés sans doublon ;
--   fiscal = EXISTS (droit fiscal) ; SYS_CONTROLEUR : droits = {LECTURE_FISCALE, EXPORT_CONTROLE}, non modifiable.
CREATE FUNCTION referentiel.verifier_role() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF EXISTS (SELECT 1 FROM unnest(NEW.droits) d WHERE d NOT IN (SELECT code FROM referentiel.droit_constante)) THEN
    RAISE EXCEPTION 'I-REF-11 : droit inconnu dans le rôle %', NEW.code; END IF;
  IF NEW.droits <> ARRAY(SELECT DISTINCT unnest(NEW.droits) ORDER BY 1) THEN
    RAISE EXCEPTION 'I-REF-11 : droits non triés ou en double'; END IF;
  IF NEW.fiscal <> EXISTS (SELECT 1 FROM referentiel.droit_constante c
                            WHERE c.code = ANY (NEW.droits) AND c.fiscal) THEN
    RAISE EXCEPTION 'I-REF-11 : indicateur fiscal incohérent pour le rôle %', NEW.code; END IF;
  IF NEW.code = 'SYS_CONTROLEUR' AND NEW.version > 1 THEN
    RAISE EXCEPTION 'I-REF-11 : le rôle SYS_CONTROLEUR n''est pas modifiable'; END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER t_role BEFORE INSERT ON referentiel.role_version FOR EACH ROW EXECUTE FUNCTION referentiel.verifier_role();

CREATE TABLE referentiel.attribution_role_version (
  attribution_id  UUID NOT NULL REFERENCES referentiel.objet,
  utilisateur_id  UUID NOT NULL REFERENCES referentiel.objet,
  role_id         UUID NOT NULL REFERENCES referentiel.objet,
  portee          referentiel.portee NOT NULL CHECK (portee <> 'SITE'),
  portee_id       UUID REFERENCES referentiel.objet,
  du              DATE NOT NULL,
  au              DATE CHECK (au IS NULL OR au >= du),
  fiscal          BOOLEAN NOT NULL,                     -- copie de role.fiscal à la création de la version
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (attribution_id, version),
  CHECK ((portee = 'ASSUJETTI') = (portee_id IS NULL)),
  CHECK (auteur <> utilisateur_id),                     -- I-REF-10 : pas d'auto-attribution
  CHECK (NOT fiscal OR effet_au IS NOT NULL)
);
CREATE INDEX attribution_utilisateur ON referentiel.attribution_role_version (utilisateur_id);
SELECT referentiel.installer_version('attribution_role_version', 'attribution_id', 'ATTRIBUTION',
                                     ARRAY['utilisateur_id','role_id','portee','portee_id'], 'si_colonne_fiscal');

CREATE TABLE technique.credential (                     -- catégorie C (IN § 2.4) ; jamais répliquée en clair
  credential_id   UUID PRIMARY KEY,
  utilisateur_id  UUID NOT NULL REFERENCES referentiel.objet,
  nature          TEXT NOT NULL CHECK (nature IN ('PIN','BADGE','MOT_DE_PASSE','CLE_ACCES')),
  verificateur    BYTEA NOT NULL,                       -- PHC Argon2id (D-INA-08) ; CLE_ACCES : clé publique WebAuthn
  index_badge     BYTEA CHECK (index_badge IS NULL OR octet_length(index_badge) = 64),  -- HMAC-SHA-512 (D-REF-07)
  echecs          SMALLINT NOT NULL DEFAULT 0 CHECK (echecs >= 0),
  verrouille_jusqua TIMESTAMPTZ,
  portee_postes   UUID[] NOT NULL DEFAULT '{}',
  cree_le         TIMESTAMPTZ NOT NULL DEFAULT now(),
  expire_le       TIMESTAMPTZ,
  revoque_le      TIMESTAMPTZ,
  CHECK ((nature = 'BADGE') = (index_badge IS NOT NULL))
);
CREATE UNIQUE INDEX credential_badge ON technique.credential (index_badge) WHERE index_badge IS NOT NULL AND revoque_le IS NULL;
CREATE UNIQUE INDEX credential_actif ON technique.credential (utilisateur_id, nature)
  WHERE revoque_le IS NULL AND nature <> 'CLE_ACCES';
-- Privilèges : caisse_app seul (SELECT, INSERT, UPDATE des colonnes echecs, verrouille_jusqua, revoque_le) ;
-- aucun droit pour caisse_lecture, caisse_metier. Chaque INSERT ou révocation : JET SECRET_UTILISATEUR_MODIFIE.
```

### 5.7 D3 — Paiement, espèces, instruments

```sql
CREATE TABLE referentiel.moyen_paiement_version (
  moyen_id        UUID NOT NULL REFERENCES referentiel.objet,
  code            TEXT NOT NULL CHECK (code ~ '^(ESPECES|CB|CHEQUE|TITRE_RESTAURANT|TITRE_RESTAURANT_DEMAT|AVOIR_EMIS|AVOIR_UTILISE|BON_UNIQUE|CARTE_CADEAU|COMPTE_CLIENT|PAIEMENT_EN_LIGNE|VIREMENT|MONNAIE_LOCALE|CASHLESS|X_[A-Z0-9_]{1,28})$'),
  libelle         referentiel.libelle NOT NULL,
  libelle_court   referentiel.texte_nfc NOT NULL CHECK (length(libelle_court) BETWEEN 1 AND 12),
  famille         TEXT NOT NULL CHECK (famille IN ('ESPECES','ELECTRONIQUE','CHEQUE','TITRE','BON','COMPTE','EN_LIGNE','AUTRE')),
  devise          CHAR(3) NOT NULL DEFAULT 'EUR' REFERENCES referentiel.devise_constante,
  rendu_autorise  BOOLEAN NOT NULL,
  ouvre_tiroir    BOOLEAN NOT NULL,
  compte_en_session BOOLEAN NOT NULL,
  tpe_integre     BOOLEAN NOT NULL DEFAULT false,
  ref_externe     TEXT NOT NULL CHECK (ref_externe IN ('AUCUNE','FACULTATIVE','OBLIGATOIRE')),
  ref_format      TEXT CHECK (length(ref_format) <= 64),
  montant_min     BIGINT CHECK (montant_min > 0),
  montant_max     BIGINT CHECK (montant_max > 0),
  plafond_journalier BIGINT CHECK (plafond_journalier > 0),
  surplus         TEXT NOT NULL DEFAULT 'REFUSE' CHECK (surplus IN ('REFUSE')),  -- D-MET-10 : seule valeur au MVP
  remboursement_autorise BOOLEAN NOT NULL,
  exige_client    BOOLEAN NOT NULL DEFAULT false,
  hors_ligne      TEXT NOT NULL CHECK (hors_ligne IN ('AUTORISE','REFUSE','PLAFONNE')),
  emetteur_titre_id UUID REFERENCES referentiel.objet,
  type_carte_id   UUID REFERENCES referentiel.objet,
  valeurs_rapides BIGINT[] NOT NULL DEFAULT '{}',
  ordre           SMALLINT NOT NULL DEFAULT 0,
  couleur         TEXT CHECK (couleur ~ '^#[0-9A-F]{6}$'),
  compte_comptable_id UUID REFERENCES referentiel.objet,
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (moyen_id, version),
  CHECK (NOT rendu_autorise OR famille = 'ESPECES'),                       -- I-REF-12 : rendu toujours en espèces
  CHECK (code <> 'ESPECES' OR (famille = 'ESPECES' AND ouvre_tiroir)),
  CHECK (code NOT IN ('CB','TITRE_RESTAURANT_DEMAT') OR NOT rendu_autorise),
  CHECK (montant_min IS NULL OR montant_max IS NULL OR montant_min <= montant_max),
  CHECK (NOT exige_client OR famille = 'COMPTE'),
  CHECK (actif OR effet_au IS NOT NULL)                                     -- retrait : jour métier suivant
);
CREATE UNIQUE INDEX moyen_code_unique ON referentiel.moyen_paiement_version (code) WHERE version = 1;
SELECT referentiel.installer_version('moyen_paiement_version', 'moyen_id', 'MOYEN_PAIEMENT', ARRAY['code','famille'], 'non');

CREATE TABLE referentiel.emetteur_titre_version (
  emetteur_id     UUID NOT NULL REFERENCES referentiel.objet,
  code            referentiel.code NOT NULL,
  libelle         referentiel.libelle NOT NULL,
  nature_titre    TEXT NOT NULL CHECK (nature_titre IN ('RESTAURANT','CULTURE','VACANCES','CADEAU_EMPLOYEUR','AUTRE')),
  format          TEXT NOT NULL CHECK (format IN ('PAPIER','CARTE')),
  siren           TEXT CHECK (siren ~ '^[0-9]{9}$'),
  centre_remise   JSONB NOT NULL DEFAULT '{}'::jsonb,
  eligibilite     JSONB NOT NULL DEFAULT '{}'::jsonb,          -- règles par classe fiscale (codes CAT)
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (emetteur_id, version)
);
SELECT referentiel.installer_version('emetteur_titre_version', 'emetteur_id', 'EMETTEUR_TITRE', ARRAY['code'], 'non');

CREATE TABLE referentiel.type_carte_version (
  type_carte_id   UUID NOT NULL REFERENCES referentiel.objet,
  code            referentiel.code NOT NULL,
  libelle         referentiel.libelle NOT NULL,
  nature          TEXT NOT NULL CHECK (nature IN ('BON_UNIQUE','BON_POLYVALENT','AVOIR')),
  vendable        BOOLEAN NOT NULL,
  validite_mois   SMALLINT CHECK (validite_mois > 0),
  montant_min     BIGINT CHECK (montant_min > 0),
  montant_max     BIGINT CHECK (montant_max > 0),
  rechargeable    BOOLEAN NOT NULL DEFAULT false,
  nominative      BOOLEAN NOT NULL DEFAULT false,
  code_secret     BOOLEAN NOT NULL DEFAULT true,
  produit_id      UUID REFERENCES referentiel.objet,           -- → CAT : article de vente
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (type_carte_id, version),
  CHECK (NOT (nature = 'BON_POLYVALENT' AND vendable)),        -- D-CLO-04 : hors CA non disponible
  CHECK (NOT (nature = 'AVOIR' AND vendable))
);
SELECT referentiel.installer_version('type_carte_version', 'type_carte_id', 'TYPE_CARTE', ARRAY['code','nature'], 'non');

CREATE TABLE referentiel.fond_caisse_version (
  fond_id         UUID NOT NULL REFERENCES referentiel.objet,
  portee          referentiel.portee NOT NULL CHECK (portee IN ('ETABLISSEMENT','POSTE')),
  portee_id       UUID NOT NULL REFERENCES referentiel.objet,
  montant_total   BIGINT NOT NULL CHECK (montant_total >= 0),
  detail          JSONB NOT NULL DEFAULT '{}'::jsonb,           -- {"5000": 2, "1000": 5, …} centimes → nombre
  tolerance_ecart BIGINT NOT NULL DEFAULT 0 CHECK (tolerance_ecart >= 0),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (fond_id, version)
);
CREATE UNIQUE INDEX fond_portee_unique ON referentiel.fond_caisse_version (portee, portee_id) WHERE version = 1;
SELECT referentiel.installer_version('fond_caisse_version', 'fond_id', 'FOND_CAISSE', ARRAY['portee','portee_id'], 'non');
-- Contrôle Rust : Σ(coupure × nombre) = montant_total, coupures ∈ denomination_constante.

-- ---- Instruments (catégorie C, metier) ----
CREATE TABLE metier.carte_cadeau (
  carte_id        UUID PRIMARY KEY,
  type_carte_id   UUID NOT NULL REFERENCES referentiel.objet,
  numero          TEXT NOT NULL UNIQUE CHECK (numero ~ '^[0-9]{16}$'),
  code_secret_verif BYTEA,
  etat            TEXT NOT NULL CHECK (etat IN ('EMISE','ACTIVE','EPUISEE','BLOQUEE','EXPIREE')),
  client_id       UUID,
  date_validite   DATE,
  solde           BIGINT NOT NULL DEFAULT 0 CHECK (solde >= 0),     -- cache
  cree_le         TIMESTAMPTZ NOT NULL DEFAULT now(),
  rev             INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE metier.mouvement_carte (
  mouvement_id    UUID PRIMARY KEY,
  carte_id        UUID NOT NULL REFERENCES metier.carte_cadeau,
  rang            BIGINT NOT NULL CHECK (rang >= 1),
  nature          TEXT NOT NULL CHECK (nature IN ('ACTIVATION','DEBIT','RECREDIT','BLOCAGE','EXPIRATION','AJUSTEMENT')),
  montant         BIGINT NOT NULL,
  solde_apres     BIGINT NOT NULL CHECK (solde_apres >= 0),
  enr_source_id   TEXT, enr_seq BIGINT, enr_hash BYTEA CHECK (enr_hash IS NULL OR octet_length(enr_hash) = 64),
  motif_code      TEXT,
  horodatage      TIMESTAMPTZ NOT NULL DEFAULT now(),
  auteur          UUID NOT NULL,
  UNIQUE (carte_id, rang),
  UNIQUE (carte_id, enr_source_id, enr_seq, nature),                 -- idempotence de la dérivation depuis le canon
  CHECK (nature IN ('BLOCAGE','AJUSTEMENT','EXPIRATION') OR enr_source_id IS NOT NULL),   -- I-REF-23
  CHECK (nature <> 'AJUSTEMENT' OR motif_code IS NOT NULL)
);
CREATE TRIGGER t_mvt BEFORE INSERT ON metier.mouvement_carte
  FOR EACH ROW EXECUTE FUNCTION metier.verifier_mouvement('carte_id', 'montant', 'positif');
CREATE TRIGGER t_ajout_seul BEFORE UPDATE OR DELETE ON metier.mouvement_carte
  FOR EACH ROW EXECUTE FUNCTION metier.ajout_seul();
-- metier.bon / metier.mouvement_bon : même structure (bon_id = UUID, numero = numéro du ticket de retour émetteur,
--   enr_* de l'émission obligatoire) ; metier.compte_client / metier.mouvement_compte : même structure,
--   type ('PREPAYE','CREANCE'), plafond_credit, solde signé (pas de contrainte 'positif' pour une créance).
```

### 5.8 D4 — Clients, fidélité, conservation

```sql
CREATE TABLE referentiel.groupe_client_version (
  groupe_client_id UUID NOT NULL REFERENCES referentiel.objet,  -- nom harmonisé avec metier.client.groupe_client_id (CAT § 11.2)
  code            referentiel.code NOT NULL,
  libelle         referentiel.libelle NOT NULL,
  type_client     TEXT NOT NULL CHECK (type_client IN ('PARTICULIER','PROFESSIONNEL','MIXTE')),
  liste_prix_id   UUID REFERENCES referentiel.objet,          -- → CAT
  regle_tva_id    UUID REFERENCES referentiel.objet,          -- → CAT regle_tva_version (portee = 'SPECIALE', contrôle Rust)
  remise_defaut_bp referentiel.bp,
  facture_obligatoire BOOLEAN NOT NULL DEFAULT false,
  conditions_paiement JSONB NOT NULL DEFAULT '{}'::jsonb,
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (groupe_client_id, version)
);
CREATE UNIQUE INDEX groupe_code_unique ON referentiel.groupe_client_version (code) WHERE version = 1;
SELECT referentiel.installer_version('groupe_client_version', 'groupe_client_id', 'GROUPE_CLIENT', ARRAY['code'], 'non');

CREATE TABLE referentiel.programme_fidelite_version (
  programme_id    UUID NOT NULL REFERENCES referentiel.objet,
  code            referentiel.code NOT NULL,
  libelle         referentiel.libelle NOT NULL,
  points_par_tranche INTEGER NOT NULL CHECK (points_par_tranche > 0),
  tranche_centimes BIGINT NOT NULL CHECK (tranche_centimes > 0),
  moyens_exclus   TEXT[] NOT NULL DEFAULT ARRAY['CARTE_CADEAU','AVOIR_UTILISE','BON_UNIQUE','COMPTE_CLIENT'],
  paliers         JSONB NOT NULL DEFAULT '[]'::jsonb,
  conversion_points INTEGER NOT NULL CHECK (conversion_points > 0),
  conversion_remise_centimes BIGINT NOT NULL CHECK (conversion_remise_centimes > 0),
  validite_points_mois SMALLINT CHECK (validite_points_mois > 0),   -- NULL : pas d'expiration (D-MET-13)
  etablissements  UUID[] NOT NULL DEFAULT '{}',                       -- vide : tous
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (programme_id, version)
);
SELECT referentiel.installer_version('programme_fidelite_version', 'programme_id', 'PROGRAMME_FIDELITE', ARRAY['code'], 'non');

CREATE TABLE referentiel.politique_retention_version (
  politique_id    UUID NOT NULL REFERENCES referentiel.objet,
  categorie_donnee TEXT NOT NULL CHECK (categorie_donnee IN ('CLIENT_PROSPECT','CLIENT_ACTIF','CLIENT_FIDELITE',
                     'CLIENT_PROFESSIONNEL','CONSENTEMENT','UTILISATEUR_IDENTITE','JOURNAL_CONNEXION',
                     'ADRESSE_ENVOI_JUSTIFICATIF','COMMANDE_WEB')),
  finalite        referentiel.libelle NOT NULL,
  base_legale     TEXT NOT NULL CHECK (base_legale IN ('CONTRAT','OBLIGATION_LEGALE','INTERET_LEGITIME','CONSENTEMENT')),
  point_depart    TEXT NOT NULL CHECK (point_depart IN ('DERNIERE_ACTIVITE','FIN_CONTRAT','RETRAIT_CONSENTEMENT',
                                                        'DEPART_SALARIE','CREATION')),
  duree_mois      SMALLINT NOT NULL CHECK (duree_mois BETWEEN 1 AND 240),
  action          TEXT NOT NULL CHECK (action IN ('EFFACER','PSEUDONYMISER','ARCHIVER_INTERMEDIAIRE')),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (politique_id, version)
);
CREATE UNIQUE INDEX retention_categorie ON referentiel.politique_retention_version (categorie_donnee) WHERE version = 1;
SELECT referentiel.installer_version('politique_retention_version', 'politique_id', 'POLITIQUE_RETENTION',
                                     ARRAY['categorie_donnee'], 'non');

-- ---- Clients (catégorie C, mutable RGPD) ----
CREATE TABLE metier.client (
  client_id       UUID PRIMARY KEY,                            -- pseudonyme recopié (client_ref)
  code            TEXT UNIQUE,
  type            TEXT NOT NULL CHECK (type IN ('PARTICULIER','PROFESSIONNEL')),
  groupe_client_id UUID REFERENCES referentiel.objet,
  civilite        TEXT CHECK (civilite IN ('M','MME','AUTRE')),
  nom             TEXT, prenom TEXT, raison_sociale TEXT,
  siren           TEXT CHECK (siren ~ '^[0-9]{9}$'),
  siret           TEXT CHECK (siret ~ '^[0-9]{14}$'),
  tva_intracom    TEXT CHECK (tva_intracom ~ '^[A-Z]{2}[0-9A-Z]{2,13}$'),
  courriel        TEXT, telephone TEXT,
  langue          TEXT REFERENCES referentiel.langue_constante,
  etat            TEXT NOT NULL CHECK (etat IN ('ACTIF','INACTIF','EFFACE')),
  derniere_activite DATE NOT NULL DEFAULT current_date,
  source_creation TEXT NOT NULL CHECK (source_creation IN ('POSTE','WEB','BACKOFFICE','IMPORT')),
  cree_le         TIMESTAMPTZ NOT NULL DEFAULT now(),
  modifie_le      TIMESTAMPTZ NOT NULL DEFAULT now(),
  efface_le       TIMESTAMPTZ,
  rev             INTEGER NOT NULL DEFAULT 0,
  CHECK (type = 'PARTICULIER' OR raison_sociale IS NOT NULL OR etat = 'EFFACE'),
  CHECK (etat <> 'EFFACE' OR (nom IS NULL AND prenom IS NULL AND courriel IS NULL AND telephone IS NULL
                              AND code IS NULL AND efface_le IS NOT NULL))
);
CREATE INDEX client_recherche ON metier.client (lower(nom), lower(prenom)) WHERE etat <> 'EFFACE';
CREATE INDEX client_activite  ON metier.client (derniere_activite) WHERE etat <> 'EFFACE';   -- purge RGPD

CREATE TABLE metier.client_adresse (
  adresse_id      UUID PRIMARY KEY,
  client_id       UUID NOT NULL REFERENCES metier.client ON DELETE CASCADE,
  nature          TEXT NOT NULL CHECK (nature IN ('FACTURATION','LIVRAISON')),
  adresse         JSONB NOT NULL CHECK (referentiel.adresse_valide(adresse)),
  par_defaut      BOOLEAN NOT NULL DEFAULT false
);
CREATE TABLE metier.client_consentement (                      -- journal en ajout seul
  client_id       UUID NOT NULL REFERENCES metier.client,
  rang            INTEGER NOT NULL CHECK (rang >= 1),
  finalite        TEXT NOT NULL CHECK (finalite IN ('FIDELITE','PROSPECTION_COURRIEL','PROSPECTION_SMS',
                                                    'ENVOI_JUSTIFICATIF_COURRIEL','PROFILAGE')),
  etat            TEXT NOT NULL CHECK (etat IN ('ACCORDE','RETIRE')),
  horodatage      TIMESTAMPTZ NOT NULL DEFAULT now(),
  canal           TEXT NOT NULL CHECK (canal IN ('POSTE','WEB','PAPIER','BACKOFFICE')),
  preuve_sha512   BYTEA NOT NULL CHECK (octet_length(preuve_sha512) = 64),   -- texte présenté + version
  auteur          UUID,
  PRIMARY KEY (client_id, rang)
);
CREATE TRIGGER t_ajout_seul BEFORE UPDATE OR DELETE ON metier.client_consentement
  FOR EACH ROW EXECUTE FUNCTION metier.ajout_seul();
-- Exception RGPD : à l'effacement du client, ses consentements sont conservés (preuve) jusqu'au terme de
-- la durée CONSENTEMENT, puis supprimés par la tâche de purge RGPD exécutée sous un rôle dédié (caisse_rgpd),
-- seul autorisé à désactiver ce trigger pour cette table ; chaque exécution : JET DONNEES_PERSONNELLES_EFFACEES.

CREATE TABLE metier.compte_fidelite (
  compte_id       UUID PRIMARY KEY,
  client_id       UUID NOT NULL UNIQUE REFERENCES metier.client,
  programme_id    UUID NOT NULL REFERENCES referentiel.objet,
  solde_points    BIGINT NOT NULL DEFAULT 0 CHECK (solde_points >= 0)    -- cache
);
CREATE TABLE metier.mouvement_fidelite (
  mouvement_id    UUID PRIMARY KEY,
  compte_id       UUID NOT NULL REFERENCES metier.compte_fidelite,
  rang            BIGINT NOT NULL,
  nature          TEXT NOT NULL CHECK (nature IN ('ACQUISITION','UTILISATION','ANNULATION','EXPIRATION','AJUSTEMENT')),
  points          BIGINT NOT NULL,
  solde_apres     BIGINT NOT NULL CHECK (solde_apres >= 0),
  enr_source_id   TEXT, enr_seq BIGINT, enr_hash BYTEA,
  motif_code      TEXT,
  horodatage      TIMESTAMPTZ NOT NULL DEFAULT now(),
  auteur          UUID NOT NULL,
  UNIQUE (compte_id, rang),
  CHECK (nature IN ('EXPIRATION','AJUSTEMENT') OR enr_source_id IS NOT NULL)
);
CREATE TRIGGER t_mvt BEFORE INSERT ON metier.mouvement_fidelite
  FOR EACH ROW EXECUTE FUNCTION metier.verifier_mouvement('compte_id', 'points', 'positif');
CREATE TRIGGER t_ajout_seul BEFORE UPDATE OR DELETE ON metier.mouvement_fidelite
  FOR EACH ROW EXECUTE FUNCTION metier.ajout_seul();
```

### 5.9 D5 — Fournisseurs, entrepôts (référence)

```sql
CREATE TABLE metier.fournisseur (
  fournisseur_id  UUID PRIMARY KEY,
  code            TEXT NOT NULL UNIQUE,
  raison_sociale  TEXT NOT NULL,
  siren           TEXT CHECK (siren ~ '^[0-9]{9}$'),
  tva_intracom    TEXT,
  adresse         JSONB CHECK (adresse IS NULL OR referentiel.adresse_valide(adresse)),
  contacts        JSONB NOT NULL DEFAULT '[]'::jsonb,
  conditions      JSONB NOT NULL DEFAULT '{}'::jsonb,
  etat            TEXT NOT NULL CHECK (etat IN ('ACTIF','INACTIF')),
  rev             INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE metier.entrepot (
  entrepot_id     UUID PRIMARY KEY,
  etablissement_id UUID NOT NULL REFERENCES referentiel.objet,
  code            TEXT NOT NULL,
  libelle         TEXT NOT NULL,
  vendable        BOOLEAN NOT NULL DEFAULT true,
  par_defaut      BOOLEAN NOT NULL DEFAULT false,
  actif           BOOLEAN NOT NULL DEFAULT true,
  UNIQUE (etablissement_id, code)
);
CREATE UNIQUE INDEX entrepot_defaut ON metier.entrepot (etablissement_id) WHERE par_defaut;
CREATE TABLE metier.emplacement (
  emplacement_id  UUID PRIMARY KEY,
  entrepot_id     UUID NOT NULL REFERENCES metier.entrepot,
  code            TEXT NOT NULL,
  libelle         TEXT NOT NULL,
  actif           BOOLEAN NOT NULL DEFAULT true,
  UNIQUE (entrepot_id, code)
);
-- Un entrepôt ou emplacement n'est jamais supprimé s'il est cité par un mouvement de stock (actif = false).
```

### 5.10 D6 — Restauration et motifs

```sql
CREATE TABLE referentiel.salle_version (
  salle_id        UUID NOT NULL REFERENCES referentiel.objet,
  etablissement_id UUID NOT NULL REFERENCES referentiel.objet,
  code            referentiel.code NOT NULL,
  libelle         referentiel.libelle NOT NULL,
  ordre           SMALLINT NOT NULL DEFAULT 0,
  liste_prix_id   UUID REFERENCES referentiel.objet,        -- zone tarifaire (CAT)
  regime_conso_defaut TEXT NOT NULL DEFAULT 'SUR_PLACE' CHECK (regime_conso_defaut IN ('SUR_PLACE','A_EMPORTER','LIVRAISON')),
  fond_plan_ressource_id UUID REFERENCES referentiel.objet,
  dimensions      JSONB NOT NULL DEFAULT '{"largeur": 1000, "hauteur": 1000}'::jsonb,
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (salle_id, version)
);
CREATE UNIQUE INDEX salle_code ON referentiel.salle_version (etablissement_id, code) WHERE version = 1;
SELECT referentiel.installer_version('salle_version', 'salle_id', 'SALLE', ARRAY['etablissement_id','code'], 'non');

CREATE TABLE referentiel.table_version (
  table_id        UUID NOT NULL REFERENCES referentiel.objet,
  salle_id        UUID NOT NULL REFERENCES referentiel.objet,
  numero          TEXT NOT NULL CHECK (numero ~ '^[A-Z0-9-]{1,8}$'),
  libelle         referentiel.libelle,
  places          SMALLINT NOT NULL CHECK (places BETWEEN 1 AND 99),
  forme           TEXT NOT NULL CHECK (forme IN ('CARREE','RONDE','RECTANGLE','COMPTOIR')),
  position        JSONB NOT NULL,                            -- {x, y, largeur, hauteur, rotation}
  groupe          TEXT,
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (table_id, version)
);
CREATE UNIQUE INDEX table_numero ON referentiel.table_version (salle_id, numero) WHERE version = 1;
SELECT referentiel.installer_version('table_version', 'table_id', 'TABLE', ARRAY['salle_id','numero'], 'non');

CREATE TABLE referentiel.poste_preparation_version (
  poste_preparation_id UUID NOT NULL REFERENCES referentiel.objet,
  etablissement_id UUID NOT NULL REFERENCES referentiel.objet,
  code            referentiel.code NOT NULL,
  libelle         referentiel.libelle NOT NULL,
  nature          TEXT NOT NULL CHECK (nature IN ('IMPRIMANTE','ECRAN','LES_DEUX')),
  peripheriques   UUID[] NOT NULL DEFAULT '{}',
  secours_id      UUID REFERENCES referentiel.objet,
  gabarit_id      UUID REFERENCES referentiel.objet,         -- gabarit BON_PREPARATION
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (poste_preparation_id, version),
  CHECK (secours_id IS DISTINCT FROM poste_preparation_id)
);
CREATE UNIQUE INDEX poste_prep_code ON referentiel.poste_preparation_version (etablissement_id, code) WHERE version = 1;
SELECT referentiel.installer_version('poste_preparation_version', 'poste_preparation_id', 'POSTE_PREPARATION',
                                     ARRAY['etablissement_id','code'], 'non');

CREATE TABLE referentiel.routage_preparation_version (
  routage_id      UUID NOT NULL REFERENCES referentiel.objet,
  etablissement_id UUID NOT NULL REFERENCES referentiel.objet,
  cible           TEXT NOT NULL CHECK (cible IN ('CATEGORIE','PRODUIT','DEFAUT')),
  categorie_id    UUID REFERENCES referentiel.objet,         -- → CAT
  produit_id      UUID REFERENCES referentiel.objet,         -- → CAT
  poste_preparation_id UUID NOT NULL REFERENCES referentiel.objet,
  priorite        SMALLINT NOT NULL DEFAULT 0,
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (routage_id, version),
  CHECK ((cible = 'CATEGORIE') = (categorie_id IS NOT NULL)),
  CHECK ((cible = 'PRODUIT') = (produit_id IS NOT NULL))
);
SELECT referentiel.installer_version('routage_preparation_version', 'routage_id', 'ROUTAGE_PREPARATION',
                                     ARRAY['etablissement_id','cible','categorie_id','produit_id'], 'non');

CREATE TABLE referentiel.course_version (
  course_id       UUID NOT NULL REFERENCES referentiel.objet,
  etablissement_id UUID NOT NULL REFERENCES referentiel.objet,
  code            referentiel.code NOT NULL,
  libelle         referentiel.libelle NOT NULL,
  ordre           SMALLINT NOT NULL,
  envoi_auto      BOOLEAN NOT NULL DEFAULT false,
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (course_id, version)
);
SELECT referentiel.installer_version('course_version', 'course_id', 'COURSE', ARRAY['etablissement_id','code'], 'non');

CREATE TABLE referentiel.motif_version (
  motif_id        UUID NOT NULL REFERENCES referentiel.objet,
  famille         TEXT NOT NULL CHECK (famille IN ('CORRECTION','DUPLICATA','MOUVEMENT_ESPECES','PRIX_MODIFIE',
                    'REMISE','OFFERT','LIGNE_SUPPRIMEE','VENTE_ABANDONNEE','ECART_CAISSE','TIROIR_SANS_VENTE',
                    'AJUSTEMENT_STOCK','AJUSTEMENT_SOLDE')),
  code            referentiel.code NOT NULL,
  libelle         referentiel.libelle NOT NULL,
  exige_commentaire BOOLEAN NOT NULL DEFAULT false,
  exige_responsable BOOLEAN NOT NULL DEFAULT false,
  reserve         BOOLEAN NOT NULL DEFAULT false,            -- code livré par le logiciel
  ordre           SMALLINT NOT NULL DEFAULT 0,
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (motif_id, version),
  CHECK (reserve OR code LIKE 'X\_%'),
  CHECK (code <> 'AUTRE' OR exige_commentaire),
  CHECK (effet_au IS NOT NULL)                                -- recopié dans les canons : fiscal
);
CREATE UNIQUE INDEX motif_code ON referentiel.motif_version (famille, code) WHERE version = 1;
SELECT referentiel.installer_version('motif_version', 'motif_id', 'MOTIF', ARRAY['famille','code','reserve'], 'toujours');
-- I-REF-13 : un motif réservé ne passe jamais à actif = false (il est seulement masqué par extensions.masque).
```

### 5.11 D7 — Périphériques, TPE, affectations

```sql
CREATE TABLE referentiel.peripherique_version (
  peripherique_id UUID NOT NULL REFERENCES referentiel.objet,
  etablissement_id UUID NOT NULL REFERENCES referentiel.objet,
  code            referentiel.code NOT NULL,
  libelle         referentiel.libelle NOT NULL,
  nature          TEXT NOT NULL CHECK (nature IN ('IMPRIMANTE_TICKET','IMPRIMANTE_PREPARATION','IMPRIMANTE_A4',
                    'TIROIR','AFFICHEUR_CLIENT','ECRAN_CLIENT','BALANCE','LECTEUR_CODE','LECTEUR_BADGE','ECRAN_CUISINE')),
  modele          TEXT,
  numero_serie    TEXT,
  connexion       JSONB NOT NULL CHECK (connexion ? 'type'
                    AND connexion->>'type' IN ('USB','SERIE','TCP','VIA','SYSTEME')),
  protocole       TEXT NOT NULL CHECK (protocole IN ('ESC_POS','IMPULSION_TIROIR','BALANCE_DOC','HID','SERIE_TEXTE','PDF','HTTP')),
  parametres      JSONB NOT NULL DEFAULT '{}'::jsonb,         -- schéma Rust par nature (§ 4.7)
  etat            TEXT NOT NULL CHECK (etat IN ('EN_SERVICE','HORS_SERVICE','RETIRE')),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (peripherique_id, version),
  CHECK (nature <> 'BALANCE' OR parametres ? 'numero_approbation')        -- métrologie légale (MV-03)
);
CREATE UNIQUE INDEX peripherique_code ON referentiel.peripherique_version (etablissement_id, code) WHERE version = 1;
SELECT referentiel.installer_version('peripherique_version', 'peripherique_id', 'PERIPHERIQUE',
                                     ARRAY['etablissement_id','code','nature'], 'non');

CREATE TABLE referentiel.terminal_paiement_version (
  terminal_id     UUID NOT NULL REFERENCES referentiel.objet,
  etablissement_id UUID NOT NULL REFERENCES referentiel.objet,
  code            referentiel.code NOT NULL,
  libelle         referentiel.libelle NOT NULL,
  mode            TEXT NOT NULL CHECK (mode IN ('AUTONOME','INTEGRE')),
  protocole       TEXT NOT NULL CHECK (protocole IN ('AUCUN','CAISSE_AP','NEXO')),
  protocole_version TEXT,
  connexion       JSONB,
  numero_caisse   TEXT CHECK (numero_caisse ~ '^[0-9A-Z]{1,8}$'),
  delai_reponse_s SMALLINT NOT NULL DEFAULT 120 CHECK (delai_reponse_s BETWEEN 10 AND 600),
  moyens          TEXT[] NOT NULL,                             -- codes de moyens couverts
  impression_ticket_cb TEXT NOT NULL DEFAULT 'TPE' CHECK (impression_ticket_cb IN ('TPE','CAISSE','AUCUNE')),
  numero_serie    TEXT,
  contrat_commercant TEXT,                                     -- non secret ; aucune clé, aucune donnée de carte
  mode_test       BOOLEAN NOT NULL DEFAULT false,
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (terminal_id, version),
  CHECK ((mode = 'AUTONOME') = (protocole = 'AUCUN')),
  CHECK (mode = 'AUTONOME' OR (connexion IS NOT NULL AND numero_caisse IS NOT NULL))
);
CREATE UNIQUE INDEX terminal_code ON referentiel.terminal_paiement_version (etablissement_id, code) WHERE version = 1;
SELECT referentiel.installer_version('terminal_paiement_version', 'terminal_id', 'TERMINAL_PAIEMENT',
                                     ARRAY['etablissement_id','code'], 'non');

CREATE TABLE referentiel.affectation_materiel_version (
  affectation_id  UUID NOT NULL REFERENCES referentiel.objet,
  poste_id        UUID NOT NULL REFERENCES referentiel.objet,
  cible           TEXT NOT NULL CHECK (cible IN ('PERIPHERIQUE','TPE')),
  cible_id        UUID NOT NULL REFERENCES referentiel.objet,
  role            TEXT NOT NULL CHECK (role IN ('PRINCIPAL','SECOURS','PARTAGE')),
  usage           TEXT NOT NULL CHECK (usage IN ('TICKET','FACTURE','PREPARATION','TIROIR','AFFICHAGE','PESEE',
                                                 'LECTURE','BADGE','PAIEMENT')),
  ordre           SMALLINT NOT NULL DEFAULT 0,
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (affectation_id, version)
);
CREATE INDEX affectation_poste ON referentiel.affectation_materiel_version (poste_id);
SELECT referentiel.installer_version('affectation_materiel_version', 'affectation_id', 'AFFECTATION_MATERIEL',
                                     ARRAY['poste_id','cible','cible_id','usage'], 'non');
-- I-REF-14 (vérifié sur la vue courante, trigger différé) : au plus une affectation active PRINCIPAL par (poste, usage)
--   pour TICKET et TIROIR ; un périphérique et son poste appartiennent au même établissement.
```

### 5.12 D8 — Impression

```sql
CREATE TABLE referentiel.gabarit_version (
  gabarit_id      UUID NOT NULL REFERENCES referentiel.objet,
  code            referentiel.code NOT NULL,
  document        TEXT NOT NULL CHECK (document IN ('TICKET','NOTE','PROVISOIRE','FACTURE','FACTURE_AVOIR','Z','X',
                    'BON_AVOIR','CARTE_CADEAU','BON_PREPARATION','DUPLICATA','RAPPORT_SESSION')),
  support         TEXT NOT NULL CHECK (support IN ('ESCPOS_58','ESCPOS_80','PDF_A4','HTML_COURRIEL','ECRAN')),
  langue          TEXT NOT NULL DEFAULT 'fr-FR' REFERENCES referentiel.langue_constante,
  blocs           JSONB NOT NULL CHECK (jsonb_typeof(blocs) = 'array'),
  mentions        UUID[] NOT NULL DEFAULT '{}',
  ressources      UUID[] NOT NULL DEFAULT '{}',
  moteur_rendu_v  SMALLINT NOT NULL CHECK (moteur_rendu_v >= 1),
  fiscal          BOOLEAN NOT NULL,                          -- document fiscal (TICKET, NOTE, PROVISOIRE, FACTURE, Z…)
  par_defaut      BOOLEAN NOT NULL DEFAULT false,
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (gabarit_id, version),
  CHECK (NOT fiscal OR langue = 'fr-FR'),                    -- I-REF-18
  CHECK (fiscal = (document NOT IN ('BON_PREPARATION','RAPPORT_SESSION','X','CARTE_CADEAU'))),
  CHECK (NOT fiscal OR effet_au IS NOT NULL)
);
CREATE UNIQUE INDEX gabarit_code ON referentiel.gabarit_version (code) WHERE version = 1;
SELECT referentiel.installer_version('gabarit_version', 'gabarit_id', 'GABARIT', ARRAY['code','document','support'], 'si_colonne_fiscal');
-- I-REF-17 : la validation Rust refuse un gabarit fiscal dont les blocs obligatoires du document sont absents
-- (la liste des blocs obligatoires par document est compilée dans tilo-fiscal, pas dans la base).

CREATE TABLE referentiel.mention_version (
  mention_id      UUID NOT NULL REFERENCES referentiel.objet,
  code            referentiel.code NOT NULL,
  nature          TEXT NOT NULL CHECK (nature IN ('COMMERCIALE','INFORMATION','LEGALE_COMPLEMENTAIRE')),
  documents       TEXT[] NOT NULL CHECK (cardinality(documents) >= 1),
  texte           referentiel.texte_nfc NOT NULL CHECK (length(texte) BETWEEN 1 AND 500),
  langue          TEXT NOT NULL DEFAULT 'fr-FR' REFERENCES referentiel.langue_constante,
  portee          referentiel.portee NOT NULL,
  portee_id       UUID REFERENCES referentiel.objet,
  fiscal          BOOLEAN NOT NULL,
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (mention_id, version),
  CHECK ((portee = 'ASSUJETTI') = (portee_id IS NULL)),
  CHECK (fiscal = (nature = 'LEGALE_COMPLEMENTAIRE')),
  CHECK (NOT fiscal OR effet_au IS NOT NULL)
);
SELECT referentiel.installer_version('mention_version', 'mention_id', 'MENTION', ARRAY['code','nature'], 'si_colonne_fiscal');

CREATE TABLE referentiel.ressource_version (
  ressource_id    UUID NOT NULL REFERENCES referentiel.objet,
  code            referentiel.code NOT NULL,
  nature          TEXT NOT NULL CHECK (nature IN ('LOGO','FOND_PLAN','IMAGE_AFFICHEUR','CGV','JUSTIFICATIF_PDF')),
  media_type      TEXT NOT NULL CHECK (media_type IN ('image/png','application/pdf','image/svg+xml')),
  contenu         BYTEA NOT NULL CHECK (octet_length(contenu) <= 2097152),
  sha512          referentiel.sha512 NOT NULL,
  largeur_px      INTEGER, hauteur_px INTEGER,
  rendu_monochrome BYTEA,                                    -- trame ESC/POS précalculée
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (ressource_id, version),
  CHECK (sha512 = sha512(contenu))                           -- fonction sha512() native de PostgreSQL
);
SELECT referentiel.installer_version('ressource_version', 'ressource_id', 'RESSOURCE', ARRAY['code','nature'], 'non');
```

### 5.13 D9 — Paramètres

```sql
CREATE TABLE referentiel.parametre_version (
  parametre_id    UUID NOT NULL REFERENCES referentiel.objet,
  cle             TEXT NOT NULL REFERENCES referentiel.parametre_definition_constante,
  portee          referentiel.portee NOT NULL,
  portee_id       UUID REFERENCES referentiel.objet,
  valeur          JSONB NOT NULL,
  fiscal          BOOLEAN NOT NULL,                          -- copié de la définition (vérifié par trigger)
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (parametre_id, version),
  CHECK ((portee = 'ASSUJETTI') = (portee_id IS NULL)),
  CHECK (NOT fiscal OR effet_au IS NOT NULL)
);
CREATE UNIQUE INDEX parametre_unique ON referentiel.parametre_version
  (cle, portee, coalesce(portee_id, '00000000-0000-0000-0000-000000000000'::uuid)) WHERE version = 1;
SELECT referentiel.installer_version('parametre_version', 'parametre_id', 'PARAMETRE',
                                     ARRAY['cle','portee','portee_id'], 'si_colonne_fiscal');

CREATE FUNCTION referentiel.verifier_parametre() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE d referentiel.parametre_definition_constante;
BEGIN
  SELECT * INTO d FROM referentiel.parametre_definition_constante WHERE cle = NEW.cle;
  IF NEW.fiscal <> d.fiscal THEN RAISE EXCEPTION 'I-REF-19 : indicateur fiscal de % incohérent', NEW.cle; END IF;
  IF NOT (NEW.portee = ANY (d.portees)) THEN RAISE EXCEPTION 'I-REF-19 : portée % interdite pour %', NEW.portee, NEW.cle; END IF;
  RETURN NEW;  -- le typage de la valeur est validé en Rust (schéma de la clé) et revérifié par la tâche périodique
END $$;
CREATE TRIGGER t_parametre BEFORE INSERT ON referentiel.parametre_version
  FOR EACH ROW EXECUTE FUNCTION referentiel.verifier_parametre();

-- Résolution d'un paramètre applicable à une date métier pour un poste (poste → site → établissement → assujetti → défaut)
CREATE FUNCTION referentiel.parametre_applicable(p_cle TEXT, p_poste UUID, p_etab UUID, p_date DATE)
RETURNS JSONB LANGUAGE sql STABLE AS $$
  WITH candidats AS (
    SELECT DISTINCT ON (v.parametre_id) v.*,
           CASE v.portee WHEN 'POSTE' THEN 1 WHEN 'SITE' THEN 2 WHEN 'ETABLISSEMENT' THEN 3 ELSE 4 END AS rang_portee
      FROM referentiel.parametre_version v
     WHERE v.cle = p_cle
       AND ((v.portee = 'POSTE' AND v.portee_id = p_poste)
         OR (v.portee = 'ETABLISSEMENT' AND v.portee_id = p_etab)
         OR v.portee = 'ASSUJETTI')
       AND coalesce(v.effet_au, (v.valide_depuis AT TIME ZONE 'Europe/Paris')::date) <= p_date
     ORDER BY v.parametre_id, v.version DESC)
  SELECT coalesce((SELECT valeur FROM candidats WHERE actif ORDER BY rang_portee LIMIT 1),
                  (SELECT defaut FROM referentiel.parametre_definition_constante WHERE cle = p_cle))
$$;
-- Remarque : la conversion en date métier utilise en production le fuseau et l'heure de coupure de l'établissement
-- (fonction Rust de tilo-fiscal) ; cette fonction SQL sert à la consultation et aux contrôles.
```

### 5.14 D10 — Comptabilité

```sql
CREATE TABLE referentiel.compte_comptable_version (
  compte_id       UUID NOT NULL REFERENCES referentiel.objet,
  numero          TEXT NOT NULL CHECK (numero ~ '^[0-9]{3,10}[A-Z0-9]*$'),
  libelle         referentiel.libelle NOT NULL,
  nature          TEXT NOT NULL CHECK (nature IN ('VENTE','TVA_COLLECTEE','TRESORERIE','CAISSE','CLIENT','ECART',
                                                  'ATTENTE','PRODUIT_DIVERS','CHARGE_DIVERSE','AUTRE')),
  compte_auxiliaire TEXT,
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (compte_id, version)
);
CREATE UNIQUE INDEX compte_numero ON referentiel.compte_comptable_version (numero) WHERE version = 1;
SELECT referentiel.installer_version('compte_comptable_version', 'compte_id', 'COMPTE_COMPTABLE', ARRAY['numero'], 'non');

CREATE TABLE referentiel.journal_comptable_version (
  journal_id      UUID NOT NULL REFERENCES referentiel.objet,
  code            TEXT NOT NULL CHECK (code ~ '^[A-Z0-9]{1,6}$'),
  libelle         referentiel.libelle NOT NULL,
  type            TEXT NOT NULL CHECK (type IN ('VENTES','CAISSE','BANQUE','OD')),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (journal_id, version)
);
CREATE UNIQUE INDEX journal_code ON referentiel.journal_comptable_version (code) WHERE version = 1;
SELECT referentiel.installer_version('journal_comptable_version', 'journal_id', 'JOURNAL_COMPTABLE', ARRAY['code'], 'non');

CREATE TABLE referentiel.regle_ventilation_version (
  regle_id        UUID NOT NULL REFERENCES referentiel.objet,
  axe             TEXT NOT NULL CHECK (axe IN ('TAUX_TVA','MOYEN','CATEGORIE','MOUVEMENT_ESPECES','ECART_CAISSE',
                                               'CARTE_CADEAU','AVOIR','COMPTE_CLIENT')),
  cle             TEXT NOT NULL,                             -- taux en bp, code de moyen, categorie_id, code de motif…
  etablissement_id UUID REFERENCES referentiel.objet,        -- NULL : toute l'entreprise
  compte_id       UUID NOT NULL REFERENCES referentiel.objet,
  journal_id      UUID NOT NULL REFERENCES referentiel.objet,
  analytique      TEXT,
  sens            TEXT NOT NULL CHECK (sens IN ('DEBIT','CREDIT','SELON_SIGNE')),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (regle_id, version)
);
CREATE UNIQUE INDEX regle_unique ON referentiel.regle_ventilation_version
  (axe, cle, coalesce(etablissement_id, '00000000-0000-0000-0000-000000000000'::uuid)) WHERE version = 1;
SELECT referentiel.installer_version('regle_ventilation_version', 'regle_id', 'REGLE_VENTILATION',
                                     ARRAY['axe','cle','etablissement_id'], 'non');
```

### 5.15 D11 — Sécurisation

```sql
CREATE TABLE referentiel.emplacement_cle_version (
  emplacement_id  UUID NOT NULL REFERENCES referentiel.objet,
  key_id          BYTEA NOT NULL REFERENCES fiscal.certificat,
  stockage        TEXT NOT NULL CHECK (stockage IN ('HSM_PKCS11','TPM','FICHIER_CHIFFRE','SIGNATAIRE_POSTE')),
  uri             TEXT NOT NULL CHECK (uri !~* '(pin-value|pin-source|password|secret)='),   -- I-REF-09
  hote            TEXT,
  etat            TEXT NOT NULL CHECK (etat IN ('ACTIVE','RETIREE')),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (emplacement_id, version),
  CHECK (effet_au IS NOT NULL)
);
CREATE UNIQUE INDEX emplacement_key ON referentiel.emplacement_cle_version (key_id) WHERE version = 1;
SELECT referentiel.installer_version('emplacement_cle_version', 'emplacement_id', 'EMPLACEMENT_CLE', ARRAY['key_id'], 'toujours');

CREATE TABLE referentiel.tsa_version (
  tsa_id          UUID NOT NULL REFERENCES referentiel.objet,
  code            referentiel.code NOT NULL,
  url             TEXT NOT NULL CHECK (url ~ '^https://'),
  politique_oid   TEXT NOT NULL CHECK (politique_oid ~ '^[0-9]+(\.[0-9]+)+$'),
  certificat_sha512 referentiel.sha512 NOT NULL,
  qualifiee_eidas BOOLEAN NOT NULL,
  hash_alg        TEXT NOT NULL DEFAULT 'SHA-512' CHECK (hash_alg = 'SHA-512'),   -- ADR 0001
  priorite        SMALLINT NOT NULL,
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (tsa_id, version),
  CHECK (effet_au IS NOT NULL)
);
SELECT referentiel.installer_version('tsa_version', 'tsa_id', 'TSA', ARRAY['code'], 'toujours');

CREATE TABLE referentiel.destination_archive_version (
  destination_id  UUID NOT NULL REFERENCES referentiel.objet,
  code            referentiel.code NOT NULL,
  type            TEXT NOT NULL CHECK (type IN ('S3_OBJECT_LOCK','SUPPORT_WORM','NAS_WORM')),
  endpoint        TEXT,
  region          TEXT,
  conteneur       TEXT,
  prefixe         TEXT,
  mode_verrou     TEXT NOT NULL CHECK (mode_verrou IN ('COMPLIANCE')),
  retention_ans   SMALLINT NOT NULL CHECK (retention_ans >= 10),          -- loi n° 2026-534
  hebergeur       referentiel.libelle NOT NULL,
  pays            CHAR(2) NOT NULL DEFAULT 'FR' REFERENCES referentiel.pays_constante,
  secret_ref      TEXT,                                                   -- nom du secret dans le coffre
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (destination_id, version),
  CHECK (type <> 'S3_OBJECT_LOCK' OR (endpoint IS NOT NULL AND conteneur IS NOT NULL)),
  CHECK (effet_au IS NOT NULL)
);
SELECT referentiel.installer_version('destination_archive_version', 'destination_id', 'DESTINATION_ARCHIVE', ARRAY['code','type'], 'toujours');
```

### 5.16 D12 — Traductions

```sql
CREATE TABLE referentiel.traduction_version (
  traduction_id   UUID NOT NULL REFERENCES referentiel.objet,
  objet_id        UUID NOT NULL REFERENCES referentiel.objet,
  champ           TEXT NOT NULL CHECK (champ IN ('libelle','libelle_court','description','texte')),
  langue          TEXT NOT NULL REFERENCES referentiel.langue_constante CHECK (langue <> 'fr-FR'),
  texte           referentiel.texte_nfc NOT NULL CHECK (length(texte) BETWEEN 1 AND 1000),
  LIKE referentiel._version_commune INCLUDING DEFAULTS INCLUDING CONSTRAINTS,
  PRIMARY KEY (traduction_id, version)
);
CREATE UNIQUE INDEX traduction_unique ON referentiel.traduction_version (objet_id, champ, langue) WHERE version = 1;
SELECT referentiel.installer_version('traduction_version', 'traduction_id', 'TRADUCTION', ARRAY['objet_id','champ','langue'], 'non');
```

### 5.17 D13 — Distribution

```sql
CREATE TABLE referentiel.jeu (
  jeu_hash        referentiel.sha512 PRIMARY KEY,           -- racine Merkle SHA-512 (IN § 2.3 règle 3)
  perimetre       TEXT NOT NULL CHECK (perimetre IN ('POSTE','SITE')),
  etablissement_id UUID NOT NULL REFERENCES referentiel.objet,
  membres         BYTEA NOT NULL,                            -- liste canonique (domaine, objet_id, version, hash_contenu)
  nb_versions     INTEGER NOT NULL CHECK (nb_versions >= 1),
  jeu_precedent   BYTEA REFERENCES referentiel.jeu,
  version_logicielle_min TEXT NOT NULL,
  cree_le         TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE TABLE referentiel.jeu_livraison (
  jeu_hash        BYTEA NOT NULL REFERENCES referentiel.jeu,
  source_id       TEXT NOT NULL REFERENCES fiscal.source,
  livre_le        TIMESTAMPTZ NOT NULL DEFAULT now(),
  applique_seq    BIGINT,                                    -- renseigné par une NOUVELLE ligne (ajout seul)
  PRIMARY KEY (jeu_hash, source_id, livre_le)
);
-- Les deux tables : t_no_upd_del / t_no_trunc. « Appliqué » = existence du JET REFERENTIEL_APPLIQUE {hash_jeu}
-- dans la chaîne du poste (la colonne applique_seq n'est qu'un index de consultation, ajouté par une ligne de plus).
```

### 5.18 Index, partitionnement, privilèges : récapitulatif

- Pas de partitionnement pour le référentiel (volumétrie faible) ; jamais purgé (MS § 10.4 : « tout le référentiel versionné »).
- Index : PK `(id, version)` ; index uniques partiels sur `version = 1` pour les codes ; index sur les clés de rattachement (`etablissement_id`, `poste_id`, `utilisateur_id`) ; index GIN facultatif sur `extensions` seulement si une recherche l'exige.
- `caisse_app` : `SELECT, INSERT` sur `referentiel.*` ; `SELECT, INSERT, UPDATE` (et `DELETE` hors journaux) sur `metier.*` par l'intermédiaire de `caisse_metier` ; `technique.credential` : `caisse_app` seul.
- `caisse_lecture` (back-office, administration) : `SELECT` sur `referentiel.*` et vues, **jamais** sur `technique.credential` ni `metier.utilisateur_identite` ; l'administration fiscale (`SYS_CONTROLEUR`) passe par des vues sans données personnelles (`referentiel.v_utilisateur_controle` : `utilisateur_id`, `nom_affiche`, `nature`, rôles et périodes).
- Rôle `caisse_rgpd` (NOLOGIN, utilisé par la tâche de purge RGPD seule) : `UPDATE` des colonnes personnelles de `metier.client` et `metier.utilisateur_identite`, `DELETE` de `metier.client_adresse` et des consentements échus ; journalisé par `pgaudit` [D-REF-10].

---

## 6. DDL SQLite répliqué (poste)

### 6.1 Trois emplacements, trois rôles

| Fichier | Contenu | Catégorie | Protection | Reconstructible ? |
|---|---|---|---|---|
| fichier fiscal `fiscal-<source>-<exercice>.db` | `ref_version` (copie **canonique** de chaque version reçue : `contenu` = octets du canon, `hash_contenu`) et `ref_jeu` (jeux reçus, `applique_seq`) — **inchangés** (MS § 3.7) | preuve de ce que le poste a reçu et appliqué | ajout seul (triggers + authorizer, IN § 3.11) | non (fait foi) |
| **`referentiel.db`** (nouveau, [D-REF-02]) | tables typées `r_*` dérivées de `ref_version`, pour les lectures rapides et la résolution hors ligne | cache de catégorie B | fichier du compte de service ; chaque ligne porte `hash_contenu` ; vérification à l'ouverture | **oui**, depuis `ref_version` (reconstruction à chaque `REFERENTIEL_APPLIQUE` et au démarrage si l'empreinte diffère) |
| `technique.db` (MS § 3.7) | caches de catégorie C : vérificateurs d'authentification chiffrés, extrait clients, soldes indicatifs | C | AES-256-GCM pour les vérificateurs (clé scellée TPM si présent) | oui (resynchronisation) |

Règle de lecture (I-REF-08) : à l'ouverture, le poste compare l'empreinte de `referentiel.db` (racine Merkle des `hash_contenu` de ses lignes, table `r_meta`) au `jeu_hash` du dernier `REFERENTIEL_APPLIQUE` ; en cas d'écart, il reconstruit le cache depuis `ref_version` et inscrit `ANOMALIE_INTEGRITE {nature: PROJECTION}` si l'écart ne s'explique pas par un arrêt anormal pendant la reconstruction. Le moteur de vente ne lit **que** le cache vérifié.

### 6.2 Configuration de `referentiel.db`

`PRAGMA journal_mode = WAL` ; `synchronous = NORMAL` (cache reconstructible) ; `foreign_keys = ON` ; `trusted_schema = OFF` ; `application_id` propre (distinct du fichier fiscal) ; `user_version` = version du schéma du cache. Tables `STRICT` ; identifiants `BLOB(16)` (UUID) ; dates métier `TEXT` ISO 8601 (`YYYY-MM-DD`) ; instants `INTEGER` (ms depuis l'époque Unix, UTC) ; booléens `INTEGER` 0/1 ; montants `INTEGER` (centimes) ; listes et objets `TEXT` JSON canonique.

Chaque table `r_*` contient **toutes les versions reçues** de son domaine (pas seulement la dernière), avec les colonnes communes réduites `(id, version, effet_au, valide_depuis_ms, actif, hash_contenu)`, pour résoudre la version applicable à la date métier sans réseau (I-REF-07). Les vues `v_<x>_applicable` sont paramétrées par la date métier courante stockée dans `r_meta`.

### 6.3 DDL

```sql
-- ===== Méta et constantes =====
CREATE TABLE r_meta (cle TEXT PRIMARY KEY, valeur TEXT NOT NULL) STRICT;
-- clés : jeu_hash, jeu_applique_seq, empreinte_cache, schema_cache_v, date_metier_courante, etablissement_id, poste_id

CREATE TABLE r_droit (code TEXT PRIMARY KEY, groupe TEXT NOT NULL, fiscal INTEGER NOT NULL CHECK (fiscal IN (0,1)),
  sensible INTEGER NOT NULL CHECK (sensible IN (0,1)), libelle TEXT NOT NULL, catalogue_v INTEGER NOT NULL) STRICT;
CREATE TABLE r_parametre_definition (cle TEXT PRIMARY KEY, type_valeur TEXT NOT NULL, fiscal INTEGER NOT NULL,
  portees TEXT NOT NULL, defaut TEXT NOT NULL, contraintes TEXT NOT NULL, unite TEXT, libelle TEXT NOT NULL) STRICT;
CREATE TABLE r_devise (code TEXT PRIMARY KEY, exposant INTEGER NOT NULL, libelle TEXT NOT NULL, symbole TEXT NOT NULL,
  utilisable INTEGER NOT NULL) STRICT;
CREATE TABLE r_denomination (devise TEXT NOT NULL, valeur_centimes INTEGER NOT NULL CHECK (valeur_centimes > 0),
  nature TEXT NOT NULL CHECK (nature IN ('BILLET','PIECE')), ordre INTEGER NOT NULL,
  PRIMARY KEY (devise, valeur_centimes)) STRICT, WITHOUT ROWID;
CREATE TABLE r_langue (code TEXT PRIMARY KEY, libelle TEXT NOT NULL) STRICT;

-- Colonnes communes de chaque table versionnée (répétées) :
--   <x>_id BLOB NOT NULL CHECK (length(<x>_id) = 16), version INTEGER NOT NULL CHECK (version >= 1),
--   effet_au TEXT, valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL CHECK (actif IN (0,1)),
--   hash_contenu BLOB NOT NULL CHECK (length(hash_contenu) = 64), PRIMARY KEY (<x>_id, version)

-- ===== D1 Organisation =====
CREATE TABLE r_assujetti (assujetti_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL CHECK (length(hash_contenu) = 64),
  siren TEXT NOT NULL CHECK (length(siren) = 9), raison_sociale TEXT NOT NULL, nom_commercial TEXT,
  forme_juridique TEXT NOT NULL, capital_centimes INTEGER, rcs TEXT, rm TEXT, code_naf TEXT NOT NULL,
  tva_intracom TEXT, regime_tva TEXT NOT NULL, tva_sur_debits INTEGER NOT NULL, adresse_siege TEXT NOT NULL,
  conditions_facture TEXT NOT NULL, devise TEXT NOT NULL, mise_en_service TEXT NOT NULL,
  PRIMARY KEY (assujetti_id, version)) STRICT;
CREATE TABLE r_etablissement (etablissement_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, siret TEXT NOT NULL CHECK (length(siret) = 14), enseigne TEXT NOT NULL, adresse TEXT NOT NULL,
  telephone TEXT, courriel TEXT, territoire_tva TEXT NOT NULL, fuseau TEXT NOT NULL, langue TEXT NOT NULL,
  liste_prix_defaut_id BLOB, regime_conso_defaut TEXT NOT NULL, ouvert_le TEXT NOT NULL, ferme_le TEXT,
  PRIMARY KEY (etablissement_id, version)) STRICT;
CREATE TABLE r_poste (poste_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT, valide_depuis_ms INTEGER NOT NULL,
  actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  etablissement_id BLOB NOT NULL, code TEXT NOT NULL, libelle TEXT NOT NULL, etat TEXT NOT NULL,
  source_active TEXT, source_formation TEXT, profil TEXT NOT NULL, mode_session TEXT NOT NULL,
  liste_prix_id BLOB, regime_conso_defaut TEXT, moyens_acceptes TEXT NOT NULL,      -- JSON [uuid…]
  PRIMARY KEY (poste_id, version)) STRICT;
-- Le poste reçoit sa propre fiche et celles des autres postes de l'établissement (libellés pour transferts, D-MET-18).
CREATE TABLE r_justification (justification_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  nature TEXT NOT NULL, organisme TEXT, referentiel_norme TEXT NOT NULL, numero TEXT NOT NULL,
  version_majeure TEXT NOT NULL, date_emission TEXT NOT NULL, date_fin TEXT, mention_imprimee TEXT NOT NULL,
  PRIMARY KEY (justification_id, version)) STRICT;
CREATE TABLE r_exercice (siren TEXT NOT NULL, exercice_id TEXT NOT NULL, version INTEGER NOT NULL,
  date_debut TEXT NOT NULL, date_fin TEXT NOT NULL, valide_depuis_ms INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  PRIMARY KEY (siren, exercice_id, version)) STRICT;

-- ===== D2 Utilisateurs et droits (sans identité civile ni secret) =====
CREATE TABLE r_utilisateur (utilisateur_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  nom_affiche TEXT NOT NULL CHECK (length(nom_affiche) <= 24), matricule TEXT, nature TEXT NOT NULL,
  etat TEXT NOT NULL, langue TEXT NOT NULL, expire_le TEXT,
  PRIMARY KEY (utilisateur_id, version)) STRICT;
CREATE TABLE r_role (role_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT, valide_depuis_ms INTEGER NOT NULL,
  actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, libelle TEXT NOT NULL, droits TEXT NOT NULL, catalogue_v INTEGER NOT NULL, fiscal INTEGER NOT NULL,
  remise_ligne_max_bp INTEGER, remise_ticket_max_bp INTEGER, remise_montant_max INTEGER, correction_max_ttc INTEGER,
  mouvement_especes_max INTEGER, prix_modifie_ecart_max_bp INTEGER,
  PRIMARY KEY (role_id, version)) STRICT;
CREATE TABLE r_attribution_role (attribution_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  utilisateur_id BLOB NOT NULL, role_id BLOB NOT NULL, portee TEXT NOT NULL, portee_id BLOB,
  du TEXT NOT NULL, au TEXT, PRIMARY KEY (attribution_id, version)) STRICT;
CREATE INDEX r_attribution_utilisateur ON r_attribution_role (utilisateur_id);
-- Seules les attributions de portée ASSUJETTI, de l'établissement du poste ou du poste lui-même sont distribuées.

-- ===== D3 Paiement =====
CREATE TABLE r_moyen_paiement (moyen_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, libelle TEXT NOT NULL, libelle_court TEXT NOT NULL, famille TEXT NOT NULL, devise TEXT NOT NULL,
  rendu_autorise INTEGER NOT NULL, ouvre_tiroir INTEGER NOT NULL, compte_en_session INTEGER NOT NULL,
  tpe_integre INTEGER NOT NULL, ref_externe TEXT NOT NULL, ref_format TEXT, montant_min INTEGER, montant_max INTEGER,
  plafond_journalier INTEGER, surplus TEXT NOT NULL, remboursement_autorise INTEGER NOT NULL,
  exige_client INTEGER NOT NULL, hors_ligne TEXT NOT NULL, emetteur_titre_id BLOB, type_carte_id BLOB,
  valeurs_rapides TEXT NOT NULL, ordre INTEGER NOT NULL, couleur TEXT,
  CHECK (rendu_autorise = 0 OR famille = 'ESPECES'),
  PRIMARY KEY (moyen_id, version)) STRICT;
CREATE TABLE r_emetteur_titre (emetteur_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, libelle TEXT NOT NULL, nature_titre TEXT NOT NULL, format TEXT NOT NULL, eligibilite TEXT NOT NULL,
  PRIMARY KEY (emetteur_id, version)) STRICT;
CREATE TABLE r_type_carte (type_carte_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, libelle TEXT NOT NULL, nature TEXT NOT NULL, vendable INTEGER NOT NULL, validite_mois INTEGER,
  montant_min INTEGER, montant_max INTEGER, rechargeable INTEGER NOT NULL, nominative INTEGER NOT NULL,
  code_secret INTEGER NOT NULL, produit_id BLOB, PRIMARY KEY (type_carte_id, version)) STRICT;
CREATE TABLE r_fond_caisse (fond_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  portee TEXT NOT NULL, portee_id BLOB NOT NULL, montant_total INTEGER NOT NULL CHECK (montant_total >= 0),
  detail TEXT NOT NULL, tolerance_ecart INTEGER NOT NULL, PRIMARY KEY (fond_id, version)) STRICT;

-- ===== D4 Clients (référentiel seulement) =====
CREATE TABLE r_groupe_client (groupe_client_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, libelle TEXT NOT NULL, type_client TEXT NOT NULL, liste_prix_id BLOB, regle_tva_id BLOB,
  remise_defaut_bp INTEGER, facture_obligatoire INTEGER NOT NULL, PRIMARY KEY (groupe_client_id, version)) STRICT;
CREATE TABLE r_programme_fidelite (programme_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, libelle TEXT NOT NULL, points_par_tranche INTEGER NOT NULL, tranche_centimes INTEGER NOT NULL,
  moyens_exclus TEXT NOT NULL, paliers TEXT NOT NULL, conversion_points INTEGER NOT NULL,
  conversion_remise_centimes INTEGER NOT NULL, validite_points_mois INTEGER, PRIMARY KEY (programme_id, version)) STRICT;

-- ===== D6 Restauration et motifs =====
CREATE TABLE r_salle (salle_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT, valide_depuis_ms INTEGER NOT NULL,
  actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL, code TEXT NOT NULL, libelle TEXT NOT NULL, ordre INTEGER NOT NULL,
  liste_prix_id BLOB, regime_conso_defaut TEXT NOT NULL, fond_plan_ressource_id BLOB, dimensions TEXT NOT NULL,
  PRIMARY KEY (salle_id, version)) STRICT;
CREATE TABLE r_table (table_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT, valide_depuis_ms INTEGER NOT NULL,
  actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL, salle_id BLOB NOT NULL, numero TEXT NOT NULL, libelle TEXT,
  places INTEGER NOT NULL CHECK (places BETWEEN 1 AND 99), forme TEXT NOT NULL, position TEXT NOT NULL, groupe TEXT,
  PRIMARY KEY (table_id, version)) STRICT;
CREATE TABLE r_poste_preparation (poste_preparation_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, libelle TEXT NOT NULL, nature TEXT NOT NULL, peripheriques TEXT NOT NULL, secours_id BLOB,
  gabarit_id BLOB, PRIMARY KEY (poste_preparation_id, version)) STRICT;
CREATE TABLE r_routage_preparation (routage_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  cible TEXT NOT NULL, categorie_id BLOB, produit_id BLOB, poste_preparation_id BLOB NOT NULL, priorite INTEGER NOT NULL,
  PRIMARY KEY (routage_id, version)) STRICT;
CREATE TABLE r_course (course_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT, valide_depuis_ms INTEGER NOT NULL,
  actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL, code TEXT NOT NULL, libelle TEXT NOT NULL, ordre INTEGER NOT NULL,
  envoi_auto INTEGER NOT NULL, PRIMARY KEY (course_id, version)) STRICT;
CREATE TABLE r_motif (motif_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT, valide_depuis_ms INTEGER NOT NULL,
  actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL, famille TEXT NOT NULL, code TEXT NOT NULL, libelle TEXT NOT NULL,
  exige_commentaire INTEGER NOT NULL, exige_responsable INTEGER NOT NULL, reserve INTEGER NOT NULL, ordre INTEGER NOT NULL,
  PRIMARY KEY (motif_id, version)) STRICT;
CREATE INDEX r_motif_famille ON r_motif (famille, code);

-- ===== D7 Périphériques (ceux du poste et les imprimantes de préparation de l'établissement) =====
CREATE TABLE r_peripherique (peripherique_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, libelle TEXT NOT NULL, nature TEXT NOT NULL, modele TEXT, connexion TEXT NOT NULL,
  protocole TEXT NOT NULL, parametres TEXT NOT NULL, etat TEXT NOT NULL, PRIMARY KEY (peripherique_id, version)) STRICT;
CREATE TABLE r_terminal_paiement (terminal_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, libelle TEXT NOT NULL, mode TEXT NOT NULL, protocole TEXT NOT NULL, protocole_version TEXT,
  connexion TEXT, numero_caisse TEXT, delai_reponse_s INTEGER NOT NULL, moyens TEXT NOT NULL,
  impression_ticket_cb TEXT NOT NULL, mode_test INTEGER NOT NULL, PRIMARY KEY (terminal_id, version)) STRICT;
CREATE TABLE r_affectation_materiel (affectation_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  poste_id BLOB NOT NULL, cible TEXT NOT NULL, cible_id BLOB NOT NULL, role TEXT NOT NULL, usage TEXT NOT NULL,
  ordre INTEGER NOT NULL, PRIMARY KEY (affectation_id, version)) STRICT;

-- ===== D8 Impression =====
CREATE TABLE r_gabarit (gabarit_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, document TEXT NOT NULL, support TEXT NOT NULL, langue TEXT NOT NULL, blocs TEXT NOT NULL,
  mentions TEXT NOT NULL, ressources TEXT NOT NULL, moteur_rendu_v INTEGER NOT NULL, fiscal INTEGER NOT NULL,
  par_defaut INTEGER NOT NULL, PRIMARY KEY (gabarit_id, version)) STRICT;
CREATE TABLE r_mention (mention_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, nature TEXT NOT NULL, documents TEXT NOT NULL, texte TEXT NOT NULL, langue TEXT NOT NULL,
  portee TEXT NOT NULL, portee_id BLOB, PRIMARY KEY (mention_id, version)) STRICT;
CREATE TABLE r_ressource (ressource_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  code TEXT NOT NULL, nature TEXT NOT NULL, media_type TEXT NOT NULL, sha512 BLOB NOT NULL CHECK (length(sha512) = 64),
  contenu BLOB NOT NULL, rendu_monochrome BLOB, PRIMARY KEY (ressource_id, version)) STRICT;
-- Seules les ressources citées par un gabarit, une salle ou un afficheur du poste sont distribuées (pas les CGV ni PDF).

-- ===== D9 Paramètres (portée assujetti, établissement du poste, poste) =====
CREATE TABLE r_parametre (parametre_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  cle TEXT NOT NULL, portee TEXT NOT NULL, portee_id BLOB, valeur TEXT NOT NULL, fiscal INTEGER NOT NULL,
  PRIMARY KEY (parametre_id, version)) STRICT;
CREATE INDEX r_parametre_cle ON r_parametre (cle, portee);

-- ===== D12 Traductions (langues activées sur l'établissement) =====
CREATE TABLE r_traduction (traduction_id BLOB NOT NULL, version INTEGER NOT NULL, effet_au TEXT,
  valide_depuis_ms INTEGER NOT NULL, actif INTEGER NOT NULL, hash_contenu BLOB NOT NULL,
  objet_id BLOB NOT NULL, champ TEXT NOT NULL, langue TEXT NOT NULL, texte TEXT NOT NULL,
  PRIMARY KEY (traduction_id, version)) STRICT;
CREATE INDEX r_traduction_objet ON r_traduction (objet_id, champ, langue);

-- ===== Vue type : version applicable à la date métier courante =====
CREATE VIEW v_moyen_paiement_applicable AS
  SELECT m.* FROM r_moyen_paiement m
   WHERE m.version = (SELECT max(m2.version) FROM r_moyen_paiement m2
                       WHERE m2.moyen_id = m.moyen_id
                         AND coalesce(m2.effet_au, date(m2.valide_depuis_ms / 1000, 'unixepoch'))
                             <= (SELECT valeur FROM r_meta WHERE cle = 'date_metier_courante'))
     AND m.actif = 1;
-- (même vue générée pour chaque table r_* ; la date métier « valide_depuis » exacte est calculée en Rust avec le
--  fuseau et l'heure de coupure, la vue SQL n'étant qu'une approximation de consultation)
```

### 6.4 Caches de catégorie C dans `technique.db`

```sql
CREATE TABLE cache_credential (                 -- vérificateurs des utilisateurs autorisés sur ce poste (D-MET-16)
  utilisateur_id BLOB NOT NULL, nature TEXT NOT NULL CHECK (nature IN ('PIN','BADGE')),
  index_badge BLOB,                             -- HMAC-SHA-512 (clé de poste dérivée, HKDF-SHA-512)
  verificateur_chiffre BLOB NOT NULL,           -- AES-256-GCM(Argon2id PHC), nonce inclus
  recu_le_ms INTEGER NOT NULL, expire_le_ms INTEGER NOT NULL,
  PRIMARY KEY (utilisateur_id, nature)) STRICT;
CREATE TABLE cache_client (                     -- extrait minimal pour la fidélité et la recherche hors ligne
  client_id BLOB PRIMARY KEY, code TEXT, nom_affiche TEXT, groupe_client_id BLOB,
  points INTEGER, recu_le_ms INTEGER NOT NULL) STRICT;
CREATE TABLE cache_solde (                      -- soldes indicatifs (cartes, bons, comptes) ; contrôle serveur en ligne
  instrument TEXT NOT NULL, instrument_id BLOB NOT NULL, solde INTEGER NOT NULL, recu_le_ms INTEGER NOT NULL,
  PRIMARY KEY (instrument, instrument_id)) STRICT;
```

Les caches `cache_client` et `cache_solde` sont facultatifs (paramètres `hors_ligne.cache_clients`, `hors_ligne.cache_soldes`) ; ils ne contiennent ni adresse, ni courriel, ni téléphone. Ils sont vidés à l'effacement RGPD d'un client (message de synchronisation descendant) et ne sont jamais copiés dans la base formation.

### 6.5 Base formation

Le poste en mode formation lit le **même** `referentiel.db` (MET § 1.7) ; il n'écrit jamais dans le référentiel (I-REF-24). Les clients utilisés en formation sont des clients fictifs générés dans la base formation (préfixe de code `F-`). Les périphériques réels sont remplacés selon CL § 12.3 (tiroir non ouvert, TPE en `mode_test` ou moyens « SIMULÉ »).

---

## 7. Données livrées par le logiciel (amorçage)

Ces données sont insérées par la **migration signée** (constantes) ou par l'**assistant de mise en service** (versions 1 du référentiel, avec JET `PARAM_*` comme toute version ; auteur = administrateur qui installe, valideur = second administrateur ou, pour la toute première installation, le représentant de l'éditeur intervenant sous `INTERVENTION_TECHNIQUE` [D-REF-16]).

### 7.1 Constantes (migration)

| Table | Contenu |
|---|---|
| `droit_constante` | catalogue du § 9.1 (`catalogue_v = 1`) |
| `parametre_definition_constante` | catalogue du § 8 |
| `devise_constante` | ISO 4217 complet ; `utilisable` = vrai pour `EUR` seul |
| `denomination_constante` | EUR : billets 500, 200, 100, 50, 20, 10, 5 € ; pièces 2, 1 €, 50, 20, 10, 5, 2, 1 c |
| `langue_constante` | `fr-FR`, `en-GB`, `de-DE`, `es-ES`, `it-IT`, `nl-NL`, `pt-PT` (extensible par migration) |
| `pays_constante` | ISO 3166-1 alpha-2, libellés français, indicateur UE |

### 7.2 Moyens de paiement proposés à la mise en service

| Code | Famille | Rendu | Tiroir | Compté en session | Réf. externe | Hors ligne | Actif par défaut |
|---|---|---|---|---|---|---|---|
| `ESPECES` | ESPECES | oui | oui | oui | aucune | autorisé | **oui** |
| `CB` | ELECTRONIQUE | non | non | non | facultative (n° d'autorisation) | autorisé (TPE autonome) | **oui** |
| `CHEQUE` | CHEQUE | non | oui | oui | facultative (n° de chèque) | autorisé | oui |
| `TITRE_RESTAURANT` | TITRE | non | oui | oui | facultative | autorisé | non (restauration : oui) |
| `TITRE_RESTAURANT_DEMAT` | TITRE | non | non | non | facultative | autorisé | non |
| `AVOIR_EMIS` / `AVOIR_UTILISE` | BON | non | non | non | obligatoire (n° du ticket de retour) | `PLAFONNE` (même poste, D-MET-12) | **oui** (système, indispensables aux corrections) |
| `CARTE_CADEAU` | BON | non | non | non | obligatoire | refusé | non |
| `COMPTE_CLIENT` | COMPTE | non | non | non | aucune | refusé | non (D-MET-11) |
| `PAIEMENT_EN_LIGNE` | EN_LIGNE | non | non | non | obligatoire (réf. prestataire) | sans objet (poste virtuel) | sites web seulement |
| `VIREMENT` | AUTRE | non | non | non | obligatoire | autorisé | non |

### 7.3 Rôles modèles (`systeme = true`)

`SYS_CAISSIER`, `SYS_SERVEUR`, `SYS_RESPONSABLE`, `SYS_GERANT`, `SYS_ADMINISTRATEUR`, `SYS_COMPTABLE`, `SYS_CONTROLEUR` (figé), `SYS_TECHNICIEN`, `SYS_SERVICE_SYNCHRO`, `SYS_SERVICE_ARCHIVAGE`. Contenu : colonnes de la matrice du § 9.2. Les rôles modèles peuvent être **copiés** puis adaptés ; seuls leurs plafonds sont modifiables en place (nouvelle version), sauf `SYS_CONTROLEUR` [D-REF-09].

### 7.4 Motifs réservés (`reserve = true`)

| Famille | Codes |
|---|---|
| `CORRECTION` | `ERREUR_SAISIE`, `ERREUR_MOYEN_PAIEMENT`, `RETOUR_CLIENT`, `PRODUIT_DEFECTUEUX`, `GESTE_COMMERCIAL`, `ANNULATION_CLIENT`, `AUTRE` (IN § 4.3 règle 6) |
| `DUPLICATA` | `DEMANDE_CLIENT`, `ECHEC_IMPRESSION`, `CONTROLE`, `AUTRE` |
| `MOUVEMENT_ESPECES` | `APPORT_FOND`, `PRELEVEMENT_COFFRE`, `REMISE_BANQUE`, `DEPENSE`, `TRANSFERT`, `CORRECTION`, `AUTRE` |
| `PRIX_MODIFIE` | `ERREUR_ETIQUETTE`, `ALIGNEMENT_PRIX`, `PRODUIT_ABIME`, `AUTRE` |
| `REMISE` / `OFFERT` | `FIDELITE`, `GESTE_COMMERCIAL`, `PERSONNEL`, `PROMOTION_MANUELLE`, `AUTRE` |
| `LIGNE_SUPPRIMEE` / `VENTE_ABANDONNEE` | `ERREUR_SAISIE`, `CLIENT_RENONCE`, `RUPTURE`, `AUTRE` |
| `ECART_CAISSE` | `ERREUR_RENDU`, `ERREUR_COMPTAGE`, `INCONNU`, `AUTRE` |
| `TIROIR_SANS_VENTE` | `MONNAIE`, `CONTROLE`, `FOND`, `AUTRE` (IN § 6.4.3) |
| `AJUSTEMENT_STOCK` / `AJUSTEMENT_SOLDE` | `CASSE`, `PERTE`, `VOL`, `ERREUR`, `AUTRE` |

### 7.5 Gabarits par défaut

Un gabarit fiscal par document et par support (`TICKET`, `NOTE`, `PROVISOIRE`, `DUPLICATA`, `Z` en 58 et 80 mm ; `FACTURE`, `FACTURE_AVOIR` en PDF A4 ; `TICKET` en HTML courriel) et les gabarits non fiscaux (`X`, `BON_PREPARATION`, `RAPPORT_SESSION`, `CARTE_CADEAU`). Mention `INFORMATION` livrée : « Ticket de caisse disponible sur demande » (affichage près du lieu de paiement, LEG-TICKET-01).

### 7.6 Durées de conservation RGPD proposées [D-REF-10, à vérifier MV-09]

| Catégorie | Point de départ | Durée | Action | Fondement proposé |
|---|---|---|---|---|
| `CLIENT_PROSPECT` | dernière activité | 36 mois | effacer | intérêt légitime / consentement (pratique CNIL « gestion commerciale ») [à vérifier] |
| `CLIENT_ACTIF` | dernière activité | 36 mois | pseudonymiser | contrat |
| `CLIENT_FIDELITE` | dernière activité | 36 mois | effacer (solde de points annulé par mouvement `EXPIRATION` après information) | contrat |
| `CLIENT_PROFESSIONNEL` | fin de relation | 120 mois | archiver (factures : obligation légale) | obligation légale (C. com. L. 123-22, LPF L. 102 B) |
| `CONSENTEMENT` | retrait ou fin de relation | 60 mois | effacer | preuve [à vérifier] |
| `UTILISATEUR_IDENTITE` | départ du salarié | 60 mois | effacer (le `nom_affiche` reste dans le référentiel et les canons) | intérêt légitime [à vérifier] |
| `JOURNAL_CONNEXION` (technique, hors JET) | création | 12 mois | effacer | sécurité ; le JET, lui, est conservé 10 ans |
| `ADRESSE_ENVOI_JUSTIFICATIF` | envoi | 0 (non conservée en clair ; empreinte salée dans le canon, D-A11) | — | minimisation |
| `COMMANDE_WEB` | fin de commande | 120 mois (données de facturation) / 36 mois (le reste) | pseudonymiser | obligation légale / contrat |

---

## 8. Catalogue des paramètres

Liste **fermée** livrée dans `parametre_definition_constante` (`depuis_logiciel = 0.1.0`). « F » = fiscal (`PARAM_FISCAL_MODIFIE`, double validation, effet au jour métier suivant). Portées : A = assujetti, E = établissement, P = poste, S = site. Les valeurs par défaut reprennent les décisions citées ; elles sont **proposées** tant que la décision n'est pas tranchée.

| Clé | Type | F | Portées | Défaut | Contraintes / source |
|---|---|---|---|---|---|
| `journee.heure_coupure` | HEURE | F | E | `04:00` | interdit `[02:00, 03:00[` (CL § 5.1) |
| `cloture.z_auto` | BOOLEEN | F | E | vrai | D-CLO-01 |
| `cloture.heure_z_auto` | HEURE | F | E | = `journee.heure_coupure` | idem |
| `cloture.delai_report_z_auto_s` | DUREE_S | F | E | 900 | CL § 5.1 |
| `cloture.tentatives_report_z_auto` | ENTIER | F | E | 4 | CL § 5.1 |
| `cloture.echeance_etab` | HEURE | F | E | `12:00` (J+1) | D-CLO-02 |
| `cloture.rappel_z_manuel_s` | DUREE_S | F | E | 1800 | LNE exig. 6 |
| `cloture.impression_z` | BOOLEEN | | E, P | vrai | D-CLO-11 |
| `cloture.z_secours_auto` | BOOLEEN | F | E | vrai | D-CLO-03 |
| `seuil.remise_bp` | BP | F | E | 2000 | D-INA-06 |
| `seuil.correction_ttc` | CENTIMES | F | E | 15000 | D-INA-06 |
| `seuil.tiroir_sans_vente_session` | ENTIER | F | E | 5 | D-INA-06 |
| `seuil.echecs_connexion` | ENTIER | F | A | 5 | D-INA-06 |
| `seuil.ecart_caisse` | CENTIMES | F | E | 1000 | D-INA-06 |
| `seuil.duplicata_responsable_rang` | ENTIER | F | A | 2 | D-INA-06 |
| `seuil.prix_modifie_bp` | BP | F | E | 2000 | JET `PRIX_MODIFIE` en ALERTE au-delà [proposition] |
| `seuil.mouvement_especes` | CENTIMES | F | E | 50000 | JET `MOUVEMENT_ESPECES` en ALERTE au-delà [proposition] |
| `hors_ligne.alerte_s` | DUREE_S | F | E | 900 | D-STO-05 |
| `hors_ligne.alerte_longue_s` | DUREE_S | F | E | 86400 | D-STO-05 |
| `hors_ligne.blocage_z_s` | DUREE_S | F | E | 259200 | D-STO-05 (72 h sans Z imprimé) |
| `hors_ligne.cache_clients` | BOOLEEN | | E | faux | § 6.4 (minimisation) |
| `hors_ligne.cache_soldes` | BOOLEEN | | E | faux | D-MET-12 |
| `horloge.ecart_alerte_s` | DUREE_S | F | A | 300 | IN § 6.4.6 |
| `horloge.ecart_blocage_s` | DUREE_S | F | A | 600 | D-CLO-07 |
| `session.fond_obligatoire` | BOOLEEN | | E, P | vrai | F-SES-01 |
| `session.comptage_aveugle` | BOOLEEN | | E | vrai | le montant attendu n'est pas affiché avant le comptage [proposition] |
| `session.rappel_dernier_comptage` | BOOLEEN | | E | vrai | MET § 2.9 |
| `vente.delai_retour_jours` | ENTIER | | E | 30 | D-INA-05 |
| `vente.retour_sans_ticket` | ENUM | F | A | `INTERDIT` | seule valeur admise (D-INA-04) |
| `vente.ligne_libre` | BOOLEEN | | E, P | vrai | F-ENC-06 |
| `vente.quantite_max_milli` | ENTIER | | E | 999000 | garde-fou de saisie |
| `vente.montant_max_ticket` | CENTIMES | | E | 1000000 | garde-fou (confirmation au-delà) |
| `ticket.impression` | ENUM | | E, P | `SUR_DEMANDE` | `JAMAIS` / `SUR_DEMANDE` / `TOUJOURS` (LEG-TICKET-01) |
| `ticket.envoi_electronique` | BOOLEEN | | E | vrai | F-ENC-12 |
| `ticket.qr_verification` | BOOLEEN | | A | vrai | F-ENC-14 |
| `note.seuil_ttc` | CENTIMES | F | A | 2500 | LEG-TICKET-02 (V1, D-FON-01) |
| `impression.gabarit.ticket` … `impression.gabarit.z` | UUID | | E, P | gabarit `par_defaut` | une clé par document (`ticket`, `note`, `provisoire`, `facture`, `facture_avoir`, `duplicata`, `z`, `x`, `bon_avoir`, `carte_cadeau`, `bon_preparation`, `rapport_session`) ; gabarit fiscal ⇒ changement fiscal |
| `impression.copies_facture` | ENTIER | | E | 1 | |
| `afficheur.message_accueil` | TEXTE | | E, P | enseigne | ≤ 40 car. |
| `securite.verrouillage_inactivite_s` | DUREE_S | | E, P | 120 | F-SEC-03 |
| `securite.pin_longueur_min` | ENTIER | | A | 4 | 4..8 |
| `securite.pin_longueur_min_fiscal` | ENTIER | | A | 6 | ≥ `securite.pin_longueur_min` |
| `securite.verrouillage_compte_s` | DUREE_S | | A | 900 | après `seuil.echecs_connexion` |
| `securite.badge_seul_vente` | BOOLEEN | | E | vrai | badge seul admis pour `VENDRE` ; jamais pour un droit fiscal (D-MET-16) |
| `securite.second_facteur_backoffice` | ENUM | | A | `DROITS_FISCAUX` | `TOUS` / `DROITS_FISCAUX` (D-REF-06) |
| `securite.duree_session_backoffice_s` | DUREE_S | | A | 28800 | |
| `formation.autorisee` | BOOLEEN | | E, P | vrai | entrée toujours autorisée par un responsable (CL § 12.3) |
| `archive.mensuelle` | BOOLEEN | F | A | vrai | D-A13 |
| `archive.heure_lancement` | HEURE | | A | `05:00` | après la clôture d'établissement |
| `sync.agregation_sync_ok_s` | DUREE_S | | A | 3600 | D-INA-09 |
| `poste.retention_locale_mois` | ENTIER | | A | 13 | D-STO-11 ; purge locale seulement après accusé serveur (MS § 3.7) |
| `poste.reserve_disque_mo` | ENTIER | | A | 500 | D-STO-11 |
| `restauration.couverts_obligatoires` | BOOLEEN | | E | vrai | F-RES-01 |
| `restauration.envoi_auto_preparation` | BOOLEEN | | E | faux | |
| `stock.vente_hors_stock` | BOOLEEN | | E | vrai | la caisse ne bloque jamais une vente pour cause de stock hors ligne |
| `fidelite.programme_id` | UUID | | E | — | programme actif de l'établissement |
| `comptabilite.compte_attente_id` | UUID | | A | — | I-REF-21 |
| `locale.langues_actives` | JSON | | E | `["fr-FR"]` | traductions distribuées au poste |

*Révision 2 :* l'ancien paramètre `balance.prefixes_prix_integre` est **retiré** ; le décodage des codes de balance (préfixe, positions, nature, décimales) est porté par l'entité versionnée `regle_balance_version` de [schema-catalogue-prix.md](schema-catalogue-prix.md) § 5.4 (écart E-10, D-CAT-13).

**Non paramétrables** (compilés dans `tilo-domain` / `tilo-fiscal`, I-REF-19) : règles d'arrondi de la TVA et des remises (MET § 4, D-MET-21), format et compteurs de numérotation (D-INA-10), liste des événements JET, algorithmes cryptographiques (gouvernés par `fiscal.politique`), durée de conservation fiscale, mentions obligatoires des justificatifs, absence d'arrondi de caisse (D-CLO-06).

---

## 9. Matrice des permissions

### 9.1 Catalogue des droits (`droit_constante`, `catalogue_v = 1`)

Reprend MET § 2.2.2 et le complète (ajouts marqués +). **F** = droit fiscal (le rôle qui le contient est fiscal) ; **S** = sensible (hors plafond ou hors cas normal, il exige une autorisation ponctuelle d'un titulaire, MET § 2.2.4).

| Groupe | Droit | F | S | Objet |
|---|---|---|---|---|
| Vente | `VENDRE` | | | encaisser |
| | `LIGNE_LIBRE` + | | | article divers (F-ENC-06) |
| | `REMISE_LIGNE`, `REMISE_TICKET` | | S | au-delà du plafond du rôle |
| | `PRIX_MODIFIER` | | S | prix à la volée (JET `PRIX_MODIFIE`) |
| | `PRIX_LIBRE` | | | article à prix libre (CAT) |
| | `OFFRIR` | | S | ligne offerte (F-TAR-06) |
| | `VENTE_ABANDONNER` | | | abandon tracé |
| | `LIGNE_SUPPRIMER_APRES_ENVOI` | | S | après envoi en préparation |
| | `NOTE_EMETTRE` +, `FACTURE_EMETTRE` | | | justificatifs |
| Corrections | `CORRECTION` | F | S | annulation, retour, échange, avoir |
| | `RESPONSABLE` | F | | autoriser une correction hors journée, sur période close, de moyen de paiement ou au-delà du seuil |
| | `FACTURE_AVOIR` | F | S | facture d'avoir |
| Espèces, session | `SESSION_OUVRIR`, `SESSION_FERMER`, `COMPTAGE` | | | |
| | `MOUVEMENT_ESPECES` | | S | au-delà du plafond |
| | `TIROIR_OUVRIR` | | S | tiroir sans vente |
| Clôtures, justificatifs | `CLOTURE_Z` | F | | Z manuel |
| | `RAPPORT_X` | | | |
| | `DUPLICATA` | | S | à partir du rang `seuil.duplicata_responsable_rang` |
| Clients | `CLIENT_CONSULTER`, `CLIENT_GERER` | | | |
| | `CLIENT_DONNEES_PERSONNELLES` | | | voir coordonnées complètes |
| | `CLIENT_EFFACER`, `CLIENT_EXPORTER` + | | | droits RGPD (F-CLI-08) |
| | `COMPTE_CLIENT_CREDITER`, `CARTE_CADEAU_EMETTRE` | | | |
| | `SOLDE_AJUSTER` + | | S | ajustement motivé d'un solde (JET `SOLDE_AJUSTE`) |
| Restauration | `TABLE_OUVRIR`, `TABLE_TRANSFERER`, `ADDITION_PARTAGER`, `ENVOI_PREPARATION` | | | |
| | `COMMANDE_TRANSFERER_POSTE` + | | | D-MET-18 |
| Catalogue, stocks | `CATALOGUE_GERER`, `PRIX_GERER`, `STOCK_AJUSTER`, `INVENTAIRE_VALIDER`, `RECEPTION_VALIDER`, `FOURNISSEUR_GERER` | | | (CAT, MET § 2.13) |
| Paramétrage | `PARAM_GERER` | | | données non fiscales du référentiel |
| | `PERIPHERIQUE_GERER` +, `COMPTABILITE_GERER` +, `GABARIT_GERER` + | | | gabarit fiscal : passe par une proposition |
| | `PARAM_FISCAL_PROPOSER`, `PARAM_FISCAL_VALIDER` | F | | double validation (§ 1.5) |
| | `UTILISATEUR_GERER`, `DROITS_GERER` | F | | |
| | `POSTE_ENROLER` | F | | enrôlement, remplacement de source |
| | `SECURISATION_GERER` + | F | | TSA, destinations WORM, emplacements de clés (par proposition) |
| | `HEURE_CORRIGER` + | F | | confirmer `HEURE_CORRIGEE` |
| Archivage, contrôle | `LECTURE_FISCALE` | F | | consultation des enregistrements fiscaux et du JET |
| | `EXPORT_CONTROLE`, `EXPORT_COMPTABLE` | F | | |
| | `ARCHIVE_GERER`, `PURGE_PROPOSER`, `PURGE_VALIDER` | F | | |
| Technique | `FORMATION_ENTRER` | | | |
| | `FORMATION_AUTORISER` + | | | responsable qui autorise l'entrée en formation |
| | `INTERVENTION_TECHNIQUE` | F | | |
| | `BACKOFFICE_ACCES` + | | | connexion au back-office |
| Services | `SYNC_POSTE` +, `ARCHIVAGE_EXECUTER` + | | | comptes `SERVICE` seulement |

### 9.2 Rôles modèles × droits

Légende : ● accordé ; ◐ accordé dans la limite des plafonds du rôle (au-delà : autorisation ponctuelle) ; ○ seulement par autorisation ponctuelle d'un titulaire ; — refusé. CAI = caissier, SRV = serveur, RSP = responsable, GER = gérant, ADM = administrateur, CPT = comptable, CTL = contrôleur (administration fiscale), TEC = technicien, SVC = comptes de service.

| Droit | CAI | SRV | RSP | GER | ADM | CPT | CTL | TEC | SVC |
|---|---|---|---|---|---|---|---|---|---|
| `VENDRE`, `VENTE_ABANDONNER` | ● | ● | ● | ● | — | — | — | — | — |
| `LIGNE_LIBRE` | ● | ● | ● | ● | — | — | — | — | — |
| `REMISE_LIGNE`, `REMISE_TICKET` | ◐ (5 %) | ◐ (5 %) | ◐ (20 %) | ● | — | — | — | — | — |
| `PRIX_MODIFIER`, `OFFRIR` | ○ | ○ | ◐ | ● | — | — | — | — | — |
| `PRIX_LIBRE` | ● | ● | ● | ● | — | — | — | — | — |
| `LIGNE_SUPPRIMER_APRES_ENVOI` | ○ | ○ | ● | ● | — | — | — | — | — |
| `NOTE_EMETTRE`, `FACTURE_EMETTRE` | ● | ● | ● | ● | — | ● | — | — | — |
| `CORRECTION` | ○ | ○ | ◐ | ● | — | — | — | — | — |
| `RESPONSABLE` | — | — | ● | ● | — | — | — | — | — |
| `FACTURE_AVOIR` | — | — | ○ | ● | — | ● | — | — | — |
| `SESSION_OUVRIR`, `SESSION_FERMER`, `COMPTAGE` | ● | ● | ● | ● | — | — | — | — | — |
| `MOUVEMENT_ESPECES` | ○ | ○ | ◐ | ● | — | — | — | — | — |
| `TIROIR_OUVRIR` | ○ | ○ | ● | ● | — | — | — | — | — |
| `CLOTURE_Z` | — | — | ● | ● | — | — | — | — | — |
| `RAPPORT_X` | ● | ● | ● | ● | — | ● | — | — | — |
| `DUPLICATA` | ◐ (rang 1) | ◐ (rang 1) | ● | ● | — | ● | — | — | — |
| `CLIENT_CONSULTER`, `CLIENT_GERER` | ● | ● | ● | ● | — | ● | — | — | — |
| `CLIENT_DONNEES_PERSONNELLES` | — | — | ● | ● | — | ● | — | — | — |
| `CLIENT_EFFACER`, `CLIENT_EXPORTER` | — | — | — | ● | ● | — | — | — | — |
| `COMPTE_CLIENT_CREDITER`, `CARTE_CADEAU_EMETTRE` | ● | — | ● | ● | — | — | — | — | — |
| `SOLDE_AJUSTER` | — | — | ○ | ● | — | — | — | — | — |
| `TABLE_*`, `ADDITION_PARTAGER`, `ENVOI_PREPARATION` | ● | ● | ● | ● | — | — | — | — | — |
| `COMMANDE_TRANSFERER_POSTE` | — | ● | ● | ● | — | — | — | — | — |
| `CATALOGUE_GERER`, `PRIX_GERER` | — | — | — | ● | ● | — | — | — | — |
| `STOCK_AJUSTER`, `INVENTAIRE_VALIDER`, `RECEPTION_VALIDER`, `FOURNISSEUR_GERER` | — | — | ● | ● | — | — | — | — | — |
| `PARAM_GERER`, `PERIPHERIQUE_GERER`, `GABARIT_GERER` | — | — | — | ● | ● | — | — | ● (en intervention) | — |
| `COMPTABILITE_GERER` | — | — | — | ● | ● | ● | — | — | — |
| `PARAM_FISCAL_PROPOSER` | — | — | — | ● | ● | ● | — | — | — |
| `PARAM_FISCAL_VALIDER` | — | — | — | ● | ● | — | — | — | — |
| `UTILISATEUR_GERER`, `DROITS_GERER` | — | — | — | ● (portée établissement) | ● | — | — | — | — |
| `POSTE_ENROLER` | — | — | — | ● | ● | — | — | ● (en intervention) | — |
| `SECURISATION_GERER` | — | — | — | — | ● | — | — | — | — |
| `HEURE_CORRIGER` | — | — | ● | ● | ● | — | — | — | — |
| `LECTURE_FISCALE` | — | — | ● (établissement) | ● | ● | ● | ● | — | — |
| `EXPORT_CONTROLE` | — | — | — | ● | ● | ● | ● | — | — |
| `EXPORT_COMPTABLE` | — | — | — | ● | — | ● | — | — | — |
| `ARCHIVE_GERER`, `PURGE_PROPOSER` | — | — | — | — | ● | — | — | — | — |
| `PURGE_VALIDER` | — | — | — | ● | ● | — | — | — | — |
| `FORMATION_ENTRER` | ● | ● | ● | ● | — | — | — | — | — |
| `FORMATION_AUTORISER` | — | — | ● | ● | — | — | — | — | — |
| `INTERVENTION_TECHNIQUE` | — | — | — | — | — | — | — | ● | — |
| `BACKOFFICE_ACCES` | — | — | ● | ● | ● | ● | ● | ● | — |
| `SYNC_POSTE`, `ARCHIVAGE_EXECUTER` | — | — | — | — | — | — | — | — | ● |

Règles transverses :
1. **Séparation des tâches** (I-REF-10) : le proposant d'un paramètre fiscal ne le valide pas ; `PURGE_PROPOSER` et `PURGE_VALIDER` sont exercés par deux personnes ; un utilisateur ne modifie jamais ses propres attributions ; l'administrateur (ADM) n'encaisse pas (ses actions de paramétrage ne se mêlent pas aux ventes).
2. **Autorisation ponctuelle** : valable pour **une** action ; le responsable s'authentifie par PIN (ou badge + PIN) sur le poste ; `responsable ≠ operateur` ; les deux identités sont recopiées dans le canon ou le JET (MET § 2.2.4).
3. **Contrôleur** (CTL) : lecture seule, aucune donnée personnelle hors `nom_affiche`, compte à durée limitée (`expire_le`), créé à la demande de l'administration (TECH-ACCES-01) ; ses consultations et exports sont tracés (`CONNEXION`, `EXPORT`).
4. **Technicien** (TEC) : droits actifs seulement entre deux JET `INTERVENTION_TECHNIQUE` `DEBUT` / `FIN` ; jamais de droit de vente ni de correction.
5. **Comptes de service** (SVC) : pas d'authentification interactive ; certificat client mTLS (ML-KEM-1024 pour l'échange de clés, ADR 0001) ou jeton lié à un certificat ; aucun droit de vente.

### 9.3 Authentification par contexte

| Contexte | Moyen principal | Droit fiscal ou autorisation ponctuelle | Hors ligne |
|---|---|---|---|
| Poste de caisse | PIN (4-8 chiffres) ou badge | badge + PIN, ou PIN de longueur ≥ `securite.pin_longueur_min_fiscal` | cache chiffré des vérificateurs (§ 6.4), limité aux utilisateurs attribués à l'établissement |
| Changement rapide d'opérateur | badge ou PIN | — | idem |
| Back-office | mot de passe (Argon2id) | + second facteur (D-REF-06) | sans objet |
| Comptes de service | mTLS (certificat client) | — | — |
| Contrôleur | mot de passe à usage limité + second facteur | lecture seule | — |

---

## 10. Versionnement, réplication, recopie, JET : matrice par domaine

« Répl. » : ce que le poste reçoit (portée). « Recopié » : valeurs copiées dans un enregistrement scellé (sans dépendance au référentiel pour la vérification à 10 ans). « Cité » : identifiant + version (+ hash). Chaîne : A = `SRV-A`, E = `SRV-<etab>`, P = poste.

| Table | Ajout seul / versionné | Répl. poste | Recopié dans | Cité dans | JET émis (domaine) | Effet |
|---|---|---|---|---|---|---|
| `assujetti_version` | oui | oui | `TICKET.etablissement.siren` (+ `raison_sociale`, `tva_intracom`, mention de franchise [D-REF-08]) ; `FACTURE` : toutes les mentions légales ; `CLOTURE` : SIREN, `mise_en_service` | — | `PARAM_FISCAL_MODIFIE` (`ETABLISSEMENT`), A | J+1 |
| `etablissement_version` | oui | le sien | `TICKET.etablissement{siret, nom, adresse}`, Z, factures ; fuseau → `tz_min` | — | `PARAM_FISCAL_MODIFIE` (`ETABLISSEMENT`), E | J+1 |
| `poste_version` | oui | ceux de l'établissement | `poste{source_id, libelle}` | — | `PARAM_FISCAL_MODIFIE` (`POSTE`), E ; enrôlement : `CLE_ENROLEMENT` ; remplacement : `SOURCE_REMPLACEE` | J+1 |
| `site_web_version` | oui | non (serveur) | `poste{source_id, libelle}` des tickets `WEB-*` | — | `PARAM_FISCAL_MODIFIE` (`POSTE`), E | J+1 |
| `justification_version` | oui | oui | mention de certification imprimée (rendue) | `VERSION_LOGICIEL.justification_ref` | `PARAM_FISCAL_MODIFIE` (`SECURISATION`), A | J+1 |
| `exercice_version` (CL) | oui | oui | `CLOTURE.exercice_id`, bornes | — | `PARAM_FISCAL_MODIFIE` + `EXERCICE_DEFINI`, A | J+1 |
| `utilisateur_version` | oui | attribués à l'établissement | `operateur{id, nom_affiche}`, `responsable{…}` | `CONNEXION` | `PARAM_MODIFIE` (`UTILISATEUR`), A | immédiat |
| `metier.utilisateur_identite` | non (C) | **non** | jamais | — | `DONNEES_PERSONNELLES_EFFACEES` à l'effacement | — |
| `role_version` | oui | oui | non | `CONNEXION.role_effectif` | `PARAM_(FISCAL_)MODIFIE` (`DROITS`), A | immédiat / J+1 si fiscal |
| `attribution_role_version` | oui | portée du poste | non | — | idem, A ou E | idem |
| `technique.credential` | non (C) | cache chiffré | jamais | — | `SECRET_UTILISATEUR_MODIFIE` (sans valeur), `COMPTE_VERROUILLE` | immédiat |
| `proposition`, `proposition_decision` | ajout seul | non | — | `PARAM_FISCAL_MODIFIE.validateurs` | (porté par le JET de la version) | — |
| `moyen_paiement_version` | oui | ceux du poste | `reglements[].moyen` (code) ; libellé [D-REF-08] ; axe `MOYEN` du Z | — | `PARAM_MODIFIE` (`MOYEN_PAIEMENT`), A | immédiat ; retrait J+1 |
| `emetteur_titre_version`, `type_carte_version` | oui | oui | non | `instrument_id` (D-MET-05) | `PARAM_MODIFIE` (`MOYEN_PAIEMENT`), A | immédiat |
| `fond_caisse_version` | oui | le sien | non (le fond **compté** est dans `SESSION_OUVERTURE`) | — | `PARAM_MODIFIE` (`PARAMETRE`), E | immédiat |
| `denomination_constante` | migration | oui | détail par coupure dans `SESSION_*` / `COMPTAGE` | — | `MIGRATION_SCHEMA` | — |
| `metier.carte_cadeau`, `bon`, `compte_client` (+ mouvements) | journaux ajout seul (C) | caches indicatifs | n° / `instrument_id` dans `reglements[]` | chaque mouvement cite son enregistrement fiscal | `SOLDE_AJUSTE` (ajustement) | — |
| `groupe_client_version`, `programme_fidelite_version` | oui | oui | non (la liste de prix et la remise appliquées sont recopiées par CAT) | — | `PARAM_MODIFIE` (`PRIX`), A | immédiat |
| `politique_retention_version` | oui | non | — | — | `PARAM_MODIFIE` (`PARAMETRE`), A | immédiat |
| `metier.client` et annexes | non (C, RGPD) | extrait facultatif | `client_ref` (pseudonyme) ; `FACTURE` : identification B2B et adresse | — | `DONNEES_PERSONNELLES_EFFACEES` | — |
| `metier.fournisseur`, `entrepot`, `emplacement` | non (C) | non | non | mouvements de stock | aucun | — |
| `salle_version`, `table_version` | oui | établissement | `table`, `couverts` [D-MET-05] | — | `PARAM_MODIFIE` (`PARAMETRE`), E | immédiat |
| `poste_preparation_version`, `routage_preparation_version`, `course_version` | oui | établissement | non | — | `PARAM_MODIFIE` (`PARAMETRE`), E | immédiat |
| `motif_version` | oui | oui | `motif_code` + texte (corrections, duplicata, espèces, prix modifié, remise, écart) | — | `PARAM_FISCAL_MODIFIE` (`PARAMETRE`), A | J+1 |
| `peripherique_version`, `affectation_materiel_version` | oui | ceux du poste | non | `PERIPHERIQUE_ERREUR` | `PARAM_MODIFIE` (`POSTE_LOCAL`), E (ou P si local) | immédiat |
| `terminal_paiement_version` | oui | ceux du poste | non | `PAIEMENT_TENTATIVE.terminal_ref` | idem | immédiat |
| `gabarit_version` | oui | ceux du poste | non (le contenu vient du canon) | `IMPRESSION.gabarit{id, version, hash}` (D-MET-14) | `PARAM_(FISCAL_)MODIFIE` (`PARAMETRE`), A | J+1 si fiscal |
| `mention_version` | oui | portée du poste | texte imprimé (rendu) | via gabarit | idem | J+1 si légale |
| `ressource_version` | oui | celles citées | non | `sha512` via gabarit | `PARAM_MODIFIE` (`PARAMETRE`), A | immédiat |
| `parametre_version` | oui | portée du poste | non ; les effets (seuils, heure de coupure) se lisent dans les canons (`declenchement`, `responsable`…) | `referentiel_hash` de `SESSION_OUVERTE` | selon `fiscal` (`PARAMETRE`), A ou E | J+1 si fiscal |
| `compte_comptable_version`, `journal_comptable_version`, `regle_ventilation_version` | oui | non | non | hash du plan cité par `EXPORT` (D-MET-22) | `PARAM_MODIFIE` (`PARAMETRE`), A | immédiat (exports futurs) |
| `emplacement_cle_version` | oui | celui du poste (référence seule) | non | `key_id` dans chaque signature (MS § 3.3) | `PARAM_FISCAL_MODIFIE` (`SECURISATION`), A ; `CLE_*` | J+1 |
| `tsa_version`, `destination_archive_version` | oui | non | non | jetons d'horodatage et dépôts (`ARCHIVE_DEPOSEE`) | `PARAM_FISCAL_MODIFIE` (`SECURISATION`), A | J+1 |
| `traduction_version` | oui | langues actives | non (le canon porte le libellé français) | — | `PARAM_MODIFIE` (domaine de l'objet) | immédiat |
| `jeu`, `jeu_livraison` | ajout seul | — | — | `REFERENTIEL_APPLIQUE.hash_jeu` | `REFERENTIEL_APPLIQUE` (P) | — |

---

## 11. Invariants I-REF

Vérifiés **à l'écriture** (trigger ou contrôle Rust de `tilo-referentiel`), **à l'application** sur le poste, et par la **tâche périodique** du serveur (quotidienne et avant chaque clôture d'exercice et archive) ; tout écart non bloqué à l'écriture produit `ANOMALIE_INTEGRITE {nature: INVARIANT, invariant_id}` (catalogue IN § 6.4.9).

| ID | Invariant | Où |
|---|---|---|
| I-REF-01 | Tout objet versionné existe dans `referentiel.objet` avec le domaine de sa table ; toute référence croisée pointe vers un objet existant | trigger `verifier_objet`, FK |
| I-REF-02 | Les codes figés (établissement, poste, site, moyen, motif, rôle, clé de paramètre, numéro de compte, code de journal…) sont identiques dans toutes les versions et uniques ; un code retiré n'est jamais réattribué | trigger `colonnes_figees`, index uniques partiels |
| I-REF-03 | Le SIREN de l'assujetti est figé et égal à `fiscal.source.siren` de toutes les sources ; les 9 premiers chiffres de chaque SIRET sont ce SIREN ; un SIRET est figé (autre SIRET = autre établissement) | CHECK, trigger, tâche |
| I-REF-04 | `hash_contenu` de chaque version est égal au SHA-512 de la sérialisation canonique recalculée depuis ses colonnes ; le JET `PARAM_*` cité porte ce même hash (ou le contient dans `membres`) | Rust à l'écriture, `exiger_jet`, tâche |
| I-REF-05 | Toute version fiscale porte `effet_au`, un `valideur ≠ auteur` et une proposition validée par ce valideur pour ce même hash | trigger `exiger_double_validation` |
| I-REF-06 | Un poste a au plus une source réelle active, du même établissement ; un changement de source active désigne une source dont la genèse cite la précédente (MS § 6.5) | trigger, tâche |
| I-REF-07 | Une version fiscale validée le jour métier J a `effet_au ≥ J + 1` dans le fuseau et selon l'heure de coupure de l'établissement ; aucune donnée fiscale ne change pendant une journée ouverte ; les versions futures validées sont distribuées avant leur date d'effet | Rust, tâche |
| I-REF-08 | Sur le poste, la racine Merkle des `hash_contenu` du cache `referentiel.db` égale le `jeu_hash` du dernier `REFERENTIEL_APPLIQUE`, lui-même recalculé depuis `ref_version` ; un jeu dont la racine ne se recalcule pas est refusé | poste (ouverture, application) |
| I-REF-09 | Aucun secret (PIN, mot de passe, graine, PIN de HSM, clé d'API) ni aucune donnée d'identité civile n'est présent dans `referentiel.*`, dans `ref_version` ni dans un canon ; l'identifiant brut d'un badge n'est stocké nulle part | CHECK (listes de clés interdites), revue, test de propriétés |
| I-REF-10 | Séparation des tâches : nul ne valide sa propre proposition, ne s'attribue un rôle, ne valide sa propre purge ; le valideur détient `PARAM_FISCAL_VALIDER` à la date de la décision | triggers, Rust, tâche |
| I-REF-11 | Les droits d'un rôle appartiennent au catalogue, triés sans doublon ; `fiscal` du rôle est vrai ssi il contient un droit fiscal ; `SYS_CONTROLEUR` n'est jamais modifié | trigger `verifier_role` |
| I-REF-12 | Seuls les moyens de famille `ESPECES` autorisent le rendu ; `ESPECES`, `AVOIR_EMIS` et `AVOIR_UTILISE` existent et ne sont jamais retirés tant qu'une source est active | CHECK, Rust |
| I-REF-13 | Un code de motif n'est jamais supprimé ; un motif réservé n'est jamais inactif ; un motif cité par un canon non archivé reste lisible | CHECK, tâche |
| I-REF-14 | Pour un poste et un usage `TICKET` ou `TIROIR`, au plus une affectation active `PRINCIPAL` ; poste et matériel appartiennent au même établissement | trigger différé, tâche |
| I-REF-15 | Le contenu de `denomination_constante` est identique à la table compilée dans `tilo-domain` | démarrage (empreinte) |
| I-REF-16 | Au démarrage d'une version logicielle, une `justification_version` active couvre sa version majeure ; sinon `VERSION_LOGICIEL` est émis en ALERTE et la mention de certification n'est pas imprimée | démarrage |
| I-REF-17 | Un gabarit fiscal contient tous les blocs obligatoires de son document ; les mentions obligatoires sont générées par le code depuis le canon, jamais depuis un texte libre | Rust (validation du gabarit), test |
| I-REF-18 | Tout justificatif fiscal est en français ; le libellé recopié dans un canon est le libellé français de la version de l'objet, jamais une traduction | CHECK gabarit, Rust |
| I-REF-19 | Les clés de paramètres appartiennent à la liste fermée ; `fiscal` et la portée d'un paramètre sont ceux de sa définition ; arrondis, numérotation, algorithmes et durée de conservation fiscale ne sont pas paramétrables | trigger `verifier_parametre`, absence de clé |
| I-REF-20 | Aucune purge RGPD ne touche `fiscal.*`, `referentiel.*`, `ref_version` ni les canons ; elle n'agit que sur la catégorie C et le `client_ref` recopié reste un pseudonyme | rôle `caisse_rgpd` limité, test de chaos |
| I-REF-21 | Toute clé (taux, moyen, catégorie, motif) apparaissant dans une clôture J exportée a une règle de ventilation applicable ; à défaut, l'écriture va au compte d'attente et une alerte est émise | génération d'export |
| I-REF-22 | À tout instant : au moins une destination d'archive active de type WORM en mode `COMPLIANCE` avec rétention ≥ 10 ans, et au moins une TSA active acceptant SHA-512 (deux recommandées, D-STO-07) | Rust (refus du retrait), tâche |
| I-REF-23 | Tout mouvement financier d'une carte, d'un bon, d'un compte client ou de points cite un enregistrement fiscal ; `solde_apres` est chaîné et la somme des mouvements est cohérente avec les montants des enregistrements cités | triggers `verifier_mouvement`, tâche (MET § 2.7.6) |
| I-REF-24 | Le mode formation n'écrit jamais dans `referentiel.*` ni dans le `metier` réel ; un site web ne vend jamais en formation | type `Mode` (MET § 6.3), test |
| I-REF-25 | Un objet cité par un enregistrement fiscal n'est jamais supprimé : il ne peut que passer à `actif = false` ; ses versions restent consultables pendant toute la conservation | triggers d'interdiction |
| I-REF-26 | Le JET `PARAM_*` d'une version est scellé dans la chaîne de la portée de l'objet (§ 1.6) | Rust, tâche |
| I-REF-27 | Un poste n'ouvre pas de session tant que la liste de contrôle du § 13 (partie bloquante) n'est pas satisfaite pour lui (`referentiel.pret_a_vendre(poste_id)` côté serveur, contrôle identique côté poste) | poste, serveur |

---

## 12. Décisions ouvertes D-REF

Lot (DO § 4) : 1 = avant de figer le noyau fiscal / `canon_v = 1` ; 2 = avant le premier poste fonctionnel ; 3 = avant production.

| ID | Intitulé | Options | Recommandation | Impact | Lot | Liens |
|---|---|---|---|---|---|---|
| **D-REF-01** | Identité civile des utilisateurs | a) hors référentiel, dans `metier.utilisateur_identite` (mutable, effaçable) ; le référentiel ne garde que `nom_affiche` ; b) dans `utilisateur_version` (MET § 2.2.1), pseudonymisation des versions futures | **a)** : supprime la tension entre versions immuables et droit à l'effacement (D-MET-15) ; généraliser `DONNEES_CLIENT_EFFACEES` en `DONNEES_PERSONNELLES_EFFACEES` (D-MET-19) | RGPD, C | 2 | D-MET-15, D-STO-09, D-MET-19 |
| **D-REF-02** | Lecture du référentiel sur le poste | a) cache typé dérivé `referentiel.db`, vérifié contre `ref_version` (Merkle) ; b) tables typées en ajout seul dans le fichier fiscal ; c) lecture directe du JSON de `ref_version` | **a)** : performances, migrations du cache sans toucher au fichier fiscal, preuve inchangée | S, P | 2 | MS § 3.7 |
| **D-REF-03** | Nouvelle valeur de domaine JET `SECURISATION` (TSA, destinations WORM, emplacements de clés, justification) | a) ajouter la valeur au champ `domaine` (catalogue `code_v = 1` non encore figé) ; b) réutiliser `PARAMETRE` | **a)** : lisibilité du contrôle (changements touchant les critères de sécurisation et d'archivage) | C | 1 | IN § 2.3, D-INA-02, D-CERT-02 |
| **D-REF-04** | Registre `referentiel.objet` | a) registre unique + FK ; b) aucune FK (contrôle applicatif seul) | **a)** | S | 2 | — |
| **D-REF-05** | Forme des tables de versions | a) colonnes typées + `extensions` JSONB (ce document) ; b) colonnes extraites minimales + `contenu` JSONB (MS § 3.6, `article_version`) | **a)** pour le référentiel hors catalogue ; CAT choisit pour le catalogue ; le `hash_contenu` est calculé de la même façon dans les deux cas | S, P | 2 | MS § 3.6, CAT |
| **D-REF-06** | Second facteur du back-office | a) WebAuthn (clés d'accès) : exige un addendum à l'ADR 0001, les authentificateurs courants signant en ECDSA P-256 (algorithme interdit pour l'intégrité, mais ici hors champ : authentification d'une session, sans valeur probante) ; b) TOTP RFC 6238 avec HMAC-SHA-512 (peu d'applications l'honorent) ; c) aucun | **a)** obligatoire pour les titulaires de droits fiscaux, avec addendum ADR 0001 groupé avec D-INA-08 ; b) en repli | S | 2 | ADR 0001, D-INA-08 |
| **D-REF-07** | Stockage de l'identifiant de badge | a) index HMAC-SHA-512 sous clé serveur (poste : clé dérivée HKDF-SHA-512) ; b) Argon2id (recherche impossible sans balayage) ; c) en clair | **a)** ; badge + PIN pour tout droit fiscal | S, RGPD | 2 | D-MET-16 |
| **D-REF-08** | Recopie complémentaire dans le canon `TICKET` : `raison_sociale`, `tva_intracom`, mention de régime (franchise), libellé du moyen de paiement | a) recopier ; b) ne recopier que les codes | **a)** : autoportance du justificatif à 10 ans sans référentiel ; volume négligeable | C (canon) | 1 | D-MET-05, D-CERT-02, MS § 3.4.1 |
| **D-REF-09** | Rôles livrés | a) modèles copiables, seuls les plafonds modifiables en place, `SYS_CONTROLEUR` figé ; b) rôles entièrement libres ; c) rôles figés | **a)** | S, C | 2 | F-SEC-01, F-SEC-05 |
| **D-REF-10** | Durées de conservation RGPD par défaut et rôle de purge | valeurs du § 7.6 ; rôle `caisse_rgpd` dédié | **valeurs proposées**, à valider par le DPO | RGPD | 3 | MV-09, D-MET-15 |
| **D-REF-11** | Personnalisation des gabarits | a) blocs libres seulement, blocs obligatoires générés ; b) gabarit entièrement libre | **a)** | C | 2 | D-MET-14, LNE exig. 9 |
| **D-REF-12** | Ajustement local des périphériques sur le poste | a) ajustement local tracé (`POSTE_LOCAL`, chaîne du poste), remonté, puis version maître créée par le serveur ; b) configuration uniquement au back-office | **a)** (dépannage hors ligne) | exploitation | 2 | IN § 2.3 |
| **D-REF-13** | Statut des motifs | a) fiscaux (J+1, double validation) car recopiés ; b) non fiscaux, la recopie du code et du texte suffisant | **a)** pour les familles `CORRECTION`, `MOUVEMENT_ESPECES`, `TIROIR_SANS_VENTE`, `DUPLICATA`, `PRIX_MODIFIE` ; **b)** acceptable pour `AJUSTEMENT_STOCK` (hors fiscal) | C | 2 | MET § 2.0.3 |
| **D-REF-14** | JET des imports en lot | a) un JET `PARAM_*` de lot (`membres[]` + racine Merkle), `exiger_jet` étendu ; b) un JET par version | **a)** au-delà de 20 versions ; b) sinon | C, volume | 2 | MV-07, MET § 2.18 |
| **D-REF-15** | Propriétaire de la table des unités | a) CAT ; b) constante `unite_constante` de ce document | **a)** si CAT la définit, sinon b) | — | 2 | CAT |
| **D-REF-16** | Amorçage : double validation lors de la toute première installation (un seul administrateur) | a) deux administrateurs exigés dès l'installation ; b) second valideur = représentant de l'éditeur en `INTERVENTION_TECHNIQUE` ; c) validation différée de 24 h par le même administrateur, tracée | **a)** par défaut, **b)** en repli (petits commerces) ; jamais c) | C | 2 | D-STO-10, D-CERT-04 |
| **D-REF-17** | Clé de `exercice_version` | a) conserver la clé `(siren, exercice_id)` de CL § 14.1 (exception à I-REF-01) ; b) passer à `exercice_id UUID` + registre | **a)** (aucun bénéfice à changer, la table est fiscale et stable) | — | 2 | CL § 14.1 |

---

## 13. Liste de contrôle : données nécessaires au démarrage d'un établissement

Données minimales à saisir **avant la première vente**. « B » = bloquant (I-REF-27 : le poste refuse d'ouvrir une session) ; « R » = recommandé ; « O » = optionnel selon l'activité. L'assistant de mise en service (F-ADM-01) suit cet ordre ; chaque étape produit les JET indiqués.

### 13.1 Entreprise et sécurisation (une fois par assujetti)

| # | Donnée | Table | Niv. | Contrôle / JET |
|---|---|---|---|---|
| 1 | Deux administrateurs nominatifs distincts (double validation) | `utilisateur_version`, `attribution_role_version`, `technique.credential` | B | D-REF-16 ; `PARAM_MODIFIE`, `SECRET_UTILISATEUR_MODIFIE` |
| 2 | Assujetti : SIREN, raison sociale, forme juridique, capital, RCS/RM, NAF, TVA intracommunautaire, régime de TVA, adresse du siège, date de mise en service | `assujetti_version` | B | Luhn, cohérence TVA/SIREN ; `PARAM_FISCAL_MODIFIE` |
| 3 | Exercice en cours (dates de début et de fin) | `exercice_version` | B | fin de mois (D-CLO-08) ; `EXERCICE_DEFINI` |
| 4 | Justification du logiciel (certificat ou attestation, version majeure couverte) | `justification_version` | B | I-REF-16 |
| 5 | PKI : racines et AC, politique cryptographique initiale (`POL-FR-…`) | `fiscal.certificat`, `fiscal.politique` (MS) | B | cérémonie (MS § 5.2) ; `CRYPTO_POLITIQUE` |
| 6 | Emplacements des clés serveur (HSM / repli) | `emplacement_cle_version` | B | aucune valeur secrète ; `CLE_ENROLEMENT` des sources serveur `SRV-A`, `SRV-<etab>` |
| 7 | Deux TSA (SHA-512) | `tsa_version` | B (au moins une) | I-REF-22 |
| 8 | Destination(s) d'archive WORM, rétention ≥ 10 ans | `destination_archive_version` | B | I-REF-22 ; test d'écriture et de verrou |
| 9 | Rôles (modèles livrés ou adaptés) et plafonds | `role_version` | B | I-REF-11 |
| 10 | Paramètres de portée assujetti (seuils de connexion, duplicata, horloge) | `parametre_version` | R (défauts livrés) | — |
| 11 | Mentions de facture (conditions de paiement, pénalités, indemnité forfaitaire) | `assujetti_version.conditions_facture` | B si factures émises | MV-06 |
| 12 | Plan de correspondance comptable (comptes, journaux, règles) | D10 | R (avant le premier export) | I-REF-21 |
| 13 | Politiques de conservation RGPD | `politique_retention_version` | R (défauts livrés) | D-REF-10 |

### 13.2 Établissement

| # | Donnée | Table | Niv. | Contrôle / JET |
|---|---|---|---|---|
| 14 | Établissement : code, SIRET, enseigne, adresse, territoire de TVA, fuseau, langue, date d'ouverture | `etablissement_version` | B | SIRET ↔ SIREN ; `PARAM_FISCAL_MODIFIE` ; source `SRV-<etab>` enrôlée |
| 15 | Heure de coupure, Z automatique et son heure, échéance de clôture d'établissement | `parametre_version` (CL § 5.1) | B (défauts livrés, à confirmer) | interdit `[02:00, 03:00[` |
| 16 | Taux et règles de TVA du territoire | CAT | B | CAT |
| 17 | Catalogue minimal (au moins un article actif avec libellé, prix, classe fiscale) et liste de prix par défaut | CAT | B | CAT |
| 18 | Moyens de paiement actifs (au moins `ESPECES` ou `CB` ; `AVOIR_EMIS`/`AVOIR_UTILISE` présents) | `moyen_paiement_version` | B | I-REF-12 |
| 19 | Motifs (réservés livrés ; ajouts éventuels) | `motif_version` | B (livrés) | I-REF-13 |
| 20 | Gabarits : ticket, duplicata, Z (et facture si factures) ; logo et mentions commerciales | `gabarit_version`, `mention_version`, `ressource_version` | B (défauts livrés) | I-REF-17 ; mention « ticket sur demande » |
| 21 | Utilisateurs de l'établissement (caissiers, responsables) avec rôle et PIN ; au moins un titulaire de `CLOTURE_Z` et un de `RESPONSABLE` | D2 | B | `SECRET_UTILISATEUR_MODIFIE` |
| 22 | Entrepôt par défaut | `metier.entrepot` | O (si stocks) | — |
| 23 | Groupes de clients, programme de fidélité | D4 | O | — |
| 24 | Salles, tables, postes de préparation, routage, suites | D6 | O (restauration : B pour le profil `RESTAURATION`) | — |
| 25 | Émetteurs de titres-restaurant, types de cartes cadeaux | D3 | O | — |

### 13.3 Chaque poste

| # | Donnée | Table | Niv. | Contrôle / JET |
|---|---|---|---|---|
| 26 | Fiche du poste : code, libellé, profil, moyens acceptés, liste de prix | `poste_version` | B | `PARAM_FISCAL_MODIFIE` |
| 27 | Enrôlement : source `P-<etab>-<poste>`, clés ML-DSA-87 + ECDSA P-384 (deux PKI), source formation `F-…` | `fiscal.source`, `fiscal.certificat`, `emplacement_cle_version` | B | `CLE_ENROLEMENT` ; genèse |
| 28 | Imprimante ticket et tiroir (affectation `PRINCIPAL`), afficheur, lecteur | D7 | B pour l'imprimante si `ticket.impression ≠ JAMAIS` et pas d'envoi électronique ; R sinon | I-REF-14 ; test d'impression (non fiscal) |
| 29 | TPE (mode autonome par défaut) | `terminal_paiement_version` | O | — |
| 30 | Balance approuvée | `peripherique_version` | O (vente au poids : B) | n° d'approbation (MV-03) |
| 31 | Fond de caisse par défaut | `fond_caisse_version` | R | — |
| 32 | Jeu de référentiel reçu et appliqué | `ref_jeu` / `referentiel.db` | B | `REFERENTIEL_APPLIQUE` ; I-REF-08 |
| 33 | Vérifications techniques : heure (écart < `horloge.ecart_alerte_s`), intégrité au démarrage, espace disque, synchronisation initiale | — | B | `DEMARRAGE`, `VERIFICATION_INTEGRITE` ; `HORLOGE_ANOMALIE` sinon |
| 34 | Essai complet en **mode formation** (vente, annulation, Z formation) avant la première vente réelle | base formation | R | `ENTREE_ECOLE` / `SORTIE_ECOLE` |

La fonction `referentiel.pret_a_vendre(poste_id, date_metier)` renvoie la liste des éléments bloquants manquants (codes 1 à 33 ci-dessus) ; le back-office l'affiche, le poste exécute le même contrôle sur son cache avant d'autoriser `SESSION_OUVERTURE`.

---

## 14. Points à vérifier et impacts sur les autres documents

### 14.1 Points [à vérifier]

| # | Point | Qui / comment | Lien |
|---|---|---|---|
| RV-01 | Mentions obligatoires des factures B2B (forme, capital, RCS, pénalités, indemnité forfaitaire, option sur les débits, catégorie d'opération et adresse de livraison exigées par la facturation électronique) | CGI art. 242 nonies A ann. II, C. com. L. 441-9 ; expert-comptable | MV-06, § 4.1 |
| RV-02 | Mention exacte de la franchise en base de TVA | CGI art. 293 B | MV-06 |
| RV-03 | Durées de conservation RGPD (prospects, clients, consentements, identité des salariés) | CNIL (référentiel gestion commerciale), DPO | D-REF-10, MV-09 |
| RV-04 | Exigence de métrologie légale pour la balance et données à conserver (n° d'approbation, vérification périodique) | DGCCRF / métrologie légale | MV-03, D-FON-02 |
| RV-05 | Paramètres de connexion Caisse-AP (version, identifiants exigés) avant de figer `terminal_paiement_version` | spécification Caisse-AP (D-TPE-02) | § 4.7 |
| RV-06 | Acceptation par le certificateur : motifs à J+1, JET de lot pour les imports, valeur de domaine `SECURISATION` | certificateur (D-CERT-02) | D-REF-03, D-REF-13, D-REF-14 |
| RV-07 | Usage de WebAuthn (ECDSA P-256) pour l'authentification du back-office au regard de l'ADR 0001 | ADR 0001, addendum | D-REF-06 |
| RV-08 | Liste et taux des territoires de TVA (Corse, DOM) utilisés par `territoire_tva` | CGI, BOFiP (via CAT) | MV-05 |
| RV-09 | Fonction `normalize(text, NFC)` et opérateur JSONB « point d'interrogation-barre » (`?` suivi de la barre verticale) dans un `CHECK` ; `LIKE … INCLUDING CONSTRAINTS` sur une table modèle portant un trigger | essai sur PostgreSQL 18 | § 5 |

### 14.2 Impacts sur les autres documents (à reporter par leurs responsables)

| Document | Impact |
|---|---|
| MS § 3.5 règle 8 et § 3.6 | Liste des tables de versions complétée (§ 2) ; la ligne « idem » de MS § 3.6 est remplacée par les définitions du § 5 pour les tables non catalogue ; ajout des schémas `metier` et du registre `referentiel.objet` ; extension de `exiger_jet()` aux JET de lot |
| MS § 3.7 | Ajout du fichier dérivé `referentiel.db` et des caches `technique.db` (§ 6) ; `ref_version` / `ref_jeu` inchangées |
| IN § 2.3 | Valeur de domaine `SECURISATION` (D-REF-03) ; motifs, gabarits fiscaux, justification et sécurisation en `PARAM_FISCAL_MODIFIE` |
| IN § 3.2 | Rôles PostgreSQL `caisse_metier` (MV-11) et `caisse_rgpd` (§ 5.18) |
| IN § 6.4 (`code_v = 2`) | `DONNEES_PERSONNELLES_EFFACEES` (généralise `DONNEES_CLIENT_EFFACEES`, D-MET-19) ; `SOLDE_AJUSTE` inchangé |
| MET § 2.1, § 2.2.1, § 2.0.3 | Identité civile des utilisateurs déplacée (D-REF-01) ; tables proposées complétées (`justification_version`, `emetteur_titre_version`, `type_carte_version`, `fond_caisse_version`, `groupe_client_version`, `politique_retention_version`, `routage_preparation_version`, `course_version`, `affectation_materiel_version`, `mention_version`, `ressource_version`, `journal_comptable_version`, `regle_ventilation_version`, `emplacement_cle_version`, `tsa_version`, `destination_archive_version`, `traduction_version`) |
| CAT (schema-catalogue-prix.md) | Alignement des clés référencées (`produit_id`, `categorie_id`, `liste_prix_id`, `regle_tva_id` (ex-`position_fiscale_id`), `taux_tva_id`) ; propriétaire des unités (D-REF-15) ; même calcul de `hash_contenu` et même gabarit de colonnes communes (D-REF-05) |
| MS § 3.4.1 / § 3.4.5 | Champs de canon proposés : `etablissement.raison_sociale`, `tva_intracom`, libellé de moyen (D-REF-08) ; `IMPRESSION.gabarit` (D-MET-14, inchangé) |
| DO | Inscription de D-REF-01 à D-REF-17 et des points RV-01 à RV-09 |
| OC | Aucune nouvelle règle fiscale ; les durées RGPD (§ 7.6) ne sont pas des règles fiscales et restent hors OC |

### 14.3 Écarts d'implémentation (organisation, migration 0004)

| # | Écart | Décision |
|---|---|---|
| E-ORG-01 | Code d'établissement `[A-Z0-9]{1,16}` (segment de source, MS § 3.2) au lieu de `E[0-9]{2,4}` ; la clé `id` de `referentiel.etablissement_version` vaut le code, celle de `referentiel.poste_version` la source réelle `P-<etab>-<poste>` | Retenu (2026-12-21) : un seul format pour les sources et les codes |
| E-ORG-02 | Une **chaîne serveur `SRV-<etab>` par établissement** (exigée par `tilo-fiscal` pour la publication du référentiel, CAT § 8.1 règle 2) ; les JET d'organisation restent dans la chaîne principale. Une instance de `tilo-serveur` sert une seule chaîne : le service multi-chaînes dans une même instance reste à faire | Retenu (2026-12-21) ; clés de démonstration sous `<postes>/serveurs/SRV-<etab>/` pour le MCP et le simulateur, à remplacer par la gestion des clés serveur (D11) en production |

**Signalement (CLAUDE.md règle 10)** : les tables du domaine D11 (TSA, destinations WORM, emplacements de clés) et `justification_version` touchent les critères de **sécurisation** et d'**archivage** ; leur mise en œuvre devra être signalée dans la PR correspondante pour évaluer la nécessité d'une nouvelle justification fiscale. Le présent document ne modifie aucun enregistrement fiscal, aucun canon figé ni aucune règle de chaînage ou de signature.

---

## Historique des révisions

| Révision | Date | Auteur | Objet |
|---|---|---|---|
| 1 | 2026-12-18 | mission D (agent de conception) | Création : référentiel et paramétrage hors catalogue (13 domaines), DDL PostgreSQL et SQLite, matrice des permissions, invariants I-REF-01 à 27, décisions D-REF-01 à 17, liste de contrôle de démarrage |
| 2 | 2026-12-19 | mise en cohérence documentaire | Retouches demandées par [schema-catalogue-prix.md](schema-catalogue-prix.md) § 11.1 : `position_fiscale_id` → `regle_tva_id` (règle de TVA de portée `SPECIALE`) ; valeur `SANS_OBJET` ajoutée au régime de consommation (établissement, poste) ; paramètre `balance.prefixes_prix_integre` retiré au profit de l'entité `regle_balance_version` (D-CAT-13) ; identifiant de `groupe_client_version` harmonisé en `groupe_client_id` (PostgreSQL et SQLite) |
| 3 | 2026-12-21 | chantier établissements et caisses | § 14.3 : écarts E-ORG-01 (codes d'établissement) et E-ORG-02 (une chaîne serveur par établissement), migration 0004 |
