# Analyse comparative — Modèles de données produits, prix et taxes dans les projets de référence

> **Statut** : étude (mission A, schéma catalogue / tarifs). **Date** : 18/12/2026.
> **Démarche clean room** : le dossier `references/` a été **lu** pour comprendre les modèles ; aucun code, schéma SQL ou texte n'est recopié ici. Les structures sont décrites avec nos propres mots et nos propres noms. Rien n'a été exécuté ni compilé dans `references/`.
> **Documents liés** : [modele-donnees-metier.md](../../conception/modele-donnees-metier.md) (MET, § 2.3 à 2.5, § 4), [fonctionnalites.md](../../specifications/fonctionnalites.md) (F-CAT-01 à 14, F-TAR-01 à 07), [inalterabilite-jet.md](../../conception/inalterabilite-jet.md) (IN § 2.3, catégorie B), analyses par projet du même dossier ([dolibarr-takepos.md](dolibarr-takepos.md), [pasteque.md](pasteque.md), [tibillet.md](tibillet.md), [odoo-pos.md](odoo-pos.md), [autres-projets.md](autres-projets.md)).
> **Exigences concernées** : TECH-VERS-02 (paramètres impactant la conformité figés et tracés), TECH-STO-05 (données élémentaires entières), TECH-JET-01 (changement de paramètre au JET), LEG-TICKET-01 à 03 (mentions recopiées sur le justificatif), LEG-INALT-01/02 (aucune réécriture).

Légende : **[constaté]** = vu dans le code ; **[déduit]** = conclusion tirée du code sans preuve directe ; **[hors clone]** = le module concerné n'est pas présent dans `references/`.

---

## Table des matières

1. [Grille d'analyse](#1-grille-danalyse)
2. [Dolibarr (module produit, multiprix, variantes, TakePOS)](#2-dolibarr)
3. [Pastèque (serveur, Desktop)](#3-pastèque)
4. [TiBillet (Lespass V2, LaBoutik V1)](#4-tibillet)
5. [Odoo (point_of_sale et pos_*)](#5-odoo)
6. [Autres projets (openpos, OpenSourcePOS, rustpos, PosKernel, POS Awesome)](#6-autres-projets)
7. [Synthèse comparative](#7-synthèse-comparative)
8. [Bonnes idées à retenir](#8-bonnes-idées-à-retenir)
9. [Pièges à éviter](#9-pièges-à-éviter)
10. [Recommandations pour notre modèle](#10-recommandations-pour-notre-modèle)
11. [Décisions ouvertes proposées](#11-décisions-ouvertes-proposées)

---

## 1. Grille d'analyse

Pour chaque projet, les mêmes questions :

| Thème | Question |
|---|---|
| Entités | produit, déclinaison, catégorie, unité, code-barres, taxe, liste de prix, règle de prix, promotion, composition / menu, option, consigne, prix par établissement ou canal |
| Cardinalités | combien de catégories, de taxes, de codes-barres, de prix par article ? |
| Historisation | un changement de prix écrase-t-il l'ancien ? Peut-on programmer un prix futur ? |
| TTC / HT | quelle est la base de saisie du prix ? Est-elle par article, par liste, globale ? |
| TVA | le taux est-il porté par l'article, la catégorie, une table de correspondance ? Gestion sur place / à emporter ? |
| Poids variable | vente au poids, au volume, au temps ; codes-barres de balance |
| Représentation | flottant, décimal, entier ? |
| Ligne de ticket | le ticket recopie-t-il les valeurs ou référence-t-il le catalogue ? |
| Faiblesses | ce qui contredit nos règles (inaltérabilité, autoportance, entiers) |

---

## 2. Dolibarr

Périmètre lu : tables d'installation du module produit (produit, historique de prix, prix par quantité, prix client et son journal, niveaux de prix, règles de niveaux, variantes, associations, dictionnaire des taux, unités, catégories), classe produit (sélection du prix de vente), écrans et appels AJAX de TakePOS.

### 2.1 Entités et cardinalités

| Entité (nos termes) | Ce qu'elle porte [constaté] | Cardinalités |
|---|---|---|
| **Produit** | référence unique, libellé, type (bien / service), prix HT **et** prix TTC courants, prix minimum HT/TTC, **base de prix** (HT ou TTC), libellé de prix, coût de revient, code de TVA par défaut + taux, indicateur NPR (« non perçue récupérable », DOM), deux taxes locales (usage espagnol), **un** code-barres + son type, unité, poids, dimensions, volume, « à vendre » / « à acheter », lots, comptes comptables (France, intracom, export), stock dénormalisé, PMP | 1 produit → N catégories (table de liaison) ; 1 seul code-barres |
| **Historique de prix** | produit, **date du prix**, **niveau** (1..N), HT, TTC, minimum, base, taux, NPR, auteur, libellé, drapeau « prix par quantité », devise | 1 produit → N lignes (une par changement et par niveau) |
| **Prix par quantité** | rattaché à une ligne d'historique : seuil de quantité, prix, remise, prix unitaire | 1 ligne d'historique → N paliers |
| **Prix client** | produit × tiers, période de validité (début / fin), HT, TTC, minimum, base, taux, remise | N par produit ; **journal séparé** qui garde les anciennes valeurs |
| **Niveau de prix du tiers** | tiers → numéro de niveau (1..N), avec historique daté | 1 tiers → 1 niveau courant |
| **Règle de niveau** | niveau N calculé comme un pourcentage d'un niveau de base, avec remise minimale | génération automatique de prix |
| **Attribut / valeur** | attribut (« Taille »), valeurs ordonnées | 1 attribut → N valeurs |
| **Combinaison (variante)** | produit parent → **produit enfant** ; écart de prix (montant ou %), écart de poids ; écart par niveau de prix | la variante est un **produit à part entière** (sa propre ligne produit) |
| **Association (kit / nomenclature)** | parent, composant, quantité, effet sur le stock | **non utilisée par TakePOS** |
| **Catégorie** | arborescence générique (produits, tiers, etc.), couleur, image | N–N avec les produits ; TakePOS : une catégorie racine par terminal, une catégorie « suppléments » |
| **Taux de TVA** | dictionnaire par pays (et département acheteur facultatif), code (« FR20 »…), taux, taxes locales, NPR, actif, comptes comptables | pas de date de validité |
| **Unité** | code, échelle, libellé court, type (poids, volume…) | 1 unité par produit |

### 2.2 Prix, historique, TTC / HT

- **Double stockage du prix courant** : la ligne produit porte le prix courant (HT et TTC), et chaque changement **ajoute** une ligne datée à l'historique [constaté]. L'historique est donc additif, **mais** la suppression d'un produit supprime aussi son historique de prix [constaté], et la date est celle de la saisie : on ne peut pas programmer un prix futur [déduit : le prix courant est écrasé immédiatement].
- **Base de prix par prix** : chaque prix (produit, niveau, client) dit s'il a été saisi HT ou TTC, l'autre valeur étant calculée et stockée [constaté]. C'est une bonne idée (la base fait foi), mal servie par le stockage en flottant double précision.
- **Sélection du prix** (ordre constaté) : prix spécifique du client en cours de validité → sinon prix du niveau du client → sinon prix unique → sinon prix par quantité selon l'option active. Les options sont **globales et exclusives** (multiprix, prix client, prix par quantité), ce qui multiplie les chemins de code.
- Le taux peut dépendre du niveau de prix par une option que le code lui-même qualifie de bogue maintenu pour compatibilité [constaté].

### 2.3 TVA, sur place / à emporter, poids variable

- **Taux porté par le produit** (et éventuellement par le prix client). Aucun concept de régime de consommation : **pas de sur place / à emporter** [constaté : aucune occurrence dans TakePOS]. Un restaurant doit dupliquer les produits ou corriger le taux à la main.
- Saisie libre (« zone libre ») : le caissier choisit le taux, la ligne n'a pas de produit [constaté].
- **Poids variable** : TakePOS demande le poids à la balance quand l'unité du produit a un identifiant technique précis codé en dur, et prend le prix TTC du niveau 1 [constaté] ; pas de champ « vendu au poids ».
- **Code-barres composé** : une règle positionnelle unique (chaîne de configuration) découpe le code en référence, partie entière et décimale de quantité [constaté] ; le produit est retrouvé **par sa référence**, pas par un code-barres. Pas de prix intégré.

### 2.4 Promotions, compositions, consignes

- Pas de moteur de promotion dans TakePOS : remises manuelles (ligne ou ticket), remise par défaut du client. Les « suppléments » sont des produits d'une catégorie dédiée ajoutés comme lignes enfants [constaté].
- Pas de menu (le kit existe dans le module produit mais TakePOS l'ignore). Pas de consigne.

### 2.5 Faiblesses observées

1. Montants et taux en **flottants** double précision (8 décimales), conversions à l'affichage.
2. Prix courant **écrasé en place** dans la ligne produit ; l'historique peut être supprimé avec le produit.
3. Un seul code-barres par produit, unicité non garantie par le schéma.
4. Taux sans date d'effet ; aucune table de correspondance « nature de produit × contexte → taux ».
5. Options de tarification globales et exclusives ; logique de sélection éparpillée (classe produit, AJAX TakePOS qui relit le niveau 1 en dur).
6. La ligne de facture référence le produit, recopie prix et taux, mais la facture est mutable tant qu'elle est en brouillon (voir l'analyse Dolibarr § 6.2).

---

## 3. Pastèque

Périmètre lu : modèles Doctrine du serveur (produit, catégorie, taxe, zone tarifaire et ses prix, groupe et élément de composition, remise, profil de remise, ligne de ticket), ticket et contrôleur de vente du Desktop.

### 3.1 Entités et cardinalités

| Entité | Ce qu'elle porte [constaté] | Cardinalités |
|---|---|---|
| **Produit** | référence unique, libellé, **un** code-barres (texte, défaut vide, sans unicité), prix d'achat facultatif, **prix de vente HT** (flottant), visible, « à la balance » + **type d'échelle** (aucun, poids, volume, temps) + **valeur de référence** (pour l'affichage d'un prix unitaire), ordre, remise autorisée + taux par défaut, **prépaiement** (recharge du compte client), **composition** (drapeau), image | 1 catégorie, **1 taxe** (obligatoires) |
| **Catégorie** | référence unique, libellé, parent (arbre), ordre, image | 1 parent au plus |
| **Taxe** | libellé, taux (fraction flottante) | aucune date, aucun code légal |
| **Zone tarifaire** | référence unique, libellé, ordre | N prix |
| **Prix de zone** | zone × produit : prix HT facultatif **et taxe de substitution facultative** | clé composite (zone, produit) |
| **Groupe de composition** | appartient à un produit « composition » ; libellé, ordre, image | 1 composition → N groupes |
| **Élément de composition** | groupe × produit proposé, ordre | N par groupe ; pas de supplément, pas de min / max |
| **Remise (promotion datée)** | libellé, début / fin, taux, code-barres facultatif + type | autonome |
| **Profil de remise** | libellé, taux | attribué aux clients |

Variantes : **absentes** (un produit par déclinaison).

### 3.2 Prix, historique, TTC / HT

- **Aucun historique** : le prix est une colonne du produit, réécrite à chaque modification [constaté]. Les marges et rapports historiques relisent le catalogue courant (voir analyse Pastèque).
- **Base HT obligatoire** dans le catalogue, alors que la vente au détail se fait en TTC : le poste recalcule le TTC à partir du HT et du taux, d'où des prix affichés « en ,99 » difficiles à obtenir exactement [déduit du modèle et de l'analyse Pastèque § 5.2].
- La **zone tarifaire** remplace le prix et/ou la taxe d'un produit. Elle est rattachée au **client** et choisie par défaut dans la configuration du poste [constaté]. Changer de zone en cours de ticket **reprix** toutes les lignes, **sauf** les lignes de composition [constaté].

### 3.3 TVA, sur place / à emporter, poids variable

- Taux = taxe du produit, éventuellement **substituée par la zone** (cas d'usage : « à emporter » = zone avec taxe réduite). La zone mélange deux notions distinctes (prix et fiscalité) dans une même entité.
- Le client peut aussi porter une taxe de substitution (exonération) côté Desktop.
- **Poids, volume, temps** : modèle explicite et propre (type d'échelle + valeur de référence) ; saisie au clavier, à la balance, ou par code-barres de balance [constaté].

### 3.4 Compositions

- Le produit « composition » porte le prix ; les composants sont ajoutés comme lignes **à prix nul** [déduit, confirmé par l'analyse Pastèque § 5.2] : toute la TVA suit le taux du menu, même si un composant relève d'un autre taux.

### 3.5 Faiblesses observées

1. Flottants partout (prix, taux, quantités).
2. Prix et taxes **écrasés** sans historique ni date d'effet.
3. Un seul code-barres, non unique.
4. Prix catalogue HT en B2C ; la zone tarifaire couple prix et TVA.
5. Menu à composants gratuits : ventilation de TVA fausse dès que les taux diffèrent.
6. La ligne de ticket recopie libellé, prix unitaires HT/TTC, taux et remise (point positif), mais **référence** la taxe par clé étrangère.

---

## 4. TiBillet

Périmètre lu : modèles de Lespass V2 (taux, catégorie de produit, produit, tarif, produit vendu / tarif vendu, code promotionnel, point de vente de la caisse V2) et de LaBoutik V1 (taux, catégorie, article, point de vente, article vendu).

### 4.1 Entités et cardinalités (V2)

| Entité | Ce qu'elle porte [constaté] | Cardinalités |
|---|---|---|
| **Taux de TVA** | taux décimal (2 décimales), unique | référentiel simple |
| **Catégorie de produit** | nom, icône, couleurs, ordre, **TVA par défaut**, drapeau cashless, **compte comptable** | 1 catégorie de caisse par produit |
| **Produit** | nom, descriptions, **TVA** (référence au taux), publié, **archivé**, catégorie d'article (billet, adhésion, recharge, fût, don…), **méthode de caisse** (vente, recharge, adhésion, **retour de consigne**, vidage de carte, fractionné…), couleurs de tuile, **prix d'achat en centimes**, monnaie de paiement (jetons), **lien vers le produit consigne que ce retour rembourse**, nominatif, quantité maximale par personne | 1 produit → **N tarifs** |
| **Tarif** | nom (« plein », « réduit », « pinte », « demi »…), **prix décimal en euros**, ordre, **prix libre**, publié, **archivé**, **taux de TVA en liste de choix codée** (non applicable, 20, 10, 8,5, 2,2 — en doublon du taux du produit), capacité, **vente au poids / volume**, **contenance** (décrément de stock par unité vendue), monnaie, « vendu seulement accompagné », adhésions requises, paramètres d'abonnement | N tarifs par produit |
| **Produit vendu / tarif vendu** | instantané figé du produit et du tarif au moment de la vente (« ne change pas si l'article change ») : prix, don éventuel | référence aussi le tarif d'origine |
| **Code promotionnel** | nom, taux de remise, produit visé, actif, limite d'utilisation | 1 produit |
| **Point de vente** | nom, comportement (direct, adhésion, cashless, billetterie, restaurant, tireuse), moyens acceptés, code journal, **produits proposés** | N–N produits |

Absents : variantes à axes, compositions / menus, **codes-barres** (aucun champ), listes de prix par client ou par horaire.

### 4.2 LaBoutik V1

- Article : nom, **prix décimal**, prix d'achat, catégorie, méthode, archivé, fractionné. **Le taux de TVA est porté par la catégorie**, pas par l'article [constaté] ; la ligne vendue recopie prix, prix d'achat, **taux**, quantité (décimale à 6 chiffres), point de vente.
- Point de vente : sélection N–N d'articles et de catégories.

### 4.3 Prix, historique, TTC / HT, TVA

- Prix **TTC** (saisie en euros décimaux, conversion en centimes à la vente). L'**archivage** du tarif remplace la suppression, et le **tarif vendu** fige les valeurs : historisation par instantané plutôt que par version.
- Aucun régime sur place / à emporter : un même produit a un taux unique (le tarif peut porter un autre taux, ce qui ouvre la porte aux incohérences).
- **Poids / volume** : drapeau sur le tarif (prix au kg ou au litre, saisie du poids à chaque vente) ; **contenance** pour un article vendu à l'unité qui décrémente le stock en grammes ou centilitres (pinte = 50 cl d'un fût). Les deux sont exclusifs [constaté].

### 4.4 Consignes et prix par canal

- **Consigne** modélisée par un **produit de retour** qui pointe vers le produit consigne (gobelet) : la caisse rend le prix et le taux de ce dernier [constaté]. Idée simple et lisible.
- Prix par canal : la sélection de produits par point de vente tient lieu de catalogue par canal ; il n'y a pas de prix différent par point de vente (il faut un autre tarif).

### 4.5 Faiblesses observées

1. Prix en **décimal euros** (conversion en centimes à la vente) ; taux en double (produit et tarif).
2. Pas de codes-barres, pas de variantes, pas de menus.
3. TVA par catégorie en V1 : un article ne peut pas déroger à sa catégorie.
4. Le produit vendu « instantané » est une bonne idée, mais il vit à côté de la ligne comptable, sans chaînage (voir analyse TiBillet § 3.2).

---

## 5. Odoo

Périmètre lu : extensions POS des modèles produit (modèle, variante, attributs, combo, liste de prix, unité), catégorie POS, préréglage, position fiscale, taxe, règles de code-barres, ligne de commande, calcul des prix de combo côté client, verrous de `l10n_fr_pos_cert`. Les modules de base `product`, `account`, `barcodes` ne sont **pas** dans le clone [hors clone] : leur structure est déduite des champs chargés par le POS.

### 5.1 Entités et cardinalités

| Entité | Ce qu'elle porte | Cardinalités |
|---|---|---|
| **Modèle d'article** | disponible en caisse, **à peser**, description publique, couleur, ordre POS ; prix de liste, taxes de vente (N–N), unité [hors clone] | 1 modèle → N variantes |
| **Variante** | combinaison de valeurs d'attributs ; supplément de prix par valeur ; code-barres [hors clone] | une valeur peut générer une variante « toujours », « dynamiquement » ou « jamais » (supplément appliqué à la ligne sans variante) [constaté dans le calcul de combo] |
| **Catégorie POS** | arbre, ordre, image, couleur, **plage horaire de disponibilité** (borne et commande en ligne) [constaté] | N–N avec les articles |
| **Combo (groupe de choix)** | **prix de base** du groupe, quantité maximale, quantité gratuite [constaté] | 1 article menu → N combos ; 1 combo → N éléments |
| **Élément de combo** | article proposé + **supplément** [constaté] | |
| **Taxe** | montant, type, **prix TTC inclus ou non par taxe**, groupe [hors clone, champs listés par le verrou] | N taxes par article |
| **Position fiscale** | correspondance taxe source → taxe cible ; sert explicitement au **sur place / à emporter** (aide du champ de configuration) [constaté] | N par caisse, 1 par défaut |
| **Préréglage** | libellé (« sur place », « à emporter », « livraison »), **liste de prix** + **position fiscale**, identification requise, mode retour, créneaux et capacité [constaté] | N par caisse, 1 par défaut |
| **Liste de prix / règle** | règles par article, modèle, catégorie, **quantité minimale**, **dates de début et de fin**, mode de calcul (fixe, pourcentage, formule sur une base avec arrondi, marges min / max) [constaté dans les champs chargés] | N listes disponibles par caisse, 1 par défaut, 1 par client |
| **Règle de code-barres** | types ajoutés par le POS : poids, prix, remise, client, caissier ; nomenclature par société avec secours par caisse [constaté] | |
| **Programme de fidélité / promotion** | règles (articles éligibles, code-barres promo), récompenses, restriction par caisse [constaté, module pos_loyalty] | |

### 5.2 Prix, historique, TTC / HT

- Pas d'historique du prix de liste [déduit] ; en revanche les **règles de liste de prix sont datées** (début / fin) et le POS ne charge que celles en vigueur, puis rafraîchit les règles qui entrent en vigueur depuis le dernier chargement [constaté]. C'est un mécanisme de **prix programmé**.
- TTC ou HT est une propriété **de la taxe**, pas du prix ; mélanger des taxes incluses et exclues sur un même article est possible, ce qui complique le calcul et le rend opaque.
- La ligne de commande porte un **type de prix** (original, manuel, automatique) [constaté] : bonne traçabilité de l'origine du prix.

### 5.3 TVA, sur place / à emporter, poids variable

- **Sur place / à emporter** : le préréglage choisit une position fiscale qui **remplace** les taxes des articles par d'autres [constaté]. Modèle générique et puissant, mais la correspondance est **taxe → taxe**, pas « nature de produit × contexte → taux » : il faut une position par contexte, maintenue à la main.
- **Verrous français** : une position fiscale déjà utilisée par une commande ne peut plus voir ses taxes modifiées (il faut l'archiver et en créer une autre) [constaté] ; une taxe utilisée dans une commande non clôturée ne peut pas changer de montant, de type ou de mode TTC/HT [constaté]. C'est du versionnement « par interdiction », appliqué après coup.
- La ligne de commande **référence** ses taxes (N–N) au lieu de recopier le taux [constaté] : l'historique dépend de l'immutabilité de la taxe, d'où les verrous.
- **Poids** : drapeau « à peser » + unité de mesure (quantité décimale) ; codes-barres de poids et de prix par règles de nomenclature.

### 5.4 Compositions (combos)

- Le prix du menu est **ventilé** entre les composants **au prorata des prix de base des groupes**, avec arrondi à chaque composant et le **dernier composant qui absorbe le reste** ; suppléments d'élément et d'attributs ajoutés ensuite [constaté]. Chaque composant garde ses propres taxes : la TVA d'un menu mixte est juste.
- Limite : la base de ventilation est le prix du **groupe**, pas celui du composant choisi ; le reliquat d'arrondi tombe toujours sur la même ligne (biais systématique) ; calcul en flottant côté navigateur.

### 5.5 Faiblesses observées

1. Flottants (prix, quantités, remises), arrondis multiples entre client et serveur (voir analyse Odoo § 5.1).
2. Taxes **référencées** par les lignes ; immutabilité obtenue par verrous ajoutés au module français.
3. Le mode TTC/HT dépend de la taxe, pas du prix ni de la liste.
4. Position fiscale taxe → taxe : explosion combinatoire si plusieurs territoires et contextes.
5. Pas d'historique du prix de base ; seules les règles de liste sont datées.

---

## 6. Autres projets

### 6.1 openpos (Rust)

- **Article** de la copie locale : code, libellés bilingues, unité, **prix en unités mineures entières**, coût, **taux en points de base**, **mode de prix** (TTC inclus / HT exclu) **par article**, **base de TVA** (sur le prix remisé ou non remisé), **nature de l'opération** (taxable, taux zéro, exonéré — distingués explicitement d'un taux nul), catégorie (texte), **liste de codes-barres**, stock, actif [constaté].
- **Copie descendante** : le poste tient une réplique du catalogue sans historique (l'historique reste au serveur), alimentée par des **deltas** (création / modification / **pierre tombale** de suppression) et un curseur. Les tests documentent un bogue corrigé : deux pierres tombales dans le même lot faisaient perdre la seconde, et l'article restait vendable pour toujours [constaté].
- Pas de variantes, menus, listes de prix ni promotions. Prix unique.
- Leçon : les nombres stockés (nature, statut) ne sont jamais renumérotés, une valeur inconnue est lue comme le cas le plus taxé [constaté] — principe de crypto-agilité appliqué aux énumérations.

### 6.2 OpenSourcePOS (PHP)

- **Article** : nom, **catégorie en texte libre**, fournisseur, numéro d'article, prix de revient et de vente **décimaux à 2 chiffres**, type (standard, kit, temporaire), suivi de stock, conditionnement (quantité par paquet, nom du paquet, article « détail » lié), code HSN, **suppression logique**, champs personnalisés [constaté].
- **Taxes** : ancien modèle « nom + pourcentage par article » (N taxes par article) ; nouveau modèle **taux = code de taxe × catégorie de taxe × juridiction**, avec **mode d'arrondi par taux** et ordre de cascade [constaté]. Inclus ou exclus : **réglage global** de la boutique [constaté].
- **Kits** : composants avec quantité et ordre, remise de kit (pourcentage ou montant), option de prix (prix des composants, prix du kit, prix du kit pour les articles stockés), option d'impression [constaté].
- **Attributs** typés (texte, date, décimal…) liés à un article, une vente ou une réception : ce ne sont pas des axes de déclinaison.
- La ligne de vente recopie description, prix unitaire, coût, remise ; les taxes de ligne recopient nom et pourcentage.

### 6.3 rustpos (Rust, Leptos)

- Catégorie (nom, ordre, « plat principal ») ; article (nom, **prix flottant**, catégorie, SKU **non unique**, en stock, image, indicateur cuisine) [constaté]. Aucune TVA, aucun code-barres, aucune variante.
- Groupes de clients utilisés pour classer les ventes, pas pour tarifer.
- Article supprimé physiquement (voir autres-projets § 2.5). Contre-exemple complet.

### 6.4 PosKernel (Rust + .NET)

- Catalogue restaurant : catégorie avec **catégorie fiscale** (texte, défaut « standard ») ; produit identifié par SKU, **prix de base en centimes entiers** [constaté].
- **Identifiants multiples typés** (code-barres, code interne, UPC, GTIN) avec **unicité (type, valeur)** et identifiant principal [constaté].
- Spécifications clé / valeur, allergènes (avec risque de contamination), valeurs nutritionnelles.
- **Modificateurs** : groupes (sélection unique, multiple, facultative ; obligatoire), modificateur avec **ajustement de prix** et **traitement fiscal** (hérité, exonéré, standard, réduit) ; la ligne de transaction recopie l'ajustement de prix au moment de la vente [constaté].
- **Règles de prix** (horaire, quantité, client ; pourcentage, montant, N achetés M offerts ; conditions JSON) liées aux produits, mais **non consommées** par le moteur (voir autres-projets) ; ajustement de prix en décimal à 6 chiffres alors que le prix de base est en centimes (incohérence).

### 6.5 POS Awesome V15 (Frappe / ERPNext)

- Le catalogue est celui d'ERPNext [hors clone] ; le POS synchronise hors ligne les **prix d'article** par **liste de prix** (avec unité, client facultatif, **dates de validité début / fin**) et les **règles de tarification** (priorité, cumul de règles, cible, période) avec propagation des suppressions [constaté].
- Listes de prix autorisées par profil de caisse ; modèle de taxe par article (gabarit de taxes ERPNext).
- **Offres** propres au POS : cible (article, groupe, marque, transaction), seuils de quantité et de montant, période, type (remise en taux, montant, pourcentage, article offert, points de fidélité), automatique ou par coupon, remplacement de l'article le moins cher [constaté].
- **Codes-barres de balance** paramétrables : préfixe, position et longueur du code article, du poids (avec décimales), du prix (avec décimales) [constaté]. Meilleur paramétrage déclaratif observé.

---

## 7. Synthèse comparative

### 7.1 Tableau comparatif

| Critère | Dolibarr / TakePOS | Pastèque | TiBillet V2 | Odoo POS | openpos | OSPOS | PosKernel | POS Awesome (ERPNext) |
|---|---|---|---|---|---|---|---|---|
| Représentation des montants | flottant | flottant | décimal € (centimes à la vente) | flottant | **entier mineur** | décimal 2 | **centimes** (base) / décimal (modif.) | décimal ERPNext |
| Variantes | produit parent → produits enfants, écarts de prix | non | non (tarifs multiples) | modèle → variantes, suppléments d'attributs | non | non (attributs descriptifs) | non (spécifications) | ERPNext |
| Catégories | N–N, arbre générique | 1, arbre | 1, avec TVA défaut et compte | N–N, arbre, plages horaires | texte | texte | 1, avec catégorie fiscale | groupe d'articles |
| Codes-barres | 1 par produit | 1 par produit, non unique | aucun | variante [hors clone] + nomenclature | N par article | numéro d'article | **N typés, uniques** | N (ERPNext) |
| Balance (code poids/prix) | règle positionnelle unique, poids seul | oui | non | règles poids / prix | non | non | non | **préfixe, poids, prix paramétrables** |
| Unité / vente au poids | unité, détection codée en dur | **poids / volume / temps + référence** | **poids-volume / contenance** | à peser + unité | unité, quantité en millièmes | conditionnement | — | unité ERPNext |
| Porteur du taux | produit (dictionnaire pays) | produit (substituable par zone et client) | produit + tarif (doublon) ; catégorie en V1 | taxes N–N de l'article | article (points de base) + nature | code × catégorie × juridiction | catégorie fiscale | gabarit de taxe |
| Taux daté | non | non | non | non (verrou si utilisé) | non | non | non | ERPNext |
| Sur place / à emporter | non | zone tarifaire avec taxe de substitution | non | **préréglage → position fiscale + liste** | non | non | traitement fiscal du modificateur | non |
| Base TTC / HT | **par prix** | HT imposé | TTC | par taxe | **par article** | globale | — | par liste |
| Historique de prix | additif + prix courant écrasé | aucun | archivage + instantané vendu | aucun (règles datées) | au serveur seulement | aucun | aucun | prix datés |
| Prix programmé (date future) | non | non | non | **oui (règles de liste)** | non | non | non | **oui (validité)** |
| Listes / niveaux de prix | niveaux 1..N + prix client daté + paliers | zones tarifaires | tarifs nommés | listes + règles (quantité, dates, catégorie) | non | non | règles non utilisées | listes + règles |
| Prix par établissement / canal | multi-société (entité) | zone par défaut du poste | produits par point de vente | listes par caisse et préréglage | par commerce | emplacement de stock | — | listes par profil |
| Promotions | non (remises manuelles) | remise datée, profils | code promo | programmes fidélité / promo | non | remise client, kit | règles non consommées | **offres + règles** |
| Menus / compositions | kit non utilisé en caisse | groupes, **composants à prix nul** | non | **combos ventilés par prorata** | non | kits (options de prix) | modificateurs | lots ERPNext |
| Options / modificateurs | suppléments (catégorie) | non | non | attributs sans variante, notes | non | non | **groupes, prix, traitement fiscal** | non |
| Consigne | non | non | **produit de retour lié** | non | non | non | non | non |
| Ligne de ticket | recopie prix et taux (facture mutable) | recopie libellé, prix, taux ; taxe en FK | instantané produit et tarif | **référence** les taxes | recopie | recopie nom et % des taxes | recopie ajustements | recopie (ERPNext) |
| Suppression d'article | suppression physique possible | possible | archivage | archivage | **refusée si historique**, pierre tombale vers la réplique | logique | désactivation | ERPNext |

### 7.2 Lecture du tableau

- **Aucun projet** ne réunit : montants entiers, taux daté par territoire, table « nature fiscale × contexte → taux », historique versionné de chaque prix avec date d'effet, et ticket totalement autoportant. Notre modèle (MET § 2.3 à 2.5) vise précisément cet ensemble.
- Les meilleurs éléments sont dispersés : openpos (entiers, mode de prix et nature d'opération par article, réplique par deltas), Odoo (préréglage, prix programmés, ventilation des menus, verrous fiscaux), PosKernel (identifiants typés uniques, modificateurs à traitement fiscal), Pastèque (types d'échelle), TiBillet (contenance, consigne liée, instantané vendu), Dolibarr (base de saisie par prix, journal des prix client), POS Awesome (balance paramétrable, offres).

---

## 8. Bonnes idées à retenir

Idées **conceptuelles**, à réimplémenter par nous :

| # | Idée | Source | Où dans notre modèle |
|---|---|---|---|
| B1 | **Base de saisie explicite** (TTC ou HT) attachée au prix, l'autre valeur étant dérivée | Dolibarr, openpos | `liste_prix.base_prix` (MET § 2.5.1), `base_calcul` recopié (D-MET-05) |
| B2 | **Nature d'opération** distincte du taux (taxable, taux zéro, exonéré, hors champ) | openpos | classe fiscale `hors_champ`, codes `ZERO` / `EXONERE` / `FRANCHISE` (MET § 2.4) |
| B3 | **Préréglage de vente** = contexte qui choisit à la fois liste de prix et règle fiscale | Odoo | `RegimeConsommation` + liste de prix par zone / canal (F-TAR-01) |
| B4 | **Prix programmés** par date de début et de fin, chargés à l'avance par le poste | Odoo, ERPNext | versions de référentiel à `date_effet` future (§ 10.3) |
| B5 | **Verrou d'un paramètre fiscal utilisé** : on archive et on crée, on ne modifie pas | Odoo (l10n_fr_pos_cert) | généralisé : toute version est immuable (IN § 2.3) |
| B6 | **Identifiants multiples typés**, unicité (type, valeur), identifiant principal | PosKernel, openpos | `code_barre_version` (MET § 2.3.4) |
| B7 | **Codes-barres de balance déclaratifs** (préfixe, positions du code, du poids, du prix, décimales) | POS Awesome, Odoo | règle de décodage dans `parametre_version` (D-MET-08) |
| B8 | **Types d'échelle** poids / volume / temps avec quantité de référence | Pastèque | `mode_quantite`, `unite` (MET § 2.3.2) |
| B9 | **Contenance** : article vendu à l'unité, stock décrémenté en unité de base | TiBillet | `contenance_milli` |
| B10 | **Consigne liée** : l'article de retour référence l'article consigné, dont il reprend prix et taux | TiBillet | `consigne_article_id` (nature `CONSIGNE`, non vendable tant que D-CLO-04 est ouverte) |
| B11 | **Ventilation du prix d'un menu** entre composants, chacun avec ses taxes | Odoo | MET § 4.5 (plus fort reste, base = prix à la carte du composant) |
| B12 | **Modificateurs** en groupes (min / max / obligatoire) avec ajustement de prix et traitement fiscal | PosKernel, Odoo | `groupe_options_version` (MET § 2.3.6) |
| B13 | **Origine du prix** sur la ligne (catalogue, manuel, règle automatique) | Odoo | `PRIX_MODIFIE` au JET + citation de la règle (D-MET-05) |
| B14 | **Instantané vendu** indépendant du catalogue | TiBillet, Pastèque, OSPOS | recopie dans le canon `TICKET` (MET § 5.2) |
| B15 | **Réplique descendante par deltas et pierres tombales**, avec curseur | openpos, Odoo, ERPNext | jeu de référentiel signé (§ 10.4) |
| B16 | **Plages horaires** de disponibilité par catégorie (borne, web) | Odoo | `categorie.disponibilite` |
| B17 | **Énumérations stockées jamais renumérotées**, valeur inconnue lue du côté prudent | openpos | règle de code pour tous les codes recopiés |
| B18 | **Paliers de quantité** (prix dégressif) | Dolibarr, Odoo | `regle_prix.type = PALIER_QUANTITE` |
| B19 | **Prix minimum** opposable aux remises | Dolibarr | `article.prix_min` |

---

## 9. Pièges à éviter

| # | Piège constaté | Où | Parade |
|---|---|---|---|
| P1 | Montants, taux, quantités en **flottants** ; ou décimaux en euros convertis à la volée | Dolibarr, Pastèque, Odoo, rustpos, TiBillet | centimes `i64`, taux en points de base, quantités en millièmes ; `rust_decimal` seulement pour les calculs intermédiaires (TECH-STO-05) |
| P2 | Prix **écrasé en place** ; historique absent ou supprimable | Pastèque, Dolibarr, Odoo, OSPOS | versions immuables (catégorie B), suppression = version inactive (LEG-INALT-01) |
| P3 | Taux **sans date** ni code légal ni territoire | tous sauf ERPNext | `taux_tva_version` daté par (code, territoire) |
| P4 | Taux porté par la **catégorie** (impossible d'y déroger) ou dupliqué produit / tarif | TiBillet V1 et V2 | taux résolu par **classe fiscale** de l'article ; catégorie = valeur par défaut seulement |
| P5 | Zone tarifaire ou position fiscale qui **mélange prix et TVA** ; correspondance taxe → taxe | Pastèque, Odoo | deux axes séparés : liste de prix (prix) et régime de consommation (taux), table de correspondance totale classe × régime → code de taux |
| P6 | Prix catalogue **HT** imposé en vente au détail ; mode TTC/HT décidé par la taxe ou globalement | Pastèque, Odoo, OSPOS | base TTC par défaut, HT explicite par liste, un ticket ne mélange pas les bases |
| P7 | Ligne de ticket qui **référence** taxe ou produit au lieu de recopier | Odoo, Pastèque (taxe) | le canon recopie libellé, prix, taux, unité, catégorie ; il **cite** `article_version` sans en dépendre |
| P8 | Composants de menu **à prix nul** : la TVA suit le menu | Pastèque | ventilation par composant (MET § 4.5) |
| P9 | Reliquat d'arrondi **toujours** sur le dernier composant, base = prix du groupe | Odoo | plus fort reste, base = prix à la carte du composant ou poids fixés (D-MET-06) |
| P10 | **Un seul** code-barres, sans unicité | Dolibarr, Pastèque | codes multiples typés, unicité (type, valeur) parmi les versions actives |
| P11 | Détection « vendu au poids » par un **identifiant d'unité codé en dur** ; prix du niveau 1 en dur | TakePOS | `mode_quantite = PESEE`, prix résolu par le moteur unique |
| P12 | Options de tarification **globales et exclusives**, logique dispersée dans l'IHM | Dolibarr | fonction pure unique `resoudre_prix` dans `caisse-domain`, partagée poste / serveur / vérificateur |
| P13 | Changement de zone en cours de ticket qui **reprix** silencieusement les lignes | Pastèque | changement de contexte tracé dans le panier, prix figé à l'ajout, recalcul explicite avant validation |
| P14 | Règles de prix **déclarées mais jamais appliquées** | PosKernel | une règle n'existe dans le schéma que si le moteur l'évalue et que des tests la couvrent |
| P15 | Article **supprimé physiquement** ; pierre tombale perdue lors de la synchronisation | rustpos, openpos (bogue corrigé) | aucune suppression ; jeu de référentiel complet et haché, pas de deltas sans contrôle d'intégrité |
| P16 | Catégorie en **texte libre** | OSPOS, openpos | catégorie référencée par identifiant + code stable recopié |
| P17 | Précision incohérente entre prix de base et ajustements | PosKernel | une seule représentation pour tous les montants |
| P18 | Paramètre fiscal rendu immuable **après coup** par des verrous applicatifs | Odoo | immutabilité native (ajout seul + triggers), sans exception |

---

## 10. Recommandations pour notre modèle

Le modèle MET § 2.3 à 2.5 couvre déjà l'essentiel. Les recommandations ci-dessous le **confirment** sur les points validés par l'analyse et le **complètent** là où les projets de référence montrent un besoin non encore tranché. Elles servent d'entrée à la conception du schéma (missions suivantes).

### 10.1 Principes structurants

1. **Trois axes indépendants** pour obtenir le montant et le taux d'une ligne :
   - **quoi** : l'article (déclinaison vendable) et sa **classe fiscale** ;
   - **à quel prix** : la **liste de prix** applicable (établissement, zone, canal, client) puis les **règles de prix** (promotions) ;
   - **à quel taux** : la **règle de TVA** (classe × régime de consommation → code de taux) puis le **taux daté** du territoire.
   Aucun projet ne sépare ces trois axes ; les mélanges (zone = prix + taxe chez Pastèque, position fiscale chez Odoo, taux sur la catégorie chez TiBillet) sont la source principale de leurs erreurs.
2. **Tout ce qui alimente un ticket est versionné** (catégorie B, IN § 2.3) : article, catégorie, classe fiscale, règle de TVA, taux, liste de prix, règle de prix, composition, groupe d'options, code-barres, règle de décodage de balance. Chaque version insérée émet `PARAM_MODIFIE`, ou `PARAM_FISCAL_MODIFIE` pour les taux, classes et règles de TVA (TECH-VERS-02, TECH-JET-01).
3. **Le ticket est autoportant** : il recopie libellé, prix unitaire, base de calcul, taux, unité, code de catégorie et, selon D-MET-05, le régime et la règle appliquée ; il cite `(article_id, version)` à titre de traçabilité seulement.
4. **Moteur unique** `caisse-domain::tarif::resoudre` (prix) et `caisse-domain::tva::resoudre` (taux), fonctions pures sans I/O, appelées par le poste, le serveur (ingestion, vente web) et `caisse-verify`.

### 10.2 Entités recommandées (complément de MET § 3.3)

| Entité | Statut dans MET | Recommandation issue de l'analyse |
|---|---|---|
| `produit_version` / `article_version` | proposé | conserver le couple modèle / déclinaison (Odoo, Dolibarr) ; ajouter `base_prix` du prix de base (TTC par défaut) pour éviter un prix de base ambigu ; `nature_operation` découle de la classe fiscale (B2) |
| `attribut_version` | proposé | supplément utilisé seulement à la génération (confirmé : Dolibarr et Odoo stockent l'écart et le recalculent, source de divergences) |
| `code_barre_version` | proposé | ajouter `principal: bool` (PosKernel) pour l'étiquetage (F-CAT-10) |
| `regle_balance_version` | dans `parametre_version` | entité propre recommandée : préfixe, positions et longueurs du code, du poids et du prix, décimales, nature (poids / prix), clé de contrôle (B7) ; plusieurs règles actives possibles |
| `categorie_version` | proposé | conserver `classe_fiscale_defaut_id` comme **valeur proposée à la création** d'article, jamais comme source du taux à la vente (P4) |
| `classe_fiscale_version`, `regle_tva_version`, `taux_tva_version` | proposé / existante | confirmés ; la table de correspondance **totale** évite l'explosion des positions fiscales d'Odoo |
| `liste_prix_version` | proposé | séparer l'en-tête (portée, base, priorité) des **lignes de prix** versionnées individuellement (`prix_liste_version` : liste, article, prix, quantité minimale, date d'effet, date de fin) : une liste de 2 000 articles ne doit pas produire une nouvelle version complète pour un seul prix modifié [**CP-01**] |
| `regle_prix_version` | existante | confirmer les types de MET ; ajouter `palier_quantite` (B18) et l'**origine** recopiée sur la ligne (B13) ; refuser tout type non évalué par le moteur (P14) |
| `composition_version`, `groupe_options_version` | proposé | confirmés ; ajouter `gratuits` par groupe de composition (Odoo : quantité gratuite) en plus du `max` |
| `preset_vente_version` (préréglage) | absent (F-TAR-01) | **nouvelle entité recommandée** : libellé, `regime_consommation`, liste de prix par défaut, identification requise, disponibilité par poste ; sélectionnable par le caissier, recopié dans le panier (B3) [**CP-04**] |
| `unite` | énumération | garder une énumération fermée (PIECE, KG, LITRE, METRE, HEURE) plutôt qu'un dictionnaire libre (P11) ; quantité de référence pour l'affichage du prix au kilo ou au litre (B8 ; information du consommateur) |

### 10.3 Historisation et prix programmés

- Chaque version porte `valide_depuis` (date métier d'effet) en plus de l'horodatage d'insertion. Une modification de prix **programmée** (soldes, nouvelle carte, changement de taux légal au 1er janvier) est une version insérée **à l'avance**, diffusée aux postes **avant** sa date d'effet, et appliquée par résolution à la date métier de la vente (B4). Le poste hors ligne au moment de la bascule applique donc le bon prix.
- La résolution « version en vigueur » est une fonction pure de (objet, date métier) ; l'intervalle de validité ne se chevauche pas par objet (contrôle à l'insertion).
- Le JET `PARAM_MODIFIE` est émis à l'**insertion** de la version (qui décide) ; le poste émet `REFERENTIEL_APPLIQUE` à la **réception** du jeu (IN § 2.3 règle 3). Proposition : la date d'effet figure dans le résumé du JET pour qu'un contrôleur sache quand le prix est devenu applicable [**CP-02**].

### 10.4 Copie descendante vers le poste (SQLite)

- Le poste reçoit un **jeu de référentiel complet** identifié par son hash (Merkle SHA-512, IN § 2.3), et non une suite de deltas non vérifiables : l'expérience d'openpos (pierre tombale perdue) montre qu'un delta oublié rend un article vendable à tort. Le transport peut rester différentiel (versions manquantes seulement), mais le poste **recalcule le hash du jeu** et refuse un jeu incomplet (P15).
- Tables SQLite en ajout seul (`ref_version`, `ref_jeu`), index dérivés reconstruisibles pour la recherche (code-barres, libellé) : seuls les index sont mutables, jamais les versions.
- Le poste conserve les versions **futures** reçues et les versions passées nécessaires aux retours (le canon de l'original fait foi pour les corrections, IN § 4.3).

### 10.5 Prix, base et calculs

- Prix en centimes `i64` (`BIGINT` PostgreSQL, `INTEGER` SQLite), taux en points de base (`INTEGER`), quantités en millièmes ; aucun champ dérivé stocké (le TTC d'un prix HT est recalculé par le moteur, P1).
- Une seule base par prix (TTC ou HT), jamais les deux stockées (Dolibarr stocke les deux et les laisse diverger).
- Arrondi unique par étape (MET § 4.1 et 4.9), symétrique (D-MET-21).

### 10.6 TVA et régimes

- Résolution : classe fiscale du composant ou de l'article × régime (ligne, sinon panier, sinon préréglage, sinon défaut du poste) × territoire de l'établissement × date métier → code → taux.
- Une modification de taux légal est une nouvelle version datée de `taux_tva_version`, jamais une modification de l'article : les milliers d'articles ne changent pas (contrairement à Dolibarr ou Pastèque où le taux est recopié dans chaque produit).

### 10.7 Poids variable et balance

- `mode_quantite` (ENTIERE, DECIMALE, PESEE, DUREE) + `unite` + quantité de référence d'affichage ; pesée stable obligatoire ; règles de balance déclaratives (B7). Le cas du prix intégré reste soumis à D-MET-08.

### 10.8 Promotions

- Règle de prix = entité versionnée, évaluée par le moteur, résultat **figé** dans la ligne (remise de ligne citant la règle). Les offres « article offert » et « N achetés M offerts » se traduisent en remise sur les lignes concernées, jamais en ligne négative (MET § 2.5.2). Coupons (F-TAR-04) : un code-barres de type `COUPON` qui active une règle, sur le modèle des règles promotionnelles d'Odoo et des offres de POS Awesome.

### 10.9 Catalogue par établissement et par canal

- Un **catalogue maître** unique (serveur) ; la disponibilité par établissement, poste, canal (caisse, borne, web) et la plage horaire sont des attributs de portée des articles et catégories ; les **prix** différents passent par des listes de prix à portée (établissement, zone, canal) [**CP-03**]. Le site web, « poste virtuel », résout ses prix avec le même moteur et la même liste « canal web ».

---

## 11. Décisions ouvertes proposées

Identifiants provisoires **CP-xx** (catalogue-prix), à reporter dans [docs/decisions-ouvertes.md](../../decisions-ouvertes.md) par le responsable du registre.

| ID | Intitulé | Options | Défaut proposé | Impact |
|---|---|---|---|---|
| **CP-01** | Granularité de version des listes de prix | a) une version = la liste entière (MET actuel) ; b) en-tête versionné + une version par ligne de prix (article × liste) | **b)** | volume des versions, lisibilité du JET, taille des jeux envoyés aux postes |
| **CP-02** | Prix et taux programmés | a) date d'effet sur chaque version, diffusion anticipée aux postes ; b) publication manuelle le jour J | **a)** ; date d'effet dans le résumé du JET | hors ligne, changements légaux de taux |
| **CP-03** | Prix propre à un établissement | a) par liste de prix à portée établissement ; b) colonne de surcharge par établissement sur l'article | **a)** (un seul mécanisme de résolution) | simplicité du moteur |
| **CP-04** | Préréglage de vente (sur place, à emporter, livraison) comme entité versionnée | a) entité `preset_vente_version` (régime + liste + règles d'identification) ; b) simple énumération du régime, liste choisie à part | **a)** | F-TAR-01, ergonomie restauration |
| **CP-05** | Base TTC / HT au niveau de l'article (prix de base) | a) TTC imposé pour le prix de base, HT seulement dans les listes professionnelles ; b) base libre par article | **a)** | B2C par défaut, cohérence avec D-MET-05 `base_calcul` |
| **CP-06** | Règle de décodage des codes-barres de balance | a) entité versionnée propre ; b) paramètre générique | **a)** | contrôle d'unicité des préfixes, tests |
| **CP-07** | Énumération fermée des unités | a) énumération dans `caisse-domain` ; b) dictionnaire versionné extensible | **a)** (b) si un besoin réel apparaît) | lisibilité, mentions de prix au kilo |

Points [à vérifier] issus de l'analyse :
- Mention du **prix à l'unité de mesure** (au kilo, au litre) pour les produits vendus au poids ou préemballés : obligation d'information du consommateur, hors fiscal ; sources DGCCRF à confirmer (rejoint MV-03).
- **Éco-contributions** et taxes incluses dans le prix (DEEE, ameublement) : affichage distinct éventuel sur le justificatif, sans effet sur la base de TVA ; à confirmer avant de prévoir un champ dédié.
- Les **taux DOM** (8,5 %, 2,1 %) et la NPR vus chez TiBillet et Dolibarr confirment le besoin de `territoire` sur les taux (MV-05).

---

## Historique des révisions

| Date | Auteur | Modification |
|---|---|---|
| 2026-12-18 | Mission A (analyse des sources) | Création : analyse comparative de 9 projets, synthèse, recommandations, décisions CP-01 à CP-07 |
