# Catalogue des fonctionnalités — Caisse enregistreuse (Rust)

- **Date** : 2026-12-18. **Version** : 1.0 (première rédaction). **Statut** : proposition, à valider par l'utilisateur.
- **Rôle** : lister **toutes** les fonctionnalités visées par le produit, les prioriser (MVP / V1 / V2 / hors périmètre) et les relier aux exigences légales (`LEG-*`, `TECH-*`) et aux documents de conception.
- **Documents qui font foi** (ce catalogue ne les remplace pas ; en cas d'écart, ils priment) : [CLAUDE.md](../../CLAUDE.md) ; [ADR 0001](../adr/0001-cryptographie-post-quantique.md) ; [ADR 0002](../adr/0002-allocation-sequences-et-verrous.md) ; [obligations-caisse.md](../legal/obligations-caisse.md) (OC) ; [modele-stockage.md](../conception/modele-stockage.md) r2 (MS) ; [clotures-grands-totaux.md](../conception/clotures-grands-totaux.md) (CL) ; [inalterabilite-jet.md](../conception/inalterabilite-jet.md) (INA) ; [archivage.md](../conception/archivage.md) (AR) ; [decisions-ouvertes.md](../decisions-ouvertes.md) ; [etude-stack-ihm.md](../etudes/etude-stack-ihm.md) (IHM).
- **Entrées de synthèse** : analyses du code source ([analyse-sources/](../etudes/analyse-sources/) : Dolibarr TakePOS, Pastèque, TiBillet, Odoo POS 19, autres projets : openpos, rustpos, PosKernel, OpenSourcePOS, POS Awesome) et études fonctionnelles ([solutions-existantes/](../etudes/solutions-existantes/)). En cas de divergence, **les analyses de code font foi** sur les études fonctionnelles.
- **Démarche « clean room »** : ce document décrit des besoins, dans nos propres termes. Il ne reprend ni code, ni schéma, ni texte des projets tiers ; le dossier `references/` n'a pas été consulté pour cette rédaction.
- **Décisions ouvertes** : aucune n'est tranchée ici. Quand une fonctionnalité en dépend, l'**option par défaut** du registre est appliquée et citée (`[défaut D-…]`). Les nouvelles questions sont listées au § 7 avec des identifiants proposés `D-FON-xx` (le registre n'est pas modifié).
- **Conventions** : montants en **centimes entiers** dans les enregistrements, `rust_decimal` pour les calculs intermédiaires, jamais de flottants (CLAUDE.md règle 9). « Enregistrement fiscal » = enregistrement chaîné (SHA-512) et doublement signé (ML-DSA-87 + ECDSA P-384, ADR 0001). **[à vérifier]** signale un point non confirmé.

## Table des matières

1. [Personas et contextes d'usage](#1-personas-et-contextes-dusage)
2. [Catalogue par domaine](#2-catalogue-par-domaine)
3. [Matrice comparative synthétique](#3-matrice-comparative-synthétique)
4. [Définition du MVP, V1, V2 et jalons](#4-définition-du-mvp-v1-v2-et-jalons)
5. [Fonctionnalités exclues](#5-fonctionnalités-exclues)
6. [Exigences non fonctionnelles](#6-exigences-non-fonctionnelles)
7. [Nouvelles décisions proposées et points à vérifier](#7-nouvelles-décisions-proposées-et-points-à-vérifier)

---

## 1. Personas et contextes d'usage

### 1.1 Contextes d'activité (personas « métier »)

| Code | Contexte | Profil type | Besoins dominants | Contraintes fiscales particulières | Cible |
|---|---|---|---|---|---|
| **P-COM** | Commerce de détail (épicerie fine, librairie, prêt-à-porter, bazar) | 1 établissement, 1 à 3 postes, 100 à 400 tickets/jour, un gérant et quelques caissiers | encaissement rapide au code-barres, retours et échanges, avoirs, remises, catalogue de quelques milliers d'articles, stock simple | clientèle majoritairement non assujettie ; factures B2B ponctuelles (facturation électronique, LEG-EINV-03) | **MVP** |
| **P-BOU** | Boulangerie, alimentaire, vente au poids ou en vrac | 1 établissement, 1 à 3 postes, forte affluence (pics de 1 ticket / 20 s), produits sans code-barres | grille tactile très rapide, vente au poids (balance) ou code-barres de balance à prix intégré, quantités décimales, commandes spéciales avec acompte | taux réduits multiples (5,5 % / 10 % / 20 %), métrologie légale de la pesée **[à vérifier]** (D-FON-02) | **V1** (le cœur MVP suffit sans balance) |
| **P-RES** | Restauration, bar, café | salle avec tables, 2 à 6 postes et tablettes, cuisine et bar | commande au fil de l'eau, envoi en préparation, additions (justificatifs provisoires), partage d'addition, sur place / à emporter, pourboires | justificatif provisoire enregistré dès émission (LEG-DATA-03) ; note de restaurant (LEG-TICKET-02/03) ; TVA différente sur place / à emporter | **V1** |
| **P-CUL** | Lieu culturel, tiers-lieu, association, festival | bénévoles peu formés, bar et boutique, événements ponctuels, parfois sans réseau fiable | prise en main immédiate, mode formation, hors-ligne robuste, adhésions, prix libre, consignes, éventuellement cashless | billetterie de spectacles à obligations adaptées (LEG-CHAMP-08, CIBS L. 216-40 al. 3) ; bons polyvalents, consignes **[à vérifier]** (V-06) | **V1** (bar/boutique) ; **V2** (adhésions, billetterie, cashless) |
| **P-MUL** | Réseau multi-magasins, franchise | 2 à 50 établissements, 5 à 50 postes, siège avec back-office central | référentiel central, consolidation, droits par établissement, transferts de stock, reporting comparatif | chaînes, cumuls et clés **séparés par établissement** (TECH-MULTI-01) ; une base par assujetti **[défaut D-STO-01]** | **V2** (MVP : mono-établissement multi-postes) |
| **P-WEB** | Vente en ligne, click & collect | commerçant d'un des profils ci-dessus avec une vitrine web | catalogue en ligne synchronisé, commande et paiement en ligne, retrait en magasin, créneaux | chaque site est un **poste virtuel** signé par le serveur (MS § 7.6) ; vente en ligne B2C dans le périmètre fiscal | **V2** |

### 1.2 Rôles utilisateurs (personas « fonction »)

| Code | Rôle | Actions typiques | Droits sensibles |
|---|---|---|---|
| **R-CAI** | Caissier, serveur, bénévole | vendre, encaisser, imprimer, ouvrir le tiroir pour une vente | aucun droit de correction au-delà des seuils |
| **R-RSP** | Responsable de caisse / chef de rang | annulations, retours hors seuil, corrections de règlement, autorisations ponctuelles, ouverture/fermeture de session, Z | autorisation superviseur, seuils `[défaut D-INA-06]` |
| **R-GER** | Gérant, administrateur de l'établissement | référentiel, utilisateurs, paramètres, rapports, archives | paramètres fiscaux avec double validation `[défaut D-STO-10]` |
| **R-CPT** | Expert-comptable, service comptable | exports comptables, FEC, consultation des Z et des archives | lecture seule |
| **R-CTL** | Agent de l'administration fiscale (contrôle, intervention inopinée LPF L. 80 O) | consultation, export intégral, vérification d'intégrité, lecture du JET | compte en lecture seule (TECH-ACCES-01) |
| **R-TEC** | Intégrateur, technicien, éditeur | installation, enrôlement des postes, mises à jour, interventions | toute intervention est tracée (JET `INTERVENTION_TECHNIQUE`) ; aucun accès qui contourne le chaînage |
| **R-CLI** | Client final | reçoit son justificatif (papier, courriel, QR), commande en ligne | — |

### 1.3 Contextes techniques transverses

- **Hors-ligne** : tout poste doit encaisser, imprimer et clôturer sa journée sans réseau (TECH-STO-06), dans les limites des seuils `[défaut D-STO-05]` (alerte à 15 min / 24 h, blocage du Z local au-delà de 72 h sans Z imprimé).
- **Multi-postes** : numérotation et chaîne **par source** (`<etablissement>-<poste>-<sequence>`, CLAUDE.md règle 8) ; le serveur fusionne par ajout et contrôle les trous.
- **Matériel modeste** : PC de caisse x86-64 ou ARM, écran tactile, imprimante thermique ; OS Linux privilégié `[défaut D-STO-16]`, Windows à qualifier ; IHM Tauri 2 + Leptos par défaut, egui en alternative `[défaut D-IHM-01]`, à confirmer après PoC.

---

## 2. Catalogue par domaine

### 2.0 Légende

- **Identifiant** : `F-<DOM>-nn`. Domaines (alignés sur le modèle de données MS § 3.4-3.5 et sur la liste de la demande) : `ENC` encaissement, `PAI` paiements, `COR` corrections, `SES` sessions et clôtures, `CAT` catalogue, `TAR` tarification et promotions, `CLI` clients et fidélité, `RES` restauration, `STK` stocks, `DOC` documents commerciaux, `BO` back-office et reporting, `WEB` e-commerce, `PER` périphériques, `SYN` hors-ligne et synchronisation, `SEC` sécurité et utilisateurs, `FIS` conformité fiscale, `INT` intégrations et exports, `ADM` administration et mises à jour, `ACC` accessibilité et i18n.
- **Priorité** : **MVP** (périmètre minimal certifiable, § 4.1) ; **V1** (première version commerciale complète pour P-COM, P-BOU, P-RES, P-CUL bar/boutique) ; **V2** (multi-magasins, e-commerce, fidélité avancée…) ; **Hors périmètre** (voir aussi § 5).
- **Référence** : présence constatée **dans le code** des solutions étudiées (analyses de code ; à défaut, étude fonctionnelle, signalé « [étude] ») : **oui** / **partiel** / **non**. « Autres » = openpos, rustpos, PosKernel, OpenSourcePOS (OSPOS), POS Awesome ; le projet concerné est précisé. Une présence « oui » ne préjuge pas de la conformité fiscale de l'implémentation (aucune solution n'implémente l'ensemble des piliers, cf. analyses § 3).
- **Différenciation** : ce que notre conception apporte par rapport aux références (souvent : la preuve cryptographique et la traçabilité JET).

### 2.1 Encaissement (ENC)

Périmètre : constitution du panier (hors périmètre fiscal, mais suppressions tracées) et validation du ticket (enregistrement fiscal `TICKET`, MS § 3.4.1).

#### F-ENC-01 — Panier tactile et grille de vente

- **Description** : Écran de vente avec grille de catégories et d'articles configurable par poste, recherche texte, saisie de quantité, ajout par appui. Le panier est un état de travail **non fiscal** (INA § 4.1) ; il ne reçoit ni numéro ni empreinte avant validation.
- **Persona** : P-COM, P-BOU, P-RES, P-CUL ; R-CAI · **Priorité** : **MVP** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres oui (openpos, rustpos, OSPOS)
- **Différenciation** : Grille pensée pour le débit (P-BOU) : un appui par article, aucune fenêtre modale sur le chemin nominal.
- **Dépendances** : F-CAT-01, F-CAT-02
- **Critères d'acceptation** :
  - Un article ajouté apparaît dans le panier en moins de 100 ms (p95) sur le matériel de référence.
  - La grille est paramétrable par poste (version de référentiel tracée par `REFERENTIEL_APPLIQUE`).
  - Aucun enregistrement fiscal n'est créé tant que le ticket n'est pas validé.

#### F-ENC-02 — Lecture de codes-barres

- **Description** : Ajout d'article par lecture EAN-13, EAN-8, UPC ou code interne (douchette HID clavier ou série), avec unicité par (type, valeur) et message clair si le code est inconnu.
- **Persona** : P-COM, P-BOU ; R-CAI · **Priorité** : **MVP** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet non · Odoo oui · Autres oui (openpos, OSPOS)
- **Différenciation** : Décodage et contrôle de clé GTIN internes (pas de SDK).
- **Dépendances** : F-PER-03, F-CAT-04
- **Critères d'acceptation** :
  - Un code EAN-13 valide ajoute l'article correspondant ; une clé de contrôle fausse est refusée.
  - Un code inconnu n'ajoute rien et propose la recherche manuelle.
  - Deux articles ne peuvent pas partager le même (type, valeur) de code.

#### F-ENC-03 — Codes-barres de balance à poids ou prix intégré

- **Description** : Interprétation des codes à préfixe paramétrable (familles 2x) contenant la référence et le poids ou le prix, produits par une balance étiqueteuse. Le prix et la quantité lus sont recopiés sur la ligne.
- **Persona** : P-BOU, P-COM ; R-CAI · **Priorité** : **V1** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr oui · Pastèque non · TiBillet non · Odoo oui [étude] · Autres partiel (openpos : idée de code balance)
- **Différenciation** : Règle positionnelle versionnée dans le référentiel (modification = `PARAM_MODIFIE`).
- **Dépendances** : F-ENC-02, D-FON-02
- **Critères d'acceptation** :
  - Un code prix intégré produit une ligne au prix lu, avec quantité calculée ou unitaire selon la règle.
  - La règle de décodage appliquée est identifiable par sa version.
  - Un code incohérent (clé fausse, article absent) est refusé.

#### F-ENC-04 — Vente au poids avec balance connectée

- **Description** : Lecture du poids stable sur une balance série, calcul du prix par `tilo-domain` (quantité en millièmes, arrondi centralisé), affichage du poids, de la tare et du prix au kilo.
- **Persona** : P-BOU ; R-CAI · **Priorité** : **V1** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr partiel (via pont matériel) · Pastèque oui · TiBillet oui (poids/volume saisi) · Odoo oui · Autres partiel (OSPOS)
- **Différenciation** : Pilote série maison ; poids recopié sur la ligne signée.
- **Dépendances** : F-PER-05, D-FON-02
- **Critères d'acceptation** :
  - Seul un poids déclaré stable par la balance est accepté.
  - Le total de ligne est identique au calcul de référence (tests de propriétés).
  - Une erreur de balance produit `PERIPHERIQUE_ERREUR` et n'ajoute pas de ligne.

#### F-ENC-05 — Quantités décimales et unités de vente

- **Description** : Quantités en millièmes (`quantite_milli`) pour le poids, le volume, la longueur ou le temps ; unité recopiée sur la ligne.
- **Persona** : P-BOU, P-COM, P-CUL · **Priorité** : **MVP** · **Exigences** : LEG-DATA-01, TECH-STO-05
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres oui
- **Différenciation** : Aucun flottant : entier en millièmes, calcul en `rust_decimal`.
- **Dépendances** : F-CAT-01
- **Critères d'acceptation** :
  - Une quantité de 0,375 kg est stockée 375 et restituée à l'identique.
  - Le total de ligne respecte la règle d'arrondi figée (demi-unité loin de zéro).

#### F-ENC-06 — Ligne libre (article divers)

- **Description** : Saisie d'une ligne sans article du catalogue, avec libellé, prix et taux de TVA choisis parmi les taux en vigueur, rattachée à une catégorie « divers ». Désactivable par poste et par rôle.
- **Persona** : P-COM, P-CUL ; R-CAI · **Priorité** : **MVP** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet non · Odoo partiel · Autres partiel (OSPOS)
- **Différenciation** : Libellé obligatoire, taux uniquement parmi les taux versionnés ; usage visible dans les rapports.
- **Dépendances** : F-SEC-01
- **Critères d'acceptation** :
  - Une ligne libre sans libellé ou avec un taux hors référentiel est refusée.
  - La fonction peut être retirée d'un rôle ; le retrait est tracé (`PARAM_MODIFIE`).

#### F-ENC-07 — Prix modifié à la volée

- **Description** : Modification du prix unitaire d'une ligne par un utilisateur habilité ; le prix du référentiel est conservé (`prix_reference`) et un JET `PRIX_MODIFIE` est scellé dans la même transaction que le ticket.
- **Persona** : P-COM, P-BOU ; R-CAI, R-RSP · **Priorité** : **MVP** · **Exigences** : LEG-DATA-01, TECH-JET-01
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet non · Odoo oui (responsable) · Autres oui (openpos)
- **Différenciation** : Ancien prix conservé dans le canon signé (imprimable « prix barré ») ; alerte au-delà d'un seuil.
- **Dépendances** : F-SEC-04, F-FIS-03
- **Critères d'acceptation** :
  - Le canon du ticket contient `prix_reference` quand le prix diffère du référentiel.
  - Un JET `PRIX_MODIFIE` existe pour chaque ligne concernée (INV vérifié par `tilo-verify`).
  - Sans le droit, la modification exige une autorisation superviseur.

#### F-ENC-08 — Remises de ligne et de ticket

- **Description** : Remise en pourcentage ou en montant, par ligne ou sur le ticket ; la remise de ticket est **répartie au prorata par taux de TVA** (méthode du plus fort reste) ; plafond par rôle ; JET `REMISE_SEUIL` au-delà du seuil `[défaut D-INA-06 : 20 %]`.
- **Persona** : P-COM, P-RES ; R-CAI, R-RSP · **Priorité** : **MVP** · **Exigences** : LEG-DATA-01, TECH-JET-01
- **Référence** : Dolibarr oui (remise globale écrase les lignes) · Pastèque oui · TiBillet non (seulement « offert ») · Odoo oui · Autres oui (openpos, plafonds)
- **Différenciation** : Ventilation TVA exacte et reproductible ; les remises de ligne ne sont jamais écrasées.
- **Dépendances** : F-SEC-04
- **Critères d'acceptation** :
  - La somme des remises ventilées par taux égale la remise saisie au centime près.
  - Une remise au-delà du plafond du rôle exige une autorisation superviseur et produit `REMISE_SEUIL`.
  - Le ticket imprimé indique chaque remise et le total des remises.

#### F-ENC-09 — Paniers en attente et reprise

- **Description** : Mise en attente de plusieurs paniers par poste (nommables), reprise ultérieure ; abandon tracé (`VENTE_ABANDONNEE`). Les paniers en attente ne sont pas des enregistrements fiscaux.
- **Persona** : P-COM, P-BOU, P-RES ; R-CAI · **Priorité** : **MVP** · **Exigences** : LEG-INALT-03, TECH-JET-01
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres oui (openpos, OSPOS, POS Awesome)
- **Différenciation** : L'abandon d'un panier contenant des lignes laisse une trace scellée (aucune référence ne le fait).
- **Dépendances** : F-FIS-03, D-INA-12
- **Critères d'acceptation** :
  - Un panier mis en attente est retrouvé intact après redémarrage du poste.
  - L'abandon d'un panier non vide produit un JET `VENTE_ABANDONNEE` avec le nombre et le montant des lignes.

#### F-ENC-10 — Suppression de lignes avant validation tracée

- **Description** : Suppression ou diminution de lignes d'un panier non validé ; journalisation agrégée dans la transaction du ticket ou de l'abandon `[défaut D-INA-12]`, immédiate si un justificatif provisoire a été remis.
- **Persona** : tous ; R-CAI · **Priorité** : **MVP** · **Exigences** : LEG-INALT-03, LEG-DATA-03, TECH-JET-01
- **Référence** : Dolibarr non · Pastèque non · TiBillet partiel (suppression de pause) · Odoo non (supprimable sans trace, F12) · Autres non
- **Différenciation** : Traçabilité des « annulations en cours de ticket », angle mort de toutes les références.
- **Dépendances** : F-FIS-03
- **Critères d'acceptation** :
  - Chaque ticket validé après suppression de lignes est accompagné d'un JET `LIGNE_SUPPRIMEE` décrivant les lignes retirées.
  - Après remise d'un justificatif provisoire, toute suppression est tracée immédiatement.

#### F-ENC-11 — Validation atomique du ticket

- **Description** : Calcul par `tilo-domain` (totaux, TVA par taux, règlements, rendu), allocation du numéro sans trou, chaînage et double signature, écriture durable (fsync) **avant** toute émission du justificatif ; échec du JET = échec de la vente.
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : LEG-INALT-01/04, LEG-SECU-03, TECH-STO-01/03/06, TECH-NUM-01, TECH-JET-02
- **Référence** : Dolibarr partiel (chaînage HMAC, brouillon mutable) · Pastèque partiel (hash sans clé, 2 transactions) · TiBillet partiel (HMAC) · Odoo partiel (empreinte serveur) · Autres non
- **Différenciation** : Preuve résistante à un administrateur (signatures asymétriques post-quantiques), au poste et hors ligne.
- **Dépendances** : F-FIS-01, F-FIS-02
- **Critères d'acceptation** :
  - Une coupure d'alimentation pendant la validation laisse soit un ticket complet et vérifiable, soit rien (tests de chaos).
  - Le justificatif n'est rendu qu'à partir du canon scellé.
  - Temps de validation hors impression < 30 ms (objectif MS § 11.3, [à mesurer]).

#### F-ENC-12 — Justificatif client : impression à la demande et dématérialisation

- **Description** : Ticket imprimé à la demande du client (pas d'impression systématique), affichage de cette faculté ; envoi par courriel ou QR code ; destinataire conservé sous forme d'empreinte salée `[défaut D-A11]`. Chaque remise est un enregistrement `IMPRESSION` (original, échec).
- **Persona** : tous ; R-CLI · **Priorité** : **MVP (impression) ; V1 (courriel, QR de téléchargement)** · **Exigences** : LEG-TICKET-01, LEG-TICKET-04, TECH-TICKET-01
- **Référence** : Dolibarr oui (courriel) · Pastèque partiel · TiBillet oui (e-mail de rapport) · Odoo oui · Autres partiel (openpos)
- **Différenciation** : Traçabilité de chaque remise ; aucun courriel en clair dans les données fiscales.
- **Dépendances** : F-PER-01, F-FIS-05
- **Critères d'acceptation** :
  - La question « ticket ? » est posée ou paramétrée ; aucune impression systématique par défaut.
  - Un échec d'impression produit `ECHEC_IMPRESSION` et la remise suivante reste un original.
  - L'envoi électronique ne stocke pas l'adresse en clair.

#### F-ENC-13 — Note de prestation de services

- **Description** : Forme `NOTE` du justificatif pour les prestations ≥ 25 € TTC ou à la demande, avec les mentions de l'arrêté de 1983 (identité du prestataire, date, décompte, nom du client si demandé).
- **Persona** : P-RES, P-CUL, prestataires ; R-CAI · **Priorité** : **V1** · **Exigences** : LEG-TICKET-02, LEG-TICKET-03
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo non · Autres non
- **Différenciation** : Forme prévue dans le canon dès `canon_v = 1` (champ `forme`).
- **Dépendances** : F-ENC-11, D-FON-01
- **Critères d'acceptation** :
  - Une prestation ≥ 25 € TTC propose automatiquement la forme `NOTE`.
  - Les mentions obligatoires figurent sur le rendu [à vérifier : liste exacte de l'arrêté].

#### F-ENC-14 — QR code de vérification sur le justificatif

- **Description** : Impression d'un QR contenant l'identifiant du ticket (source, séquence, extrait d'empreinte) permettant au contrôleur de retrouver le ticket et de prouver son inclusion (`tilo-verify ticket --qr`).
- **Persona** : tous ; R-CTL, R-CLI · **Priorité** : **MVP** · **Exigences** : TECH-TICKET-01 (recommandé), LEG-INALT-06
- **Référence** : Dolibarr partiel (identifiant de signature) · Pastèque non · TiBillet non · Odoo partiel (empreinte imprimée) · Autres non
- **Différenciation** : Vérification hors logiciel, avec preuve de Merkle depuis l'archive.
- **Dépendances** : F-FIS-12
- **Critères d'acceptation** :
  - Le QR imprimé permet à `tilo-verify` de retrouver le ticket dans l'archive.
  - Le contenu du QR ne contient aucune donnée personnelle.

#### F-ENC-15 — Notes de ligne et ticket cadeau

- **Description** : Commentaire libre sur une ligne ou sur le ticket (non fiscal, recopié dans le canon) ; impression d'un « ticket cadeau » sans prix, tracé comme une remise de document.
- **Persona** : P-COM, P-RES · **Priorité** : **V1** · **Exigences** : LEG-TICKET-04
- **Référence** : Dolibarr oui · Pastèque non · TiBillet non · Odoo oui · Autres partiel
- **Différenciation** : Le ticket cadeau est une `IMPRESSION` tracée, jamais un nouveau ticket.
- **Dépendances** : F-ENC-12
- **Critères d'acceptation** :
  - Un ticket cadeau ne montre aucun montant et référence le ticket d'origine.
  - Sa remise est tracée comme une impression.

#### F-ENC-16 — Idempotence de la validation

- **Description** : Identifiant unique généré au poste pour chaque validation : un double appui ou une relance ne crée jamais deux tickets.
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : LEG-INALT-03
- **Référence** : Dolibarr non · Pastèque non · TiBillet oui · Odoo oui (UUID) · Autres oui (POS Awesome)
- **Différenciation** : Couplé à la chaîne locale : un rejeu est détecté avant scellement.
- **Dépendances** : F-SYN-02
- **Critères d'acceptation** :
  - Deux validations rapprochées du même panier produisent un seul ticket.
  - Un rejeu de synchronisation ne crée aucun doublon au serveur.

#### F-ENC-17 — Prix libre avec minimum, dons

- **Description** : Saisie du prix par le client ou l'opérateur au-dessus d'un minimum (P-CUL). Les dons non soumis à TVA dépendent du régime des lignes hors chiffre d'affaires.
- **Persona** : P-CUL ; R-CAI · **Priorité** : **V2** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr non · Pastèque non · TiBillet oui · Odoo non · Autres non
- **Différenciation** : Ligne `regime` déjà présente dans le canon ; seule la valeur `CA` est admise `[défaut D-CLO-04]`.
- **Dépendances** : D-CLO-04, V-06
- **Critères d'acceptation** :
  - Un prix inférieur au minimum est refusé.
  - Tant que D-CLO-04 n'est pas tranchée, un don est enregistré comme une vente au taux paramétré.

#### F-ENC-18 — Consigne et retour de consigne

- **Description** : Vente d'une consigne (verre, contenant) et remboursement au retour, sans ticket d'origine individuel.
- **Persona** : P-CUL, P-RES, P-BOU · **Priorité** : **V2** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr non · Pastèque non · TiBillet oui · Odoo non · Autres non
- **Différenciation** : Traitement fiscal à valider avant implémentation (hors CA ou non).
- **Dépendances** : D-CLO-04, V-06, D-INA-04
- **Critères d'acceptation** :
  - La consigne et son remboursement apparaissent dans une rubrique distincte du Z.
  - Aucune implémentation avant avis de l'expert-comptable (V-06).

#### F-ENC-19 — Borne de commande en libre-service

- **Description** : Commande et paiement par le client sur une borne, rattachée à une source (poste) dédiée.
- **Persona** : P-RES, P-CUL ; R-CLI · **Priorité** : **V2** · **Exigences** : LEG-CHAMP-04
- **Référence** : Dolibarr non · Pastèque non · TiBillet partiel (borne de recharge) · Odoo oui (`pos_self_order`) · Autres non
- **Différenciation** : Borne = poste à part entière (chaîne, clés, JET).
- **Dépendances** : F-SYN-07, F-ACC-02
- **Critères d'acceptation** :
  - Une borne est enrôlée comme un poste et numérote sa propre série.
  - La borne respecte les exigences d'accessibilité applicables [à vérifier : EAA].

### 2.2 Paiements (PAI)

Périmètre : règlements du ticket (`reglements[]`), tentatives de paiement électronique (`PAIEMENT_TENTATIVE`, MS § 3.4.4 et § 6.4), moyens de paiement versionnés.

#### F-PAI-01 — Espèces et rendu de monnaie

- **Description** : Saisie du montant remis, calcul du rendu par `tilo-domain` ; invariant « Σ montant − rendu = TTC » signé ; rendu limité aux espèces (un paiement excédentaire par carte est refusé).
- **Persona** : tous ; R-CAI · **Priorité** : **MVP** · **Exigences** : LEG-DATA-01, TECH-STO-05
- **Référence** : Dolibarr oui (calcul navigateur) · Pastèque oui · TiBillet oui · Odoo oui · Autres oui
- **Différenciation** : Rendu calculé dans le noyau partagé et vérifié par `tilo-verify`.
- **Dépendances** : F-ENC-11
- **Critères d'acceptation** :
  - Le rendu affiché est égal au calcul du noyau (tests de propriétés).
  - Un excédent sur un moyen non espèces est refusé.
  - Le Z ventile les espèces nettes du rendu.

#### F-PAI-02 — Paiement fractionné multi-moyens

- **Description** : Plusieurs règlements de moyens différents sur un même ticket, dans l'ordre souhaité, avec reste à payer affiché.
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui (cascade) · Odoo oui · Autres oui
- **Différenciation** : Chaque moyen est ventilé dans les clôtures.
- **Dépendances** : F-PAI-01
- **Critères d'acceptation** :
  - La somme des règlements moins le rendu égale le TTC.
  - Chaque moyen apparaît séparément sur le ticket et dans le Z.

#### F-PAI-03 — Carte bancaire par TPE autonome

- **Description** : Le montant est saisi sur le TPE ; la caisse enregistre un règlement « CB » avec le montant et, facultativement, le numéro d'autorisation `[défaut D-TPE-01]`.
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : LEG-DATA-01, LEG-SANC-03
- **Référence** : Dolibarr partiel (SumUp, Stripe) · Pastèque partiel (Yavin) · TiBillet partiel (Stripe, saisie) · Odoo oui (intégrés) · Autres non
- **Différenciation** : Aucune dépendance logicielle tierce ; conforme sans intégration.
- **Dépendances** : —
- **Critères d'acceptation** :
  - Un règlement CB peut porter une référence externe facultative.
  - Le rapprochement CB du Z est possible par total et par nombre de transactions.

#### F-PAI-04 — TPE intégré (protocole caisse-TPE maison)

- **Description** : Envoi du montant au TPE et retour du résultat par un protocole documenté, implémenté en interne derrière l'abstraction `TerminalPaiement` (`crates/tilo-tpe`, D-INT-01) `[défaut D-TPE-02 : Caisse-AP après achat de la spécification]`. Tentatives scellées (`INITIEE`, `ACCEPTEE`, `REFUSEE`, `ANNULEE`, `ABANDONNEE`, `INCONNUE`), reprise par interrogation sans double débit, réconciliation tracée au JET, ticket carte non sensible (TECH-PAI-01).
- **Persona** : P-COM, P-RES, P-MUL · **Priorité** : **V1** · **Exigences** : LEG-DATA-01, TECH-JET-01, TECH-PAI-01
- **Référence** : Dolibarr partiel (SDK tiers) · Pastèque partiel · TiBillet partiel · Odoo oui · Autres non
- **Différenciation** : Aucun SDK constructeur ; toute tentative laisse une trace, y compris en cas de panne.
- **Dépendances** : F-PER-06, D-TPE-02, D-INT-01, V-16
- **État au 2026-12-21** : abstraction, simulateur (`TpeSimule`, `tilo-simulateur --tpe`, protocole de démonstration `TILO-TPE-SIM/1`), canon `PAIEMENT_TENTATIVE`, branchement du poste (IPC `TPE`, écran attente / refus / reprise) **faits** ; adaptateur Caisse-AP en attente de l'achat de la spécification ([étude](../etudes/etude-protocoles-tpe.md)).
- **Critères d'acceptation** :
  - Une tentative `INITIEE` sans issue au redémarrage ouvre l'écran de réconciliation et produit `RECONCILIATION_PAIEMENT`. *(fait : liste des tentatives en suspens, interrogation, clôture en `INCONNUE`)*
  - Le règlement accepté référence sa tentative. *(fait : `ref_externe = "AUT:<autorisation> TENT:<numéro>"`, contrôlé à la validation)*
  - Une coupure après débit ne provoque jamais un second débit. *(fait : proptest `jamais_de_double_debit`)*
  - Le ticket carte ne contient jamais le numéro complet. *(fait : rejet `DonneeSensible`, contrôle `PAIEMENT_INCOHERENT`)*
  - En mode formation, le TPE réel n'est jamais sollicité. *(fait)*
  - Un remboursement CB passe par une tentative comme un encaissement. *(canon et abstraction prêts ; écran de correction à brancher)*
  - Le Z est refusé tant qu'une tentative `INITIEE` est en suspens. *(à faire)*

#### F-PAI-05 — Chèque

- **Description** : Règlement par chèque avec numéro et banque facultatifs ; option de refus au-delà d'un montant.
- **Persona** : P-COM, P-BOU, P-CUL · **Priorité** : **MVP** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui (moyen paramétré) · Autres partiel
- **Différenciation** : —
- **Dépendances** : F-PAI-07
- **Critères d'acceptation** :
  - Le numéro de chèque est stocké dans `ref_externe`.
  - Le Z totalise les chèques en nombre et en montant.

#### F-PAI-06 — Titres-restaurant et autres titres spéciaux

- **Description** : Moyens dédiés (titre-restaurant papier ou carte, chèque-vacances, chèque culture) avec règles propres : pas de rendu, plafond journalier, articles éligibles **[à vérifier : règles en vigueur au 01/01/2027]**.
- **Persona** : P-BOU, P-RES, P-COM · **Priorité** : **V1** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr partiel (moyen libre) · Pastèque partiel · TiBillet non · Odoo partiel · Autres non
- **Différenciation** : Règles d'éligibilité versionnées dans le référentiel.
- **Dépendances** : F-PAI-07, D-FON-08
- **Critères d'acceptation** :
  - Aucun rendu de monnaie n'est proposé sur un titre-restaurant.
  - Le plafond paramétré est contrôlé et son dépassement refusé.

#### F-PAI-07 — Moyens de paiement paramétrables

- **Description** : Référentiel versionné des moyens (code, libellé, type, rendu autorisé, ouverture du tiroir, compte comptable), modifications tracées `PARAM_MODIFIE`.
- **Persona** : R-GER · **Priorité** : **MVP** · **Exigences** : TECH-VERS-02
- **Référence** : Dolibarr partiel (3 modes en mode LNE) · Pastèque oui · TiBillet oui · Odoo oui · Autres oui
- **Différenciation** : Moyens extensibles, chacun ventilé dans les clôtures (leçon Dolibarr).
- **Dépendances** : F-BO-08
- **Critères d'acceptation** :
  - Un nouveau moyen apparaît sur les postes après application du référentiel.
  - Un moyen utilisé ne peut pas être supprimé, seulement désactivé.

#### F-PAI-08 — Bons d'avoir comme moyen de paiement

- **Description** : Émission d'un bon (`AVOIR_EMIS`, négatif, sur un `RETOUR`) et utilisation (`AVOIR_UTILISE` sur une `VENTE`, identifié par le numéro du ticket de retour) ; contrôle du solde restant au serveur.
- **Persona** : P-COM ; R-CAI, R-RSP · **Priorité** : **MVP** · **Exigences** : LEG-INALT-02, TECH-STO-02
- **Référence** : Dolibarr partiel (avoir total) · Pastèque non · TiBillet oui · Odoo oui · Autres partiel (OSPOS)
- **Différenciation** : Pas de solde mutable : le solde se déduit des enregistrements.
- **Dépendances** : F-COR-03
- **Critères d'acceptation** :
  - Un bon ne peut pas être utilisé au-delà de son montant restant.
  - Hors ligne, l'utilisation d'un bon émis par une autre source est soumise à une règle explicite (D-FON-12).

#### F-PAI-09 — Pourboires

- **Description** : Saisie d'un pourboire, notamment par carte, reversé au personnel.
- **Persona** : P-RES · **Priorité** : **V2** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo oui · Autres non
- **Différenciation** : Régime hors chiffre d'affaires à valider.
- **Dépendances** : D-CLO-04, V-06
- **Critères d'acceptation** :
  - Le pourboire n'entre pas dans le CA tant que D-CLO-04 n'est pas tranchée autrement.
  - Il apparaît dans une rubrique distincte du Z.

#### F-PAI-10 — Compte client : prépaiement et paiement différé

- **Description** : Règlement imputé sur un compte client prépayé ou en dette plafonnée, puis remboursement de la dette.
- **Persona** : P-CUL, P-COM · **Priorité** : **V2** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr oui (paiement différé) · Pastèque oui · TiBillet oui · Odoo oui · Autres oui (openpos)
- **Différenciation** : Mouvements de compte scellés, jamais un solde mutable.
- **Dépendances** : F-CLI-05
- **Critères d'acceptation** :
  - Le plafond de dette est contrôlé.
  - Le solde est recalculable depuis les mouvements.

#### F-PAI-11 — Cartes et bons cadeaux

- **Description** : Vente, utilisation et solde de cartes cadeaux (bons polyvalents) à mouvements.
- **Persona** : P-COM, P-MUL · **Priorité** : **V2** · **Exigences** : LEG-DATA-01, LEG-CHAMP-05
- **Référence** : Dolibarr non · Pastèque non · TiBillet oui (jetons cadeau) · Odoo oui · Autres oui (POS Awesome, OSPOS)
- **Différenciation** : Traitement fiscal des bons polyvalents (CGI 256 ter) à valider.
- **Dépendances** : F-CLI-06, V-06, D-FON-12
- **Critères d'acceptation** :
  - La vente d'un bon polyvalent est traitée selon l'avis de l'expert-comptable.
  - Chaque utilisation réduit le solde par un mouvement scellé.

#### F-PAI-12 — Paiement cashless (carte NFC, monnaie locale)

- **Description** : Portefeuilles prépayés sur support NFC pour festivals et tiers-lieux.
- **Persona** : P-CUL · **Priorité** : **V2** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr non · Pastèque non · TiBillet oui (sans chaînage en V2) · Odoo non · Autres non
- **Différenciation** : Si retenu : mouvements de portefeuille = enregistrements chaînés et signés.
- **Dépendances** : D-FON-06
- **Critères d'acceptation** :
  - Chaque recharge et chaque débit est un enregistrement fiscal.
  - Le solde d'une carte est recalculable.

#### F-PAI-13 — Paiement en devise étrangère

- **Description** : Acceptation d'espèces en devise avec taux du jour et rendu en euros.
- **Persona** : P-COM (zones touristiques) · **Priorité** : **Hors périmètre (réévaluer en V2)** · **Exigences** : —
- **Référence** : Dolibarr partiel (affichage) · Pastèque oui · TiBillet non · Odoo non · Autres oui (POS Awesome)
- **Différenciation** : Complexité de clôture et de caisse disproportionnée.
- **Dépendances** : D-FON-11
- **Critères d'acceptation** :
  - —

#### F-PAI-14 — Arrondi de caisse

- **Description** : Arrondi du total espèces à 5 ou 10 centimes.
- **Persona** : — · **Priorité** : **Hors périmètre** · **Exigences** : —
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo oui · Autres oui (OSPOS)
- **Différenciation** : Non pratiqué en France `[défaut D-CLO-06 : a) non]`.
- **Dépendances** : D-CLO-06
- **Critères d'acceptation** :
  - Aucun arrondi de caisse n'est appliqué.

### 2.3 Corrections (COR)

Périmètre : documents correctifs, tous des `TICKET` de nature `ANNULATION` ou `RETOUR` dans le même compteur que les ventes (INA § 4.2) ; jamais de modification du ticket d'origine (LEG-INALT-01/02).

#### F-COR-01 — Annulation totale d'un ticket validé

- **Description** : Ticket `ANNULATION` / `ANNULATION_TOTALE`, inverse exact de l'original (mêmes lignes, quantités opposées, mêmes PU, taux, remises), référençant l'original par son empreinte ; remboursement par le(s) moyen(s) d'origine ou motivé ; JET miroir `CONTRE_PASSATION`.
- **Persona** : tous ; R-RSP · **Priorité** : **MVP** · **Exigences** : LEG-INALT-01/02/05, TECH-STO-02
- **Référence** : Dolibarr oui (avoir total) · Pastèque partiel (sans référence) · TiBillet oui · Odoo oui · Autres partiel (openpos)
- **Différenciation** : Inverse exact garanti par le noyau ; motif obligatoire ; responsable hors journée ou au-delà du seuil `[défaut D-INA-06]`.
- **Dépendances** : F-ENC-11, F-SEC-04
- **Critères d'acceptation** :
  - La somme original + annulation est nulle sur chaque rubrique.
  - Une seconde annulation du même ticket est refusée.
  - Le JET miroir `CONTRE_PASSATION` est présent.

#### F-COR-02 — Retour partiel ligne à ligne

- **Description** : Ticket `RETOUR` / `RETOUR_PARTIEL` sélectionnant des lignes de l'original (`ref_num`), quantités négatives, PU, remise au prorata et taux recopiés de l'original ; contrôle de la quantité restante retournable.
- **Persona** : P-COM, P-BOU ; R-CAI habilité · **Priorité** : **MVP** · **Exigences** : LEG-INALT-02, TECH-STO-02
- **Référence** : Dolibarr non (avoir total seulement) · Pastèque oui (sans référence) · TiBillet oui · Odoo oui · Autres oui (openpos)
- **Différenciation** : Prix et taux du canon d'origine, jamais du catalogue courant.
- **Dépendances** : F-COR-01, F-COR-09
- **Critères d'acceptation** :
  - Le cumul des retours d'une ligne ne dépasse jamais la quantité vendue (poste) ou déclenche `RETOUR_EXCEDENTAIRE` (serveur).
  - Les montants recopiés sont ceux de l'original.

#### F-COR-03 — Avoir (bon d'achat)

- **Description** : Retour réglé par `AVOIR_EMIS` ; le bon est identifié par le numéro du ticket de retour, imprimé avec ses mentions.
- **Persona** : P-COM ; R-CAI, R-RSP · **Priorité** : **MVP** · **Exigences** : LEG-INALT-02, TECH-STO-02
- **Référence** : Dolibarr partiel · Pastèque non · TiBillet oui · Odoo oui · Autres partiel
- **Différenciation** : Avoir = retour réglé par un bon : aucune nature fiscale supplémentaire.
- **Dépendances** : F-PAI-08
- **Critères d'acceptation** :
  - Le Z distingue les avoirs émis et utilisés.
  - Le bon imprimé porte le numéro du ticket de retour [à vérifier : mentions, V-06].

#### F-COR-04 — Échange

- **Description** : Deux tickets liés dans la même transaction : `RETOUR` / `RETOUR_ECHANGE` puis `VENTE` citant le retour ; solde réglé ou remboursé.
- **Persona** : P-COM · **Priorité** : **MVP** · **Exigences** : LEG-INALT-02
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo partiel · Autres oui (POS Awesome)
- **Différenciation** : Jamais de ticket mixte de signe indéterminé.
- **Dépendances** : F-COR-02
- **Critères d'acceptation** :
  - Un échange produit exactement deux tickets liés.
  - Le solde payé ou remboursé correspond à la différence des deux.

#### F-COR-05 — Correction de moyen de paiement

- **Description** : Annulation (`CORRECTION_REGLEMENT`) puis ré-émission (`VENTE` / `REEMISSION`) avec le bon moyen `[défaut D-CLO-05 : pas de nature dédiée au MVP]`.
- **Persona** : tous ; R-RSP · **Priorité** : **MVP** · **Exigences** : LEG-INALT-02
- **Référence** : Dolibarr non · Pastèque non · TiBillet oui (vente CORRECTION) · Odoo non · Autres non
- **Différenciation** : Correction traçable, sans retouche du règlement d'origine.
- **Dépendances** : F-COR-01
- **Critères d'acceptation** :
  - La correction exige un responsable.
  - Le Z montre l'annulation et la ré-émission ; le CA net reste inchangé.

#### F-COR-06 — Réémission après annulation erronée

- **Description** : Nouvelle `VENTE` / `REEMISSION` référençant l'annulation, recopiant l'original.
- **Persona** : R-RSP · **Priorité** : **V1** · **Exigences** : LEG-INALT-02
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo non · Autres non
- **Différenciation** : —
- **Dépendances** : F-COR-01
- **Critères d'acceptation** :
  - La réémission référence l'annulation par son empreinte.
  - Elle exige un responsable.

#### F-COR-07 — Retour sans ticket d'origine

- **Description** : Retour de marchandise sans justificatif retrouvable.
- **Persona** : P-COM · **Priorité** : **Hors périmètre MVP (V2 si D-INA-04 b)** · **Exigences** : LEG-INALT-02
- **Référence** : Dolibarr partiel · Pastèque oui · TiBillet non · Odoo partiel · Autres partiel
- **Différenciation** : Interdit au MVP `[défaut D-INA-04 : a)]`.
- **Dépendances** : D-INA-04
- **Critères d'acceptation** :
  - Au MVP, un retour exige la sélection d'un ticket d'origine.

#### F-COR-08 — Délai commercial de retour

- **Description** : Paramètre non fiscal de délai de retour `[défaut D-INA-05 : 30 jours]`, au-delà : responsable.
- **Persona** : R-GER · **Priorité** : **MVP** · **Exigences** : —
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo partiel · Autres non
- **Différenciation** : —
- **Dépendances** : F-COR-02
- **Critères d'acceptation** :
  - Un retour au-delà du délai exige un responsable.

#### F-COR-09 — Cumul des retours entre postes

- **Description** : Le serveur contrôle le cumul des corrections d'un même ticket émises par plusieurs sources ; dépassement = JET serveur `RETOUR_EXCEDENTAIRE` `[défaut D-INA-11 : alerte]`.
- **Persona** : P-COM multi-postes · **Priorité** : **MVP** · **Exigences** : LEG-INALT-05
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo non · Autres non
- **Différenciation** : Contrôle propre au multi-poste hors ligne.
- **Dépendances** : F-SYN-03
- **Critères d'acceptation** :
  - Deux retours concurrents hors ligne dépassant la quantité vendue produisent une alerte serveur, sans réécriture.

#### F-COR-10 — Correction d'un mouvement d'espèces

- **Description** : `MOUVEMENT_ESPECES` inverse (même nature, montant opposé, `ref`), par un responsable.
- **Persona** : R-RSP · **Priorité** : **MVP** · **Exigences** : LEG-INALT-02
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo non (supprimable, F14) · Autres non
- **Différenciation** : Fond de caisse inaltérable.
- **Dépendances** : F-SES-02
- **Critères d'acceptation** :
  - Le mouvement d'origine reste intact ; la correction le référence.

#### F-COR-11 — Correction portant sur une période close

- **Description** : Correction d'un ticket d'une période déjà clôturée, enregistrée dans la période courante (`origine_periode_close`, rubrique dédiée du Z), avec responsable ; aucune clôture n'est rouverte.
- **Persona** : R-RSP · **Priorité** : **MVP** · **Exigences** : LEG-CLOT-05, LEG-INALT-02
- **Référence** : Dolibarr non (clôture rouvrable) · Pastèque non · TiBillet partiel (interdite après J) · Odoo non · Autres non
- **Différenciation** : Clôtures jamais rouvrables.
- **Dépendances** : F-SES-08
- **Critères d'acceptation** :
  - La période close est inchangée ; la correction apparaît dans le Z courant sous la rubrique dédiée.

### 2.4 Sessions de caisse et clôtures (SES)

Périmètre : sessions par poste, fond et mouvements d'espèces, Z de source, clôtures d'établissement, mensuelles et d'exercice, grands totaux (CL § 4 à § 11, MS § 8).

#### F-SES-01 — Ouverture de session avec fond de caisse

- **Description** : Ouverture d'une session par poste avec comptage du fond (par coupures ou global), rappel du dernier comptage, écart signalé ; enregistrement `SESSION_OUVERTURE` et JET miroir.
- **Persona** : tous ; R-CAI, R-RSP · **Priorité** : **MVP** · **Exigences** : LEG-DATA-02, TECH-JET-01
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres oui
- **Différenciation** : Écart de fond scellé et visible au Z.
- **Dépendances** : F-FIS-03
- **Critères d'acceptation** :
  - Aucune vente n'est possible sans session ouverte.
  - Un écart avec le fond attendu produit un JET de gravité ALERTE au-delà du seuil.

#### F-SES-02 — Mouvements d'espèces motivés

- **Description** : Apport, prélèvement, dépense, transfert vers le coffre, avec motif dans une liste fermée et montant ; enregistrement `MOUVEMENT_ESPECES` et miroir JET.
- **Persona** : R-CAI, R-RSP · **Priorité** : **MVP** · **Exigences** : LEG-DATA-02, TECH-JET-01
- **Référence** : Dolibarr partiel · Pastèque partiel (locaux) · TiBillet oui · Odoo oui · Autres oui
- **Différenciation** : Mouvements inaltérables (supprimables dans Odoo).
- **Dépendances** : F-SES-01
- **Critères d'acceptation** :
  - Le théorique espèces de la session intègre chaque mouvement.
  - Un mouvement au-delà du seuil exige un responsable.

#### F-SES-03 — Ouverture du tiroir sans vente

- **Description** : Ouverture manuelle du tiroir hors encaissement, motivée, tracée `TIROIR_SANS_VENTE` (alerte au-delà de N par session `[défaut D-INA-06 : 5]`).
- **Persona** : R-CAI · **Priorité** : **MVP** · **Exigences** : TECH-JET-01
- **Référence** : Dolibarr non (non journalisée) · Pastèque non · TiBillet non · Odoo oui (journalisée) · Autres oui (openpos)
- **Différenciation** : Indicateur de fraude classique, scellé.
- **Dépendances** : F-PER-02
- **Critères d'acceptation** :
  - Chaque ouverture hors vente produit un JET.
  - Le Z et le rapport X affichent le nombre d'ouvertures sans vente.

#### F-SES-04 — Fermeture de session avec comptage

- **Description** : Comptage par moyen (espèces par coupures, chèques, titres), calcul du théorique par le noyau, écarts par moyen, fermeture forcée par responsable ; refus tant que des opérations sont en cours.
- **Persona** : R-CAI, R-RSP · **Priorité** : **MVP** · **Exigences** : LEG-DATA-02
- **Référence** : Dolibarr oui (théorique fourni par le navigateur) · Pastèque oui · TiBillet partiel (pas d'écart) · Odoo oui · Autres oui
- **Différenciation** : Théorique calculé par le noyau, jamais par l'IHM.
- **Dépendances** : F-SES-01
- **Critères d'acceptation** :
  - L'écart est égal à compté − théorique pour chaque moyen.
  - Une session close n'est jamais rouverte ; une erreur se corrige à la session suivante (CL § 11).

#### F-SES-05 — Rapport X

- **Description** : Situation intermédiaire non fiscale de la session ou de la journée, par le même moteur que le Z, sans enregistrement de clôture ; tracé `RAPPORT_X`.
- **Persona** : R-RSP, R-GER · **Priorité** : **MVP** · **Exigences** : LEG-CLOT-01
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres oui (openpos)
- **Différenciation** : Moteur unique X/Z/rapports.
- **Dépendances** : F-SES-06
- **Critères d'acceptation** :
  - Le X n'altère aucun compteur.
  - X et Z calculés au même instant sont identiques sur les totaux.

#### F-SES-06 — Z de source journalier

- **Description** : Clôture journalière par poste, manuelle ou automatique à l'heure de coupure `[défaut D-CLO-01]` : CA HT, TVA par taux, TTC, ventilation par moyen, corrections, GT de période et perpétuel ; enregistrement `CLOTURE` signé ; JET `CLOTURE_EFFECTUEE`.
- **Persona** : tous ; R-RSP · **Priorité** : **MVP** · **Exigences** : LEG-CLOT-01/02, TECH-CLOT-01
- **Référence** : Dolibarr partiel (non stocké, rouvrable) · Pastèque partiel (totaux fournis par le poste) · TiBillet oui (HMAC) · Odoo partiel (TTC seul) · Autres partiel (openpos, sans TVA)
- **Différenciation** : Z signé hors ligne au poste, recalculé et contre-signé au serveur.
- **Dépendances** : F-FIS-01
- **Critères d'acceptation** :
  - Le Z couvre exactement l'intervalle de séquences depuis le Z précédent (aucun trou, aucun recouvrement).
  - Les totaux du Z sont recalculables depuis les tickets par `tilo-verify`.
  - Après le Z, aucune vente ne peut être datée de la journée close.

#### F-SES-07 — Clôture journalière d'établissement

- **Description** : Clôture serveur agrégeant les Z de toutes les sources de l'établissement, échéance paramétrée `[défaut D-CLO-02]`.
- **Persona** : P-COM multi-postes ; R-GER · **Priorité** : **MVP** · **Exigences** : LEG-CLOT-01/02, TECH-MULTI-01
- **Référence** : Dolibarr non · Pastèque partiel · TiBillet oui (par lieu) · Odoo partiel (par société) · Autres non
- **Différenciation** : Agrégation vérifiable (Merkle des Z couverts).
- **Dépendances** : F-SES-06, F-SYN-02
- **Critères d'acceptation** :
  - La clôture d'établissement liste les Z couverts et leurs empreintes.
  - Un poste non synchronisé à l'échéance est signalé, sans blocage des autres.

#### F-SES-08 — Clôtures mensuelles et d'exercice

- **Description** : Cascade automatique J → M → exercice, signées, chaînées, jamais rouvrables ; jeton d'horodatage dédié pour l'exercice `[défaut D-CLO-13]`.
- **Persona** : R-GER, R-CPT · **Priorité** : **MVP** · **Exigences** : LEG-CLOT-01/04/05, TECH-CLOT-01
- **Référence** : Dolibarr partiel (rouvrable) · Pastèque partiel (type non persisté) · TiBillet oui · Odoo partiel · Autres non
- **Différenciation** : Cumuls par taux et par moyen, recalculables ; aucune remise à zéro du perpétuel.
- **Dépendances** : F-SES-06, F-SES-10
- **Critères d'acceptation** :
  - La mensuelle égale la somme des journalières du mois sur chaque rubrique.
  - Une clôture ne peut pas être supprimée ni modifiée (triggers et signature).

#### F-SES-09 — Grand total perpétuel

- **Description** : Cumul absolu depuis la mise en service, jamais remis à zéro, y compris lors des mises à jour ; réinitialisation seulement au changement de système, avec archivage des anciens compteurs.
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : LEG-CLOT-02/03/04, TECH-CLOT-02
- **Référence** : Dolibarr partiel (calculé à la volée) · Pastèque partiel (HT seul) · TiBillet oui (TTC net) · Odoo partiel (par fréquence) · Autres non
- **Différenciation** : Perpétuel par taux et par moyen, stocké et recalculable.
- **Dépendances** : F-SES-06, F-FIS-19
- **Critères d'acceptation** :
  - Le perpétuel du Z n = perpétuel du Z n−1 + total du Z n.
  - Une migration de version conserve le perpétuel à l'identique.

#### F-SES-10 — Exercice paramétrable

- **Description** : Définition des exercices (décalé, premier exercice long) en données de référence fiscales versionnées (`EXERCICE_DEFINI`) `[défaut D-CLO-08]`.
- **Persona** : R-GER, R-CPT · **Priorité** : **MVP** · **Exigences** : LEG-CLOT-01, LEG-ARCH-01
- **Référence** : Dolibarr partiel · Pastèque oui · TiBillet oui · Odoo partiel · Autres non
- **Différenciation** : —
- **Dépendances** : F-SEC-06
- **Critères d'acceptation** :
  - Une modification d'exercice exige la double validation et prend effet au jour métier suivant.
  - Un exercice > 12 mois est accepté selon la règle par défaut [à vérifier : V-07].

#### F-SES-11 — Z de secours au démarrage

- **Description** : Si une journée précédente n'a pas été clôturée, Z de rattrapage automatique (aucune session ouverte) ou confirmé par un habilité `[défaut D-CLO-03]`.
- **Persona** : R-RSP · **Priorité** : **MVP** · **Exigences** : LEG-CLOT-01
- **Référence** : Dolibarr non · Pastèque non · TiBillet oui (filet automatique) · Odoo non · Autres non
- **Différenciation** : —
- **Dépendances** : F-SES-06
- **Critères d'acceptation** :
  - Au démarrage après une journée non close, aucune vente n'est possible avant le Z de secours.
  - Le Z de secours porte le mode de déclenchement dans son canon.

#### F-SES-12 — Restitution du Z

- **Description** : Impression par défaut, désactivable au profit de l'affichage et de l'envoi électronique tracés `[défaut D-CLO-11]` ; rendu exclusivement depuis le canon signé.
- **Persona** : R-RSP, R-GER · **Priorité** : **MVP** · **Exigences** : LEG-CLOT-02, TECH-TICKET-01
- **Référence** : Dolibarr oui · Pastèque oui (3 imprimantes) · TiBillet oui (PDF, e-mail) · Odoo oui · Autres partiel
- **Différenciation** : Mentions du Z issues du canon signé (CL § 10.1).
- **Dépendances** : F-PER-01
- **Critères d'acceptation** :
  - Le Z imprimé et le canon signé présentent les mêmes montants.
  - Une réimpression du Z porte « DUPLICATA ».

#### F-SES-13 — Blocage des opérations sur période close et prérequis de clôture

- **Description** : Refus de toute vente ou correction datée dans une période close ; refus du Z tant que des tentatives de paiement sont sans issue ou que la session n'est pas fermée.
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : LEG-CLOT-05
- **Référence** : Dolibarr oui · Pastèque oui (file vide exigée) · TiBillet oui · Odoo partiel (session > 24 h neutralisée) · Autres non
- **Différenciation** : Invariants vérifiés au poste, à l'ingestion et par `tilo-verify`.
- **Dépendances** : F-SES-06
- **Critères d'acceptation** :
  - Une vente horodatée dans une période close est refusée.
  - Le Z est refusé si une tentative `INITIEE` est sans issue.

#### F-SES-14 — Rapport X hebdomadaire

- **Description** : Situation hebdomadaire non fiscale (pas de clôture hebdomadaire `[défaut D-CLO-14 : a)]`).
- **Persona** : R-GER · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr non · Pastèque non · TiBillet oui (H) · Odoo non · Autres non
- **Différenciation** : —
- **Dépendances** : F-SES-05
- **Critères d'acceptation** :
  - Le rapport hebdomadaire ne crée aucun enregistrement `CLOTURE`.

#### F-SES-15 — Remise en banque et coffre

- **Description** : Préparation d'un bordereau de remise (espèces, chèques) depuis les prélèvements, suivi du coffre.
- **Persona** : R-GER · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr partiel · Pastèque non · TiBillet partiel · Odoo non · Autres non
- **Différenciation** : Bordereau dérivé des mouvements scellés.
- **Dépendances** : F-SES-02
- **Critères d'acceptation** :
  - Le bordereau totalise exactement les prélèvements sélectionnés.

#### F-SES-16 — Sessions par caissier (tiroirs multiples)

- **Description** : Plusieurs sessions simultanées sur un poste, une par caissier et par tiroir.
- **Persona** : P-RES, P-COM · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo partiel · Autres partiel (POS Awesome)
- **Différenciation** : Modèle MVP : session par poste.
- **Dépendances** : D-FON-13
- **Critères d'acceptation** :
  - —

### 2.5 Catalogue (CAT)

Périmètre : données de référence mutables mais **versionnées** (`article_version`, `taux_tva_version`…, MS § 3.5) ; jamais d'`UPDATE` en place.

#### F-CAT-01 — Articles versionnés

- **Description** : Création et modification d'articles (libellé, prix TTC ou HT, taux de TVA, catégorie, unité, codes, actif), chaque modification = nouvelle version + JET `PARAM_MODIFIE` ; les tickets recopient libellé, prix et taux et citent `article_version`.
- **Persona** : R-GER · **Priorité** : **MVP** · **Exigences** : LEG-DATA-01, TECH-STO-05
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui (archivage des tarifs) · Odoo oui · Autres partiel (OSPOS)
- **Différenciation** : Historique complet et prouvé des prix ; aucun effet rétroactif.
- **Dépendances** : F-SYN-05
- **Critères d'acceptation** :
  - Une modification de prix ne change aucun ticket antérieur.
  - Chaque version est liée à un JET de même empreinte (`referentiel.exiger_jet`).

#### F-CAT-02 — Catégories et grilles de boutons

- **Description** : Arborescence de catégories, couleurs, ordre, grilles par poste ou par profil.
- **Persona** : R-GER · **Priorité** : **MVP** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres oui
- **Différenciation** : —
- **Dépendances** : F-CAT-01
- **Critères d'acceptation** :
  - Une grille modifiée est appliquée au poste au prochain jeu de référentiel.

#### F-CAT-03 — Taux de TVA versionnés

- **Description** : Taux en vigueur (métropole 20 %, 10 %, 5,5 %, 2,1 %) en donnée fiscale versionnée (`PARAM_FISCAL_MODIFIE`, double validation), avec date d'effet ; DOM et Corse en V2.
- **Persona** : R-GER, R-CPT · **Priorité** : **MVP (métropole) ; V2 (DOM, Corse)** · **Exigences** : LEG-DATA-01, TECH-VERS-02
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres oui (OSPOS : juridictions)
- **Différenciation** : Changement de taux à effet au jour métier suivant, prouvé.
- **Dépendances** : F-SEC-06
- **Critères d'acceptation** :
  - Un changement de taux exige deux personnes habilitées `[défaut D-STO-10]`.
  - Aucun ticket d'une journée ouverte n'utilise un taux modifié en cours de journée.

#### F-CAT-04 — Identifiants multiples par article

- **Description** : Plusieurs codes typés par article (EAN-13, EAN-8, code interne, préfixe balance), unicité par (type, valeur).
- **Persona** : R-GER · **Priorité** : **MVP** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet non · Odoo oui · Autres oui (openpos : idée)
- **Différenciation** : —
- **Dépendances** : F-ENC-02
- **Critères d'acceptation** :
  - Un même code ne peut être affecté à deux articles actifs.

#### F-CAT-05 — Import et export CSV du catalogue

- **Description** : Import en masse d'articles (création de versions) avec rapport d'erreurs ; export.
- **Persona** : R-GER · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet non · Odoo oui · Autres partiel
- **Différenciation** : Import = versions + JET groupé, réversible par nouvelle version.
- **Dépendances** : F-CAT-01
- **Critères d'acceptation** :
  - Un fichier invalide n'importe rien et liste les erreurs par ligne.
  - Un import réussi produit les versions et les JET correspondants.

#### F-CAT-06 — Variantes

- **Description** : Déclinaisons (taille, couleur) avec codes et prix propres.
- **Persona** : P-COM · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque non · TiBillet partiel (multi-tarifs) · Odoo oui · Autres oui (OSPOS : attributs)
- **Différenciation** : —
- **Dépendances** : F-CAT-01
- **Critères d'acceptation** :
  - Chaque variante a son code et son prix et apparaît distinctement sur le ticket.

#### F-CAT-07 — Menus, formules et compositions

- **Description** : Article composé de groupes de choix (min/max), composants à prix nul ou en supplément ; ventilation de TVA par composant.
- **Persona** : P-RES, P-BOU · **Priorité** : **V1** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr non · Pastèque oui · TiBillet non · Odoo oui (combos) · Autres oui (PosKernel)
- **Différenciation** : Ventilation TVA d'une formule par composant, figée dans le canon.
- **Dépendances** : F-CAT-08
- **Critères d'acceptation** :
  - Une formule incomplète (min non atteint) ne peut pas être ajoutée.
  - Le ticket ventile la TVA par composant.

#### F-CAT-08 — Modificateurs et suppléments

- **Description** : Lignes enfants rattachées à une ligne (suppléments payants, options gratuites, instructions), groupes avec min/max.
- **Persona** : P-RES · **Priorité** : **V1** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr partiel (suppléments) · Pastèque non · TiBillet non · Odoo oui · Autres oui (PosKernel, rustpos)
- **Différenciation** : Lignes enfants figées dans le canon avec prix et taux.
- **Dépendances** : F-CAT-07
- **Critères d'acceptation** :
  - Un supplément payant apparaît comme ligne enfant avec son prix et son taux.

#### F-CAT-09 — Kits et lots

- **Description** : Article vendu comme ensemble d'articles stockés.
- **Persona** : P-COM · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr partiel · Pastèque non · TiBillet non · Odoo oui · Autres oui (OSPOS)
- **Différenciation** : —
- **Dépendances** : F-STK-01
- **Critères d'acceptation** :
  - La vente d'un kit décrémente le stock de chaque composant.

#### F-CAT-10 — Étiquettes de prix et codes-barres

- **Description** : Génération d'étiquettes (PDF, imprimante d'étiquettes) depuis le catalogue.
- **Persona** : P-COM, P-BOU · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet non · Odoo oui · Autres partiel
- **Différenciation** : —
- **Dépendances** : F-PER-07
- **Critères d'acceptation** :
  - L'étiquette reprend le prix de la version courante et le code de l'article.

#### F-CAT-11 — Prix d'achat et marge

- **Description** : Prix d'achat versionné, recopié sur la ligne pour le calcul de marge.
- **Persona** : R-GER · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque non · TiBillet oui (marge brute) · Odoo oui · Autres partiel
- **Différenciation** : Marge calculée sur les données figées à la vente (leçon Pastèque).
- **Dépendances** : F-CAT-01
- **Critères d'acceptation** :
  - La marge d'une période ne varie pas après un changement de prix d'achat.

#### F-CAT-12 — Désactivation sans suppression

- **Description** : Un article, une catégorie, un taux ou un moyen utilisé n'est jamais supprimé : nouvelle version `actif = false`.
- **Persona** : R-GER · **Priorité** : **MVP** · **Exigences** : LEG-INALT-01
- **Référence** : Dolibarr partiel · Pastèque partiel · TiBillet oui · Odoo partiel · Autres oui (openpos)
- **Différenciation** : Aucune suppression physique du référentiel.
- **Dépendances** : F-CAT-01
- **Critères d'acceptation** :
  - La suppression physique d'un article utilisé est impossible (trigger).

#### F-CAT-13 — Allergènes et informations consommateur

- **Description** : Allergènes et mentions par article, affichables au poste et sur le site **[à vérifier : obligations INCO pour la vente en vrac et la restauration]**.
- **Persona** : P-BOU, P-RES, P-WEB · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo partiel · Autres non
- **Différenciation** : —
- **Dépendances** : F-CAT-01
- **Critères d'acceptation** :
  - Les allergènes d'un article sont consultables depuis l'écran de vente.

#### F-CAT-14 — Libellés multilingues

- **Description** : Libellés de catalogue en plusieurs langues (borne, site), le libellé français restant celui du justificatif.
- **Persona** : P-WEB, P-CUL · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque non · TiBillet non · Odoo oui · Autres non
- **Différenciation** : Libellé figé sur la ligne dans la langue du justificatif.
- **Dépendances** : F-ACC-05
- **Critères d'acceptation** :
  - Le justificatif utilise toujours le libellé de référence en français.

### 2.6 Tarification et promotions (TAR)

Périmètre : `regle_prix_version` (MS § 3.5) ; le résultat appliqué est figé sur la ligne.

#### F-TAR-01 — Préréglages de vente et zones tarifaires

- **Description** : Contextes « sur place », « à emporter », « livraison » ou zones tarifaires, avec prix et taux de TVA de substitution, choisis par ticket ; zone par défaut par poste.
- **Persona** : P-RES, P-BOU · **Priorité** : **V1** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr partiel (niveaux de prix) · Pastèque oui · TiBillet non · Odoo oui · Autres non
- **Différenciation** : Taux appliqué figé sur la ligne ; règle versionnée.
- **Dépendances** : F-CAT-03
- **Critères d'acceptation** :
  - Un même article vendu « à emporter » et « sur place » porte les taux paramétrés pour chaque contexte.
  - Le contexte figure sur le ticket.

#### F-TAR-02 — Listes de prix par client ou catégorie de clients

- **Description** : Prix spécifiques ou niveaux de prix appliqués à l'ajout de ligne selon le client.
- **Persona** : P-COM, P-MUL · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque partiel · TiBillet oui (tarifs adhérents) · Odoo oui · Autres non
- **Différenciation** : —
- **Dépendances** : F-CLI-01
- **Critères d'acceptation** :
  - Le prix appliqué est celui de la liste valide à l'heure de la vente.

#### F-TAR-03 — Promotions automatiques

- **Description** : Règles datées : remise par catégorie, « x achetés = y offerts », prix spécial sur période ; ventilation figée sur la ligne.
- **Persona** : P-COM, P-BOU · **Priorité** : **V1** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr non · Pastèque partiel (profils de remise) · TiBillet non · Odoo oui · Autres oui (POS Awesome)
- **Différenciation** : Règle identifiée par sa version sur la ligne ; imprimée.
- **Dépendances** : F-ENC-08
- **Critères d'acceptation** :
  - Une promotion hors période ne s'applique pas.
  - Le ticket indique la promotion appliquée et son montant.

#### F-TAR-04 — Coupons et codes promotionnels

- **Description** : Coupons à usage limité (code-barres ou code saisi), validité, consommation tracée.
- **Persona** : P-COM, P-WEB · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr non · Pastèque oui (coupons datés) · TiBillet partiel (en ligne) · Odoo oui · Autres oui (POS Awesome)
- **Différenciation** : Consommation de coupon = mouvement scellé, jamais un compteur mutable.
- **Dépendances** : F-TAR-03
- **Critères d'acceptation** :
  - Un coupon épuisé ou expiré est refusé.

#### F-TAR-05 — Prix barré sur le justificatif

- **Description** : Impression de l'ancien prix quand le prix appliqué diffère du prix de référence.
- **Persona** : P-COM · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo oui · Autres non
- **Différenciation** : Issu de `prix_reference` du canon.
- **Dépendances** : F-ENC-07
- **Critères d'acceptation** :
  - Le prix barré imprimé correspond à `prix_reference`.

#### F-TAR-06 — Offert

- **Description** : Article offert (remise de 100 %) en mode responsable, distinct d'un paiement par bon cadeau.
- **Persona** : P-RES, P-CUL ; R-RSP · **Priorité** : **V1** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr non · Pastèque non · TiBillet oui · Odoo partiel · Autres non
- **Différenciation** : Offert tracé comme remise, rubrique dédiée du Z.
- **Dépendances** : F-ENC-08
- **Critères d'acceptation** :
  - Un offert exige le droit dédié et apparaît dans la rubrique « offerts » du Z.

#### F-TAR-07 — Prix horaires (happy hour)

- **Description** : Règles de prix selon l'heure et le jour.
- **Persona** : P-RES · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo partiel · Autres non
- **Différenciation** : —
- **Dépendances** : F-TAR-03
- **Critères d'acceptation** :
  - Le prix appliqué dépend de l'heure de validation, figée sur la ligne.

### 2.7 Clients et fidélité (CLI)

Périmètre : le canon fiscal ne porte qu'un **pseudonyme** (`client_ref`, MS § 3.4.1) ; les données personnelles vivent hors des enregistrements scellés (RGPD).

#### F-CLI-01 — Fiche client minimale

- **Description** : Nom, coordonnées, consentements ; rattachement d'un ticket par pseudonyme ; recherche au poste.
- **Persona** : P-COM, P-CUL ; R-CAI, R-GER · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres oui
- **Différenciation** : Aucune donnée nominative dans les enregistrements scellés.
- **Dépendances** : F-CLI-08
- **Critères d'acceptation** :
  - Le canon du ticket ne contient que le pseudonyme du client.
  - La fiche est consultable hors ligne si le client a été synchronisé.

#### F-CLI-02 — Client professionnel pour facturation

- **Description** : SIREN, raison sociale, adresse, n° de TVA intracommunautaire, nécessaires à la facture.
- **Persona** : P-COM, P-BOU ; R-GER · **Priorité** : **V1** · **Exigences** : LEG-EINV-03, LEG-EINV-05
- **Réalisation (2026-12-21, lot N)** : `tilo_facturation::client` (SIREN et SIRET à clé de Luhn, n° de TVA FR à clé calculée depuis le SIREN, adresse et pays) ; client recopié dans le canon `FACTURE` ; versions en ajout seul `referentiel.client_pro_version` (migration 0007).
- **Référence** : Dolibarr oui · Pastèque partiel · TiBillet partiel · Odoo oui · Autres partiel (OSPOS)
- **Différenciation** : Contrôle de format du SIREN et de la clé de TVA.
- **Dépendances** : F-DOC-01
- **Critères d'acceptation** :
  - Une facture B2B exige un SIREN valide.

#### F-CLI-03 — Historique d'achats du client

- **Description** : Liste des tickets et factures d'un client (back-office, poste).
- **Persona** : R-GER, R-CAI · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque oui (JSAdmin) · TiBillet oui · Odoo oui · Autres oui
- **Différenciation** : Lecture depuis les projections immuables.
- **Dépendances** : F-CLI-01
- **Critères d'acceptation** :
  - L'historique liste les tickets rattachés, y compris les corrections.

#### F-CLI-04 — Fidélité à points

- **Description** : Acquisition et utilisation de points selon des règles versionnées ; utilisation des points comme remise ou moyen.
- **Persona** : P-COM, P-BOU · **Priorité** : **V2** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr non · Pastèque non · TiBillet partiel (points/temps) · Odoo oui · Autres oui (OSPOS)
- **Différenciation** : Mouvements de points scellés ; traitement fiscal de la remise fidélité à valider.
- **Dépendances** : F-CLI-01, V-06
- **Critères d'acceptation** :
  - Le solde de points est recalculable depuis les mouvements.
  - L'utilisation de points apparaît sur le ticket.

#### F-CLI-05 — Comptes clients (prépayé, dette)

- **Description** : Voir F-PAI-10 ; relevé de compte imprimable.
- **Persona** : P-CUL · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres oui (openpos)
- **Différenciation** : —
- **Dépendances** : F-PAI-10
- **Critères d'acceptation** :
  - Le relevé reprend chaque mouvement avec son ticket.

#### F-CLI-06 — Cartes cadeaux

- **Description** : Voir F-PAI-11 ; gestion des supports (numéro, code-barres, expiration).
- **Persona** : P-COM · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr non · Pastèque non · TiBillet oui · Odoo oui · Autres oui
- **Différenciation** : —
- **Dépendances** : F-PAI-11
- **Critères d'acceptation** :
  - Une carte expirée est refusée selon la règle paramétrée.

#### F-CLI-07 — Adhésions et abonnements

- **Description** : Vente d'adhésions à durée, tarifs réservés aux adhérents, renouvellement.
- **Persona** : P-CUL · **Priorité** : **V2** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr non · Pastèque non · TiBillet oui · Odoo non · Autres non
- **Différenciation** : —
- **Dépendances** : F-CLI-01, D-FON-05
- **Critères d'acceptation** :
  - Un tarif adhérent n'est proposé qu'à un client adhérent à la date de la vente.

#### F-CLI-08 — Droits RGPD

- **Description** : Accès, rectification, effacement des données personnelles **hors** périmètre fiscal (le pseudonyme reste) ; registre des traitements ; durée de conservation paramétrable.
- **Persona** : R-GER · **Priorité** : **V1** · **Exigences** : LEG-CONS-01
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo partiel · Autres oui (OSPOS : anonymisation)
- **Différenciation** : Séparation par construction : l'effacement ne touche aucun enregistrement scellé.
- **Dépendances** : F-CLI-01
- **Critères d'acceptation** :
  - Après effacement, les tickets restent vérifiables et ne permettent plus d'identifier le client.

### 2.8 Restauration (RES)

#### F-RES-01 — Plan de salle, tables et couverts

- **Description** : Salles, tables positionnées, couverts, état des tables ; tables éphémères.
- **Persona** : P-RES ; R-CAI · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres partiel (OSPOS)
- **Différenciation** : —
- **Dépendances** : F-SYN-10
- **Réalisation (lot M)** : plan de salle d'établissement (zones, tables, couverts, positions, postes de préparation) = référentiel non fiscal versionné en ajout seul (`restauration.plan_salle`, JET `PARAM_MODIFIE` avec l'auteur), défini par l'IA (outils MCP `plan_salle_lire`, `plan_salle_definir`) et transmis aux postes avec la file des commandes à table ; calcul et contrôles dans `tilo_domain::restauration` (D-RES-04). Plan de salle au poste (tables libres ou occupées, montant, ancienneté), tables éphémères admises. Au poste : écran React « Salle » (zones, tables libres ou occupées, couverts, montant, lignes à envoyer), commandes ouvertes conservées par Rust dans un fichier non fiscal par source (réel et formation séparés) et retrouvées après redémarrage ; scénario de bout en bout `tilo-simulateur --salle` (Z puis `tilo-verify` à 0). Affichage sur **les autres** postes : reste à faire (D-RES-06, D-MET-18).
- **Critères d'acceptation** :
  - Une table ouverte affiche son montant et son ancienneté sur tous les postes.

#### F-RES-02 — Commande au fil de l'eau et envoi en préparation

- **Description** : Envoi des lignes nouvelles ou modifiées vers les imprimantes de préparation par (catégorie × point de vente), notes, réimpression tracée.
- **Persona** : P-RES · **Priorité** : **V1** · **Exigences** : TECH-JET-01
- **Référence** : Dolibarr oui (3 imprimantes) · Pastèque oui · TiBillet oui · Odoo oui (différentiel) · Autres partiel (rustpos : après paiement)
- **Différenciation** : Envoi différentiel ; réimpression de bon tracée ; suppression après envoi tracée.
- **Dépendances** : F-PER-08
- **Réalisation (lot M)** : envoi différentiel calculé par `tilo_domain::restauration::bons_differentiels` (bons d'envoi et d'annulation par poste de préparation, routage article puis catégorie puis poste par défaut) ; impression ESC/POS (`tilo_peripheriques::rendu::preparation`, sans prix, mention « NE VAUT PAS JUSTIFICATIF ») sur l'imprimante du poste ou une imprimante réseau ; bons transmis à l'écran de cuisine (F-RES-07). Routage défini par l'outil MCP `routage_cuisine_definir`.
- **Critères d'acceptation** :
  - Seules les lignes non encore envoyées partent en cuisine.
  - Une ligne supprimée après envoi produit un JET `LIGNE_SUPPRIMEE` immédiat.

#### F-RES-03 — Justificatif provisoire (addition)

- **Description** : Addition remise avant paiement = enregistrement `JUSTIFICATIF_PROVISOIRE` scellé ; une modification ultérieure produit un nouveau provisoire référant au précédent ; le ticket final les référence.
- **Persona** : P-RES · **Priorité** : **V1** · **Exigences** : LEG-DATA-03
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo non · Autres non
- **Différenciation** : Exigence légale non couverte par les références.
- **Dépendances** : F-ENC-11
- **Critères d'acceptation** :
  - Chaque addition imprimée existe comme enregistrement scellé.
  - Le ticket final référence tous les provisoires de la table.

#### F-RES-04 — Partage d'addition

- **Description** : Partage par articles, en parts égales ou par montant, chaque partie produisant son ticket.
- **Persona** : P-RES · **Priorité** : **V1** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres non
- **Différenciation** : Partage par montant = tickets à lignes proportionnelles, TVA exacte.
- **Dépendances** : F-RES-03
- **Réalisation (lot M)** : par article ou par couvert (lignes affectées) : **N tickets** par scission de la commande ; à parts égales, par montant ou par couvert en montants : **1 ticket, N règlements** (D-MET-17 a, D-RES-01) ; parts au centime par plus fort reste, centimes restants aux premières parts (D-RES-02, I-RES-01, tests de propriétés). Au poste : requêtes `SCINDER_TABLE` (part détachée, encaissée seule ; abandon d'une part refusé, `POSER_TABLE` l'annule) et `CALCULER_PARTAGE` (parts égales, par montants, par couvert), écran de partage React qui saisit un règlement par part.
- **Critères d'acceptation** :
  - La somme des tickets issus d'un partage égale l'addition au centime près.

#### F-RES-05 — Transfert et fusion de tables

- **Description** : Déplacement de lignes ou de tables entières, fusion de tables.
- **Persona** : P-RES · **Priorité** : **V1** · **Exigences** : TECH-JET-01
- **Référence** : Dolibarr oui · Pastèque partiel · TiBillet oui · Odoo oui · Autres oui (OSPOS)
- **Différenciation** : Transfert tracé si un provisoire a été remis.
- **Dépendances** : F-RES-01
- **Réalisation (lot M)** : transfert d'une table vers une table libre et fusion de deux tables sur le poste propriétaire, tracés dans le journal de service non fiscal du poste (D-RES-03) ; les lignes envoyées en préparation suivent la commande.
- **Critères d'acceptation** :
  - Un transfert après remise d'un provisoire produit un nouveau provisoire.

#### F-RES-06 — Note de restaurant

- **Description** : Justificatif avec les mentions de la réglementation des notes de restaurant **[à vérifier : LEG-TICKET-03]**.
- **Persona** : P-RES · **Priorité** : **V1** · **Exigences** : LEG-TICKET-02/03
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo non · Autres non
- **Différenciation** : —
- **Dépendances** : F-ENC-13
- **Critères d'acceptation** :
  - Le rendu comporte les mentions validées par le juriste.

#### F-RES-07 — Écran cuisine (KDS)

- **Description** : Affichage des commandes en cuisine, statuts de préparation.
- **Persona** : P-RES · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo partiel (module) · Autres oui (rustpos)
- **Différenciation** : —
- **Dépendances** : F-RES-02, D-FON-14
- **Réalisation (lot M, socle avancé en V1)** : écran web simple `/cuisine` servi par `tilo-borne` (jeton d'écran `tilo_kds_…` en empreinte SHA-512, outils MCP `ecran_cuisine_enregistrer`, `ecrans_cuisine_lister`, `ecran_cuisine_revoquer`, `bons_cuisine_lister`) : bons des postes et commandes des bornes routées par le plan, états « prêt » puis « servi » en ajout seul, rafraîchi toutes les 2 s (D-RES-05).
- **Planning de préparation** : écran `/cuisine/planning` (front `apps/tilo-borne/ui-cuisine`, même jeton). Une ligne de bon, de commande de borne ou de commande du site (F-WEB-03, heure promise = début du créneau) est une tâche, prise, terminée ou rendue ; s'y ajoutent les tâches d'avance. Ordre, début conseillé et retards calculés par `tilo-preparation` à chaque lecture. Toutes les tâches d'un bon terminées : bon « prêt » ; bon « prêt » depuis `/cuisine` : tâches terminées ; commande du site « en préparation » puis « prête ». Une annulation retire les tâches pas commencées et signale celles en cours. Rôle porté par le jeton (`PREPARATEUR` par défaut, `RESPONSABLE` : charge par poste, réaffectation, tâches d'avance). Aucun prix, aucune statistique par personne. Temps, capacités et préparateurs réglés au back-office (`/cuisine`) ou par les outils MCP `temps_preparation_*` et `preparateur*`, droit `CATALOGUE_GERER`, JET `PARAM_MODIFIE`.
- **Critères d'acceptation** :
  - Une commande envoyée apparaît en cuisine en moins de 2 s sur le réseau local.

#### F-RES-08 — Prise de commande mobile

- **Description** : Tablette ou téléphone serveur, poste à part entière ou terminal de saisie rattaché.
- **Persona** : P-RES · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque oui (Android) · TiBillet non · Odoo oui · Autres non
- **Différenciation** : Le terminal mobile qui encaisse est une source enrôlée.
- **Dépendances** : F-SYN-07
- **Critères d'acceptation** :
  - Une tablette qui encaisse possède sa propre série de tickets.

#### F-RES-09 — Commande par QR code à table

- **Description** : Le client commande depuis son téléphone ; la commande arrive sur un poste.
- **Persona** : P-RES ; R-CLI · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque non · TiBillet non · Odoo oui · Autres non
- **Différenciation** : Commande non fiscale jusqu'à la remise d'un justificatif. Le volet « QR par table » est livré au MVP par F-RES-12 ; reste en V2 la commande sans table attribuée (lien public, F-WEB-01).
- **Dépendances** : F-WEB-01, F-RES-12
- **Critères d'acceptation** :
  - Une commande QR crée un panier sur la table, sans ticket avant validation.

#### F-RES-12 — Borne de commande à table

- **Description** : Chaque table porte un QR code (jeton signé propre à la table) qui ouvre une PWA : carte publiée, panier, envoi de la commande, suivi (reçue, en préparation, servie), appel du serveur et demande d'addition. La commande arrive dans la file du poste, qui la reprend dans un panier et l'encaisse normalement.
- **Persona** : P-RES ; R-CLI · **Priorité** : **MVP** · **Exigences** : TECH-RES-01 à 03, LEG-DATA-03, LEG-CHAMP-04
- **Référence** : Dolibarr oui · Pastèque non · TiBillet non · Odoo oui · Autres non
- **Différenciation** : Aucun calcul dans le navigateur (prix et totaux par `tilo-domain`, recalcul serveur, rejeu au poste) ; commande non fiscale en ajout seul, reliée au ticket ; bornes enregistrées et révoquées par l'agent IA (outils MCP `borne_enregistrer`, `bornes_lister`, `borne_revoquer`), sans saisie manuelle.
- **Dépendances** : F-RES-01, F-RES-03 ; précise F-RES-09 ; paiement à table : F-ENC-19 (V2)
- **Critères d'acceptation** :
  - Le total affiché par la borne est égal au total du panier repris au poste au même instant.
  - La commande reprise et encaissée cite le ticket fiscal (source, séquence, numéro, empreinte).
  - Une borne révoquée est refusée immédiatement ; enregistrement et révocation sont inscrits au JET.
  - Le récapitulatif porte « NOTE NON VALANT TICKET » ; aucun justificatif n'est émis par la borne.

#### F-RES-10 — Suites et courses

- **Description** : Envoi par suite (entrées, plats, desserts) sur ordre du serveur.
- **Persona** : P-RES · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo oui · Autres non
- **Différenciation** : —
- **Dépendances** : F-RES-02
- **Critères d'acceptation** :
  - Une suite n'est envoyée qu'à la commande « suite ».

#### F-RES-11 — Facturation au volume (tireuses connectées)

- **Description** : Débit de boisson mesuré par une vanne connectée.
- **Persona** : P-CUL · **Priorité** : **Hors périmètre** · **Exigences** : —
- **Référence** : Dolibarr non · Pastèque non · TiBillet oui · Odoo non · Autres non
- **Différenciation** : Matériel spécifique hors cible.
- **Dépendances** : —
- **Critères d'acceptation** :
  - —

### 2.9 Stocks (STK)

Périmètre : données de gestion hors périmètre fiscal (le stock n'est pas une donnée de caisse au sens du BOI), modélisées en mouvements ajoutés.

#### F-STK-01 — Décrément de stock à la vente

- **Description** : Suivi activable par article ; mouvement de sortie à la validation (au serveur à l'ingestion) ; la vente n'est jamais bloquée par un stock insuffisant (paramètre).
- **Persona** : P-COM, P-BOU · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque non · TiBillet oui · Odoo oui · Autres oui (OSPOS, openpos)
- **Différenciation** : Stock dérivé des tickets synchronisés : cohérent avec le hors-ligne.
- **Dépendances** : F-SYN-02
- **Critères d'acceptation** :
  - Le stock théorique = stock initial + entrées − ventes + retours.
  - Un stock négatif est signalé, sans bloquer l'encaissement par défaut.

#### F-STK-02 — Ajustements motivés

- **Description** : Correction de stock avec motif (casse, vol, péremption), par mouvement.
- **Persona** : R-GER · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque non · TiBillet oui · Odoo oui · Autres oui (openpos)
- **Différenciation** : —
- **Dépendances** : F-STK-01
- **Critères d'acceptation** :
  - Un ajustement exige un motif et laisse l'historique intact.

#### F-STK-03 — Alertes de seuil

- **Description** : Seuil minimal par article, liste de réassort.
- **Persona** : R-GER · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque non · TiBillet oui · Odoo oui · Autres partiel
- **Différenciation** : —
- **Dépendances** : F-STK-01
- **Critères d'acceptation** :
  - Un article sous son seuil apparaît dans la liste de réassort.

#### F-STK-04 — Inventaire

- **Description** : Comptage (y compris au lecteur), écarts, inventaire-barrière daté.
- **Persona** : R-GER · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque non · TiBillet partiel · Odoo oui · Autres oui (openpos)
- **Différenciation** : —
- **Dépendances** : F-STK-02
- **Critères d'acceptation** :
  - Les écarts d'inventaire produisent des ajustements datés à la barrière.

#### F-STK-05 — Réceptions et fournisseurs

- **Description** : Bons de réception, fournisseurs, prix d'achat.
- **Persona** : R-GER · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque non · TiBillet non · Odoo oui · Autres oui (openpos)
- **Différenciation** : —
- **Dépendances** : F-CAT-11
- **Critères d'acceptation** :
  - Une réception incrémente le stock et peut mettre à jour le prix d'achat (nouvelle version).

#### F-STK-06 — Multi-emplacements et transferts

- **Description** : Stock par établissement ou emplacement, transferts.
- **Persona** : P-MUL · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque non · TiBillet non · Odoo oui · Autres oui (OSPOS)
- **Différenciation** : —
- **Dépendances** : F-STK-01
- **Critères d'acceptation** :
  - Un transfert est neutre sur le stock total.

#### F-STK-07 — Lots et dates limites

- **Description** : Traçabilité par lot, DLC/DDM.
- **Persona** : P-BOU · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque non · TiBillet non · Odoo oui · Autres non
- **Différenciation** : —
- **Dépendances** : F-STK-05
- **Critères d'acceptation** :
  - Le lot vendu est recopié sur la ligne quand le suivi est actif.

### 2.10 Documents commerciaux (DOC)

#### F-DOC-01 — Facture depuis un ou plusieurs tickets

- **Description** : Enregistrement `FACTURE` distinct, numérotation continue propre, référençant les tickets **sans les modifier** ; mentions légales de facture ; PDF.
- **Persona** : P-COM, P-BOU ; R-CAI, R-GER · **Priorité** : **V1** · **Exigences** : LEG-EINV-03, LEG-EINV-05, LEG-EINV-10, LEG-INALT-01, TECH-EINV-02
- **Réalisation (2026-12-21, lot N)** : crate `tilo-facturation` (canon `FactureCanonV1`, construction depuis les canons scellés des tickets, sans recalcul) ; `DepotPg::emettre_facture` (chaîne serveur `SRV-<etab>`, tête verrouillée, projections `fiscal.facture` et `fiscal.facture_ticket`, garde « un ticket, une facture active » en base) ; outil MCP `facture_creer` (droit `FACTURE_EMETTRE`, sans validation ligne à ligne) ; écran back-office « Factures » (consultation, XML CII et PDF).
- **Référence** : Dolibarr oui (ticket = facture) · Pastèque non · TiBillet non · Odoo oui · Autres partiel (OSPOS)
- **Différenciation** : Ticket et facture distincts (leçon Dolibarr) ; la facture ne double pas le CA.
- **Dépendances** : F-CLI-02
- **Critères d'acceptation** :
  - Une facture ne change aucun total de clôture (le CA vient des tickets).
  - Un ticket ne peut être facturé qu'une fois (hors facture d'avoir).

#### F-DOC-02 — Facture d'avoir

- **Description** : `FACTURE` négative référençant la facture d'origine et le ticket de correction ; miroir JET `CONTRE_PASSATION`.
- **Persona** : R-GER · **Priorité** : **V1** · **Exigences** : LEG-INALT-02, LEG-EINV-06
- **Réalisation (2026-12-21, lot N)** : avoir **total** de nature `AVOIR` (montants opposés, numéro, date et empreinte de l'originale, motif), miroir JET `CONTRE_PASSATION` dans la même transaction ; outil MCP `facture_avoir` (droit `FACTURE_AVOIR`). Avoir partiel : D-FAC-06.
- **Référence** : Dolibarr oui · Pastèque non · TiBillet non · Odoo oui · Autres non
- **Différenciation** : —
- **Dépendances** : F-DOC-01, F-COR-02
- **Critères d'acceptation** :
  - Une facture d'avoir référence sa facture d'origine par son empreinte.

#### F-DOC-03 — Facturation électronique

- **Description** : Émission des factures B2B au format du socle (CII, UBL, Factur-X : LEG-EINV-04) via une plateforme agréée, états tracés en `EINV_TRANSMISSION` ; obligation d'émission des PME au 01/09/2027 (BOI-TVA-DECLA-20-30-50 § 10).
- **Persona** : P-COM, P-BOU ; R-GER · **Priorité** : **V1** · **Exigences** : LEG-EINV-01/03/04/05/10, TECH-EINV-01, TECH-EINV-03
- **Réalisation partielle (2026-12-21, lot N)** : XML CII EN 16931 (profil Factur-X EN 16931, cadre BT-23 `B7` / `S7`) et PDF lisible avec le XML en pièce jointe, générés depuis le canon scellé (`tilo_facturation::cii`, `::pdf`) ; contrôles de règles EN 16931 en Rust. Restent : PDF/A-3 (D-FAC-03), validation XSD / Schematron officielle (D-FAC-04), connecteur PA et `EINV_TRANSMISSION` (D-FAC-05).
- **Référence** : Dolibarr partiel [étude] · Pastèque non · TiBillet non · Odoo partiel [étude] · Autres non
- **Différenciation** : Connecteur interne sur API publique, aucun SDK propriétaire.
- **Dépendances** : F-DOC-01, F-INT-03, V-19
- **Critères d'acceptation** :
  - Chaque transmission et chaque accusé sont des enregistrements ajoutés.
  - La facture électronique est générée depuis l'enregistrement `FACTURE`.

#### F-DOC-04 — Acomptes et commandes spéciales

- **Description** : Commande client (gâteau, commande click & collect) avec acompte, solde au retrait.
- **Persona** : P-BOU, P-WEB · **Priorité** : **V2** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr partiel · Pastèque non · TiBillet non · Odoo partiel · Autres non
- **Différenciation** : Traitement TVA de l'acompte à valider.
- **Dépendances** : D-FON-04
- **Critères d'acceptation** :
  - L'acompte et le solde sont deux tickets liés.

#### F-DOC-05 — Devis et bons de commande

- **Description** : Devis imprimable, transformable en ticket ou facture.
- **Persona** : P-COM · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque non · TiBillet non · Odoo oui · Autres oui (OSPOS)
- **Différenciation** : Devis non fiscal ; conversion tracée.
- **Dépendances** : F-DOC-01
- **Critères d'acceptation** :
  - Un devis n'entre dans aucun total.

### 2.11 Back-office et reporting (BO)

Périmètre : application web (Leptos SSR + axum `[défaut D-IHM-03]`) en lecture des projections immuables ; écriture uniquement de données de référence versionnées.

#### F-BO-01 — Consultation des tickets et corrections

- **Description** : Recherche multicritère (date, poste, opérateur, montant, numéro), détail d'un ticket et de ses corrections liées, réimpression en duplicata.
- **Persona** : R-GER, R-RSP, R-CTL · **Priorité** : **MVP** · **Exigences** : LEG-DATA-04, LEG-INALT-05
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres oui
- **Différenciation** : Affichage de l'état de vérification de chaque ticket.
- **Dépendances** : F-FIS-05
- **Critères d'acceptation** :
  - Un ticket corrigé affiche les liens vers ses corrections et inversement.
  - Une réimpression depuis le back-office est un duplicata tracé.

#### F-BO-02 — Rapports de ventes

- **Description** : Ventes par période, poste, opérateur, moyen, taux de TVA, catégorie, article ; calculés par le moteur unique depuis les clôtures et les tickets.
- **Persona** : R-GER, R-CPT · **Priorité** : **MVP (TVA, moyens, période) ; V1 (articles, catégories, opérateurs)** · **Exigences** : LEG-CLOT-02
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui (rapport très complet) · Odoo oui · Autres oui (openpos, rustpos)
- **Différenciation** : Rapports réconciliés avec les Z signés.
- **Dépendances** : F-SES-06
- **Critères d'acceptation** :
  - Le total TTC d'un rapport sur une période close égale la somme des Z de la période.

#### F-BO-03 — Consultation des clôtures

- **Description** : Liste et détail des Z, clôtures d'établissement, mensuelles, d'exercice ; perpétuels ; état de vérification.
- **Persona** : R-GER, R-CPT, R-CTL · **Priorité** : **MVP** · **Exigences** : LEG-CLOT-04, TECH-ACCES-01
- **Référence** : Dolibarr partiel · Pastèque oui · TiBillet oui · Odoo partiel · Autres non
- **Différenciation** : Totaux en ligne même après purge (LEG-ARCH-07).
- **Dépendances** : F-SES-08
- **Critères d'acceptation** :
  - Une clôture affichée présente son empreinte et le résultat de vérification de ses signatures.

#### F-BO-04 — Tableau de bord

- **Description** : CA du jour, nombre de tickets, panier moyen, état des postes et de la synchronisation.
- **Persona** : R-GER · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr partiel · Pastèque non · TiBillet oui (indicateurs) · Odoo oui · Autres oui (rustpos)
- **Différenciation** : Inclut l'état de la conformité (postes en retard, alertes JET).
- **Dépendances** : F-SYN-04
- **Critères d'acceptation** :
  - Le tableau de bord signale tout poste non synchronisé depuis plus du seuil.

#### F-BO-05 — Rapport d'écarts de caisse

- **Description** : Écarts de comptage par session, poste, opérateur, moyen.
- **Persona** : R-GER · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr partiel · Pastèque oui · TiBillet partiel · Odoo oui · Autres oui (POS Awesome)
- **Différenciation** : —
- **Dépendances** : F-SES-04
- **Critères d'acceptation** :
  - Le rapport liste chaque session avec son écart par moyen.

#### F-BO-06 — Exports de rapports

- **Description** : CSV (BOM UTF-8 `[défaut D-A03]`, formules neutralisées `[défaut D-A04]`), tableur, PDF.
- **Persona** : R-GER, R-CPT · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres oui (rustpos)
- **Différenciation** : Neutralisation des formules CSV.
- **Dépendances** : F-BO-02
- **Critères d'acceptation** :
  - Une cellule commençant par « = » est neutralisée dans les CSV produits.

#### F-BO-07 — Rapport « trous et anomalies »

- **Description** : Synthèse des événements JET de synchronisation et d'intégrité (trou, fork, rollback, retour excédentaire, horloge).
- **Persona** : R-GER, R-TEC · **Priorité** : **MVP** · **Exigences** : LEG-INALT-03, TECH-JET-01
- **Référence** : Dolibarr non · Pastèque partiel (rejets) · TiBillet non · Odoo non · Autres oui (openpos : quarantaine)
- **Différenciation** : Alimenté par le JET serveur, jamais par une mise à jour d'état.
- **Dépendances** : F-SYN-03
- **Critères d'acceptation** :
  - Chaque anomalie listée renvoie à son événement JET.

#### F-BO-08 — Gestion du référentiel

- **Description** : Écrans de gestion des articles, catégories, taux, moyens, utilisateurs, rôles, établissement, postes, paramètres ; chaque enregistrement crée une version et un JET.
- **Persona** : R-GER · **Priorité** : **MVP** · **Exigences** : TECH-VERS-02
- **Référence** : Dolibarr oui · Pastèque oui (JSAdmin) · TiBillet oui · Odoo oui · Autres oui
- **Différenciation** : Historique versionné consultable pour chaque objet.
- **Dépendances** : F-CAT-01, F-SEC-01
- **Critères d'acceptation** :
  - L'historique d'un objet liste toutes ses versions avec auteur et JET.

#### F-BO-09 — Consolidation multi-établissements

- **Description** : Rapports agrégés et comparatifs entre établissements d'un même assujetti.
- **Persona** : P-MUL ; R-GER · **Priorité** : **V2** · **Exigences** : TECH-MULTI-01
- **Référence** : Dolibarr oui · Pastèque non · TiBillet partiel · Odoo oui · Autres non
- **Différenciation** : Agrégation en lecture, chaînes restant séparées.
- **Dépendances** : F-ADM-08
- **Critères d'acceptation** :
  - La consolidation égale la somme des clôtures des établissements.

#### F-BO-10 — Envoi programmé de rapports

- **Description** : Envoi périodique de rapports (Z, ventes) par courriel.
- **Persona** : R-GER, R-CPT · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr non · Pastèque non · TiBillet oui · Odoo partiel · Autres non
- **Différenciation** : —
- **Dépendances** : F-BO-02
- **Critères d'acceptation** :
  - L'envoi utilise le même moteur que l'écran.

### 2.12 E-commerce et click & collect (WEB)

Périmètre : sites en axum + askama + htmx `[défaut D-IHM-04]` ; chaque site encaissant est un **poste virtuel** signé par le serveur (MS § 7.6).

F-WEB-01 à F-WEB-04 sont servies par [`apps/tilo-site`](../../apps/tilo-site/README.md) (Laravel Rust, Inertia et React, troisième possibilité ouverte par D-IHM-04). Le paiement en ligne n'a pour l'instant qu'un prestataire simulé ; F-WEB-02 se limite à la carte, sans photo.

#### F-WEB-01 — Poste virtuel web

- **Description** : Source fiscale serveur (`W-…`) avec sa chaîne, son compteur, ses clés et son JET, recevant les ventes en ligne.
- **Persona** : P-WEB · **Priorité** : **V2** · **Exigences** : TECH-MULTI-01, LEG-CHAMP-04
- **Référence** : Dolibarr non · Pastèque non · TiBillet partiel · Odoo partiel · Autres non
- **Différenciation** : Vente en ligne dans le même périmètre de preuve que la caisse.
- **Dépendances** : F-FIS-01
- **Critères d'acceptation** :
  - Une vente en ligne produit un `TICKET` signé dans la chaîne du poste virtuel.
  - Le poste virtuel participe aux clôtures de l'établissement.

#### F-WEB-02 — Vitrine et catalogue en ligne

- **Description** : Publication d'une sélection du catalogue (prix, photos, disponibilité).
- **Persona** : P-WEB · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr partiel · Pastèque non · TiBillet oui (billetterie) · Odoo oui · Autres non
- **Différenciation** : Catalogue issu des mêmes versions que la caisse.
- **Dépendances** : F-CAT-01
- **Critères d'acceptation** :
  - Un changement de prix est visible en ligne après application du référentiel.

#### F-WEB-03 — Click & collect

- **Description** : Commande en ligne, préparation, retrait en magasin, créneaux et capacité ; paiement en ligne ou au retrait.
- **Persona** : P-WEB, P-BOU · **Priorité** : **V2** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr partiel · Pastèque non · TiBillet non · Odoo oui · Autres non
- **Différenciation** : Moment d'enregistrement fiscal explicite.
- **Dépendances** : D-FON-03, F-DOC-04
- **Critères d'acceptation** :
  - Une commande payée au retrait n'est enregistrée qu'à l'encaissement en magasin.
  - Une commande payée en ligne est enregistrée par le poste virtuel selon D-FON-03.

#### F-WEB-04 — Paiement en ligne

- **Description** : Encaissement en ligne via l'API publique documentée d'un prestataire de paiement, sans SDK propriétaire.
- **Persona** : P-WEB · **Priorité** : **V2** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr partiel (Stripe) · Pastèque non · TiBillet oui (Stripe) · Odoo oui · Autres non
- **Différenciation** : Intégration maison sur API HTTP documentée.
- **Dépendances** : D-FON-09
- **Critères d'acceptation** :
  - Un paiement en ligne réussi produit un règlement référencé par l'identifiant du prestataire.

#### F-WEB-05 — Billetterie et réservations

- **Description** : Événements, billets, contrôle d'accès.
- **Persona** : P-CUL · **Priorité** : **Hors périmètre (réévaluer en V2)** · **Exigences** : LEG-CHAMP-08
- **Référence** : Dolibarr non · Pastèque non · TiBillet oui · Odoo non · Autres non
- **Différenciation** : Obligations adaptées propres à la billetterie de spectacles.
- **Dépendances** : D-FON-05
- **Critères d'acceptation** :
  - —

### 2.13 Périphériques (PER)

Périmètre : crate interne `caisse-devices` (traits `TicketPrinter`, `CashDrawer`, `CustomerDisplay`, `Scanner`, `Scale`, `PaymentTerminal`), implémentations maison sur protocoles documentés (IHM § 3).

#### F-PER-01 — Imprimante ticket ESC/POS

- **Description** : Encodeur ESC/POS interne (texte, styles, logo, codes-barres, QR, coupe) sur USB, série ou TCP 9100 ; rendu depuis le canon scellé ; mentions « DUPLICATA » et « FORMATION » imposées par le rendu.
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : LEG-TICKET-04, TECH-TICKET-01
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui (ePOS, IoT) · Autres oui (openpos)
- **Différenciation** : Rendu certifiable sans dépendance tierce.
- **Dépendances** : —
- **Critères d'acceptation** :
  - Le ticket imprimé est généré uniquement depuis le canon scellé (test de snapshot).
  - Un échec (papier, capot, déconnexion) produit `ECHEC_IMPRESSION`.

#### F-PER-02 — Tiroir-caisse

- **Description** : Ouverture par impulsion via l'imprimante, uniquement à l'encaissement espèces ou par `TIROIR_SANS_VENTE`.
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : TECH-JET-01
- **Référence** : Dolibarr oui (non journalisé) · Pastèque oui · TiBillet oui · Odoo oui · Autres oui
- **Différenciation** : Toute ouverture est tracée.
- **Dépendances** : F-PER-01, F-SES-03
- **Critères d'acceptation** :
  - Aucune commande d'ouverture n'est émise sans vente espèces ou JET associé.
  - Le tiroir est désactivé en mode formation `[défaut D-STO-12]`.

#### F-PER-03 — Lecteur de codes-barres

- **Description** : Mode clavier (wedge), HID POS ou série ; distinction de la saisie manuelle.
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet non · Odoo oui · Autres oui
- **Différenciation** : —
- **Dépendances** : —
- **Critères d'acceptation** :
  - Une lecture rapide n'est jamais confondue avec une saisie clavier dans un champ de quantité.

#### F-PER-04 — Afficheur client

- **Description** : Second écran (fenêtre IHM) ou afficheur VFD série : lignes, total, rendu ; mention « FORMATION » en mode formation.
- **Persona** : P-COM, P-BOU · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet non · Odoo oui · Autres oui (rustpos)
- **Différenciation** : —
- **Dépendances** : —
- **Critères d'acceptation** :
  - L'afficheur montre le total identique à celui du poste.

#### F-PER-05 — Balance

- **Description** : Pilote série maison sur protocoles publiés par les fabricants **[à vérifier]** ; lecture du poids stable.
- **Persona** : P-BOU · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr partiel · Pastèque oui · TiBillet non · Odoo oui · Autres non
- **Différenciation** : Exigences de métrologie légale à confirmer.
- **Dépendances** : F-ENC-04, D-FON-02
- **Critères d'acceptation** :
  - Le pilote rejette les poids instables ou négatifs.

#### F-PER-06 — Terminal de paiement

- **Description** : Voir F-PAI-03 (autonome, MVP) et F-PAI-04 (intégré, V1).
- **Persona** : tous · **Priorité** : **MVP (autonome) ; V1 (intégré)** · **Exigences** : LEG-SANC-03
- **Référence** : Dolibarr partiel · Pastèque partiel · TiBillet partiel · Odoo oui · Autres non
- **Différenciation** : Aucun SDK constructeur.
- **Dépendances** : D-TPE-01, D-TPE-02
- **Critères d'acceptation** :
  - Voir F-PAI-03 et F-PAI-04.

#### F-PER-07 — Impression A4 et PDF

- **Description** : Factures, Z, rapports en PDF (typst ou pdf-writer) et impression système.
- **Persona** : R-GER, R-CPT · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres partiel
- **Différenciation** : PDF/A pour les documents archivés [à vérifier : D-A03/V-20].
- **Dépendances** : —
- **Critères d'acceptation** :
  - Le PDF d'une facture reprend les montants de l'enregistrement `FACTURE`.

#### F-PER-08 — Imprimantes de préparation et routage

- **Description** : Plusieurs imprimantes avec filtres (catégorie × point de vente).
- **Persona** : P-RES · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres oui (rustpos)
- **Différenciation** : —
- **Dépendances** : F-RES-02
- **Critères d'acceptation** :
  - Une ligne est imprimée sur l'imprimante de sa catégorie et seulement sur celle-ci.

#### F-PER-09 — Simulateurs de périphériques

- **Description** : Imprimante, tiroir, balance, TPE simulés pour les tests, la démonstration et le mode formation.
- **Persona** : R-TEC · **Priorité** : **MVP** · **Exigences** : TECH-ECOLE-01
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo partiel · Autres non
- **Différenciation** : Scénarios fiscaux de bout en bout reproductibles en CI.
- **Dépendances** : —
- **Critères d'acceptation** :
  - La suite de scénarios fiscaux s'exécute sans matériel.

#### F-PER-10 — Supervision des périphériques

- **Description** : État en temps réel (papier, capot, connexion), erreurs tracées `PERIPHERIQUE_ERREUR`.
- **Persona** : R-CAI, R-TEC · **Priorité** : **MVP** · **Exigences** : TECH-JET-01
- **Référence** : Dolibarr non · Pastèque partiel · TiBillet non · Odoo partiel · Autres non
- **Différenciation** : —
- **Dépendances** : F-PER-01
- **Critères d'acceptation** :
  - Une imprimante déconnectée est signalée avant la validation suivante.

#### F-PER-11 — Badge opérateur NFC

- **Description** : Identification de l'opérateur par badge.
- **Persona** : P-RES, P-CUL · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr non · Pastèque non · TiBillet oui (carte) · Odoo oui (badge) · Autres non
- **Différenciation** : —
- **Dépendances** : F-SEC-02
- **Critères d'acceptation** :
  - Un badge révoqué est refusé et l'échec est tracé.

### 2.14 Hors-ligne et synchronisation (SYN)

Périmètre : MS § 7, INA § 5.8-5.10 ; TECH-STO-06.

#### F-SYN-01 — Encaissement complet hors ligne

- **Description** : Vente, correction, session, Z de source, impression et signature sans réseau, sur SQLite local (WAL, triggers, authorizer).
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : TECH-STO-06
- **Référence** : Dolibarr non · Pastèque oui (cache, file) · TiBillet non · Odoo oui · Autres oui (openpos, POS Awesome)
- **Différenciation** : Sécurisé à l'émission (Odoo chaîne au serveur, F6).
- **Dépendances** : F-FIS-01
- **Critères d'acceptation** :
  - Un poste débranché du réseau pendant une journée produit des tickets et un Z vérifiables.
  - Les seuils d'alerte et de blocage `[défaut D-STO-05]` s'appliquent.

#### F-SYN-02 — Synchronisation append-only idempotente

- **Description** : Outbox dérivée de la chaîne locale, envoi par lots, idempotence par (source, séquence, empreinte), reprises à délai croissant ; le serveur ajoute et ne réécrit jamais.
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : TECH-STO-06, LEG-INALT-01
- **Référence** : Dolibarr non · Pastèque partiel (file 10 s) · TiBillet non · Odoo oui · Autres oui (POS Awesome)
- **Différenciation** : Le poste garde sa chaîne jusqu'à archive vérifiée (pas de vidage, leçon openpos).
- **Dépendances** : F-SYN-01
- **Critères d'acceptation** :
  - Une coupure en cours de lot ne produit ni doublon ni trou.
  - Un enregistrement déjà reçu et identique est acquitté sans réécriture.

#### F-SYN-03 — Contrôles serveur : trous, forks, rollback

- **Description** : Rejet ou alerte sur trou de séquence, divergence de chaîne, retour arrière, signature invalide ; événements scellés dans `SRV-<etab>`.
- **Persona** : R-GER, R-TEC · **Priorité** : **MVP** · **Exigences** : LEG-INALT-03/04, TECH-STO-04
- **Référence** : Dolibarr non · Pastèque partiel (rejets tracés) · TiBillet non · Odoo non · Autres oui (openpos)
- **Différenciation** : Aucune exclusion des totaux : la quarantaine est un événement ajouté.
- **Dépendances** : F-SYN-02
- **Critères d'acceptation** :
  - Un trou de séquence produit un JET serveur et bloque l'acquittement au-delà du trou.
  - Un enregistrement falsifié est détecté avec un message précis.

#### F-SYN-04 — État réseau et seuils hors ligne

- **Description** : Indicateur permanent au poste, alertes (15 min, 24 h) et blocage du Z local au-delà de 72 h sans Z imprimé `[défaut D-STO-05]`.
- **Persona** : R-CAI, R-GER · **Priorité** : **MVP** · **Exigences** : TECH-STO-06
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo partiel · Autres oui (POS Awesome)
- **Différenciation** : Seuils = paramètres fiscaux versionnés.
- **Dépendances** : F-SYN-01
- **Critères d'acceptation** :
  - L'indicateur passe à l'état hors ligne en moins de 10 s après la coupure.

#### F-SYN-05 — Distribution du référentiel

- **Description** : Jeu de référentiel identifié par son empreinte, inséré en ajout seul au poste, `REFERENTIEL_APPLIQUE` avant usage ; application des paramètres fiscaux au jour métier suivant.
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : TECH-VERS-02
- **Référence** : Dolibarr partiel · Pastèque oui (cache) · TiBillet non · Odoo oui · Autres oui (openpos)
- **Différenciation** : Chaque ticket est rattachable au jeu de référentiel utilisé.
- **Dépendances** : F-CAT-01
- **Critères d'acceptation** :
  - Un poste n'utilise jamais un jeu de référentiel non tracé.

#### F-SYN-06 — Heure fiable et dérive d'horloge

- **Description** : Double horodatage poste/serveur, `HORLOGE_ANOMALIE` au-delà de 5 min, blocage au-delà de 10 min hors ligne `[défaut D-CLO-07]`, correction confirmée `HEURE_CORRIGEE`.
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : LEG-DATA-01, TECH-JET-01
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo non · Autres partiel (openpos)
- **Différenciation** : —
- **Dépendances** : F-SYN-02
- **Critères d'acceptation** :
  - Un recul d'horloge est détecté et tracé.
  - La contre-signature serveur porte l'heure serveur.

#### F-SYN-07 — Enrôlement de poste

- **Description** : Code court à usage unique, génération des clés au poste (TPM si disponible), certificats des deux PKI, identifiant de source.
- **Persona** : R-TEC, R-GER · **Priorité** : **MVP** · **Exigences** : LEG-SECU-03, TECH-STO-03
- **Référence** : Dolibarr non · Pastèque partiel · TiBillet oui (PIN) · Odoo oui (identifiant appareil) · Autres oui (openpos)
- **Différenciation** : Clés ML-DSA-87 et ECDSA P-384 distinctes, jamais exportées en clair.
- **Dépendances** : F-SEC-07
- **Critères d'acceptation** :
  - Un code d'enrôlement expiré ou réutilisé est refusé.
  - Un poste enrôlé possède deux certificats distincts.

#### F-SYN-08 — Remplacement, réinstallation, restauration de poste

- **Description** : Nouvelle source ou nouvelle époque ; un compteur ne recule jamais ; restauration de sauvegarde détectée.
- **Persona** : R-TEC · **Priorité** : **MVP** · **Exigences** : LEG-INALT-04, TECH-NUM-01
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo non · Autres oui (openpos : époque)
- **Différenciation** : Détection prouvable d'une restauration.
- **Dépendances** : F-SYN-03
- **Critères d'acceptation** :
  - La restauration d'une ancienne base de poste est détectée par le serveur.
- **État** : une source restaurée sans preuve de sa dernière tête est figée au poste, puis remplacée par une source successeur (`P01` → `P01B`) ; poste synchronisé : outil MCP `poste_remplacer`, dossier déposé sur la caisse, ouverture par un responsable. Restent ouverts D-EXP-11 à 14 ; `ROLLBACK_DETECTE` n'est pas inscrit.

#### F-SYN-09 — Rétention locale et réserve disque

- **Description** : Rétention 13 mois, réserve 500 Mo et lest 256 Mo `[défaut D-STO-11]`, alerte avant saturation.
- **Persona** : R-TEC · **Priorité** : **MVP** · **Exigences** : LEG-CONS-01
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo non · Autres non
- **Différenciation** : —
- **Dépendances** : F-SYN-02
- **Critères d'acceptation** :
  - Le poste bloque proprement l'encaissement avant saturation, sans corruption.

#### F-SYN-10 — Partage temps réel des commandes ouvertes

- **Description** : Tables et paniers ouverts visibles et modifiables depuis plusieurs postes (WebSocket), verrou optimiste.
- **Persona** : P-RES · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr non · Pastèque non · TiBillet oui (verrou optimiste) · Odoo oui · Autres oui (rustpos)
- **Différenciation** : Données non fiscales ; chaque validation reste locale au poste qui encaisse.
- **Dépendances** : F-RES-01
- **Critères d'acceptation** :
  - Deux modifications concurrentes d'une table sont signalées.

### 2.15 Sécurité et utilisateurs (SEC)

#### F-SEC-01 — Utilisateurs, rôles et permissions

- **Description** : Rôles versionnés (`role_version`, `attribution_role_version`) par établissement ; permissions fines (retours, remises, prix, tiroir, Z, paramètres) ; nom d'affichage court sur les tickets `[défaut D-STO-09]`.
- **Persona** : R-GER · **Priorité** : **MVP** · **Exigences** : TECH-VERS-02
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui (3 niveaux) · Autres oui (OSPOS)
- **Différenciation** : Toute modification de droits est un JET.
- **Dépendances** : F-BO-08
- **Critères d'acceptation** :
  - Un utilisateur sans le droit « retour » ne peut pas créer de `RETOUR`.
  - Une modification de rôle produit `PARAM_MODIFIE` (ou `PARAM_FISCAL_MODIFIE` pour les droits fiscaux).

#### F-SEC-02 — Authentification

- **Description** : PIN au poste, mot de passe au back-office, dérivation Argon2id `[défaut D-INA-08]`, secrets hors enregistrements scellés, verrouillage après 5 échecs `[défaut D-INA-06]`.
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : TECH-JET-01
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui (PIN SHA-1 non salé, F16) · Autres partiel (rustpos : PIN sans sel)
- **Différenciation** : Aucune empreinte faible ; JET `CONNEXION`, `ECHEC_CONNEXION`, `COMPTE_VERROUILLE`.
- **Dépendances** : —
- **Critères d'acceptation** :
  - Un PIN est stocké uniquement sous forme Argon2id.
  - Le 5ᵉ échec consécutif verrouille le compte et produit un JET.

#### F-SEC-03 — Changement rapide d'opérateur et verrouillage

- **Description** : Bascule d'opérateur en deux appuis, verrouillage automatique après inactivité.
- **Persona** : P-RES, P-BOU · **Priorité** : **MVP** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres oui
- **Différenciation** : —
- **Dépendances** : F-SEC-02
- **Critères d'acceptation** :
  - Après le délai d'inactivité, l'écran se verrouille sans perdre le panier.

#### F-SEC-04 — Autorisation superviseur ponctuelle

- **Description** : Un responsable autorise une action au-delà des droits du caissier ; double identité (opérateur, responsable) dans le canon et le JET.
- **Persona** : R-CAI, R-RSP · **Priorité** : **MVP** · **Exigences** : TECH-JET-01
- **Référence** : Dolibarr non · Pastèque partiel · TiBillet partiel (mode gérant) · Odoo partiel · Autres oui (openpos)
- **Différenciation** : Double identité scellée.
- **Dépendances** : F-SEC-01
- **Critères d'acceptation** :
  - Le ticket autorisé porte le champ `responsable`.

#### F-SEC-05 — Accès lecture seule de l'administration

- **Description** : Compte dédié en lecture seule, export intégral, vérificateur, manuel en français.
- **Persona** : R-CTL · **Priorité** : **MVP** · **Exigences** : LEG-DATA-04, TECH-ACCES-01
- **Référence** : Dolibarr partiel · Pastèque partiel · TiBillet oui · Odoo non · Autres non
- **Différenciation** : Vérification indépendante possible sans l'éditeur.
- **Dépendances** : F-FIS-12
- **Critères d'acceptation** :
  - Le compte contrôleur ne dispose d'aucune action d'écriture.

#### F-SEC-06 — Double validation des paramètres fiscaux

- **Description** : Taux, arrondis, heure de coupure, exercices, mentions, seuils, droits fiscaux : deux personnes habilitées distinctes `[défaut D-STO-10]`, effet au jour métier suivant.
- **Persona** : R-GER · **Priorité** : **MVP** · **Exigences** : TECH-VERS-02
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo non · Autres non
- **Différenciation** : —
- **Dépendances** : F-BO-08
- **Critères d'acceptation** :
  - Un paramètre fiscal proposé par une personne n'est pas appliqué sans validation d'une seconde.

#### F-SEC-07 — Gestion des clés et PKI parallèles

- **Description** : Deux PKI (ML-DSA-87, ECDSA P-384), clés poste protégées (TPM si disponible), HSM serveur `[défaut D-STO-04]` (SoftHSM en développement), rotation et révocation, opérateur des AC `[défaut D-STO-02]`.
- **Persona** : R-TEC · **Priorité** : **MVP** · **Exigences** : LEG-SECU-03, TECH-CONS-02
- **Référence** : Dolibarr non (HMAC) · Pastèque non (hash sans clé) · TiBillet non (HMAC) · Odoo non · Autres non
- **Différenciation** : Seule solution à signature asymétrique, post-quantique.
- **Dépendances** : ADR 0001, D-STO-02/03/04
- **Critères d'acceptation** :
  - Les clés privées ne sont jamais stockées dans la base de données.
  - Un certificat révoqué n'est plus accepté pour de nouveaux enregistrements.

#### F-SEC-08 — Transport sécurisé

- **Description** : TLS 1.3 avec ML-KEM-1024, authentification mutuelle poste/serveur.
- **Persona** : R-TEC · **Priorité** : **MVP** · **Exigences** : ADR 0001
- **Référence** : Dolibarr partiel · Pastèque partiel · TiBillet partiel · Odoo partiel · Autres partiel
- **Différenciation** : Échange de clés post-quantique.
- **Dépendances** : D-STO-15 (tranchée)
- **Critères d'acceptation** :
  - Un poste sans certificat valide ne peut pas synchroniser.

#### F-SEC-09 — Durcissement du poste

- **Description** : Mode kiosque, instance unique, verrou SQLite exclusif `[défaut D-INA-03]`, aucun accès système depuis l'IHM.
- **Persona** : R-TEC · **Priorité** : **MVP** · **Exigences** : LEG-INALT-03
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo non · Autres oui (PosKernel : instance unique)
- **Différenciation** : —
- **Dépendances** : —
- **Critères d'acceptation** :
  - Le lancement d'une seconde instance est refusé.

#### F-SEC-10 — Sécurité du back-office

- **Description** : Authentification forte (second facteur) pour les rôles administrateur, journal de connexion.
- **Persona** : R-GER · **Priorité** : **V1** · **Exigences** : TECH-JET-01
- **Référence** : Dolibarr partiel · Pastèque non · TiBillet partiel · Odoo oui · Autres non
- **Différenciation** : —
- **Dépendances** : F-SEC-02
- **Critères d'acceptation** :
  - Un administrateur sans second facteur ne peut pas modifier un paramètre fiscal.

#### F-SEC-11 — Isolation multi-assujetti

- **Description** : Une base par assujetti `[défaut D-STO-01]` ; chaînes, cumuls, clés et archives séparés.
- **Persona** : P-MUL, éditeur SaaS · **Priorité** : **V2** · **Exigences** : TECH-MULTI-01
- **Référence** : Dolibarr partiel (multi-entité) · Pastèque oui (une base par compte) · TiBillet oui (par lieu) · Odoo partiel · Autres oui (openpos : RLS)
- **Différenciation** : —
- **Dépendances** : F-ADM-08
- **Critères d'acceptation** :
  - Aucune requête ne peut lire les données d'un autre assujetti.

### 2.16 Conformité fiscale (FIS)

Périmètre : noyau `tilo-fiscal` partagé poste / serveur ; les 4 conditions ISCA (inaltérabilité, sécurisation, conservation, archivage).

#### F-FIS-01 — Chaînage et double signature

- **Description** : Chaque enregistrement fiscal (ticket, provisoire, facture, tentative, impression, session, mouvement, clôture, JET, archive) est chaîné en SHA-512 sur sa sérialisation canonique et signé ML-DSA-87 + ECDSA P-384 ; bloc de scellement crypto-agile (`hash_alg`, `alg_id`, `key_id`).
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : LEG-INALT-04, LEG-SECU-03, TECH-STO-03, ADR 0001
- **Référence** : Dolibarr partiel (HMAC) · Pastèque partiel (hash sans clé) · TiBillet partiel (HMAC) · Odoo partiel (empreinte partielle) · Autres non
- **Différenciation** : Preuve vérifiable par un tiers avec les seules clés publiques.
- **Dépendances** : D-STO-06, D-CERT-02
- **Critères d'acceptation** :
  - La modification d'un octet d'un enregistrement est détectée par `tilo-verify`.
  - Un enregistrement sans les deux signatures valides est refusé à l'ingestion.

#### F-FIS-02 — Numérotation sans trou par source

- **Description** : Compteurs dérivés de la tête de chaîne, alloués dans la transaction sous verrou exclusif (aucune `SEQUENCE`), format `<etab>-<poste>-<seq>` `[défaut D-INA-10]`.
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : TECH-NUM-01, ADR 0002
- **Référence** : Dolibarr non (max + 1) · Pastèque partiel (serveur seulement) · TiBillet partiel (max + 1 sous verrou) · Odoo non (numéros réutilisés, F13) · Autres non (trous assumés)
- **Différenciation** : Démonstration formelle de l'absence de trou (INA § 5.6).
- **Dépendances** : D-INA-01
- **Critères d'acceptation** :
  - Aucun trou n'apparaît après 10 000 transactions avec pannes aléatoires (test de chaos).

#### F-FIS-03 — Journal des événements techniques (JET)

- **Description** : Catalogue normatif `code_v = 1` (79 codes, INA § 6.4) ; miroirs obligatoires `[défaut D-INA-02]` ; l'échec d'écriture du JET bloque l'opération sensible ; JET ≠ `tracing`.
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : TECH-JET-01/02, LEG-SECU-01
- **Référence** : Dolibarr partiel (BlockedLog) · Pastèque non · TiBillet partiel (3 types) · Odoo non · Autres non
- **Différenciation** : Le JET partage la chaîne des ventes : l'ordre paramètre/vente est prouvé.
- **Dépendances** : D-INA-02, D-INA-12, D-CERT-02
- **Critères d'acceptation** :
  - Toute action du catalogue produit son événement, vérifié par `tilo-verify jet`.
  - Une panne d'écriture du JET empêche la vente (aucun mode dégradé).

#### F-FIS-04 — Consultation et export du JET

- **Description** : Consultation en lecture seule (vue `fiscal.v_jet`, aucune table `audit_events` `[défaut D-INA-14]`), filtres, export `JET-CONTROLE/1`.
- **Persona** : R-GER, R-CTL · **Priorité** : **MVP** · **Exigences** : LEG-ARCH-05, TECH-ACCES-01
- **Référence** : Dolibarr oui (liste filtrable) · Pastèque oui (consultation web) · TiBillet partiel · Odoo non · Autres non
- **Différenciation** : Export scellé, tracé `EXPORT`.
- **Dépendances** : F-FIS-03
- **Critères d'acceptation** :
  - L'export du JET d'une période est vérifiable par `tilo-verify jet`.

#### F-FIS-05 — Duplicata tracé

- **Description** : Toute remise après la première est un `DUPLICATA n° k` (rang contigu par document et source), motif, responsable dès le 2ᵉ `[défaut D-INA-06]`, miroir JET.
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : LEG-TICKET-04
- **Référence** : Dolibarr oui · Pastèque oui (mention de réimpression) · TiBillet oui · Odoo non (compteur seulement) · Autres oui (openpos : mention de copie)
- **Différenciation** : Rang dérivé des enregistrements, jamais un compteur muté.
- **Dépendances** : F-PER-01
- **Critères d'acceptation** :
  - Le duplicata porte « DUPLICATA n° k » et un JET `DUPLICATA` existe.
  - Le rang est contigu par (document, source).

#### F-FIS-06 — Vérification d'intégrité au démarrage et périodique

- **Description** : Au démarrage : vérification incrémentale de la chaîne locale, empreinte du schéma, version ; au serveur : tâche périodique ; `VERIFICATION_INTEGRITE`, `ANOMALIE_INTEGRITE`.
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : LEG-INALT-06, TECH-JET-01
- **Référence** : Dolibarr oui (contrôle de chaîne) · Pastèque oui (CLI) · TiBillet oui · Odoo oui (rapport) · Autres non
- **Différenciation** : Désactivation impossible sur des données réelles.
- **Dépendances** : F-FIS-01
- **Critères d'acceptation** :
  - Une base de poste altérée hors application est détectée au démarrage suivant et bloque l'encaissement.

#### F-FIS-07 — Mode formation isolé

- **Description** : Base séparée, sources `F-` `[défaut D-CLO-10]`, même chaîne de sécurité, mentions « FORMATION - NE PAS ENCAISSER » à l'écran et sur les justificatifs, numérotation distincte, aucun effet sur les totaux réels, tiroir désactivé et synchronisation facultative `[défaut D-STO-12]`, conservation 10 ans `[défaut D-CLO-09]` ; entrée et sortie tracées dans la chaîne réelle.
- **Persona** : P-CUL, tous ; R-CAI · **Priorité** : **MVP** · **Exigences** : LEG-SECU-04, TECH-ECOLE-01
- **Référence** : Dolibarr non (absent) · Pastèque non (absent) · TiBillet non (inactif) · Odoo non (absent) · Autres non
- **Différenciation** : Aucune référence ne l'implémente.
- **Dépendances** : D-CLO-09, D-CLO-10, D-STO-12
- **Critères d'acceptation** :
  - Aucun enregistrement formation n'apparaît dans la base réelle ni dans un total réel.
  - Chaque justificatif formation porte la mention imposée par le rendu.

#### F-FIS-08 — Archives fiscales scellées

- **Description** : Archives mensuelles `[défaut D-A13]` et d'exercice complètes `[défaut D-A12]` au format `FR-TILO-ARCHIVE/1` (ZIP STORED déterministe, CSV + JSONL, schémas, notice française, manifeste JCS), empreinte SHA-512, double signature, fichiers compagnons, enregistrement `ARCHIVE` et JET.
- **Persona** : R-GER, R-CTL · **Priorité** : **MVP** · **Exigences** : LEG-ARCH-01/02/03/05, TECH-ARCH-01
- **Référence** : Dolibarr partiel (CSV signé HMAC) · Pastèque partiel (GPG, chaînage bcrypt) · TiBillet partiel (ZIP HMAC) · Odoo non · Autres non
- **Différenciation** : Archive vérifiable hors logiciel sur 10 ans.
- **Dépendances** : D-A01..D-A04, D-CERT-02, V-04
- **Critères d'acceptation** :
  - Deux générations d'une même archive produisent des fichiers identiques octet pour octet.
  - `tilo-verify archive` valide l'archive sans accès au serveur.

#### F-FIS-09 — Horodatage qualifié

- **Description** : Jeton RFC 3161 en SHA-512 de deux TSA ; aucune archive sans jeton `[défaut D-STO-07]`.
- **Persona** : R-TEC · **Priorité** : **MVP** · **Exigences** : LEG-ARCH-01 (date certaine)
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo non · Autres non
- **Différenciation** : Date certaine opposable.
- **Dépendances** : D-STO-07, V-09
- **Critères d'acceptation** :
  - Une archive sans jeton valide n'est pas considérée comme déposée.

#### F-FIS-10 — Dépôt externe WORM

- **Description** : Dépôt automatique sur deux stockages objet S3 Object Lock COMPLIANCE (hébergeurs français) ou supports physiques `[défaut D-STO-08]`, rétention ≥ fin d'exercice + 10 ans + 1 an, vérification post-dépôt, file de reprise et alertes.
- **Persona** : R-GER, R-TEC · **Priorité** : **MVP** · **Exigences** : LEG-ARCH-06, TECH-ARCH-02, TECH-CONS-01
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo non · Autres non
- **Différenciation** : Stockage indépendant du poste et de l'exploitant.
- **Dépendances** : D-STO-08, V-14
- **Critères d'acceptation** :
  - Une archive déposée ne peut pas être supprimée avant l'échéance (test en mode GOVERNANCE).
  - Un dépôt échoué est retenté et alerté.

#### F-FIS-11 — Ré-horodatage dans le temps (RFC 4998)

- **Description** : Arbres ERS par assujetti `[défaut D-A14]`, renouvellement avant l'obsolescence des algorithmes.
- **Persona** : R-TEC · **Priorité** : **V1** · **Exigences** : LEG-INALT-06, LEG-ARCH-04
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo non · Autres non
- **Différenciation** : Vérifiabilité à 10 ans et plus.
- **Dépendances** : F-FIS-09, V-13
- **Critères d'acceptation** :
  - Une archive ré-horodatée reste vérifiable avec la chaîne de preuves complète.

#### F-FIS-12 — Outil de vérification `tilo-verify`

- **Description** : Outil open source autonome : archive, JET, sceau, dossier, ticket par QR, inclusion, base, extraction, notice ; licence `[défaut D-STO-13 : Apache-2.0 OR MIT]`, source vendorisé dans l'archive d'exercice `[défaut D-A09]`.
- **Persona** : R-CTL, R-CPT, R-TEC · **Priorité** : **MVP** · **Exigences** : TECH-ACCES-01, LEG-ARCH-04
- **Référence** : Dolibarr partiel (dans l'instance) · Pastèque oui (CLI) · TiBillet oui (commandes) · Odoo partiel (rapport) · Autres non
- **Différenciation** : Vérification hors logiciel, recalcul indépendant des totaux.
- **Dépendances** : F-FIS-08
- **Critères d'acceptation** :
  - L'outil détecte chaque cas de la suite « attaquant » avec un code retour distinct.
  - Il fonctionne sans réseau.

#### F-FIS-13 — Exports de contrôle et restitution

- **Description** : Exports scellés `FR-TILO-NATIF/1`, `CSV-CONTROLE/1`, futur `ADMIN-<norme>` dès publication des normes ; enregistrement `EXPORT` (demandeur, finalité, période, empreinte), copie WORM `[défaut D-A08]`.
- **Persona** : R-CTL, R-CPT · **Priorité** : **MVP** · **Exigences** : LEG-ARCH-08, LEG-DATA-04, TECH-ARCH-03
- **Référence** : Dolibarr partiel · Pastèque oui (JSON par période) · TiBillet oui · Odoo non · Autres oui (openpos : JSONL)
- **Différenciation** : Exporteur interchangeable prêt pour les normes administratives.
- **Dépendances** : V-04
- **Critères d'acceptation** :
  - Chaque export produit un enregistrement `EXPORT` et une enveloppe scellée.

#### F-FIS-14 — Version logicielle tracée

- **Description** : Semver + hash de build dans chaque enregistrement ; `VERSION_LOGICIEL` au premier démarrage d'une nouvelle version ; liste du périmètre fiscal et incrément majeur en cas de modification.
- **Persona** : R-TEC · **Priorité** : **MVP** · **Exigences** : LEG-VERS-01/02/03, TECH-VERS-01
- **Référence** : Dolibarr partiel (contrôle des fichiers) · Pastèque partiel (file_checksums) · TiBillet non · Odoo non · Autres non
- **Différenciation** : Version prouvée par enregistrement.
- **Dépendances** : F-ADM-02
- **Critères d'acceptation** :
  - Un binaire remplacé manuellement est détecté au démarrage (`VERSION_LOGICIEL`).

#### F-FIS-15 — Ancrage externe périodique

- **Description** : À chaque clôture au minimum, la tête de chaîne est ancrée hors du contrôle de l'exploitant (contre-signature serveur, jeton TSA).
- **Persona** : R-TEC · **Priorité** : **MVP** · **Exigences** : TECH-STO-04
- **Référence** : Dolibarr partiel (drapeau de fin) · Pastèque partiel (sentinelle EOS) · TiBillet non · Odoo non · Autres non
- **Différenciation** : Détection d'un retour arrière complet.
- **Dépendances** : F-FIS-09
- **Critères d'acceptation** :
  - Une troncature de la queue de chaîne est détectée par comparaison à l'ancrage.

#### F-FIS-16 — Mentions légales et de certification

- **Description** : Mentions des justificatifs (identité, SIRET, numéro, date, TVA, « DUPLICATA », « FORMATION », référence de certification) issues du canon et du paramétrage fiscal.
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : TECH-TICKET-01, LEG-TICKET-01
- **Référence** : Dolibarr partiel (options forcées en mode LNE) · Pastèque partiel · TiBillet partiel · Odoo partiel · Autres non
- **Différenciation** : —
- **Dépendances** : F-PER-01, V-06
- **Critères d'acceptation** :
  - Un justificatif sans les mentions obligatoires ne peut pas être produit.

#### F-FIS-17 — Paramètres de conformité figés

- **Description** : Paramètres impactant la conformité non modifiables en production sans réinitialisation tracée ; aucun « mode maintenance ».
- **Persona** : R-TEC · **Priorité** : **MVP** · **Exigences** : TECH-VERS-02, LEG-JUST-04
- **Référence** : Dolibarr partiel · Pastèque non · TiBillet partiel · Odoo partiel (désactivation possible, F15) · Autres non
- **Différenciation** : —
- **Dépendances** : F-SEC-06
- **Critères d'acceptation** :
  - Aucune option ne permet de désactiver le chaînage ou la vérification sur une base réelle.

#### F-FIS-18 — Purge partielle après archive vérifiée

- **Description** : Purge facultative des enregistrements de classe `TRANSACTION` après double vérification de l'archive et double validation ; cumuls et traces jamais purgés ; `PURGE_DEMANDEE`.
- **Persona** : R-GER · **Priorité** : **V2** · **Exigences** : LEG-ARCH-06/07, TECH-ARCH-02
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo non · Autres non
- **Différenciation** : —
- **Dépendances** : F-FIS-08, D-STO-10
- **Critères d'acceptation** :
  - La purge est refusée si l'archive couvrante n'est pas vérifiée sur les deux dépôts.
  - Les totaux restent consultables après purge.

#### F-FIS-19 — Changement de système et mise hors service

- **Description** : Procédure de fin d'utilisation : clôture finale, archive, gel des compteurs ; nouveau système avec perpétuel remis à zéro et lien vers l'ancien.
- **Persona** : R-GER, R-TEC · **Priorité** : **V1** · **Exigences** : LEG-CLOT-03, TECH-CLOT-02
- **Référence** : Dolibarr non · Pastèque non · TiBillet partiel (clôture de reprise) · Odoo non · Autres non
- **Différenciation** : —
- **Dépendances** : F-FIS-08
- **Critères d'acceptation** :
  - La mise hors service produit une archive finale et un événement scellé.

#### F-FIS-20 — Dossier de justification

- **Description** : Documentation pour l'organisme certificateur (liste des fichiers du périmètre fiscal, matrice exigences, scénarios de tests) `[défaut D-CERT-01 : certification ; D-CERT-02 : LNE]`.
- **Persona** : R-TEC, éditeur · **Priorité** : **MVP** · **Exigences** : LEG-JUST-01..07
- **Référence** : Dolibarr partiel · Pastèque partiel · TiBillet non · Odoo partiel · Autres non
- **Différenciation** : Traçabilité exigence → code → test (identifiants `LEG-*`/`TECH-*`).
- **Dépendances** : D-CERT-01..04
- **Critères d'acceptation** :
  - Chaque exigence LEG/TECH est reliée à au moins un test automatisé.

### 2.17 Intégrations et exports (INT)

#### F-INT-01 — Export d'écritures comptables

- **Description** : Écritures dérivées des clôtures (ventes par taux, TVA, moyens), plan de comptes paramétrable et figé dans la clôture ; export tracé `EXPORT`.
- **Persona** : R-CPT · **Priorité** : **V1** · **Exigences** : TECH-ARCH-03
- **Référence** : Dolibarr oui · Pastèque oui (« ??? » si compte manquant) · TiBillet oui · Odoo oui · Autres non
- **Différenciation** : Écritures figées à la clôture (leçon TiBillet).
- **Dépendances** : F-SES-06
- **Critères d'acceptation** :
  - L'export d'une période close est identique à chaque génération.
  - Un compte manquant bloque l'export avec un message explicite.

#### F-INT-02 — FEC

- **Description** : Fichier des écritures comptables (A. 47 A-1) si une fonction comptable est fournie, scellé et tracé (`FEC-A47A1/1`) **[à vérifier : continuité d'`EcritureNum`]**.
- **Persona** : R-CPT · **Priorité** : **V1** · **Exigences** : TECH-ARCH-03
- **Référence** : Dolibarr oui [étude] · Pastèque non · TiBillet oui · Odoo oui · Autres non
- **Différenciation** : —
- **Dépendances** : F-INT-01, V-04
- **Critères d'acceptation** :
  - Le FEC respecte les 18 colonnes de l'arrêté et équilibre chaque écriture.

#### F-INT-03 — E-reporting B2C

- **Description** : Agrégats journaliers par taux de TVA et données d'encaissement, construits depuis les clôtures, transmis à une plateforme agréée par connecteur interne ; `EREPORTING_LOT` ; échéance PME 01/09/2027 (BOI-TVA-DECLA-20-30-50 § 10).
- **Persona** : tous · **Priorité** : **V1** · **Exigences** : LEG-EINV-02, LEG-EINV-07/08/09, TECH-EINV-01, TECH-EINV-04
- **Réalisation partielle (2026-12-21, lot N)** : préparation seulement (`tilo_facturation::ereporting`) : agrégats par jour, catégorie (`TLB1`, `TPS1`, `TNT1`) et taux depuis les Z J chaînés et les tickets scellés, rapprochés exactement avec les Z ; données de paiement des services par jour et par taux ; lot en JSON canonique avec SHA-512 ; outil MCP `ereporting_preparer` (période, sans validation ligne à ligne). Restent : format flux 10 exact (XSD de l'annexe 6), transmission à une PA et enregistrements `EREPORTING_LOT` (D-FAC-05).
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo non · Autres non
- **Différenciation** : Construit depuis les clôtures signées (moteur unique).
- **Dépendances** : F-SES-07, V-19
- **Critères d'acceptation** :
  - Les agrégats transmis égalent les clôtures journalières.
  - Chaque transmission et chaque accusé sont scellés.

#### F-INT-04 — API caisse ↔ serveur

- **Description** : REST/JSON + OpenAPI + WebSocket `[défaut D-IHM-05]`, authentification mutuelle, versionnée.
- **Persona** : R-TEC · **Priorité** : **MVP** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres oui
- **Différenciation** : —
- **Dépendances** : F-SEC-08
- **Critères d'acceptation** :
  - Le contrat OpenAPI est publié et testé en CI.

#### F-INT-05 — API publique pour tiers

- **Description** : Lecture des ventes et du référentiel, écriture du référentiel, jetons à portée limitée ; aucune écriture fiscale directe.
- **Persona** : R-TEC, intégrateurs · **Priorité** : **V1** · **Exigences** : LEG-INALT-03
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres partiel
- **Différenciation** : Aucune route de modification de donnée fiscale.
- **Dépendances** : F-INT-04
- **Critères d'acceptation** :
  - Aucune route de l'API ne permet de modifier ou supprimer un enregistrement fiscal.

#### F-INT-06 — Webhooks

- **Description** : Notifications d'événements (vente, clôture) vers des systèmes tiers.
- **Persona** : R-TEC · **Priorité** : **V2** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque non · TiBillet non · Odoo oui · Autres non
- **Différenciation** : —
- **Dépendances** : F-INT-05
- **Critères d'acceptation** :
  - Un webhook en échec est retenté sans bloquer l'encaissement.

#### F-INT-07 — Export complet des données (portabilité)

- **Description** : Export JSONL complet de l'assujetti pour changement de logiciel.
- **Persona** : R-GER · **Priorité** : **V1** · **Exigences** : LEG-ARCH-04
- **Référence** : Dolibarr partiel · Pastèque oui · TiBillet oui · Odoo partiel · Autres oui (openpos)
- **Différenciation** : Export scellé et vérifiable.
- **Dépendances** : F-FIS-13
- **Critères d'acceptation** :
  - L'export est vérifiable par `tilo-verify`.

### 2.18 Administration et mises à jour (ADM)

#### F-ADM-01 — Mise en service

- **Description** : Assistant : assujetti (SIREN, SIRET, TVA), établissement, exercice, taux, moyens, postes ; clôture de reprise marquant la mise en service.
- **Persona** : R-TEC, R-GER · **Priorité** : **MVP** · **Exigences** : LEG-CLOT-03
- **Référence** : Dolibarr partiel · Pastèque partiel · TiBillet oui (clôture de reprise) · Odoo partiel · Autres non
- **Différenciation** : —
- **Dépendances** : F-SES-10
- **Critères d'acceptation** :
  - La mise en service produit un premier événement scellé et un perpétuel à zéro.

#### F-ADM-02 — Mises à jour signées

- **Description** : Paquet signé ML-DSA-87 (+ ECDSA P-384), vérifié avant installation `[défaut D-IHM-06 : b) updater maison]` ; `MISE_A_JOUR`, `VERSION_LOGICIEL`.
- **Persona** : R-TEC · **Priorité** : **MVP** · **Exigences** : LEG-VERS-01, TECH-VERS-01, ADR 0001
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo non · Autres non
- **Différenciation** : Chaîne d'approvisionnement post-quantique.
- **Dépendances** : D-IHM-06
- **Critères d'acceptation** :
  - Un paquet à signature invalide est refusé et tracé (`MISE_A_JOUR` `ECHEC`).

#### F-ADM-03 — Migrations de schéma tracées

- **Description** : Migrations SQLite et PostgreSQL versionnées, `MIGRATION_SCHEMA`, empreinte de schéma vérifiée.
- **Persona** : R-TEC · **Priorité** : **MVP** · **Exigences** : TECH-CLOT-02
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo non · Autres non
- **Différenciation** : —
- **Dépendances** : F-FIS-06
- **Critères d'acceptation** :
  - Une migration ne modifie aucun enregistrement fiscal existant (test).

#### F-ADM-04 — Sauvegardes et restauration

- **Description** : Sauvegarde continue (pgBackRest) et poste, distincte de l'archive, chiffrée AES-256 ; restauration tracée `RESTAURATION`.
- **Persona** : R-TEC · **Priorité** : **MVP** · **Exigences** : LEG-ARCH-09
- **Référence** : Dolibarr partiel · Pastèque partiel · TiBillet partiel · Odoo oui · Autres partiel
- **Différenciation** : Sauvegarde jamais présentée comme archive.
- **Dépendances** : F-SYN-08
- **Critères d'acceptation** :
  - Une restauration produit un JET et ne fait reculer aucun compteur.

#### F-ADM-05 — Supervision du serveur

- **Description** : Santé, files de synchronisation et d'archives, échéances de certificats et de TSA, alertes.
- **Persona** : R-TEC · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo partiel · Autres non
- **Différenciation** : —
- **Dépendances** : F-FIS-10
- **Critères d'acceptation** :
  - Une archive en attente depuis plus de 24 h déclenche une alerte.

#### F-ADM-06 — Interventions techniques tracées

- **Description** : Début et fin de toute intervention (`INTERVENTION_TECHNIQUE`).
- **Persona** : R-TEC · **Priorité** : **MVP** · **Exigences** : TECH-JET-01, LEG-JUST-04
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo non · Autres non
- **Différenciation** : —
- **Dépendances** : F-FIS-03
- **Critères d'acceptation** :
  - Toute session de maintenance est encadrée par deux événements JET.

#### F-ADM-07 — Gestion du parc de postes

- **Description** : Liste des postes, état, version, dernière synchronisation, révocation.
- **Persona** : R-TEC, R-GER · **Priorité** : **MVP** · **Exigences** : —
- **Référence** : Dolibarr partiel (constantes) · Pastèque oui · TiBillet oui · Odoo oui · Autres oui (openpos)
- **Différenciation** : Entité poste explicite.
- **Dépendances** : F-SYN-07
- **Critères d'acceptation** :
  - Un poste révoqué ne peut plus synchroniser.

#### F-ADM-08 — Provisionnement multi-assujetti (SaaS)

- **Description** : Création d'un assujetti (base dédiée), PKI, compartiments WORM.
- **Persona** : éditeur · **Priorité** : **V2** · **Exigences** : TECH-MULTI-01
- **Référence** : Dolibarr non · Pastèque oui · TiBillet oui · Odoo partiel · Autres oui (openpos)
- **Différenciation** : —
- **Dépendances** : F-SEC-11, D-CERT-04
- **Critères d'acceptation** :
  - La création d'un assujetti produit une base et des clés distinctes.

#### F-ADM-09 — Diagnostic technique

- **Description** : Export des journaux `tracing` (distincts du JET) pour le support.
- **Persona** : R-TEC · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr partiel · Pastèque partiel · TiBillet partiel · Odoo oui · Autres partiel
- **Différenciation** : —
- **Dépendances** : —
- **Critères d'acceptation** :
  - Les journaux exportés ne contiennent ni secret ni donnée client nominative.

### 2.19 Accessibilité et internationalisation (ACC)

#### F-ACC-01 — Ergonomie tactile et clavier

- **Description** : Cibles tactiles larges, pavé numérique, navigation complète au clavier, raccourcis.
- **Persona** : tous ; R-CAI · **Priorité** : **MVP** · **Exigences** : —
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres oui
- **Différenciation** : —
- **Dépendances** : —
- **Critères d'acceptation** :
  - Le parcours de vente nominal est réalisable au clavier seul.

#### F-ACC-02 — Conformité d'accessibilité

- **Description** : Back-office et sites : RGAA / WCAG 2.2 AA ; bornes et e-commerce soumis à l'European Accessibility Act **[à vérifier]**.
- **Persona** : R-GER, R-CLI · **Priorité** : **V1 (back-office) ; V2 (sites, bornes)** · **Exigences** : —
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo partiel · Autres non
- **Différenciation** : —
- **Dépendances** : D-FON-10
- **Critères d'acceptation** :
  - Un audit automatisé et manuel ne relève aucun défaut bloquant AA.

#### F-ACC-03 — Lecteurs d'écran

- **Description** : Exposition à l'accessibilité système (ARIA ou AccessKit selon D-IHM-01).
- **Persona** : R-CAI · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr non · Pastèque non · TiBillet non · Odoo partiel · Autres non
- **Différenciation** : —
- **Dépendances** : D-IHM-01
- **Critères d'acceptation** :
  - Les éléments du poste sont annoncés par un lecteur d'écran.

#### F-ACC-04 — Contraste et taille de police

- **Description** : Thèmes à fort contraste, taille réglable, mode sombre.
- **Persona** : R-CAI · **Priorité** : **V1** · **Exigences** : —
- **Référence** : Dolibarr partiel · Pastèque partiel · TiBillet partiel · Odoo oui · Autres partiel
- **Différenciation** : —
- **Dépendances** : —
- **Critères d'acceptation** :
  - Le contraste du thème par défaut est ≥ 4,5:1.

#### F-ACC-05 — Français et internationalisation

- **Description** : Interface en français ; infrastructure de traduction ; autres langues de l'interface en V2 ; justificatifs et notice toujours en français.
- **Persona** : tous · **Priorité** : **MVP (français) ; V2 (autres langues)** · **Exigences** : LEG-ARCH-03
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres partiel
- **Différenciation** : —
- **Dépendances** : —
- **Critères d'acceptation** :
  - Aucun texte d'interface n'est codé en dur hors des fichiers de traduction.

#### F-ACC-06 — Formats français

- **Description** : Euro, séparateur décimal virgule, dates JJ/MM/AAAA, fuseau Europe/Paris (heure d'été gérée).
- **Persona** : tous · **Priorité** : **MVP** · **Exigences** : LEG-DATA-01
- **Référence** : Dolibarr oui · Pastèque oui · TiBillet oui · Odoo oui · Autres partiel
- **Différenciation** : —
- **Dépendances** : —
- **Critères d'acceptation** :
  - Les passages heure d'été / hiver n'altèrent ni l'ordre ni la journée métier des tickets.

---

## 3. Matrice comparative synthétique

Légende : **●** couvert de façon substantielle (d'après le code), **◐** partiel, **○** absent ; **cible** = palier où notre couverture devient complète. Une couverture « ● » des références ne signifie pas une implémentation conforme : sur la conformité fiscale, aucune solution n'atteint le niveau de preuve visé (signatures asymétriques, JET complet, mode formation, archives horodatées).

| Domaine | Dolibarr TakePOS | Pastèque | TiBillet | Odoo POS 19 | Autres (openpos, rustpos, PosKernel, OSPOS, POS Awesome) | **Notre cible** |
|---|---|---|---|---|---|---|
| Encaissement | ● (grille, code-barres composé, ventes parallèles) | ● (quantités décimales, ligne libre) | ◐ (pas de code-barres, pas de remise %) | ● | ● (openpos : cœur pur, plafonds) | **MVP** + V1 (balance, note) |
| Paiements | ◐ (3 modes en mode LNE, TPE tiers) | ● (multi-devise, prépayé, dette) | ● (cascade, cashless) | ● (TPE intégrés, arrondi) | ◐ | **MVP** (espèces, CB autonome, chèque, avoir) ; V1 (TPE intégré, titres) |
| Corrections | ◐ (avoir total seulement) | ◐ (remboursement sans référence) | ● (avoir ligne, correction de moyen) | ● (retour ligne à ligne) | ◐ (openpos : prorata ; POS Awesome : échange) | **MVP** (typologie complète INA § 4.2) |
| Sessions et clôtures | ◐ (Z non stocké, rouvrable) | ◐ (totaux fournis par le poste, HT seul) | ● (J/H/M/A, filet automatique) | ◐ (TTC seul, non chaîné) | ◐ (X/Z sans TVA) | **MVP** |
| Catalogue | ● | ● (compositions, pas de variantes) | ◐ | ● | ● (PosKernel : modificateurs ; OSPOS : kits, taxes) | **MVP** (articles versionnés) ; V1 (variantes, menus) |
| Tarification / promotions | ◐ (niveaux de prix) | ● (zones tarifaires, coupons) | ◐ (offert, codes en ligne) | ● | ◐ (POS Awesome : offres) | **V1** ; V2 (coupons, listes clients) |
| Clients / fidélité | ◐ (pas de fidélité) | ◐ (comptes, pas de points) | ● (adhésions, points) | ● | ◐ | **V1** (fiche, B2B, RGPD) ; V2 (fidélité) |
| Restauration | ● (plan, cuisine, QR) | ● (salles, couverts) | ● (plan, addition partagée) | ● (différentiel, courses, bornes) | ◐ (rustpos : KDS, envoi tardif) | **V1** (+ justificatif provisoire, absent partout) ; V2 (KDS, QR) |
| Stocks | ● | ○ | ● | ● | ● (openpos, OSPOS) | **V1** (simple) ; V2 (complet) |
| Documents commerciaux | ● (ticket = facture) | ○ | ○ | ● | ◐ (OSPOS) | **V1** (facture distincte, e-invoicing) |
| Back-office / reporting | ● | ● | ● (rapport très complet) | ● | ◐ (rustpos, openpos) | **MVP** (consultation, Z, TVA) ; V1 |
| E-commerce | ◐ | ○ | ● (billetterie) | ● | ◐ | **V2** (poste virtuel signé) |
| Périphériques | ● (via pont) | ● | ◐ | ● | ◐ | **MVP** (ESC/POS, tiroir, douchette) ; V1 (balance, afficheur) |
| Hors-ligne / synchro | ○ | ● (cache, file) | ○ | ● (non sécurisé à l'émission) | ● (openpos, POS Awesome) | **MVP** (chaîne locale signée) |
| Sécurité / utilisateurs | ● | ● | ● | ◐ (PIN SHA-1) | ◐ | **MVP** (Argon2id, PKI parallèles) |
| Conformité fiscale (JET, clôtures, archives, verify, formation) | ◐ (HMAC, pas de JET, pas de formation) | ◐ (hash sans clé, pas de JET ni formation) | ◐ (HMAC, JET 3 types, formation inactive) | ◐ (empreinte partielle, rien d'autre) | ○ | **MVP** (complet, post-quantique) |
| Intégrations / exports | ● (FEC [étude]) | ◐ (écritures sans FEC) | ● (FEC) | ● | ◐ (openpos : JSONL) | MVP (API interne) ; **V1** (FEC, e-reporting) |
| Administration / MAJ | ◐ | ◐ | ◐ | ● | ◐ | **MVP** (MAJ signées ML-DSA-87) |
| Accessibilité / i18n | ◐ | ◐ | ◐ | ◐ | ◐ | MVP (français, clavier) ; **V1** (RGAA) |

### 3.1 Répartition de notre catalogue

| Domaine | Fonctionnalités | MVP | V1 | V2 | Hors périmètre |
|---|---|---|---|---|---|
| Encaissement (ENC) | 19 | 12 | 4 | 3 | 0 |
| Paiements (PAI) | 14 | 6 | 2 | 4 | 2 |
| Corrections (COR) | 11 | 9 | 1 | 0 | 1 |
| Sessions et clôtures (SES) | 16 | 13 | 2 | 1 | 0 |
| Catalogue (CAT) | 14 | 5 | 7 | 2 | 0 |
| Tarification et promotions (TAR) | 7 | 0 | 4 | 3 | 0 |
| Clients et fidélité (CLI) | 8 | 0 | 4 | 4 | 0 |
| Restauration (RES) | 11 | 0 | 6 | 4 | 1 |
| Stocks (STK) | 7 | 0 | 3 | 4 | 0 |
| Documents commerciaux (DOC) | 5 | 0 | 3 | 2 | 0 |
| Back-office et reporting (BO) | 10 | 5 | 3 | 2 | 0 |
| E-commerce (WEB) | 5 | 0 | 0 | 4 | 1 |
| Périphériques (PER) | 11 | 6 | 4 | 1 | 0 |
| Hors-ligne et synchronisation (SYN) | 10 | 9 | 1 | 0 | 0 |
| Sécurité et utilisateurs (SEC) | 11 | 9 | 1 | 1 | 0 |
| Conformité fiscale (FIS) | 20 | 17 | 2 | 1 | 0 |
| Intégrations et exports (INT) | 7 | 1 | 5 | 1 | 0 |
| Administration et mises à jour (ADM) | 9 | 6 | 2 | 1 | 0 |
| Accessibilité et i18n (ACC) | 6 | 3 | 3 | 0 | 0 |
| **Total** | **201** | **101** | **57** | **38** | **5** |

Une fonctionnalité à double palier (ex. « MVP (impression) ; V1 (courriel) ») est comptée dans son premier palier.

---

## 4. Définition du MVP, V1, V2 et jalons

### 4.1 MVP : périmètre minimal certifiable

**Objectif** : un logiciel **présentable à l'organisme certificateur** `[défaut D-CERT-01 : certification ; D-CERT-02 : LNE]` et utilisable par un **commerce simple (P-COM)**, **mono-établissement**, **multi-postes**, **hors ligne**.

**Noyau fiscal complet** (aucune impasse) : F-FIS-01 à F-FIS-10, F-FIS-12 à F-FIS-17, F-FIS-20 ; sessions et clôtures F-SES-01 à F-SES-13 ; corrections F-COR-01 à F-COR-05 et F-COR-08 à F-COR-11 ; JET complet ; mode formation ; archives horodatées et déposées sur WORM ; `tilo-verify`.

**Encaissement d'un commerce simple** : F-ENC-01, 02, 05 à 12, 14, 16 ; paiements F-PAI-01, 02, 03 (TPE autonome), 05, 07, 08 ; catalogue F-CAT-01 à 04 et 12 ; périphériques F-PER-01, 02, 03, 06, 09, 10.

**Multi-postes et hors ligne** : F-SYN-01 à F-SYN-09 ; serveur (ingestion, contrôles, clôture d'établissement F-SES-07).

**Socle** : sécurité F-SEC-01 à F-SEC-09 ; back-office minimal F-BO-01, 02 (TVA, moyens, période), 03, 07, 08 ; API interne F-INT-04 ; administration F-ADM-01 à 04, 06, 07 ; ergonomie F-ACC-01, 05, 06.

**État de réalisation** : voir [couverture-mvp.md](couverture-mvp.md) (audit sur preuve dans le code et les tests).

**Liste exhaustive des 101 fonctionnalités MVP** : F-ENC-01, F-ENC-02, F-ENC-05, F-ENC-06, F-ENC-07, F-ENC-08, F-ENC-09, F-ENC-10, F-ENC-11, F-ENC-12, F-ENC-14, F-ENC-16, F-PAI-01, F-PAI-02, F-PAI-03, F-PAI-05, F-PAI-07, F-PAI-08, F-COR-01, F-COR-02, F-COR-03, F-COR-04, F-COR-05, F-COR-08, F-COR-09, F-COR-10, F-COR-11, F-SES-01, F-SES-02, F-SES-03, F-SES-04, F-SES-05, F-SES-06, F-SES-07, F-SES-08, F-SES-09, F-SES-10, F-SES-11, F-SES-12, F-SES-13, F-CAT-01, F-CAT-02, F-CAT-03, F-CAT-04, F-CAT-12, F-BO-01, F-BO-02, F-BO-03, F-BO-07, F-BO-08, F-PER-01, F-PER-02, F-PER-03, F-PER-06, F-PER-09, F-PER-10, F-SYN-01, F-SYN-02, F-SYN-03, F-SYN-04, F-SYN-05, F-SYN-06, F-SYN-07, F-SYN-08, F-SYN-09, F-SEC-01, F-SEC-02, F-SEC-03, F-SEC-04, F-SEC-05, F-SEC-06, F-SEC-07, F-SEC-08, F-SEC-09, F-FIS-01, F-FIS-02, F-FIS-03, F-FIS-04, F-FIS-05, F-FIS-06, F-FIS-07, F-FIS-08, F-FIS-09, F-FIS-10, F-FIS-12, F-FIS-13, F-FIS-14, F-FIS-15, F-FIS-16, F-FIS-17, F-FIS-20, F-INT-04, F-ADM-01, F-ADM-02, F-ADM-03, F-ADM-04, F-ADM-06, F-ADM-07, F-ACC-01, F-ACC-05, F-ACC-06.

**Hors MVP volontairement** : restauration, balance, factures (donc pas de client B2B au MVP : l'assujetti à activité B2B doit attendre la V1 ou facturer hors caisse **[à vérifier : acceptabilité pour les pilotes]**), stocks, fidélité, e-commerce, FEC, e-reporting.

### 4.2 V1 : première version commerciale (cible avant le 01/09/2027 **[à vérifier]**)

- **Obligations datées** : e-reporting B2C (F-INT-03) et émission des factures électroniques par les PME (F-DOC-01 à 03) au 01/09/2027 **[à vérifier : V-19]**.
- **Contextes ouverts** : P-BOU (balance F-ENC-03/04, F-PER-05, titres-restaurant F-PAI-06), P-RES (F-RES-01 à 06, F-PER-08, F-SYN-10, F-CAT-07/08, F-TAR-01), P-CUL bar et boutique (mode formation déjà au MVP, offert F-TAR-06).
- **Confort et gestion** : TPE intégré F-PAI-04, afficheur client F-PER-04, rapports étendus et exports (F-BO-02 complet, F-BO-04 à 06), stock simple (F-STK-01 à 03), clients et RGPD (F-CLI-01 à 03, 08), export comptable et FEC (F-INT-01/02), API publique (F-INT-05), RFC 4998 (F-FIS-11), changement de système (F-FIS-19), accessibilité RGAA du back-office (F-ACC-02 à 04), MFA back-office (F-SEC-10).

### 4.3 V2 : extension

Multi-établissements et SaaS (F-BO-09, F-SEC-11, F-ADM-08, F-STK-06), e-commerce et click & collect (F-WEB-01 à 04), fidélité, cartes cadeaux, comptes clients et cashless (F-CLI-04 à 07, F-PAI-10 à 12), restauration avancée (F-RES-07 à 10), coupons et listes de prix (F-TAR-02, 04, 07), stocks complets (F-STK-04 à 07), purge (F-FIS-18), consignes et prix libre (F-ENC-17/18, après V-06), bornes (F-ENC-19), langues (F-ACC-05, F-CAT-14), acomptes et devis (F-DOC-04/05).

### 4.4 Jalons suggérés

Les durées sont indicatives **[à vérifier : capacité de l'équipe]** ; les jalons suivent l'ordre de traitement des décisions (registre § 4).

| Jalon | Contenu | Décisions à trancher avant | Critère de sortie |
|---|---|---|---|
| **J0 — Noyau** | workspace, `tilo-domain` (montants, TVA, arrondis, calcul de ticket), `tilo-fiscal` (canon, chaînage, signatures, compteurs, JET, moteur de clôture), `tilo-verify` embryonnaire | lot 1 (D-CERT-*, D-STO-13, D-STO-06, D-INA-01, D-INA-10, D-CLO-10, D-INA-04, D-CLO-05/06, D-STO-09, D-CLO-04, D-INA-12, D-INA-02, D-CLO-08) | tests de propriétés et suite « attaquant » au vert, **sans gel** de `canon_v` |
| **J1 — Poste autonome** | PoC IHM (D-IHM-01/02), poste mono hors ligne : vente, corrections, sessions, Z, impression ESC/POS, tiroir, formation | D-STO-16, D-IHM-01/02, D-INA-03/15, D-STO-12, D-CLO-09 | scénarios fiscaux de bout en bout sur un poste, coupure d'alimentation comprise |
| **J2 — Serveur et multi-postes** | axum + PostgreSQL, enrôlement, synchronisation, contrôles, clôture d'établissement, back-office minimal | D-STO-01/02/03/05/10/11, D-INA-05/06/07/09/11/14, D-CLO-01/02/03/07/11/14, D-IHM-03/05, D-TPE-01 | 3 postes hors ligne 72 h puis resynchronisation sans trou |
| **J3 — Archivage** | archives `FR-TILO-ARCHIVE/1`, TSA, WORM, exports de contrôle, `tilo-verify` complet, MAJ signées | lot 3 (D-STO-04/07/08, D-A*, D-CLO-12/13, D-IHM-06) | archive d'un exercice simulé vérifiée hors ligne par `tilo-verify` |
| **J4 — Pré-audit** | gel `canon_v = 1`, `code_v = 1`, format d'archive ; dossier de justification ; pilote chez 1 à 3 commerces | D-CERT-02/03 (référentiel obtenu) | pré-audit sans écart majeur |
| **J5 — MVP certifié** | certification, mise en production des pilotes | — | certificat obtenu |
| **J6 — V1** | § 4.2 | D-TPE-02, D-FON-01/02/08, D-IHM-04 | e-reporting et e-invoicing opérationnels avant l'échéance |
| **J7 — V2** | § 4.3 | D-FON-03/04/05/06/09/11/12 | — |

---

## 5. Fonctionnalités exclues

| Fonctionnalité | Statut | Raison |
|---|---|---|
| Remise à zéro des ventes, des totaux ou du grand total perpétuel | **interdite** | LEG-CLOT-03 ; seule exception : changement de système avec archivage (F-FIS-19). TiBillet expose une telle commande en production : à ne jamais reproduire |
| Suppression ou modification d'une vente validée, d'un règlement, d'une clôture, d'un mouvement d'espèces | **interdite** | LEG-INALT-01, CLAUDE.md « Interdits » ; correction = nouvelle écriture (§ 2.3) |
| Réouverture ou suppression d'une clôture | **interdite** | LEG-CLOT-05 ; erreur constatée = JET `ANOMALIE_INTEGRITE` (CL § 11) |
| « Mode maintenance », désactivation du chaînage ou de la vérification d'intégrité sur données réelles | **interdite** | CLAUDE.md ; LEG-JUST-04 |
| Exclusion rétroactive d'un ticket des totaux (biffage, quarantaine excluante) | **interdite** | leçons openpos, POS Awesome ; la quarantaine est un événement ajouté |
| Compteurs mutables (impressions, numéros, soldes) ; numérotation « max + 1 » ou par `SEQUENCE` | **interdite** | TECH-NUM-01 ; ADR 0002 |
| Impression systématique du ticket | **exclue** (par défaut) | LEG-TICKET-01 : remise à la demande |
| SDK, middleware ou logiciel propriétaire de caisse ou de TPE (SDK constructeurs, Nepting, SE1042, CTEP) | **exclue** | CLAUDE.md « Indépendance » ; protocoles implémentés en interne (F-PAI-04) |
| Algorithmes interdits par l'ADR 0001 (SHA-256 hors LMS, SHA-1, MD5, CRC pour l'intégrité, P-256, Ed25519, RSA < 3072, HashML-DSA, SLH-DSA) ; signature classique seule ; HMAC comme preuve | **exclue** | ADR 0001 (voir aussi D-IHM-06 pour les mises à jour) |
| Montants en flottants | **exclue** | CLAUDE.md règle 9 |
| Arrondi de caisse | **exclue** | `[défaut D-CLO-06]` |
| Retour sans ticket d'origine | **exclue au MVP** | `[défaut D-INA-04]` |
| Clôture hebdomadaire fiscale | **exclue** | `[défaut D-CLO-14]` (X hebdomadaire seulement) |
| Rendu en devise étrangère, multi-devise | **hors périmètre** | complexité de clôture ; réévaluation D-FON-11 |
| Facturation au volume par tireuses connectées | **hors périmètre** | matériel spécifique |
| Billetterie de spectacles et contrôle d'accès | **hors périmètre initial** | obligations adaptées (LEG-CHAMP-08) ; D-FON-05 |
| Comptabilité générale, paie, gestion commerciale complète (ERP) | **hors périmètre** | le produit exporte vers la comptabilité (F-INT-01/02), il ne la tient pas |
| Livraison, logistique, place de marché | **hors périmètre** | hors métier de caisse |
| Cashless non chaîné (portefeuilles à solde mutable) | **interdit** sous cette forme | si D-FON-06 retient le cashless, chaque mouvement est un enregistrement fiscal |
| Table ou vue `audit_events` | **exclue** | `[défaut D-INA-14]` : le JET est `fiscal.v_jet` |
| Télémétrie vers l'éditeur | **exclue** par défaut | confidentialité ; aucune donnée de vente ne sort sans action de l'assujetti (hors archives et services qu'il a configurés) |

---

## 6. Exigences non fonctionnelles

Les valeurs marquées **[à mesurer]** sont des objectifs à confirmer par des bancs `criterion` sur le matériel retenu (V-18).

| ID | Catégorie | Exigence | Mesure / vérification | Source |
|---|---|---|---|---|
| ENF-01 | Performance d'encaissement | Ajout d'un article au panier ≤ 100 ms au 95ᵉ centile | test d'IHM instrumenté | P-BOU |
| ENF-02 | Performance d'encaissement | Validation d'une vente (calcul + 2 signatures + commit durable) ≤ 30 ms hors impression ; ≤ 300 ms jusqu'au début d'impression **[à mesurer]** | `criterion`, matériel x86-64 et ARM | MS § 11.3 |
| ENF-03 | Débit | Un poste soutient 1 ticket / 10 s pendant 4 h sans dégradation (pic boulangerie) | test de charge | P-BOU |
| ENF-04 | Ingestion serveur | ≥ 500 enregistrements/s par cœur avec double vérification | banc serveur | MS § 11.3 |
| ENF-05 | Démarrage | Écran de vente disponible ≤ 15 s après lancement, vérification d'intégrité incrémentale comprise **[à mesurer]** ; vérification complète en tâche de fond | chronométrage | F-FIS-06 |
| ENF-06 | Disponibilité hors ligne | 100 % des fonctions d'encaissement, de correction, de session et de Z de source disponibles sans réseau ; jusqu'à 72 h sans Z imprimé avant blocage `[défaut D-STO-05]` | scénarios de coupure | TECH-STO-06 |
| ENF-07 | Disponibilité serveur | ≥ 99,5 % mensuel ; une indisponibilité serveur n'arrête jamais l'encaissement | supervision | MS § 7 |
| ENF-08 | Durabilité | Aucune perte d'enregistrement validé en cas de coupure d'alimentation (fsync avant justificatif) ; RPO fiscal = 0 | tests de chaos (LazyFS) | TECH-STO-06 |
| ENF-09 | Intégrité | 100 % des cas de la suite « attaquant » détectés | CI | MS § 13.3, INA § 9.4 |
| ENF-10 | Sécurité cryptographique | Conformité ADR 0001 (SHA-512, ML-DSA-87 + ECDSA P-384, ML-KEM-1024, AES-256-GCM) ; vecteurs ACVP en CI | CI | ADR 0001 |
| ENF-11 | Sécurité applicative | Back-office et API : OWASP ASVS niveau 2 **[à vérifier : niveau retenu]** ; dépendances contrôlées par `cargo-deny` ; aucune dépendance copyleft non validée | audit, CI | CLAUDE.md |
| ENF-12 | Accessibilité | Back-office et sites RGAA / WCAG 2.2 AA ; poste utilisable au clavier seul | audit | F-ACC-01/02 |
| ENF-13 | Volumétrie | 10 ans sans purge : ≈ 8 Go (profil A), ≈ 110 Go (B), ≈ 1,8 To (C), ≈ 8 To (D SaaS) ; poste ≈ 2,6 Go (B, 13 mois) | estimation MS § 11.2 | MS § 11, AR § 19 |
| ENF-14 | Conservation | Données et preuves ≥ 10 ans + 1 an de marge WORM ; lisibles après changement de version | `tilo-verify` sur archives anciennes | LEG-CONS-01, TECH-CONS-01 |
| ENF-15 | Vérifiabilité dans le temps | Archive vérifiable sans l'éditeur, avec un outil open source et une notice en français | test de vérification indépendante (AR § 14.5) | LEG-ARCH-03/04 |
| ENF-16 | Matériel | Poste fonctionnel sur PC de caisse modeste (4 Go de RAM, stockage SSD 64 Go) **[à vérifier]** | qualification matérielle | IHM |
| ENF-17 | Portabilité | Linux privilégié, Windows à qualifier `[défaut D-STO-16]` | CI multi-plateforme | IHM § 8 |
| ENF-18 | Reproductibilité | Builds reproductibles ; hash de build inscrit dans chaque enregistrement | CI | TECH-VERS-01 |
| ENF-19 | Qualité du code fiscal | `fmt`, `clippy -D warnings`, tests, `deny` ; pas d'`unwrap`/`expect` en production ; tests de propriétés et snapshots | CI | CLAUDE.md |
| ENF-20 | Exploitabilité | Mise à jour d'un poste ≤ 5 min hors période d'ouverture, retour arrière possible sans perte de chaîne **[à vérifier]** | test de mise à jour | F-ADM-02 |

---

## 7. Nouvelles décisions proposées et points à vérifier

### 7.1 Nouvelles décisions (identifiants proposés, non inscrites au registre)

| ID proposé | Domaine | Intitulé | Options | Défaut proposé | Impact | Lot suggéré | Fonctionnalités |
|---|---|---|---|---|---|---|---|
| **D-FON-01** | Justificatifs | Note de prestation (forme `NOTE`) au MVP ? | a) V1 ; b) MVP | **a) V1** (le canon porte déjà le champ `forme`) | C, P | 2 | F-ENC-13, F-RES-06 |
| **D-FON-02** | Pesée | Architecture de la vente au poids | a) balance étiqueteuse homologuée qui calcule le prix (codes à prix intégré) ; b) balance connectée « poids seul », prix calculé par la caisse (l'ensemble caisse + balance relève alors de la métrologie légale **[à vérifier]**) ; c) les deux | **a)** en V1, b) après avis métrologique | C, €, P | 2 | F-ENC-03/04, F-PER-05 |
| **D-FON-03** | E-commerce | Moment et source de l'enregistrement fiscal d'une vente en ligne | a) à la confirmation du paiement en ligne, par le poste virtuel ; b) à la remise au retrait, par le poste du magasin | **a)** si payé en ligne, b) si payé au retrait | C | 3 | F-WEB-01/03 |
| **D-FON-04** | Documents | Acomptes et arrhes (commandes spéciales, click & collect) | a) V2 avec ticket d'acompte et ticket de solde liés ; b) hors périmètre | **a) V2**, après avis sur l'exigibilité de la TVA **[à vérifier]** | C | 3 | F-DOC-04 |
| **D-FON-05** | Périmètre | Billetterie et adhésions (P-CUL) | a) hors périmètre ; b) adhésions en V2, billetterie hors périmètre ; c) les deux en V2 | **b)** | C, P | 3 | F-CLI-07, F-WEB-05 |
| **D-FON-06** | Paiements | Cashless / monnaie locale | a) hors périmètre ; b) V2 avec mouvements chaînés | **a)** tant que V-06 n'est pas levé | C, P | 3 | F-PAI-12 |
| **D-FON-07** | Stocks | Stock intégré ou délégué | a) stock simple intégré (V1), complet en V2 ; b) export vers un outil tiers | **a)** | P | 2 | F-STK-* |
| **D-FON-08** | Paiements | Règles des titres-restaurant (papier, cartes) | a) moyen paramétrable avec plafond et éligibilité ; b) moyen simple | **a)** après vérification des règles 2027 **[à vérifier]** | C | 2 | F-PAI-06 |
| **D-FON-09** | E-commerce | Prestataire de paiement en ligne | a) API HTTP publique d'un PSP, intégration maison ; b) plusieurs PSP par trait | **a)** derrière un trait, sans SDK | €, P | 3 | F-WEB-04 |
| **D-FON-10** | Accessibilité | Niveau cible et périmètre EAA | a) RGAA AA back-office et sites, EAA pour bornes et e-commerce ; b) best effort | **a)** **[à vérifier : applicabilité EAA]** | C, P | 2 | F-ACC-02, F-ENC-19 |
| **D-FON-11** | Paiements | Multi-devise | a) hors périmètre ; b) V2 | **a)** | P | 3 | F-PAI-13 |
| **D-FON-12** | Paiements | Utilisation hors ligne d'un bon d'avoir ou d'une carte émis par une autre source | a) refus hors ligne ; b) accepté sous plafond avec contrôle a posteriori (`RETOUR_EXCEDENTAIRE`-like) | **a)** au MVP | C, S | 2 | F-PAI-08/11 |
| **D-FON-13** | Sessions | Session par poste ou par caissier | a) par poste (MVP) ; b) par caissier en V2 | **a)** | P | 2 | F-SES-16 |
| **D-FON-14** | Restauration | Écran cuisine | a) V2 ; b) hors périmètre | **a)** | P | 3 | F-RES-07 |
| **D-FON-15** | MVP | Factures au MVP pour les assujettis à activité mixte B2B/B2C | a) V1 ; b) MVP | **a)** sauf exigence d'un pilote | C, P | 2 | F-DOC-01 |

### 7.2 Points [à vérifier]

Ils complètent les points V-01 à V-20 du registre.

| # | Point | Qui | Fonctionnalités |
|---|---|---|---|
| VF-01 | Métrologie légale : une caisse calculant un prix à partir d'un poids lu sur une balance connectée doit-elle être évaluée avec la balance (instrument de pesage à fonctionnement non automatique) ? | organisme de métrologie, fabricant de balances | F-ENC-04, F-PER-05, D-FON-02 |
| VF-02 | Règles des titres-restaurant applicables au 01/01/2027 (dématérialisation, plafond journalier, produits éligibles) | expert-comptable, émetteurs | F-PAI-06 |
| VF-03 | Exigibilité de la TVA sur les acomptes de livraisons de biens | expert-comptable | F-DOC-04 |
| VF-04 | Mentions exactes de la note de prestation (arrêté de 1983) et de la note de restaurant (LEG-TICKET-03) | juriste, DGCCRF | F-ENC-13, F-RES-06 |
| VF-05 | Applicabilité de l'European Accessibility Act (loi de transposition) aux bornes en libre-service et au e-commerce des petites entreprises | juriste | F-ACC-02, F-ENC-19 |
| VF-06 | Obligations d'information sur les allergènes (vente en vrac, restauration) et support attendu par le logiciel | DGCCRF | F-CAT-13 |
| VF-07 | Régime des pourboires, consignes, dons et bons polyvalents (rejoint V-06) | expert-comptable | F-PAI-09/11, F-ENC-17/18 |
| VF-08 | Formats de la facture électronique du socle et calendrier PME (rejoint V-19) | expert-comptable | F-DOC-03, F-INT-03 |
| VF-09 | Matériel de référence (RAM, stockage, ARM) pour ENF-02, ENF-05, ENF-16 | équipe projet | § 6 |
| VF-10 | Présence du FEC dans Dolibarr : vue dans l'étude fonctionnelle, non relevée dans l'analyse de code | équipe projet | matrice § 3 |
| VF-11 | Acceptabilité, pour les pilotes, d'un MVP sans facture ni balance | utilisateur | § 4.1, D-FON-15 |

---

## Historique des révisions

| Date | Version | Auteur | Changement |
|---|---|---|---|
| 2026-12-18 | 1.0 | équipe projet (rédaction assistée) | première rédaction : 201 fonctionnalités dans 19 domaines, matrice, MVP/V1/V2, exclusions, exigences non fonctionnelles, 15 décisions proposées (D-FON-01 à 15) |
