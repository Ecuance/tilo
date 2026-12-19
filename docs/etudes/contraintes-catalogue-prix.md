# Étude — Contraintes réglementaires et normatives sur la définition des produits et des prix

| Champ | Valeur |
|---|---|
| Statut | Étude (mission B du lot « schéma catalogue et prix ») — proposition, non normative |
| Date | 18/12/2026 |
| Périmètre | Catalogue (produits, articles, catégories, classes fiscales), taux de TVA, prix et règles de prix, informations consommateur liées au produit, données produit utiles à la facturation électronique et à l'e-reporting |
| Documents liés | [obligations-caisse.md](../legal/obligations-caisse.md) (LEG-*, TECH-*), [modele-donnees-metier.md](../conception/modele-donnees-metier.md) (MET, D-MET-*), [fonctionnalites.md](../specifications/fonctionnalites.md) (F-CAT-*, F-TAR-*), [decisions-ouvertes.md](../decisions-ouvertes.md) |
| Démarche | Recherche web sur sources officielles (Légifrance, BOFiP, impots.gouv.fr, economie.gouv.fr / DGCCRF, GS1, EUR-Lex). Aucun code, schéma ou texte des projets de `references/` n'est repris (clean room). |

## Table des matières

0. [Synthèse](#0-synthèse)
1. [Méthode, fiabilité des sources et principes de traduction](#1-méthode-fiabilité-des-sources-et-principes-de-traduction)
2. [TVA : taux, territoires, restauration, menus, historisation](#2-tva--taux-territoires-restauration-menus-historisation)
3. [Information sur les prix et mentions liées au produit](#3-information-sur-les-prix-et-mentions-liées-au-produit)
4. [Produits à poids variable, codes-barres GS1, métrologie légale](#4-produits-à-poids-variable-codes-barres-gs1-métrologie-légale)
5. [Éco-contributions, consignes, accises et taxes, vente d'alcool](#5-éco-contributions-consignes-accises-et-taxes-vente-dalcool)
6. [Informations alimentaires : allergènes, origine des viandes](#6-informations-alimentaires--allergènes-origine-des-viandes)
7. [Facturation électronique et e-reporting B2C](#7-facturation-électronique-et-e-reporting-b2c)
8. [RGPD et prix nominatifs](#8-rgpd-et-prix-nominatifs)
9. [Synthèse des impacts sur le modèle de données](#9-synthèse-des-impacts-sur-le-modèle-de-données)
10. [Exigences candidates LEG-CAT / TECH-CAT](#10-exigences-candidates-leg-cat--tech-cat)
11. [Décisions ouvertes proposées et points à vérifier](#11-décisions-ouvertes-proposées-et-points-à-vérifier)
12. [Sources](#12-sources)

---

## 0. Synthèse

Le catalogue n'est pas une donnée fiscale scellée, mais il est **contraint de toutes parts** : droit fiscal (taux de TVA, ventilation, e-reporting), droit de la consommation (prix TTC, prix à l'unité de mesure, réductions de prix, notes), métrologie légale (pesées), droit de l'environnement (éco-contributions, consignes), santé publique (alcool) et information alimentaire (allergènes, origine des viandes). Les conséquences structurantes pour le modèle sont les suivantes.

| # | Constat | Conséquence sur le modèle |
|---|---|---|
| 1 | Le taux de TVA dépend du **produit**, du **mode de consommation** (sur place, à emporter, livraison, consommation immédiate ou différée), du **territoire** (métropole, Corse, DOM, Guyane et Mayotte hors TVA) et de la **date**. | Confirme MET § 2.4 : classe fiscale × régime de consommation × territoire → code de taux → taux versionné. Ajouter l'axe « consommation immédiate / différée » et les territoires Corse et DOM. |
| 2 | Les **boissons alcooliques** sont au taux normal en toutes circonstances en métropole (10 % sur place en Corse) ; un menu qui en contient doit être **ventilé**, sinon tout le menu passe au taux normal. | Classe fiscale dédiée « boisson alcoolique » obligatoire ; ventilation des compositions déjà prévue (MET § 2.3.5, D-MET-06) ; méthode documentée et figée par composition. |
| 3 | Le **droit des taux est recodifié** : la TVA passe du CGI au CIBS le **01/01/2027** (ord. n° 2025-1247 reportée par ord. n° 2026-671). | Les références juridiques des classes fiscales et les mentions imprimées (franchise en base, exonérations) doivent être **versionnées par date d'effet**, pas codées en dur. |
| 4 | Toute **annonce de réduction de prix** doit afficher le **prix antérieur = prix le plus bas des 30 jours** précédant la réduction (C. conso. L. 112-1-1). | Historique des prix **interrogeable** par article, établissement et canal ; fonction de calcul du prix de référence ; prix de référence figé dans la règle de prix au démarrage de la réduction. |
| 5 | **Prix à l'unité de mesure** obligatoire en affichage pour les préemballés et le vrac (arrêté du 16/11/1999, directive 98/6/CE). | Champs `quantite_nette`, `unite_prix_mesure`, éventuellement `poids_net_egoutte` ; prix unitaire calculé pour les étiquettes (F-CAT-10) et le web. |
| 6 | **Pesée** : la balance (IPFNA, directive 2014/31/UE) doit être conforme et vérifiée ; si le poste calcule le prix à partir du poids, il entre dans la chaîne de mesure. | Données de pesée recopiées dans la ligne (poids net, tare, identifiant de balance, référence de mémoire alibi) ; décision d'architecture sur le rôle du poste (balance calculatrice ou poste « POS » au sens WELMEC). |
| 7 | Les **codes GS1 02 et 20-29** sont des numéros à diffusion restreinte, **pas des GTIN** ; la caisse doit lire les codes **2D GS1** (DataMatrix, QR GS1 Digital Link) d'ici fin 2027 (engagement de filière, non légal). | Table des codes-barres typée (GTIN normalisé sur 14 chiffres, RCN, codes internes) ; règle de décodage RCN paramétrable par établissement ; analyse des identifiants d'application GS1. |
| 8 | **Éco-contribution** DEEE (et ameublement, sous réserve) : montant affiché **en sus et à l'identique** jusqu'au consommateur, sur l'étiquette et la facture ; il est inclus dans la base de TVA. | Champ versionné `eco_contribution_ttc` par article, recopié dans la ligne du ticket (« dont éco-participation »). |
| 9 | **Facturation électronique et e-reporting B2C** : il faut, par ligne ou par agrégat, la **nature de l'opération** (bien ou service → TLB1 / TPS1), la **catégorie de TVA UNTDID 5305**, le motif d'exonération **VATEX**, l'**unité UN/ECE Rec. 20**, éventuellement le **GTIN** et le régime de **marge** (TMA1). | Ajouter ces attributs à la classe fiscale et à l'article ; table de correspondance des unités internes vers Rec. 20 ; recopie de la nature bien/service dans la ligne scellée. |
| 10 | **Allergènes** (14 de l'annexe II INCO) et **origine des viandes** en restauration : informations obligatoires, non fiscales, mais à tenir à jour et **datées**. | Champs structurés (énumérations) et non texte libre ; héritage par les compositions ; versionnés comme le reste du référentiel. |
| 11 | **Alcool** : vente interdite aux mineurs, restrictions horaires (carburant, 22 h-8 h), happy hours encadrées, forfait « à volonté » interdit. | Attributs `alcool` / `titre_alcoometrique` / `groupe_boisson` ; contrôles de vente (rappel de majorité, plages horaires interdites) ; contrôle des règles de prix happy hour. |
| 12 | **Prix nominatifs** (listes de prix par client) d'une personne physique = données personnelles. | Minimisation, durée de conservation, pseudonymisation (D-MET-15) ; le ticket recopie l'identifiant de liste, pas l'identité. |

Une liste de **19 exigences LEG-CAT** et **22 exigences TECH-CAT** candidates est proposée au § 10, à intégrer dans `docs/legal/obligations-caisse.md` après relecture (ce document ne le modifie pas).

---

## 1. Méthode, fiabilité des sources et principes de traduction

### 1.1 Niveaux de fiabilité

| Marque | Sens |
|---|---|
| **[O]** | Source officielle consultée directement (page Légifrance, BOFiP, EUR-Lex, impots.gouv.fr, economie.gouv.fr, gs1.org). |
| **[O-id]** | Source officielle identifiée (référence, NOR, identifiant Légifrance), contenu connu par des reprises concordantes, texte non relu intégralement. |
| **[S]** | Source secondaire (cabinet, éditeur, organisation professionnelle) : oriente, **non probante**. |
| **[à vérifier]** | Point à confirmer sur la version en vigueur avant d'en faire une exigence normative. |

Toutes les sources ont été consultées le **18/12/2026**. Les dates indiquées sont celles du texte ou de sa dernière version connue.

### 1.2 Principes de traduction dans le modèle

Ces principes découlent des règles du projet (CLAUDE.md, MET § 1) et s'appliquent à toutes les contraintes ci-dessous.

1. **Le catalogue n'est pas scellé, le ticket l'est.** Toute valeur réglementaire utilisée pour une vente (libellé, quantité, unité, prix unitaire, taux, classe fiscale, éco-contribution, nature bien/service) est **recopiée** dans la ligne du ticket scellé : le ticket reste vérifiable 10 ans sans le catalogue (LNE exig. 3, MET § 5.2).
2. **Tout paramètre réglementaire est versionné par date d'effet** (catégorie B du référentiel, MET § 2.0.3) : une modification n'écrase jamais l'ancienne valeur. Une modification de prix ou de taux est un changement de paramètre inscrit au JET (`PARAM_FISCAL_MODIFIE` pour les taux et règles de TVA ; changement de paramètre pour les prix).
3. **Montants en centimes entiers (`i64`)**, `rust_decimal` pour les calculs intermédiaires (prix au kilo, ventilation, prix à l'unité de mesure), jamais de flottants.
4. **PostgreSQL** (serveur) porte le catalogue maître et l'historique complet ; **SQLite** (poste) en reçoit une copie descendante suffisante pour vendre hors ligne, **y compris les taux futurs déjà publiés** (une nouvelle date d'effet doit être connue du poste avant minuit).
5. **Une information obligatoire non fiscale** (allergènes, origine, prix à l'unité de mesure) reste une donnée du référentiel versionnée et datée, pour pouvoir démontrer ce qui était affiché à une date donnée (preuve en cas de contrôle DGCCRF), sans entrer dans la chaîne fiscale.

---

## 2. TVA : taux, territoires, restauration, menus, historisation

### 2.1 Taux en vigueur en France métropolitaine

| Élément | Contenu |
|---|---|
| **Source** | CGI art. 278 (taux normal), 279 (taux intermédiaire), 278-0 bis et suivants (taux réduit), 281 quater et suivants (taux particulier) **[O-id]** ; economie.gouv.fr « TVA : quels sont les taux de votre quotidien ? » **[O-id]** ; reprises concordantes 2026 **[S]**. À compter du **01/01/2027** : CIBS, livre II (ord. n° 2025-1247 du 17/12/2025, entrée en vigueur reportée par ord. n° 2026-671 du 27/07/2026) **[O-id]**. |
| **Date** | Taux inchangés depuis le 01/01/2014 ; aucune modification de taux dans la LFI 2026 (loi n° 2026-103 du 19/02/2026) pour les opérations courantes de caisse, hormis des ajustements de champ (ex. agendas et calendriers exclus du taux des livres selon une source **[S, à vérifier]** ; services de gestion des déchets à 5,5 % selon l'ord. n° 2026-671). |
| **Exigence** | 4 taux : **20 %** (normal), **10 %** (intermédiaire : restauration, hébergement, transport de voyageurs, produits alimentaires préparés pour consommation immédiate…), **5,5 %** (réduit : produits alimentaires, livres, certains équipements…), **2,1 %** (particulier : médicaments remboursables, publications de presse inscrites à la CPPAP…). Le champ de chaque taux est fixé par la loi et évolue par ajustements ponctuels (listes de produits). |
| **Impact** | La table `taux_tva_version` (MET § 2.4.1) suffit pour les valeurs. Le point délicat est le **rattachement d'un produit à un taux** : il doit passer par une **classe fiscale** documentée (MET § 2.4.2) dont la `description_juridique` cite l'article (CGI jusqu'au 31/12/2026, CIBS ensuite). Un produit ne porte jamais un taux en dur. Taux stockés en points de base (`taux_bp` : 2000, 1000, 550, 210). |

### 2.2 Corse

| Élément | Contenu |
|---|---|
| **Source** | CGI art. 297 **[O-id]** ; BOFiP BOI-TVA-GEO-10-10 (version du 16/10/2020 consultée, versions postérieures du 07/08/2024 et du 20/11/2024 publiées) **[O]**. Recodification au CIBS le 01/01/2027 **[O-id]**. |
| **Date** | Version BOFiP lue : 16/10/2020 ; dispositif inchangé selon les reprises 2026 **[S]**. |
| **Exigence** | Taux spécifiques : **0,9 %** (premières représentations de certains spectacles, animaux vivants de boucherie vendus à des non-assujettis, § 30-40) ; **2,1 %** (eau, boissons non alcooliques, produits alimentaires sauf confiseries, chocolats, margarines, caviar ; livres ; presse ; hébergement, § 60-90) ; **10 %** (**ventes à consommer sur place, y compris boissons alcooliques consommées sur place**, travaux immobiliers, électricité basse tension…, § 100 et suivants) ; **13 %** (produits pétroliers, § 260). Les opérations non visées suivent le droit commun (20 %, notamment **alcool à emporter**). |
| **Impact** | Le **territoire** de l'établissement (MET § 2.1.2) est une clé de résolution. Codes de taux supplémentaires (`CORSE_SUPER_REDUIT` 90 bp, `CORSE_REDUIT` 210 bp, `CORSE_13` 1300 bp) ou, plus simplement, un même code (`REDUIT`, `INTERMEDIAIRE`…) dont la valeur dépend du territoire ; la **règle de TVA par territoire** (MET § 2.4.4) traduit les écarts de champ (ex. alcool sur place : 20 % en métropole, 10 % en Corse). Les classes fiscales doivent être assez fines pour distinguer confiseries et chocolats des autres produits alimentaires. |

### 2.3 Départements d'outre-mer, Guyane et Mayotte

| Élément | Contenu |
|---|---|
| **Source** | CGI art. 294 (Guyane, Mayotte : TVA « provisoirement » non applicable), art. 296 (Guadeloupe, Martinique, La Réunion), art. 296 bis **[O-id]** (Légifrance, LEGIARTI000028419532) ; reprises 2026 **[S]**. |
| **Date** | Taux inchangés en 2026. |
| **Exigence** | Guadeloupe, Martinique, La Réunion : **8,5 %** (normal) et **2,1 %** (réduit, pour les opérations relevant en métropole des art. 278-0 bis à 279-0 bis A, donc y compris la restauration) ; taux particulier **1,05 %** (art. 296 bis, presse et assimilés) **[à vérifier : champ exact]**. Guyane et Mayotte : **pas de TVA** (opérations hors champ). L'octroi de mer est une taxe à l'importation et à la production, incluse dans le coût, non mentionnée sur le ticket **[à vérifier]**. |
| **Impact** | Valeurs `TerritoireTva` : `METROPOLE`, `CORSE`, `GUADELOUPE_MARTINIQUE_REUNION` (ou une valeur par département pour l'agilité), `GUYANE`, `MAYOTTE`. Pour Guyane et Mayotte, la règle de TVA renvoie à un code `HORS_CHAMP` (taux 0, catégorie UNTDID **O**, § 7) et les totaux du Z ventilent une base « hors champ ». |

### 2.4 Restauration : sur place, à emporter, livraison ; boissons alcooliques

| Élément | Contenu |
|---|---|
| **Source** | CGI art. 278-0 bis (5,5 %), art. 279 a bis et m (10 %) **[O-id]** ; BOFiP BOI-TVA-LIQ-30-10-10 (produits alimentaires, définition des boissons alcooliques § 130) **[O-id]** ; BOI-TVA-LIQ-30-20-10 et -20 (restauration, version du 07/08/2024) **[O]** ; BOI-ANNX-000495 « Tableau récapitulatif des taux applicables pour les ventes à emporter ou à livrer de produits alimentaires préparés en vue d'une consommation immédiate » (version du 21/08/2024) **[O-id]**. |
| **Date** | Régime en place depuis le 01/01/2014 ; annexe BOFiP mise à jour le 21/08/2024. |
| **Exigence** | 1) **Sur place** : 10 % pour les aliments et boissons non alcooliques ; **20 % pour les boissons alcooliques**. 2) **À emporter ou livré, consommation immédiate** (sandwichs, pizzas, salades avec couverts, plats chauds…) : 10 %. 3) **À emporter, consommation différée** (produits conditionnés pour être conservés : traiteur, surgelés, plats cuisinés en barquette scellée, pâtisserie entière…) : 5,5 %. 4) **Boissons alcooliques** (plus de 1,2 % vol., bières plus de 0,5 % vol.) : **20 % en toutes circonstances**, sur place, à emporter, livrées. 5) **Livraison** : 10 % si préparation, vente et livraison se suivent immédiatement ; sinon taux du produit (5,5 %). 6) Le critère est **la nature et le conditionnement du produit au moment de la vente**, pas le lieu effectif de consommation (BOI-ANNX-000495). 7) Le **service** facturé en supplément suit le taux de ce à quoi il se rapporte (BOI-TVA-LIQ-30-20-10-20 § 90) **[à vérifier : numéro de paragraphe]**. |
| **Impact** | a) **Classe fiscale** de l'article (MET § 2.4.2) avec au minimum : `ALIMENTAIRE_CONSO_DIFFEREE`, `ALIMENTAIRE_CONSO_IMMEDIATE`, `BOISSON_NON_ALCOOLIQUE`, `BOISSON_ALCOOLIQUE`, `CONFISERIE_CHOCOLAT` (5,5 % en métropole mais exclue du 2,1 % corse), `SERVICE_STANDARD`, `LIVRE`, `PRESSE`, `MEDICAMENT_REMBOURSABLE`, `BIEN_STANDARD`. b) **Régime de consommation** (MET § 2.4.3) : `SUR_PLACE`, `A_EMPORTER`, `LIVRAISON`, `SANS_OBJET` ; il ne suffit pas seul : un même produit (pizza) change de taux selon qu'il est vendu chaud (immédiat) ou sous vide (différé), d'où **deux articles ou deux classes** plutôt qu'un attribut de ligne. c) **Matrice totale** classe × régime × territoire (contrôle à l'insertion, MET § 2.4.4) ; la case `BOISSON_ALCOOLIQUE` × tout régime = `NORMAL` en métropole et DOM, `INTERMEDIAIRE` × `SUR_PLACE` en Corse. d) Recopie dans la ligne scellée du **taux résolu** (obligatoire) et, selon D-MET-05 et MV-14, du **régime de consommation** et du **code de classe fiscale**, qui justifient le taux réduit lors d'un contrôle. |

### 2.5 Menus mixtes : ventilation obligatoire

| Élément | Contenu |
|---|---|
| **Source** | BOFiP BOI-TVA-LIQ-30-20-10-20, § 80 (version du 07/08/2024 ; versions antérieures 2014 et 2020) **[O-id]** ; reprises 2026 **[S]**. |
| **Date** | 07/08/2024. |
| **Exigence** | Un menu forfaitaire comprenant des éléments à taux différents (formule « vin compris », menu enfant avec boisson à emporter…) doit être **ventilé** pour isoler la fraction relevant du taux normal ; **à défaut de ventilation, tout le prix du menu est soumis au taux normal**. La méthode est **au libre choix** du redevable sous réserve d'être économiquement rationnelle et **appliquée menu par menu** ; exemples BOFiP : prorata des prix de vente à la carte, prorata des coûts de revient (version 2014, maintien à vérifier), méthode forfaitaire si les proportions sont semblables d'un menu à l'autre **[à vérifier]**. Une boisson alcoolique **commandée en plus** du menu n'entre pas dans la ventilation (taux normal en totalité). L'alcool intégré à un plat suit le taux du plat. |
| **Impact** | Conforte MET § 2.3.5 et § 4.5 (ventilation par composant, D-MET-06) : chaque composant garde sa classe fiscale ; `methode_ventilation` (`PRORATA_PRIX_CARTE`, `POIDS_FIXES`, éventuellement `PRORATA_COUT_REVIENT`) est **versionnée par composition** et **citée** dans le ticket (ou au moins dans le JET de paramétrage) pour pouvoir justifier la méthode lors d'un contrôle. Contrôle à l'insertion : refus d'une composition dont un composant n'a pas de classe fiscale (sinon tout passerait au taux normal sans que l'exploitant le sache). Les suppléments payants (`OPTION`) portent leur propre classe. |

### 2.6 Cas particuliers touchant le catalogue

| Cas | Source et date | Exigence | Impact |
|---|---|---|---|
| **Franchise en base** | CGI art. 293 B (seuils 2026 : 85 000 € ventes, 37 500 € services ; seuil unique de 25 000 € abandonné par la loi du 03/11/2025) **[S, à vérifier sur BOFiP]** ; mention « TVA non applicable, art. 293 B du CGI » ; **nouvelle mention renvoyant au CIBS au 01/01/2027**, ancienne admise jusqu'au 30/06/2028 **[S, à vérifier]**. | Pas de TVA facturée ; mention obligatoire sur les factures et notes. | Paramètre d'**assujetti** (MET § 2.1.1) qui force la règle de TVA spéciale `FRANCHISE` (taux 0, UNTDID **E**, VATEX `VATEX-FR-FRANCHISE`) ; **texte de mention versionné par date d'effet**. |
| **Régime de la marge** (biens d'occasion, art, collection, antiquités) | CGI art. 297 A et suivants **[O-id]** ; e-reporting catégorie **TMA1** **[S]**. | TVA calculée sur la marge (prix de vente − prix d'achat), non sur le prix ; pas de TVA apparente sur la facture. | Classe fiscale `MARGE` ; l'article doit porter le **prix d'achat unitaire** (ou un lot) recopié dans la ligne pour le calcul de la TVA sur marge ; hors MVP, à confirmer avec l'expert-comptable. |
| **2,1 %** médicaments remboursables / presse | CGI art. 281 octies, 298 septies **[O-id]**. | Le taux dépend du **statut** du produit (remboursable, inscrit CPPAP), qui peut changer (déremboursement). | Classe fiscale distincte et changement de classe = **nouvelle version d'article** (pas de modification rétroactive). |
| **Service compris / pourboires** | Arrêté du 27/03/1987 relatif à l'affichage des prix dans les établissements servant des repas, denrées ou boissons à consommer sur place **[O-id, à vérifier]** ; exonération sociale et fiscale des pourboires prolongée jusqu'au 31/12/2028 par la LFI 2026 **[S]**. | Les prix affichés en restauration s'entendent **service compris** ; le service fait partie du prix et suit son taux. Le pourboire volontaire reversé intégralement au personnel n'est en principe pas une contrepartie taxable **[à vérifier : BOFiP]**. | Pas d'article « service » ajouté automatiquement au prix affiché ; un pourboire saisi en caisse relève d'une **nature hors CA** (`POURBOIRE`, à ajouter à la liste MET § 2.3.2, soumise à D-CLO-04 et MV-01). |

### 2.7 Historisation des changements de taux et de règles

| Élément | Contenu |
|---|---|
| **Source** | CGI art. 269 (fait générateur et exigibilité) **[O-id]** ; précédent du changement de taux du 01/01/2014 (dispositions transitoires publiées au BOFiP) **[O-id]** ; ord. n° 2026-671 (art. 17 : maintien de la doctrine opposable lors du passage au CIBS) **[O-id]** ; BOFiP ACTU-2026-00126 du 07/10/2026 et glossaire BOI-ANNX-000514 **[O-id]**. |
| **Date** | Recodification : 01/01/2027. |
| **Exigence** | 1) Le taux applicable est celui en vigueur à la date du **fait générateur** (livraison du bien, exécution du service). 2) Les lois de finances peuvent modifier taux et champs au 1er janvier ou en cours d'année, parfois avec des **dispositions transitoires** (ex. acomptes encaissés avant la date). 3) La recodification change **les références**, pas le fond (« à droit constant »). 4) Ces changements doivent rester **explicables 10 ans** (LPF L. 102 B, porté à 10 ans par la loi n° 2026-534 pour les délais expirant après le 01/01/2027). |
| **Impact** | a) `taux_tva_version`, `classe_fiscale_version`, `regle_tva_version` avec `date_effet` / `date_fin` **sans chevauchement** (déjà prévu) ; b) **publication anticipée** au poste : une version future est diffusée dès sa saisie, avec sa date d'effet, et le poste bascule seul à minuit (heure légale de l'établissement), même hors ligne ; c) **résolution à la date métier de la ligne** (pas à l'heure de paiement) [voir D-CAT-03 pour une commande ouverte qui chevauche minuit] ; d) champ `reference_juridique` versionné sur les classes fiscales et les mentions ; e) chaque nouvelle version = événement JET `PARAM_FISCAL_MODIFIE` avec double validation (MET § 2.4.1) ; f) un **rapport de contrôle** liste les articles dont la classe fiscale n'a pas de correspondance après un changement de règle (aucun article ne doit tomber silencieusement au taux par défaut). |

---

## 3. Information sur les prix et mentions liées au produit

### 3.1 Prix TTC en euros, marquage, lots, prestations de services

| Élément | Contenu |
|---|---|
| **Source** | C. conso. art. L. 112-1 **[O-id]** ; arrêté du 03/12/1987 relatif à l'information du consommateur sur les prix (NOR ECOC8700137A, LEGITEXT000006057893), art. 1, 4, 5, 7, 13, 14 **[O]** (version consolidée en vigueur au 18/12/2026) ; CE, 07/04/2023, n° 461082 **[O]**. |
| **Date** | Art. 1 modifié par l'arrêté du 21/12/2001 (euros, 01/01/2002) ; art. 14 modifié par l'arrêté du 04/07/2014. |
| **Exigence** | 1) Toute information sur les prix indique la **somme totale TTC effectivement payée**, en **euros** (art. 1) ; frais de livraison précisés s'ils ne sont pas inclus. 2) Tout produit exposé est **marqué** (écriteau ou étiquette) de façon qu'il n'existe **aucune incertitude** sur le produit auquel le prix se rapporte (art. 4 et 5). 3) **Lots** : écriteau mentionnant le prix et la composition du lot **et le prix de chaque produit** du lot. 4) **Prestations de services** : affichage d'un document unique listant les prestations et leur prix (art. 13). 5) **Vente à distance** : prix indiqué de façon précise avant la conclusion du contrat (art. 14). |
| **Impact** | a) Le prix de référence du catalogue B2C est **TTC** (`prix_ttc`, MET § 2.3.2), le HT étant dérivé ; les listes en base HT (MET § 2.5.1) sont réservées au B2B. b) Une **composition de type lot** (F-CAT-09) doit garder le **prix unitaire de chaque composant** consultable pour l'étiquette. c) Les **frais de livraison** du web sont un article (service) visible avant la commande. d) Les prix affichés (étiquettes, écrans, web) et les prix encaissés doivent provenir **de la même version** de liste de prix (§ 3.2). |

### 3.2 Concordance entre prix affiché et prix encaissé

| Élément | Contenu |
|---|---|
| **Source** | C. conso. art. L. 121-2 (pratiques commerciales trompeuses) et L. 112-1 **[O-id]** ; doctrine DGCCRF sur les écarts étiquette / caisse **[S, à vérifier]**. |
| **Date** | En vigueur. |
| **Exigence** | Le prix encaissé ne doit pas être supérieur au prix annoncé ; un écart systématique est une pratique trompeuse. |
| **Impact** | a) L'impression d'étiquettes (F-CAT-10) et la synchronisation d'étiquettes électroniques citent la **version de prix** imprimée ; b) un **rapport « étiquettes à réimprimer »** est produit à chaque nouvelle version de prix ; c) une règle de prix future (promotion) est diffusée au poste **avant** son heure de début. |

### 3.3 Prix à l'unité de mesure, vrac, réduction de quantité

| Élément | Contenu |
|---|---|
| **Source** | Directive 98/6/CE du 16/02/1998 (art. 2 b, 3, 4) **[O]** (EUR-Lex) ; arrêté du 16/11/1999 relatif à la publicité, à l'égard du consommateur, des prix de vente à l'unité de mesure de certains produits préemballés (NOR ECOC9900157A) **[O-id]** ; C. conso. art. L. 120-1 (vente en vrac, loi AGEC n° 2020-105, modifié par la loi n° 2021-1104) **[O-id]** ; fiche DGCCRF « vente en vrac » **[O-id]** ; arrêté du 16/04/2024 relatif à l'information du consommateur sur les réductions de quantité (« shrinkflation », JO du 04/05/2024, modifié le 28/06/2024, en vigueur le 01/07/2024) **[O-id]** ; décret n° 61-501 du 03/05/1961 relatif aux unités de mesure **[O-id]**. |
| **Date** | 1998, 1999, 2021, 2024. |
| **Exigence** | 1) Le **prix à l'unité de mesure** (prix TTC du kilogramme, litre, mètre, mètre carré ou cube, ou autre unité d'usage) est indiqué pour les préemballés visés, **sauf s'il est identique au prix de vente**. 2) Pour le **vrac** (mesuré devant le consommateur), **seul le prix à l'unité de mesure** est indiqué ; la pesée utilise un **instrument de mesure légal**. 3) Pour les produits avec **poids net égoutté**, le prix unitaire se rapporte au poids net égoutté. 4) Toute **publicité** mentionnant un prix de vente mentionne aussi le prix unitaire. 5) **Réduction de quantité** (grandes et moyennes surfaces ≥ 400 m², produits de grande consommation préemballés à quantité nominale constante) : mention imposée « pour ce produit, la quantité vendue est passée de X à Y et son prix au (unité) a augmenté de …% ou …€ » pendant **2 mois**. 6) Les unités affichées sont des **unités légales** (symboles kg, g, l ou L, m…). |
| **Impact** | a) Article : `quantite_nette` (en millièmes de l'unité, entier), `unite_prix_mesure` (`KG`, `LITRE`, `METRE`, `M2`, `M3`, `PIECE`), `quantite_nette_egouttee` facultative, `prix_mesure_exempte` (bool) ; b) **prix à l'unité de mesure calculé** (jamais saisi) = `prix_ttc × 1000 / quantite_nette` en `rust_decimal`, arrondi au centime (règle d'arrondi figée, à documenter) ; c) détection automatique d'une **baisse de `quantite_nette`** entre deux versions d'un article avec `gtin` inchangé : génération de la mention « shrinkflation » pour l'étiquette pendant 2 mois (paramètre d'établissement « surface ≥ 400 m² ») ; d) unité de vente `KG` avec `mode_quantite = PESEE` pour le vrac (MET § 2.3.2) ; e) codes d'unités internes alignés sur les unités légales et mappés vers UN/ECE Rec. 20 (§ 7). |

### 3.4 Annonces de réduction de prix, soldes, revente à perte

| Élément | Contenu |
|---|---|
| **Source** | C. conso. art. L. 112-1-1 (créé par l'ord. n° 2021-1734 du 22/12/2021, transposition de la directive Omnibus 2019/2161) **[O-id]** ; FAQ MEDEF-DGCCRF du 31/05/2022 **[S, validée par la DGCCRF]** ; guide DGCCRF du vendeur e-commerce **[O-id]** ; C. com. art. L. 310-3 (soldes) **[O-id]** ; C. com. art. L. 442-5 (revente à perte) **[O-id]** ; dispositifs EGalim (seuil de revente à perte majoré de 10 % et encadrement des promotions alimentaires) **[O-id, à vérifier : durée et champ en vigueur]**. |
| **Date** | Réduction de prix : en vigueur depuis le 28/05/2022. |
| **Exigence** | 1) Toute **annonce de réduction de prix** indique le **prix antérieur**, égal au **prix le plus bas pratiqué à l'égard de tous les consommateurs au cours des 30 jours précédant** la réduction. 2) Réduction de plus de 30 jours ou **réductions successives** : le prix de référence reste celui des 30 jours précédant la **première** réduction. 3) Forme libre : prix barré, pourcentage, montant. 4) **Exceptions** : produits menacés d'altération rapide ; offres de lancement (pas de prix antérieur) ; promotions **réservées à certains clients** (fidélité), sauf si elles sont en fait ouvertes à tous ; comparaison avec un prix conseillé ou concurrent (pas une réduction). 5) **Soldes** : seulement pendant les périodes légales, pour des produits proposés à la vente depuis au moins un mois, et dans le respect de L. 112-1-1. 6) **Revente à perte** interdite (prix inférieur au prix d'achat effectif) ; pour l'alimentaire, seuil majoré (SRP + 10 %) et plafonds de promotions **[à vérifier]**. |
| **Impact** | a) **Historique des prix effectifs** interrogeable par (article, établissement, canal) : il découle des versions de `liste_prix` **et** des règles de prix actives, ce qui impose de pouvoir rejouer « prix public le plus bas au jour J » ; b) fonction pure `prix_reference_30j(article, contexte, date_debut)` dans `caisse-domain` (hors listes de prix nominatives et promotions réservées) ; c) `regle_prix_version` : attributs `annonce_reduction` (bool), `prix_reference_ttc` **figé** au premier démarrage, `chaine_reductions_id` (rattachement à la première réduction), `motif_exception` (`PERISSABLE`, `LANCEMENT`, `RESERVEE_CLIENTS`) ; d) le « prix barré » imprimé sur le ticket (F-TAR-05) est ce prix de référence, recopié dans la ligne ; e) type de règle `SOLDES` avec contrôle des dates contre un paramètre « périodes de soldes » ; f) contrôle de `prix_min` (MET § 2.3.2) **alimenté par le coût d'achat** pour alerter sur la revente à perte (alerte, pas blocage, l'exploitant restant responsable). |

### 3.5 Mentions des notes, tickets et factures liées au produit

| Élément | Contenu |
|---|---|
| **Source** | Arrêté n° 83-50/A du 03/10/1983 relatif à la publicité des prix de tous les services (JORFTEXT000000494187), art. 1, 3 (modifié par l'arrêté du 15/07/2010), 4 **[O]** ; réponse ministérielle Sénat 2026 (q. n° 07523) **[O-id]** ; arrêté du 08/06/1967 et arrêté du 27/03/1987 pour les hôtels, cafés et restaurants **[O-id, à vérifier]** (cf. LEG-TICKET-03) ; CGI art. 242 nonies A annexe II (mentions des factures, et facture simplifiée) **[O-id]** ; C. env. L. 541-15-10 IV (fin de l'impression systématique, LEG-TICKET-01) ; loi n° 94-665 du 04/08/1994 (emploi de la langue française), art. 2 **[O-id]**. |
| **Date** | 1983 (modifié 2010), 1994. |
| **Exigence** | 1) **Note de prestation de services** obligatoire à partir de **25 € TTC** (et sur demande en dessous) ; mentions : date de rédaction, nom et adresse du prestataire, nom du client (sauf opposition), date et lieu d'exécution, **décompte détaillé en quantité et prix de chaque prestation et produit : dénomination, prix unitaire, désignation de l'unité, quantité**, somme totale HT et TTC ; **double exemplaire**, conservé 2 ans. 2) **Facture** (B2B, ou à la demande) : désignation précise, quantité, prix unitaire HT, taux de TVA par ligne, réductions, total HT et TVA par taux ; mentions d'exonération le cas échéant. 3) **Langue** : la désignation, l'offre, la présentation, les factures et les quittances sont rédigées **en français** (traductions admises en plus). |
| **Impact** | a) Chaque article porte une **dénomination en français** non vide (`libelle`) et un **libellé ticket** court qui doit rester **compréhensible** (pas de code interne seul) ; les libellés multilingues (F-CAT-14) sont des compléments. b) L'**unité** est une donnée obligatoire de l'article et de la ligne (déjà `unite`), imprimée sur la note. c) La ligne recopie `pu_ttc` (et `pu_ht` pour les factures), `quantite`, `unite`, `taux_tva_bp`, `libelle`, ce qui couvre l'ensemble des mentions produit (déjà prévu, MET § 5.2). d) Le seuil de 25 € et la **nature service** de l'article (§ 7) permettent au poste de **proposer la note** automatiquement. e) Mention « dont éco-participation » (§ 5.1) et prix de référence barré (§ 3.4) en sous-ligne. |

### 3.6 Affichage des prix en restauration et débits de boissons

| Élément | Contenu |
|---|---|
| **Source** | Arrêté du 27/03/1987 relatif à l'affichage des prix dans les établissements servant des repas, denrées ou boissons à consommer sur place **[O-id, à vérifier sur Légifrance]** ; C. santé publ. L. 3323-1 (happy hours, § 5.4) **[O-id]**. |
| **Date** | 1987. |
| **Exigence** | Affichage à l'extérieur et à l'intérieur des cartes et menus du jour avec leurs prix, et de prix de boissons courantes ; prix **service compris** ; mention de la gratuité de l'eau en carafe **[à vérifier : contenu exact]**. |
| **Impact** | Le catalogue doit pouvoir **éditer la carte** (back-office, site) à partir des mêmes articles et prix que la caisse ; attribut `affiche_carte` et ordre d'affichage par catégorie ; pas de majoration « service » ajoutée en caisse au-delà du prix affiché. |

---

## 4. Produits à poids variable, codes-barres GS1, métrologie légale

### 4.1 Codes-barres GS1 : GTIN, numéros à diffusion restreinte, DataBar, 2D

| Élément | Contenu |
|---|---|
| **Source** | GS1 General Specifications (préfixes 02 et 20-29 : *Restricted Circulation Numbers*, structure définie par chaque organisation membre) **[O-id]** ; GS1 « Summary of GS1 MO Prefixes 20-29 » (gs1.org, version ancienne) **[O]** ; publications GS1 France (unités logistiques à mesure variable, GS1-128, AI 310x) **[O]** ; GS1 « Sunrise 2027 / Ambition 2027 » **[O-id]**. |
| **Date** | Spécifications GS1 en vigueur ; échéance Ambition 2027 : **31/12/2027**. |
| **Exigence** | 1) Un **GTIN** (8, 12, 13 ou 14 chiffres, clé de contrôle modulo 10) identifie de façon unique un article commercial. 2) Les numéros à préfixes **02 et 20 à 29** ne sont **pas des GTIN** : ils ne sont uniques que dans un périmètre restreint (magasin, enseigne, pays) et servent aux **articles à mesure variable** (poids ou prix intégré) et aux numérotations internes ; leur structure (préfixe, référence article, poids ou prix, clé) dépend du pays et de la configuration de la balance — en France, usage courant : préfixe + 5 chiffres de référence + 5 chiffres de prix ou de poids + clé **[S, la table officielle GS1 France en vigueur n'a pas été trouvée : à vérifier]**. 3) **GS1 DataBar** (notamment Expanded) peut porter GTIN, poids net (AI 310n), prix (AI 392n), date limite (AI 15/17), lot (AI 10). 4) Objectif de filière (non légal) : les points de vente doivent **lire le GTIN dans un code 2D** (GS1 DataMatrix, QR code GS1 Digital Link) d'ici fin 2027 ; le code linéaire reste présent tant que 90 % des scanners ne lisent pas le 2D. |
| **Impact** | a) Table `code_barre_version` (MET § 2.3.4) : `type_code` étendu à `GTIN` (stocké **normalisé sur 14 chiffres**), `RCN_POIDS`, `RCN_PRIX`, `INTERNE`, `GS1_DATAMATRIX`, `GS1_DIGITAL_LINK`, `DATABAR` ; b) un champ `gtin` principal sur l'article (utile à la facturation électronique, BT-157, § 7) ; c) **règle de décodage RCN** versionnée par établissement (préfixe, positions de la référence, de la valeur, nature poids ou prix, nombre de décimales) — c'est un paramètre, pas une constante ; d) **analyseur d'identifiants d'application GS1** dans la couche périphériques : GTIN, poids, prix, date limite, lot ; la date limite et le lot peuvent être **recopiés en information de ligne** (traçabilité et retraits-rappels ; remise anti-gaspillage sur date courte) ; e) unicité des codes actifs par (type, valeur) déjà prévue ; un RCN n'est unique que **par établissement** : clé (établissement, type, valeur). |

### 4.2 Métrologie légale des instruments de pesage

| Élément | Contenu |
|---|---|
| **Source** | Directive 2014/31/UE (instruments de pesage à fonctionnement non automatique, IPFNA) **[O-id]** ; décret n° 2001-387 du 03/05/2001 relatif au contrôle des instruments de mesure (art. 27 : responsabilité du détenteur) **[O-id]** ; arrêté du 31/12/2001 modifié et arrêté du 26/05/2004 (IPFNA en service) **[O-id]** ; DREETS (périodicité) **[S]** ; norme EN 45501 et guides WELMEC 2.2 (dispositifs de point de vente) et 7.2 (logiciel) **[O-id, à vérifier]**. |
| **Date** | 2014, 2001, 2004 (modifiés depuis). |
| **Exigence** | 1) Une balance utilisée pour la **vente directe au public** est un IPFNA de **classe III** (en pratique), marquée CE avec marquage métrologique, et soumise à **vérification périodique** (tous les 2 ans pour une portée ≤ 30 kg en vente directe, annuelle sinon, selon la DREETS **[à vérifier]**), attestée par une vignette. 2) Le **détenteur** est responsable de la vérification (sanction contraventionnelle). 3) Lorsque le prix est calculé à partir du poids par un dispositif **autre que la balance** (poste de caisse connecté), ce dispositif fait partie de l'instrument au sens de la directive et doit satisfaire les exigences applicables aux dispositifs périphériques (impression fidèle du poids, du prix unitaire et du prix à payer, affichage côté client, protection du logiciel légalement pertinent) **[à vérifier : WELMEC 2.2, organisme notifié]**. 4) Le poids facturé est le **poids net** (tare déduite). |
| **Impact** | a) **Décision d'architecture** (D-CAT-05) : soit balance **calculatrice de prix** homologuée (elle transmet poids, prix unitaire et prix ; la caisse recopie), soit poste agissant comme dispositif de point de vente (exige une évaluation métrologique du logiciel du poste, lourde) ; b) ligne de pesée : `poids_net_g`, `tare_g`, `pu_kg_ttc`, `balance_id`, `pesee_ref` (identifiant de **mémoire alibi** si la balance en a une), `pesee_stable = true` ; ces valeurs sont **recopiées** dans la ligne scellée (preuve en cas de litige) ; c) table `balance` (MET § 2.1.6) : numéro de série, classe, portée, échelon, **date de dernière vérification périodique** et alerte d'échéance ; d) refus d'une pesée instable, nulle ou négative (déjà MET § 4.7) ; e) afficheur client obligatoire sur un poste qui pèse. |

### 4.3 Préemballés à poids variable et code à prix intégré

| Élément | Contenu |
|---|---|
| **Source** | Règlement (UE) n° 1169/2011 (INCO), art. 23 et annexe IX (quantité nette) **[O-id]** ; directive 76/211/CEE (préemballages) **[O-id]** ; arrêté du 16/11/1999 (prix unitaire) **[O-id]**. |
| **Date** | En vigueur. |
| **Exigence** | L'étiquette d'un préemballé à poids variable porte le **poids net**, le **prix au kilo** et le **prix à payer** ; le prix étiqueté fait foi pour le consommateur. |
| **Impact** | Conforte **D-MET-08 a)** (quantité 1 et prix unitaire = prix étiqueté, poids en information de ligne) qui évite tout écart d'arrondi avec l'étiquette ; si le code porte le poids, le prix est recalculé par la caisse et **doit** être identique au prix affiché sur l'étiquette de rayon (contrôle de cohérence avec la version de prix). |

---

## 5. Éco-contributions, consignes, accises et taxes, vente d'alcool

### 5.1 Éco-contribution (éco-participation)

| Élément | Contenu |
|---|---|
| **Source** | C. env. art. L. 541-10-20 (équipements électriques et électroniques ménagers) **[O-id]** ; art. L. 541-10-21 (éléments d'ameublement, obligation « jusqu'au 01/01/2026 », prolongation discutée dans la loi de simplification et le PLF 2026 : **issue non confirmée**) **[O-id, à vérifier]** ; art. R. 543-256-1 (amende 450 € pour défaut d'affichage, ameublement) **[O-id]** ; CE 2017 (l'éco-contribution est la contrepartie d'un service, soumise à TVA) **[S]**. |
| **Date** | En vigueur pour les DEEE ; incertaine pour l'ameublement après le 01/01/2026. |
| **Exigence** | Le **coût unitaire de gestion des déchets** est répercuté **à l'identique**, **en sus du prix unitaire**, **de façon visible et séparée**, sur les **étiquettes** et les **factures** jusqu'au consommateur final (et par tout moyen approprié en vente à distance). Il est **compris dans le prix TTC payé** et dans la base de TVA. Les autres filières REP n'ont pas d'obligation d'affichage (piles et batteries notamment) selon une réponse ministérielle de 2023 **[S]**. |
| **Impact** | a) Article : `eco_contribution_ttc` (centimes, versionné ; la valeur suit le barème de l'éco-organisme), `filiere_rep` (`DEEE`, `AMEUBLEMENT`, …), `eco_organisme` facultatif ; b) le prix affiché est TTC **éco-contribution incluse** et l'étiquette mentionne « dont éco-participation X € » ; c) la ligne scellée recopie `eco_contribution_ttc × quantite` (information, même taux que le produit, pas une ligne séparée de CA) ; d) une remise de ligne **ne réduit pas** l'éco-contribution répercutée **[à vérifier]** ; e) obligation paramétrable par filière avec date de fin (pour suivre l'incertitude sur l'ameublement). |

### 5.2 Consignes des emballages réemployables

| Élément | Contenu |
|---|---|
| **Source** | Arrêté du 06/02/2026 relatif aux montants de consignation des emballages de boissons (publié fin février 2026, remplace l'arrêté du 01/08/2001, **application au 01/01/2027**) **[O-id]** ; décret n° 2022-507 du 08/04/2022 (trajectoire de réemploi) **[O-id]** ; C. conso. L. 120-2 (contenant apporté par le client) **[O-id]** ; BOFiP sur le traitement TVA des consignes **[à vérifier]**. |
| **Date** | 2026 (application 2027). |
| **Exigence** | Montants de consigne fixés réglementairement pour les emballages de boissons du circuit concerné (bouteilles, casiers, fûts) ; la consigne remboursée n'est pas en principe une contrepartie taxable tant que l'emballage est rendu **[à vérifier]**. Vente en vrac : le client peut apporter son contenant (tare). |
| **Impact** | Conforte la nature `CONSIGNE` (MET § 2.3.2, **bloquée** par D-CLO-04) et `consigne_article_id` ; ajouter : montant de consigne **versionné** par type d'emballage (table `emballage_consigne_version`), rattachement article → emballage, **date d'effet 01/01/2027** pour les nouveaux montants ; prévoir la **tare du contenant client** en vrac (`tare_g` saisie ou pesée). |

### 5.3 Accises, contributions et taxes incluses dans le prix

| Élément | Contenu |
|---|---|
| **Source** | CIBS, livre III, accise sur les alcools et boissons alcooliques (L. 313-1 et s. ; L. 313-19 plafonnement de la hausse à 1,75 % en 2026) **[O-id]** ; CSS art. L. 245-7 et s. (cotisation sécurité sociale sur les boissons de plus de 18 % vol.) **[O-id]** ; CGI art. 1613 ter et 1613 quater (contributions sur les boissons sucrées et édulcorées, barèmes 2026) **[O-id]** ; avis DGDDI des tarifs au 01/01/2026 **[O-id]**. |
| **Date** | Tarifs 2026 ; indexation annuelle au 1er janvier. |
| **Exigence** | Ces impositions sont dues par le producteur, l'importateur ou l'entrepositaire, **pas par le détaillant à la caisse** (sauf cas particuliers : restaurateur qui assemble des boissons pour la contribution soda) ; elles sont **comprises dans le prix** et **dans la base de TVA** ; elles n'ont pas à être détaillées sur le ticket. |
| **Impact** | **Aucun champ obligatoire** pour la caisse. Attributs **informatifs** facultatifs (`titre_alcoometrique`, `volume_ml`) utiles pour les contrôles de vente d'alcool (§ 5.4) et pour un éventuel calcul de coût. Ne jamais modéliser une accise comme ligne taxable séparée sur le ticket. |

### 5.4 Vente de boissons alcooliques

| Élément | Contenu |
|---|---|
| **Source** | C. santé publ. art. L. 3321-1 (classement des boissons en groupes), L. 3331-1 et s. (licences), L. 3331-4 (formation pour la vente à emporter entre 22 h et 8 h ; vente à distance = vente à emporter), L. 3342-1 (interdiction de vente aux mineurs, **obligation** d'exiger la preuve de majorité depuis la loi n° 2016-41), L. 3342-4 (affichage), L. 3322-9 (interdiction de l'offre « à volonté » et de la vente au forfait ; carburant : pas de vente à emporter de 18 h à 8 h ni de boissons réfrigérées), L. 3323-1 (happy hours : réduction équivalente sur les boissons non alcooliques **[à vérifier : numéro d'article]**), L. 3341-4 (éthylotests) ; L. 3353-3 (sanctions) **[O-id]** ; affiches officielles sante.gouv.fr **[O]**. |
| **Date** | Loi HPST n° 2009-879 du 21/07/2009 ; loi n° 2016-41 du 26/01/2016. |
| **Exigence** | 1) Interdiction de vendre ou d'offrir de l'alcool aux mineurs ; le vendeur **exige** la preuve de majorité. 2) Vente au forfait et « à volonté » interdite (hors exceptions : fêtes et foires, dégustation). 3) Happy hour sur l'alcool : obligation de proposer **pendant les mêmes horaires** des prix réduits sur les boissons non alcooliques. 4) Restrictions horaires (carburant 18 h-8 h, arrêtés préfectoraux ou municipaux locaux) et formation obligatoire du vendeur de nuit. 5) Le type de **licence** de l'établissement limite les groupes de boissons vendables. 6) En vente en ligne : bandeau d'interdiction aux mineurs sur les pages d'accueil et de paiement **[S]**. |
| **Impact** | a) Article : `alcool` (bool, dérivé de `titre_alcoometrique > 1,2 % vol.` ou bière `> 0,5 % vol.`), `groupe_boisson` (`1`, `3`, `4` **[à vérifier : groupes en vigueur]**), `controle_age` (bool, aussi pour d'autres produits réglementés) ; b) le poste affiche un **rappel de contrôle de majorité** à l'ajout (événement non fiscal, éventuellement tracé) ; c) établissement : `licence` (type), `restrictions_horaires_alcool` (plages, versionnées) → **refus de vente** à emporter dans les plages interdites ; d) **contrôle des règles de prix** : une règle happy hour ciblant des articles `alcool` doit être accompagnée d'une règle simultanée sur des boissons non alcooliques (refus d'activation sinon) ; une composition ne peut pas être une offre alcoolisée « à volonté » (attribut `a_volonte` interdit si un composant est `alcool`) ; e) la classe fiscale `BOISSON_ALCOOLIQUE` est **dérivée ou contrôlée** à partir de `alcool` (cohérence vérifiée à l'insertion de version). |

---

## 6. Informations alimentaires : allergènes, origine des viandes

### 6.1 Allergènes et informations INCO

| Élément | Contenu |
|---|---|
| **Source** | Règlement (UE) n° 1169/2011 (INCO), art. 9, 14 (vente à distance), 21, 44 et annexe II (14 allergènes) **[O-id]** ; décret n° 2015-447 du 17/04/2015 relatif à l'information des consommateurs sur les allergènes et les denrées alimentaires non préemballées (JORFTEXT000030491481, en vigueur le 01/07/2015 ; dispositions codifiées au C. conso., partie réglementaire, R. 412-12 et s. **[à vérifier : numérotation]**) **[O-id]** ; F-CAT-13, VF-06. |
| **Date** | 2011, 2015. |
| **Exigence** | 1) Les **14 allergènes** de l'annexe II (gluten, crustacés, œufs, poissons, arachides, soja, lait, fruits à coque, céleri, moutarde, sésame, sulfites > 10 mg/kg, lupin, mollusques) présents dans le produit fini, même sous forme modifiée, sont portés à la connaissance du consommateur, **y compris pour les denrées non préemballées** (vrac, à la coupe, restauration, vente à emporter, livraison). 2) Information **écrite**, sur la denrée ou à proximité, ou en restauration, sur un support lisible et visible, ou modalités d'accès libre et direct. 3) **Dénomination** obligatoire des denrées non préemballées. 4) **Vente à distance** : les informations obligatoires sont disponibles **avant la conclusion de l'achat** (art. 14). 5) Les « traces éventuelles » sont une information **volontaire**. |
| **Impact** | a) `allergenes` : **ensemble d'énumérations fermées** (14 codes, versionnables si l'annexe II change), pas du texte libre ; `traces` facultatif (même énumération) ; b) **héritage** : une composition ou un plat agrège les allergènes de ses composants et options (calcul, avec possibilité de surcharge justifiée) ; c) versionné avec l'article (on doit pouvoir dire ce qui était déclaré à une date) ; d) exposé au **site web** et à la **borne** avant validation de commande, et éditable en « carte des allergènes » ; e) non recopié dans le ticket scellé (non fiscal), mais la version d'article citée par la ligne permet de le retrouver. |

### 6.2 Origine des viandes en restauration

| Élément | Contenu |
|---|---|
| **Source** | Décret n° 2002-1465 du 17/12/2002 modifié par le décret n° 2022-65 du 26/01/2022 (viandes porcines, ovines, volailles) **[O-id]** ; décret n° 2024-171 du 04/03/2024 (viandes en ingrédient de préparations) **[O-id]** ; décret n° 2024-760 du 08/07/2024 (restauration à emporter et livraison, pérennisé) **[O-id]** ; décret n° 2025-141 du 13/02/2025 (pérennisation en restauration commerciale et collective) **[O-id]**. |
| **Date** | Pérenne depuis 2024-2025. |
| **Exigence** | En restauration (sur place, à emporter, livraison), indiquer **l'origine ou la provenance** des viandes **bovines, porcines, ovines et de volailles** achetées crues (et, depuis 2024, utilisées comme ingrédient) : « Origine : pays » si naissance, élevage et abattage dans le même pays ; sinon « Né et élevé : pays » (bovins) ou « Élevé : pays » (autres), et « Abattu : pays » ; affichage lisible sur les cartes, menus ou tout autre support, **avant la commande**. |
| **Impact** | Article (ou recette) : liste `origines_viandes[] = {espece, pays_naissance, pays_elevage, pays_abattage}` (codes pays ISO 3166-1) ; mention calculée selon la règle ci-dessus ; versionnée (un changement de fournisseur = nouvelle version, sans effet fiscal) ; affichée sur la carte, le site et la borne. Mention « fait maison » (décret n° 2015-505) **[à vérifier]** : attribut facultatif `fait_maison`. |

---

## 7. Facturation électronique et e-reporting B2C

| Élément | Contenu |
|---|---|
| **Source** | CGI art. 289 bis, 290, 290 A (CIBS L. 216-x au 01/01/2027) **[O-id]** ; **spécifications externes DGFiP v3.2 du 30/04/2026** et annexes (annexe 6 v1.10 ; annexe 7 : liste des codes VATEX dont codes français) **[O-id]** ; tableaux DGFiP des données de transaction et de paiement V2 du 13/08/2026 (impots.gouv.fr) **[O-id]** ; norme EN 16931 (BT-129, BT-130, BT-146, BT-151, BT-152, BT-153, BT-157, BT-120/121) **[O-id]** ; normes AFNOR XP Z12-012 (v1.5) et XP Z12-014 (cas d'usage) **[S]** ; UNTDID 5305 ; UN/ECE Recommandation 20 et 21 **[O-id]** ; LEG-EINV-01 à 03. |
| **Date** | Réception obligatoire pour tous depuis le 01/09/2026 ; émission et e-reporting au 01/09/2026 (GE, ETI) et **01/09/2027** (PME, TPE, micro). |
| **Exigence** | 1) **E-reporting B2C (flux 10.3)** : par jour, par devise et par **catégorie de transaction** (TT-81) : **TLB1** (livraisons de biens soumises à TVA), **TPS1** (prestations de services soumises à TVA), **TNT1** (opérations non soumises à la TVA en France), **TMA1** (régimes de marge) ; montant HT, TVA totale et **répartition par taux** ; le nombre de transactions devient facultatif en v3.2. Une vente mixte bien + service compte dans les deux catégories. 2) **Données de paiement (flux 10.4)** : seulement pour les **prestations de services** (TPS1), selon l'option de paiement de la TVA (débits / encaissements). 3) **Facture électronique B2B émise depuis la caisse** : par ligne, désignation (BT-153), quantité (BT-129), **unité Rec. 20** (BT-130, obligatoire, règle BR-23), prix net (BT-146), **catégorie de TVA UNTDID 5305** (BT-151 : S standard, Z taux zéro, E exonéré, AE autoliquidation, K intracommunautaire, G export, O hors champ), **taux** (BT-152), identifiant normalisé facultatif (BT-157, GTIN = schéma 0160) ; motif d'exonération (BT-120 texte, **BT-121 code VATEX**, ex. `VATEX-FR-FRANCHISE`, `VATEX-EU-O`, `VATEX-EU-F` biens d'occasion) ; mention de la **catégorie d'opération** (livraison de biens, prestation de services, mixte) et option pour le paiement de la TVA d'après les débits. |
| **Impact** | a) **Nature de l'opération** `BIEN` / `SERVICE` portée par la **classe fiscale** (avec surcharge possible par article), **recopiée dans la ligne scellée** : sans elle, impossible de répartir le CA entre TLB1 et TPS1 a posteriori (proposition de complément au canon, à ajouter à D-MET-05) ; b) classe fiscale : `categorie_tva_untdid` (S, Z, E, AE, K, G, O), `vatex` (facultatif), `mention_exoneration` versionnée ; c) table de correspondance **unité interne → Rec. 20** (`PIECE`→`C62` ou `H87`, `KG`→`KGM`, `GRAMME`→`GRM`, `LITRE`→`LTR`, `MILLILITRE`→`MLT`, `METRE`→`MTR`, `M2`→`MTK`, `M3`→`MTQ`, `HEURE`→`HUR`, `JOUR`→`DAY`) ; jamais `PCE`, `KG`, `L` ; d) `gtin` sur l'article (BT-157) ; e) paramètre d'assujetti `option_tva_debits` (services) et régime (franchise) ; f) les agrégats de l'e-reporting se calculent **à partir des tickets scellés** (taux, base HT, TVA, nature), jamais à partir du catalogue courant ; g) un ticket de vente au détail n'est **pas** une facture : la conversion en facture (MET § 2.14) reprend les valeurs recopiées du ticket. |

---

## 8. RGPD et prix nominatifs

| Élément | Contenu |
|---|---|
| **Source** | Règlement (UE) 2016/679 (RGPD), art. 5 (minimisation, limitation de la conservation), 6, 15-17, 22 (décision automatisée) **[O-id]** ; CNIL, référentiel « gestion commerciale » (clients et prospects) **[O-id]** ; C. conso. art. L. 221-5 (information précontractuelle, dont le cas d'un **prix personnalisé sur la base d'une prise de décision automatisée**, issu de l'ord. n° 2021-1734) **[O-id, à vérifier : alinéa]** ; C. pénal art. 225-1 et 225-2 (discrimination) **[O-id]**. |
| **Date** | 2016 (RGPD) ; 28/05/2022 (Omnibus). |
| **Exigence** | 1) Une liste de prix ou une remise rattachée à un **client personne physique** (y compris entrepreneur individuel) est une donnée personnelle : base légale (contrat ou intérêt légitime), information, droit d'accès, durée de conservation limitée (CNIL : 3 ans après la fin de la relation commerciale pour les données de prospection, à confirmer pour les conditions tarifaires). 2) Un **prix personnalisé par algorithme** en vente à distance doit être signalé au consommateur avant l'achat. 3) Pas de différenciation de prix fondée sur un critère discriminatoire. 4) Les obligations de conservation fiscale (10 ans) priment pour les données recopiées dans les tickets. |
| **Impact** | a) Séparer la **liste de prix** (catalogue, non nominative, identifiant opaque) de son **affectation** à un client (table `affectation_liste_prix` dans le domaine client) ; b) le ticket scellé recopie l'**identifiant de liste et le prix obtenu**, et l'UUID client si besoin, jamais le nom (D-MET-15 a) ; c) effacement RGPD : suppression de l'affectation et pseudonymisation de la fiche ; la liste et son historique restent (nécessaires au calcul du prix de référence 30 jours, qui **exclut** les listes nominatives) ; d) attribut `personnalise_automatise` sur les règles de prix du web, déclenchant la mention obligatoire ; e) journal d'accès aux conditions tarifaires nominatives côté back-office (traçabilité technique, ≠ JET). |

---

## 9. Synthèse des impacts sur le modèle de données

Les noms reprennent ceux de MET § 2.3 à 2.5 ; **en gras** les ajouts proposés par la présente étude. « R » = recopié dans la ligne du ticket scellé.

### 9.1 Article (`article_version`)

| Champ | Type (Rust / SQL) | Contrainte | R | Motif |
|---|---|---|---|---|
| `libelle` | `Libelle` / `TEXT` | français, non vide, NFC | R | § 3.5 (arrêté 1983, loi 94-665) |
| `libelle_ticket` | `TEXT` ≤ 32 | compréhensible, pas de code seul | R (si utilisé) | § 3.5 |
| **`gtin`** | `Option<Gtin14>` / `CHAR(14)` | clé GS1 valide ; jamais un RCN 02/20-29 | non (D-MET-05) | § 4.1, § 7 (BT-157) |
| `classe_fiscale_id` | `UUID` | active à la date | R (code, D-MET-05) | § 2.1-2.5 |
| **`nature_operation`** | `NatureOperation` (`BIEN`, `SERVICE`) / `TEXT` | par défaut celle de la classe | **R** | § 7 (TLB1/TPS1), § 3.5 (note ≥ 25 €) |
| `unite` | `Unite` / `TEXT` | unité légale, mappée Rec. 20 | R | § 3.3, § 7 |
| **`quantite_nette`**, **`unite_prix_mesure`**, **`quantite_nette_egouttee`**, **`prix_mesure_exempte`** | `Option<Quantite>` (millièmes, `BIGINT`), `TEXT`, `bool` | `> 0` si présent | non | § 3.3 |
| `prix_ttc` | `PrixUnitaire` / `BIGINT` (centimes) | ≥ 0, TTC éco-contribution incluse | R (`pu_ttc`) | § 3.1 |
| **`eco_contribution_ttc`**, **`filiere_rep`** | `Option<Centimes>`, `TEXT` | ≤ `prix_ttc` | **R** (montant) | § 5.1 |
| **`alcool`**, **`titre_alcoometrique_bp`**, **`groupe_boisson`**, **`controle_age`** | `bool`, `Option<u16>` (centièmes de % vol.), `TEXT`, `bool` | cohérence avec la classe fiscale | non | § 5.4, § 2.4 |
| **`perissable`** | `bool` | | non | § 3.4 (exception L. 112-1-1) |
| `allergenes`, **`traces`** | `BTreeSet<Allergene>` / `JSONB` (codes) | 14 valeurs fermées | non | § 6.1 |
| **`origines_viandes`** | `Vec<OrigineViande>` / `JSONB` | pays ISO 3166-1 | non | § 6.2 |
| **`consigne_emballage_id`** | `Option<Uuid>` | | R (si D-CLO-04) | § 5.2 |
| `cout_achat` | `Option<PrixUnitaire>` | | non (sauf régime de marge) | § 3.4 (revente à perte), § 2.6 (marge) |

### 9.2 Classe fiscale (`classe_fiscale_version`)

| Champ | Contrainte | Motif |
|---|---|---|
| `code`, `libelle` | code stable, jamais réattribué | § 2.4 |
| **`reference_juridique`** | versionnée (CGI → CIBS au 01/01/2027) | § 2.7 |
| **`nature_operation_defaut`** | `BIEN` / `SERVICE` | § 7 |
| **`categorie_tva_untdid`**, **`vatex`**, **`mention_exoneration`** | listes fermées UNTDID 5305 / VATEX | § 7 |
| **`regime_marge`** | bool | § 2.6, TMA1 |
| `hors_champ` | bool (Guyane, Mayotte, débours) | § 2.3 |

### 9.3 Autres tables

| Table | Ajouts | Motif |
|---|---|---|
| `taux_tva_version` | territoires `CORSE`, `DOM_*`, `GUYANE`, `MAYOTTE` ; taux 90, 105, 850, 1300 bp | § 2.2, § 2.3 |
| `regle_tva_version` | matrice classe × régime × **mode de consommation (immédiat / différé, porté par la classe)** × territoire, totale | § 2.4 |
| `composition_version` | `methode_ventilation` élargie (`PRORATA_COUT_REVIENT`), justification textuelle ; refus de `a_volonte` avec alcool | § 2.5, § 5.4 |
| `liste_prix_version` | séparation liste / **affectation nominative** ; `personnalise_automatise` | § 8 |
| `regle_prix_version` | **`annonce_reduction`, `prix_reference_ttc` figé, `chaine_reductions_id`, `motif_exception`**, type `SOLDES`, contrôle happy hour alcool / sans alcool | § 3.4, § 5.4 |
| `code_barre_version` | types `GTIN` (14), `RCN_POIDS`, `RCN_PRIX`, `GS1_DATAMATRIX`, `GS1_DIGITAL_LINK`, `DATABAR` ; unicité RCN par établissement | § 4.1 |
| **`regle_decodage_rcn_version`** (paramètre d'établissement) | préfixes, positions, nature, décimales | § 4.1 |
| `balance` (périphérique) | classe, portée, échelon, **date de vérification périodique** | § 4.2 |
| **`emballage_consigne_version`** | montant, type, date d'effet | § 5.2 |
| **`unite_rec20`** (constante versionnée de `caisse-domain`) | correspondance unité interne → code Rec. 20 | § 7 |
| établissement | **`licence_boissons`**, **`restrictions_horaires_alcool`**, **`surface_vente_m2`** (≥ 400 m² : shrinkflation) | § 5.4, § 3.3 |
| assujetti | **`franchise_en_base`** + mention versionnée, **`option_tva_debits`** | § 2.6, § 7 |

### 9.4 Ligne de ticket scellée : compléments proposés au canon

À arbitrer dans D-MET-05 (canon `TICKET`, `canon_v = 1` non figé) : **`nature_operation`** (nécessaire à l'e-reporting, proposition : **obligatoire**) ; `eco_contribution_ttc` ; `prix_reference_ttc` (prix barré affiché) ; pesée (`poids_net_g`, `tare_g`, `pu_kg_ttc`, `balance_id`, `pesee_ref`) ; `regime_consommation` et `classe_fiscale` (justification du taux réduit, MV-14) ; `lot` et `date_limite` facultatifs (code GS1).

---

## 10. Exigences candidates LEG-CAT / TECH-CAT

À reporter dans `docs/legal/obligations-caisse.md` (nouvelle section « Catalogue et prix ») après relecture ; ce document **ne modifie pas** ce fichier. Les exigences marquées † reposent sur un point **[à vérifier]** du § 11.

### 10.1 Exigences légales (LEG-CAT)

| ID | Exigence | Source |
|---|---|---|
| LEG-CAT-01 | Le taux de TVA d'une opération est celui en vigueur à la date du fait générateur, selon la nature du produit, le mode de consommation et le territoire. | CGI art. 269, 278 à 281 nonies (CIBS au 01/01/2027) |
| LEG-CAT-02 | Taux métropole : 20 %, 10 %, 5,5 %, 2,1 %. | CGI art. 278, 279, 278-0 bis, 281 quater et s. |
| LEG-CAT-03 | Taux de Corse : 0,9 %, 2,1 %, 10 % (dont ventes à consommer sur place et alcool sur place), 13 %. | CGI art. 297 ; BOI-TVA-GEO-10-10 |
| LEG-CAT-04 | Guadeloupe, Martinique, La Réunion : 8,5 % et 2,1 % (1,05 % †) ; Guyane et Mayotte : TVA non applicable. | CGI art. 294, 296, 296 bis |
| LEG-CAT-05 | Boissons alcooliques au taux normal en toutes circonstances (métropole, DOM) ; restauration sur place et consommation immédiate à 10 % ; consommation différée à 5,5 %. | CGI art. 278-0 bis, 279 ; BOI-TVA-LIQ-30-10-10 ; BOI-ANNX-000495 |
| LEG-CAT-06 | Un menu à taux multiples est ventilé selon une méthode rationnelle appliquée menu par menu ; à défaut, tout le menu est au taux normal. | BOI-TVA-LIQ-30-20-10-20 § 80 |
| LEG-CAT-07 | Franchise en base : aucune TVA facturée et mention légale obligatoire (référence CGI puis CIBS au 01/01/2027 †). | CGI art. 293 B ; ord. n° 2026-671 |
| LEG-CAT-08 | Les prix annoncés au consommateur sont exprimés TTC, en euros, frais de livraison précisés ; tout produit exposé est marqué sans incertitude ; les lots indiquent le prix de chaque produit. | C. conso. L. 112-1 ; arrêté du 03/12/1987 |
| LEG-CAT-09 | Le prix à l'unité de mesure est indiqué pour les préemballés visés et seul pour le vrac ; les quantités vendues au poids sont mesurées par un instrument légal. | Directive 98/6/CE ; arrêté du 16/11/1999 ; C. conso. L. 120-1 |
| LEG-CAT-10 | Réduction de quantité d'un produit de grande consommation (surface ≥ 400 m²) : mention imposée pendant 2 mois. | Arrêté du 16/04/2024 |
| LEG-CAT-11 | Toute annonce de réduction de prix indique le prix antérieur, égal au prix le plus bas pratiqué envers tous les consommateurs dans les 30 jours précédant la (première) réduction, sauf produits à altération rapide. | C. conso. L. 112-1-1 |
| LEG-CAT-12 | Note de prestation de services ≥ 25 € TTC (et sur demande) avec dénomination, prix unitaire, unité et quantité de chaque prestation ou produit, totaux HT et TTC ; double conservé 2 ans. | Arrêté n° 83-50/A du 03/10/1983 |
| LEG-CAT-13 | Désignations, factures et justificatifs remis au consommateur sont rédigés en français. | Loi n° 94-665, art. 2 |
| LEG-CAT-14 | Balance de vente directe : IPFNA conforme et vérifiée périodiquement ; facturation au poids net. | Directive 2014/31/UE ; décret n° 2001-387 ; arrêté du 26/05/2004 |
| LEG-CAT-15 | Éco-contribution DEEE (et ameublement †) répercutée à l'identique, en sus du prix unitaire, visible et séparée sur étiquette et facture. | C. env. L. 541-10-20, L. 541-10-21 |
| LEG-CAT-16 | Vente d'alcool : interdite aux mineurs avec exigence de preuve de majorité ; pas d'offre à volonté ni de vente au forfait ; happy hour accompagnée de réductions sur les boissons sans alcool † ; restrictions horaires applicables. | C. santé publ. L. 3342-1, L. 3322-9, L. 3323-1 †, L. 3331-4 |
| LEG-CAT-17 | Les 14 allergènes de l'annexe II INCO sont communiqués pour toutes les denrées, y compris non préemballées, en restauration et avant la conclusion d'une vente à distance. | Règl. (UE) 1169/2011 ; décret n° 2015-447 |
| LEG-CAT-18 | En restauration, l'origine ou la provenance des viandes bovines, porcines, ovines et de volailles est indiquée avant la commande, y compris à emporter et en livraison. | Décrets n° 2002-1465 mod., 2022-65, 2024-171, 2024-760, 2025-141 |
| LEG-CAT-19 | E-reporting B2C : agrégats journaliers par catégorie de transaction (TLB1, TPS1, TNT1, TMA1) et par taux ; factures électroniques avec unité Rec. 20, catégorie UNTDID 5305 et motif VATEX. | CGI art. 290, 290 A ; spécifications externes DGFiP v3.2 ; EN 16931 |

### 10.2 Exigences techniques (TECH-CAT)

| ID | Exigence technique | Couvre |
|---|---|---|
| TECH-CAT-01 | Aucun article ne porte de taux en dur : taux = résolution pure (classe fiscale, régime de consommation, territoire, règle spéciale, date métier) dans `caisse-domain`. | LEG-CAT-01 à 05 |
| TECH-CAT-02 | La matrice de règle de TVA est **totale** (chaque classe active × régime × territoire) ; insertion de version refusée sinon. | LEG-CAT-01, 05 |
| TECH-CAT-03 | Taux, classes, règles et mentions sont versionnés par date d'effet sans chevauchement ; les versions futures sont diffusées au poste avant leur effet et appliquées hors ligne à minuit (heure légale de l'établissement). | LEG-CAT-01, 07 |
| TECH-CAT-04 | Toute nouvelle version de taux, de classe fiscale, de règle de TVA ou de prix est un changement de paramètre inscrit au JET (`PARAM_FISCAL_MODIFIE` pour la fiscalité), avec double validation pour la fiscalité. | LEG-CAT-01 ; TECH-JET |
| TECH-CAT-05 | La classe `BOISSON_ALCOOLIQUE` est cohérente avec l'attribut `alcool` et le titre alcoométrique (contrôle à l'insertion). | LEG-CAT-05, 16 |
| TECH-CAT-06 | Toute composition ventile son prix par composant selon une méthode versionnée et citée ; une composition sans classe fiscale sur un composant est refusée. | LEG-CAT-06 |
| TECH-CAT-07 | La ligne de ticket scellée recopie : libellé, quantité, unité, prix unitaire, taux, nature de l'opération (bien/service), éco-contribution, prix de référence barré, données de pesée. | LEG-CAT-05, 12, 14, 15, 19 ; LNE exig. 3 |
| TECH-CAT-08 | Le prix catalogue B2C est stocké TTC en centimes (`i64`) ; le prix à l'unité de mesure est calculé (`rust_decimal`, arrondi centralisé), jamais saisi. | LEG-CAT-08, 09 |
| TECH-CAT-09 | Les étiquettes et prix affichés citent la version de prix ; un rapport liste les étiquettes à réimprimer à chaque nouvelle version. | LEG-CAT-08 |
| TECH-CAT-10 | Détection d'une baisse de quantité nette à GTIN constant et génération de la mention « shrinkflation » pendant 2 mois si l'établissement y est soumis. | LEG-CAT-10 |
| TECH-CAT-11 | Historique des prix effectifs interrogeable ; calcul du prix de référence 30 jours (hors listes nominatives et promotions réservées) et figement dans la règle de prix au premier démarrage d'une chaîne de réductions. | LEG-CAT-11 |
| TECH-CAT-12 | La nature `SERVICE` et le total ≥ 25 € TTC déclenchent la proposition d'une note ; la note contient les mentions LEG-CAT-12. | LEG-CAT-12 |
| TECH-CAT-13 | Libellé français obligatoire ; les traductions sont des compléments. | LEG-CAT-13 |
| TECH-CAT-14 | Ligne de pesée acceptée seulement avec pesée stable et poids net > 0 ; poids net, tare, prix au kilo, identifiant de balance et référence alibi recopiés ; alerte d'échéance de vérification périodique. | LEG-CAT-14 |
| TECH-CAT-15 | Codes-barres typés : GTIN normalisé sur 14 chiffres avec clé vérifiée ; RCN 02/20-29 jamais traités comme GTIN et décodés par une règle versionnée par établissement ; lecture des identifiants d'application GS1 (DataBar, DataMatrix, Digital Link). | LEG-CAT-09, 14 ; GS1 |
| TECH-CAT-16 | Éco-contribution versionnée par article, incluse dans le TTC, imprimée « dont éco-participation » et recopiée. | LEG-CAT-15 |
| TECH-CAT-17 | Rappel de contrôle de majorité à l'ajout d'un article `controle_age` ; refus de vente d'alcool à emporter dans les plages interdites de l'établissement ; refus d'activation d'une happy hour alcool sans règle simultanée sur les boissons sans alcool †. | LEG-CAT-16 |
| TECH-CAT-18 | Allergènes en énumération fermée (14 codes), agrégés automatiquement dans les compositions et options, versionnés et publiés sur la carte, la borne et le site avant validation. | LEG-CAT-17 |
| TECH-CAT-19 | Origine des viandes structurée (espèce, pays de naissance, d'élevage, d'abattage) et mention générée selon la règle réglementaire. | LEG-CAT-18 |
| TECH-CAT-20 | Classe fiscale porteuse de la catégorie UNTDID 5305, du code VATEX et de la nature d'opération ; correspondance unité interne → Rec. 20 centralisée ; GTIN exporté en BT-157 (schéma 0160). | LEG-CAT-19 |
| TECH-CAT-21 | Les agrégats d'e-reporting sont calculés exclusivement à partir des tickets scellés (taux, base, TVA, nature recopiés), jamais du catalogue courant. | LEG-CAT-19 ; LEG-INALT |
| TECH-CAT-22 | Les listes de prix sont non nominatives ; l'affectation à un client est une donnée personnelle séparée, effaçable (pseudonymisation) sans altérer les tickets ni l'historique des prix. | RGPD ; D-MET-15 |

---

## 11. Décisions ouvertes proposées et points à vérifier

### 11.1 Décisions proposées (identifiants D-CAT-xx, à reporter dans le registre)

| ID | Intitulé | Options | Défaut proposé | Lot |
|---|---|---|---|---|
| D-CAT-01 | `nature_operation` (bien / service) dans le canon `TICKET` | a) obligatoire ; b) dérivée de la classe fiscale à l'export | **a)** (indispensable pour TLB1 / TPS1 sans dépendre du catalogue) | 1 |
| D-CAT-02 | Consommation immédiate / différée | a) portée par la classe fiscale (deux articles si besoin) ; b) attribut de ligne choisi par le vendeur | **a)** (limite les erreurs de saisie ; b) en option restauration rapide) | 1 |
| D-CAT-03 | Taux d'une commande ouverte chevauchant un changement de taux à minuit | a) date d'ajout de chaque ligne ; b) date de validation | **a)** (fait générateur au service) **[à valider par l'expert-comptable]** | 2 |
| D-CAT-04 | Territoires TVA | a) une valeur par département d'outre-mer ; b) une valeur groupée | **a)** (agilité si un taux local diverge) | 1 |
| D-CAT-05 | Rôle métrologique du poste en pesée | a) balance calculatrice homologuée, le poste recopie ; b) poste dispositif de point de vente évalué | **a)** | 2 |
| D-CAT-06 | Recopie de l'éco-contribution et du prix de référence barré dans le canon | a) oui ; b) non (impression seule) | **a)** | 1 |
| D-CAT-07 | Historique des prix pour L. 112-1-1 | a) calcul à la demande depuis les versions ; b) table matérialisée « prix public effectif par jour » | **b)** côté serveur (performance, preuve), a) en contrôle | 2 |

### 11.2 Points à vérifier

| # | Point | Où / qui |
|---|---|---|
| VC-01 | Numérotation CIBS des articles de taux et de franchise en base au 01/01/2027 ; libellé exact de la nouvelle mention de franchise | Légifrance (tables de concordance du 28/07/2026), BOFiP ACTU-2026-00126 |
| VC-02 | Versions BOFiP en vigueur : BOI-TVA-GEO-10-10 (20/11/2024), BOI-TVA-LIQ-30-20-10-20 (07/08/2024, méthodes de ventilation, § 80-90), BOI-ANNX-000495 (21/08/2024) | bofip.impots.gouv.fr |
| VC-03 | Champ exact du taux de 1,05 % dans les DOM et traitement de l'octroi de mer sur les justificatifs | CGI art. 296 bis ; DGDDI |
| VC-04 | Table officielle GS1 France des préfixes 02 et 20-29 (structures poids / prix) | GS1 France (adhésion) |
| VC-05 | Exigences applicables à un poste de caisse connecté à une balance (WELMEC 2.2, EN 45501, organisme notifié) ; périodicité de la vérification périodique | DGE / métrologie légale, DREETS |
| VC-06 | Prolongation de l'obligation d'affichage de l'éco-participation ameublement après le 01/01/2026 ; traitement d'une remise sur un produit avec éco-contribution | Légifrance (L. 541-10-21), Ecomaison |
| VC-07 | Traitement TVA des consignes (montants de l'arrêté du 06/02/2026) et des pourboires | BOFiP ; expert-comptable (MV-01) |
| VC-08 | Numéro de l'article sur les happy hours (L. 3323-1 ou autre) et groupes de boissons en vigueur (L. 3321-1) | Légifrance, C. santé publ. |
| VC-09 | Contenu exact de l'arrêté du 27/03/1987 (affichage en restauration) et de l'arrêté de 1967 sur les notes (LEG-TICKET-03) | Légifrance |
| VC-10 | Numérotation actuelle des dispositions du décret n° 2015-447 dans le code de la consommation | Légifrance |
| VC-11 | Seuil de revente à perte majoré et encadrement des promotions alimentaires (EGalim) : durée et champ en vigueur fin 2026 | Légifrance, C. com. |
| VC-12 | Valeurs UNTDID 5305 admises dans la répartition de TVA du flux 10.3 (liste restreinte ?) et traitement des DOM et de Guyane / Mayotte en e-reporting | Annexe 6 v1.10 des spécifications externes DGFiP |
| VC-13 | Règle d'arrondi du prix à l'unité de mesure affiché | DGCCRF |
| VC-14 | Alinéa de L. 221-5 sur la mention du prix personnalisé ; durée de conservation des conditions tarifaires nominatives | Légifrance ; CNIL |

---

## 12. Sources

Consultées le 18/12/2026. [O] officielle consultée, [O-id] officielle identifiée, [S] secondaire.

### Fiscalité (TVA, e-reporting)

- [O-id] CGI art. 269, 278, 278-0 bis, 279, 281 quater et s., 293 B, 294, 296, 296 bis, 297, 297 A, 289 bis, 290, 290 A — Légifrance (art. 296 : LEGIARTI000028419532 ; art. 297 : LEGIARTI000046869134).
- [O-id] Ordonnance n° 2025-1247 du 17/12/2025 (recodification de la TVA au CIBS) ; ordonnance n° 2026-671 du 27/07/2026 (JO du 28/07/2026, report au 01/01/2027).
- [O-id] Loi n° 2026-103 du 19/02/2026 de finances pour 2026.
- [O] BOFiP BOI-TVA-GEO-10-10-20201016 « Régime de la Corse — Taux » (versions du 07/08/2024 et du 20/11/2024 publiées).
- [O-id] BOFiP BOI-TVA-LIQ-30-10-10 ; BOI-TVA-LIQ-30-20-10-20 (07/08/2024) ; BOI-ANNX-000495 (21/08/2024) ; ACTU-2026-00126 (07/10/2026) ; BOI-ANNX-000514.
- [O-id] DGFiP, spécifications externes de la facturation électronique v3.2 (30/04/2026), annexes 6 (v1.10) et 7 ; tableaux des données de transaction et de paiement V2 (13/08/2026), impots.gouv.fr.
- [O-id] EN 16931 ; UNTDID 5305 ; UN/ECE Recommandations 20 et 21 ; liste VATEX (CEF / Peppol).
- [S] AFNOR XP Z12-012 v1.5 et XP Z12-014 (cas d'usage), via fnfe-mpe.org et e-invoicing-france.eu.
- [S] Sites de cabinets et éditeurs 2026 (taux, franchise en base, restauration) : orientation seulement.

### Consommation, prix, langue

- [O] Arrêté du 03/12/1987 relatif à l'information du consommateur sur les prix, LEGITEXT000006057893 (art. 1, 4, 5, 13, 14).
- [O] CE, 07/04/2023, n° 461082.
- [O-id] Arrêté du 16/11/1999 (NOR ECOC9900157A) ; arrêté du 16/04/2024 (shrinkflation, JO du 04/05/2024).
- [O] Directive 98/6/CE (EUR-Lex, texte consolidé).
- [O-id] C. conso. L. 112-1, L. 112-1-1 (ord. n° 2021-1734), L. 120-1, L. 120-2, L. 121-2, L. 221-5.
- [S] FAQ MEDEF-DGCCRF du 31/05/2022 sur L. 112-1-1 ; [O-id] guide DGCCRF du vendeur e-commerce (economie.gouv.fr).
- [O] Arrêté n° 83-50/A du 03/10/1983, JORFTEXT000000494187 (art. 1, 3, 4, 5) ; [O-id] question écrite Sénat 2026 n° 07523.
- [O-id] Arrêté du 27/03/1987 (restauration) ; arrêté du 08/06/1967 (notes) — à vérifier.
- [O-id] Loi n° 94-665 du 04/08/1994 ; décret n° 61-501 du 03/05/1961.
- [O-id] C. com. L. 310-3, L. 442-5.

### Métrologie, codes-barres

- [O-id] Directive 2014/31/UE ; décret n° 2001-387 du 03/05/2001 ; arrêtés du 31/12/2001 et du 26/05/2004 ; [S] DREETS Pays de la Loire (2024).
- [O-id] Règlement (UE) n° 1169/2011 art. 23 et annexe IX ; directive 76/211/CEE.
- [O] GS1 « Summary of GS1 MO Prefixes 20-29 » (gs1.org) ; GS1 France, manuels sur les unités logistiques à mesure variable (gs1.fr) ; [O-id] GS1 General Specifications ; GS1 Ambition / Sunrise 2027.

### Environnement, alcool, taxes

- [O-id] C. env. L. 541-10-20, L. 541-10-21, R. 543-256-1, L. 541-15-10 ; arrêté du 06/02/2026 (consignation des emballages de boissons) ; décret n° 2022-507.
- [O-id] C. santé publ. L. 3321-1, L. 3322-9, L. 3323-1, L. 3331-4, L. 3341-4, L. 3342-1, L. 3342-4, L. 3353-3 ; [O] affiches réglementaires sante.gouv.fr.
- [O-id] CIBS L. 313-1 et s., L. 313-19 ; CSS L. 245-7 ; CGI 1613 ter et 1613 quater ; avis DGDDI des tarifs au 01/01/2026.

### Information alimentaire, données personnelles

- [O-id] Règlement (UE) n° 1169/2011, art. 9, 14, 21, 44, annexe II ; décret n° 2015-447 du 17/04/2015 (JORFTEXT000030491481).
- [O-id] Décrets n° 2002-1465, 2022-65, 2024-171, 2024-760 (JORFTEXT000049907936), 2025-141 ; décret n° 2015-505 (fait maison).
- [O-id] Règlement (UE) 2016/679 ; CNIL, référentiel « gestion commerciale » ; C. pénal 225-1 et 225-2.

---

## Historique des révisions

| Version | Date | Auteur | Objet |
|---|---|---|---|
| 1.0 | 18/12/2026 | Agent d'étude (mission B) | Création : contraintes réglementaires et normatives sur le catalogue et les prix, exigences candidates LEG-CAT / TECH-CAT, décisions D-CAT proposées |
