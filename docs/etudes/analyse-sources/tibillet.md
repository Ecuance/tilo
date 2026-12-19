# Analyse du code source — TiBillet (Lespass V2 / LaBoutik V1)

> **Date** : 2026-12-18
> **Objet** : extraire du **code source** de TiBillet un modèle de données conceptuel et un périmètre fonctionnel vérifié, pour alimenter la conception de notre caisse 100 % Rust.
> **Méthode « clean room »** : lecture seule de `references/tibillet/`. Rien n'a été exécuté, installé ni compilé. **Aucun code, aucune requête ou DDL SQL, aucun commentaire ni texte n'est recopié** (licence AGPL-3.0). Les entités, règles et algorithmes sont décrits en nos propres mots ; les chemins de fichiers et noms de classes ne servent que de repères.
> **Complète** : [../solutions-existantes/tibillet.md](../solutions-existantes/tibillet.md) (étude fonctionnelle fondée sur la documentation). Ce document ne répète pas cette étude : il la **vérifie dans le code**, la **corrige** là où le code a évolué, et ajoute le modèle de données.

---

## 0. Corrections apportées à l'étude fonctionnelle

| Affirmation de l'étude fonctionnelle | Constat dans le code (commit analysé) |
|---|---|
| « La correction de moyen de paiement modifie la ligne d'origine et casse volontairement l'empreinte » (§3.1) | **Plus vrai.** La correction crée une **vente de nature CORRECTION**, liée à la vente d'origine, sans article, avec deux règlements opposés (ancien moyen en négatif, nouveau en positif), numérotée et chaînée comme toute vente. La vente d'origine n'est pas touchée. La table de traces `CorrectionPaiement` subsiste, mais n'a plus de rôle de décision (marquée à retirer). Repère : `laboutik/views.py` (action `corriger_moyen_paiement`). |
| Fedow présenté comme « blockchain à preuve d'autorité », transactions signées et chaînées (§4) | **Faux pour la V2.** Dans `fedow_core/models.py`, la transaction porte un champ d'empreinte **individuelle**, explicitement **sans chaîne**, et ce champ est **laissé vide** en production (« phase 2 » du plan de migration). Aucune signature n'est calculée. Les portefeuilles conservent une clé publique héritée de la V1. |
| Chaînage HMAC « sur la Vente encaissée et sur les clôtures » | Exact, mais **deux chaînes coexistent** : la nouvelle chaîne **par vente** (unique par lieu, ordonnée par numéro) et l'ancienne chaîne **par ligne d'article**, encore alimentée pour certaines lignes, ordonnée par horodatage puis identifiant aléatoire, et séparée par origine de vente. |
| « Numérotation séquentielle sans trou » | Exact, mais **sans séquence de base de données** : le numéro vaut « plus grand numéro existant + 1 », calculé sous un **verrou consultatif PostgreSQL** propre au lieu, **au moment de l'encaissement** seulement. |
| « Total perpétuel copié dans chaque clôture » | Précision : le perpétuel est la **somme des CA TTC nets des clôtures journalières** (avoirs compris, donc il peut baisser) ; les clôtures H/M/A **recopient** celui de la dernière J sans rien y ajouter. Un champ `total_perpetuel` existe aussi dans la configuration de la caisse, mais la source de vérité est la clôture. |
| Journal des opérations « chaîné » | Exact mais limité à **trois types** (archivage, vérification, export fiscal). L'empreinte précédente **n'est pas stockée** dans l'entrée, l'ordre de chaînage repose sur l'horodatage, et l'empreinte est écrite par une **mise à jour** juste après l'insertion. |
| Remises au comptoir « non trouvées » | Confirmé : seule la **part offerte** (bouton OFFRIR, en mode gérant) existe en caisse ; les **codes promo** (taux sur un produit, limite d'usage) ne servent qu'à la vente en ligne. |
| Mode école | Confirmé **désactivé** : le drapeau existe encore et pilote toujours la mention « SIMULATION » à l'impression ESC/POS, mais il n'est plus modifiable. La « remise à zéro des ventes » est une **commande de production** qui supprime physiquement ventes, billets, adhésions, mouvements de stock, etc. |

---

## 1. Cartographie du code et versions analysées

### 1.1 Versions

| Dépôt | Branche | Commit | Version déclarée | Rôle |
|---|---|---|---|---|
| `tibillet/Lespass/` | main | `c15aac914721a75aef0f67c05f9147fcc82f40c6` | fichier `VERSION` : **2.5.12** | **V2** : mono-dépôt Django multi-tenant (billetterie + caisse + cashless + comptabilité). **Analyse principale.** |
| `tibillet/LaBoutik/` | main | `892dc616d6a62626bf5d68a8c3e49f019fe381d4` (26/11/2026) | — | **V1** : ancienne caisse/cashless autonome. Analysée en complément (comparaison, dette). |

Licence des deux dépôts : AGPL-3.0.

### 1.2 Lespass (V2) — où se trouve quoi

| Module | Contenu |
|---|---|
| `BaseBillet/models.py` (≈ 7 000 lignes) | Cœur métier partagé : configuration du lieu, TVA, catégories, **produit** (avec sous-types par proxy : billet, pass, adhésion, ressource, article de caisse, fût), **tarif**, code promo, commande en ligne, événement, réservation, billet, **produit vendu / tarif vendu** (instantanés), **ligne d'article**, adhésion, paiement Stripe, fédération. Énumérations d'**origine de vente** et de **moyen de paiement**. |
| `BaseBillet/models_vente.py` | **Vente**, **Règlement**, **Part des articles** (addition partagée). |
| `BaseBillet/services_vente.py` | **Seul point d'écriture d'une vente** : formule unique des montants, ouverture, ajout d'articles, règlements, encaissement (numérotation + chaînage), avoirs, écarts d'encaissement, vente Stripe, virements reçus. |
| `BaseBillet/reprise_des_ventes*.py` | Reprise de l'historique antérieur dans le nouveau modèle Vente/Règlement. |
| `laboutik/` | Caisse : configuration de caisse, imprimantes, terminaux, TPE, points de vente, imprimantes par catégorie, responsables de caisse, tables, journal des impressions, sorties de caisse, historique du fond, journal des opérations, **plan comptable** (comptes, correspondances moyen→compte, monnaie→compte). Vues (`views.py`, ≈ 21 000 lignes), **intégrité** (`integrity.py`), **archivage** (`archivage.py`), FEC historique, services tables / ventes en pause / addition partagée, impression (`printing/` : ESC/POS, Sunmi cloud et interne, simulateur). |
| `comptabilite/` | **Clôture unique** du lieu (`models.py`), intégrité des clôtures (`integrite.py`), **moteur de rapport unique** (`rapport.py`, ≈ 2 600 lignes), tâches de clôture (`tasks.py`), FEC (`fec.py`, `ventilation.py`), exports CSV/Excel/PDF, balance. |
| `fedow_core/` | Moteur de portefeuilles V2 : **monnaie (actif)**, **jeton (solde)**, **transaction**, **fédération** ; services de crédit/débit sous verrou de ligne. Docs internes `CARTES.md`, `REFUND.md`, `PSP_INTERFACE.md`. |
| `fedow_connect/`, `fedow_public/` | Pont vers l'ancien Fedow V1, vue publique des actifs. |
| `QrcodeCashless/` | **Carte NFC** (identifiant de puce, numéro imprimé, propriétaire, portefeuille éphémère) et **lot de génération** de cartes. |
| `AuthBillet/` | Utilisateur unique (humain, terminal, Android), rôles de terminal, droits par lieu, portefeuille, paire de clés RSA héritée, jeton d'appairage par PIN. |
| `Customers/` | Tenant (lieu) et domaines (django-tenants : un schéma PostgreSQL par lieu). |
| `inventaire/` | **Stock** par produit et **mouvements de stock**. |
| `controlvanne/` | Tireuses connectées : bec, fût actif, débitmètre, sessions RFID, facturation au volume. |
| `kiosk/` | Borne de recharge en libre-service (intention de paiement Stripe Terminal). |
| `booking/`, `crowds/` | Réservation de ressources, planning bénévole, financement participatif. |
| `api_v2/` | API REST sémantique. |
| `Administration/` | Admin (Unfold) : vente, avoirs, rapports, tableaux de bord, récap quotidien. |
| `TECH_DOC/`, `CHANGELOG/`, `tests/` | Notes de conception, journaux, ≈ 200 fichiers de tests pytest/Playwright (non exécutés ici). |

### 1.3 LaBoutik (V1) — repères

`APIcashless/models.py` (appareils, membres, points de vente, articles, catégories, moyens de paiement, cartes, tables, **commandes sauvegardées** avec états de préparation, **article vendu**, clôture), `administration/ticketZ*.py` (ticket Z recalculé), `epsonprinter/`, `fedow_connect/`, `odoo_api/`.

---

## 2. Modèle de données conceptuel (V2, reformulé)

Conventions : « centimes » = entier signé ; « réf. » = référence vers une autre entité ; les noms sont **les nôtres**, avec entre parenthèses la classe TiBillet correspondante comme repère.

### 2.1 Vente

#### Vente (`Vente`)
- **Attributs** : identifiant ; **numéro** (entier, vide tant que non réglée, unique dans le lieu) ; **nature** (vente, avoir, vidage de carte, correction de moyen) ; **statut** (en attente, réglée, annulée) ; **origine** (caisse, en ligne, admin, API, QR, NFC, webhook, tireuse, externe) ; **unité** (« EUR » ou identifiant d'une monnaie de points : **une seule unité par vente**) ; réf. point de vente, opérateur, client, carte, **vente liée** (origine d'un avoir/correction), table ; **cinq totaux** en centimes (catalogue, offert, net TTC, HT, TVA) recopiés à l'encaissement ; date de création ; **date d'encaissement** ; empreinte et empreinte précédente ; raison (texte libre d'une correction) ; clé d'idempotence (unique si présente).
- **Cycle de vie** : en attente → réglée (numéro, heure, totaux et empreinte posés ensemble, sous verrou) ; en attente → annulée (paiement refusé ; pas de numéro, pas de retour). Une vente réglée **refuse toute écriture** applicative.
- **Règles** : au moins un article sauf pour « vidage de carte » et « correction » ; **deux égalités** contrôlées avant encaissement et à chaque vérification : (1) Σ règlements = Σ totaux catalogue des articles ; (2) Σ règlements hors moyen « offert » = Σ nets vendus. Le point de vente et la vente liée sont dans l'empreinte (suppression interdite), le client/opérateur/carte non (suppression d'un compte possible).
- **Usage « ticket en attente »** : une vente EN_ATTENTE sert de panier mis en pause, d'addition de table ou d'addition partagée. Elle peut être **supprimée physiquement** tant qu'elle n'est pas réglée.

#### Ligne d'article (`LigneArticle`)
- **Attributs** : identifiant ; horodatage ; réf. **tarif vendu** (instantané) ; **quantité** (décimal 6 chiffres, négative pour un avoir) ; **prix unitaire** TTC en centimes ; **taux de TVA** (décimal) ; **quantité poids/volume** saisie (g ou cl) ; **total catalogue** ; **part offerte** et sa **source** (bouton OFFRIR ou jetons) ; **part payée en jetons cadeau** ; **net TTC** ; **HT** ; **TVA** ; **coût d'achat figé** (vide si inconnu) ; **hors chiffre d'affaires** (figé à la vente : recharges, virement reçu, fidélité, écarts) ; réf. vente ; ligne d'origine d'un avoir ; réf. code promo, réservation, adhésion, réservation de ressource, paiement Stripe, point de vente, carte, portefeuille, monnaie ; identifiant de transaction (regroupe les lignes d'un même paiement pour réimpression) ; statut hérité (créée, non payée, payée, validée, annulée, remboursée, avoir, échec…) ; clé d'idempotence ; ancienne empreinte chaînée par ligne.
- **Contraintes en base** : net = catalogue − offert (toujours) ; HT + TVA = net (si rattachée à une vente) ; part en jetons entre 0 et le net, de même signe, nulle si hors CA.
- **Immutabilité** : les champs monétaires d'une ligne appartenant à une vente réglée ne peuvent plus changer (contrôle applicatif comparant à la base) ; sa suppression est refusée.

#### Instantanés catalogue (`ProductSold`, `PriceSold`)
Copie du produit (par événement pour la billetterie) et du tarif au moment de la vente : prix figé, quantité vendue, montant « don » éventuel. La ligne pointe sur l'instantané, pas sur le tarif vivant : le catalogue peut évoluer sans réécrire l'historique.

#### Remises et modificateurs
- **Part offerte** par ligne (montant en centimes, bornée par le total catalogue) + règlement de moyen « offert » pour équilibrer l'égalité (1).
- **Code promo** (`PromotionalCode`) : nom, **taux de remise** sur un produit, actif, limite d'usage ; vente en ligne uniquement.
- **Aucun modificateur / option / supplément** de caisse. Les « options générales » (cases à cocher/radio) concernent les formulaires de réservation.

#### Écart d'encaissement
Produit système « reçu en plus » / « reçu en moins », TVA 0, hors CA, quantité ±1 : absorbe la différence entre l'argent effectivement reçu (Stripe, tireuse à solde insuffisant, débit QR partiel) et la valeur des articles, pour que les égalités tiennent sans toucher au prix des articles.

### 2.2 Paiements

#### Règlement (`Reglement`)
- **Attributs** : réf. vente ; **moyen** (inconnu, offert, CB TPE, espèces, chèque, QR/NFC, virement, Stripe fédéré, Stripe direct, SEPA, Stripe récurrent, monnaie locale euro, monnaie locale cadeau, points/temps non monétaires) ; **montant signé en centimes, jamais nul** ; monnaie, carte, portefeuille (cashless) ; identifiant de transaction de portefeuille (sans clé étrangère : autre schéma) ; réf. paiement Stripe ; **référence externe** (remboursement Stripe, n° de chèque…) ; horodatage.
- **Règles** : le montant est **recopié de sa source**, jamais recalculé ; un règlement d'une vente réglée est immuable ; la part en jetons cadeau est un **vrai règlement** (dette du lieu soldée), tandis que l'« offert » ne compte que dans l'égalité (1).

#### Part des articles (`PartDesArticles`)
Lien règlement × ligne × nombre d'unités : qui a payé quelles unités dans une addition partagée. Unités encore dues = quantité de la ligne − Σ parts. Hors empreinte.

#### Paiement en ligne (`Paiement_stripe`, `Commande`)
Commande en ligne : acheteur, statut (brouillon → en attente de paiement → payée | annulée | expirée), réf. paiement Stripe et vente, code promo, dates. La vente correspondante est encaissée à la confirmation (webhook ou retour), de façon idempotente.

#### Monnaies et cashless (`fedow_core`)
- **Monnaie / actif** (`Asset`) : nom, code, **catégorie** (fiduciaire locale, cadeau locale, fiduciaire fédérée, temps, points de fidélité), portefeuille et lieu d'origine, actif/archivé, fédérations et invitations.
- **Solde** (`Token`) : portefeuille × monnaie → valeur entière.
- **Transaction** (`Transaction`) : identifiant croissant + uuid ; émetteur et récepteur (portefeuilles) ; monnaie ; **montant positif** ; **action** (genèse, création, recharge, vente, vente QR, fusion, remboursement, vidage, dépôt bancaire, virement, virement du pot central) ; carte, carte primaire ; horodatage, commentaire, métadonnées ; abonnement (type, début) ; session Stripe ; lieu ; IP ; drapeau « migré » ; empreinte individuelle **non calculée**.
- **Fédération** : lieux membres et en attente, monnaies partagées.
- **Carte NFC** (`CarteCashless`) : identifiant de puce, uuid (QR), numéro imprimé, lot de génération (lieu d'origine, génération), propriétaire (optionnel), **portefeuille éphémère** pour une carte anonyme, fusionné dans le portefeuille de l'utilisateur à la liaison.
- **Règles** : crédit/débit sous verrou de ligne sur le solde ; débit refusé si solde insuffisant ; règlement de caisse « cascade » (cartes puis complément) ; **dette du lieu** calculée par monnaie (`calculer_dette`).

### 2.3 Sessions de caisse, fond, mouvements d'espèces

- **Pas d'entité « session de caisse »** : l'ouverture enregistre seulement le responsable dans la session HTTP (`laboutik/session_caisse.py`). La période d'un Z est « depuis la fin du Z précédent ».
- **Fond de caisse** : **un seul montant pour tout le lieu** dans la configuration de caisse ; **historique** (`HistoriqueFondDeCaisse`) : ancien et nouveau montant, raison, opérateur, horodatage, et un point de vente (incohérent avec un fond global).
- **Sortie de caisse** (`SortieCaisse`) : point de vente, opérateur, horodatage, **montant total recalculé côté serveur**, **ventilation par coupure** (structure JSON), note.
- **Solde théorique du tiroir** (calculé dans le rapport, non stocké hors clôture) : fond + espèces reçues + espèces rendues (négatives) + net des corrections − sorties. **Aucune saisie de comptage ni écart enregistré.**

### 2.4 Clôtures et totaux

#### Clôture (`comptabilite.ClotureCaisse`)
- **Attributs** : **niveau** (J, H, M, A) ; **numéro séquentiel unique et partagé par tous les niveaux** ; début et fin (fin exclue) ; responsable et point de vente (informatifs, hors empreinte) ; **plage de ventes** (premier et dernier numéro) ; CA TTC, HT, TVA ; argent reçu net ; nombre de ventes ; **total perpétuel** et **nombre de ventes perpétuel** ; **rapport complet figé** (JSON de toutes les sections) ; empreinte et empreinte précédente ; date de création.
- **Contrainte** : unicité (niveau, début, fin).
- **Règles** : J glissante [fin de la J précédente, maintenant[ ; H/M/A calendaires en heure locale ; J refusée s'il n'y a aucune vente ; **filet automatique** à l'heure de fermeture + 2 h ; une **seule chaîne** pour toutes les clôtures du lieu ; l'empreinte couvre aussi l'**empreinte de la dernière vente couverte** ; continuité des J vérifiée (début = fin précédente ; première vente = dernière précédente + 1).
- **Clôture « de reprise »** : J spéciale marquant la mise en service ; le FEC est refusé avant.
- Ancienne clôture (`laboutik.ClotureCaisse`) conservée : totaux par moyen fixes (espèces, CB, cashless, chèque), « empreinte des lignes ». Héritage.

### 2.5 Catalogue

- **Catégorie** (`CategorieProduct`) : nom, icône, couleurs, ordre, **TVA par défaut**, drapeau cashless, **compte comptable**.
- **Produit** (`Product`) : nom, descriptions, TVA, publié, archivé, **catégorie d'article** (billet, adhésion, recharge, fût, ressource, badgeuse, don, QR…), **méthode de caisse** (vente, recharge euros/cadeau/temps, adhésion, retour de consigne, vidage de carte, fractionné, billet, fidélité, virement reçu), catégorie de caisse, couleurs et icône de tuile, **prix d'achat** (centimes), monnaie (articles payables en points), **consigne liée**, nominatif, quantité max par personne, « est un pass ». Sous-types par proxy (billet, pass, adhésion, ressource, caisse, fût).
- **Tarif** (`Price`) : réf. produit, nom, **prix en euros décimaux** (converti en centimes à la vente), ordre, **prix libre**, publié, **archivé** ; code TVA (non applicable, 20, 10, 8,5, 2,2 — **en doublon** du modèle TVA) ; stock (billetterie) ; **vente au poids/volume** et **contenance** ; monnaie et « non fiduciaire » ; « vendu seulement accompagné » ; adhésions obligatoires (tarif réservé) ; **paramètres d'abonnement** (durée : heure, jour, semaine, mois, 1er du mois, 365 jours, année civile, année scolaire, à vie ; récurrent ; nombre d'itérations ; engagement ; validation manuelle) ; récompense en monnaie.
- **TVA** (`Tva`) : taux unique.
- **Absents** : variantes à axes, compositions/menus, **codes-barres** (aucun champ ; le mot n'apparaît que dans l'impression), listes de prix par client ou par horaire.
- **Point de vente** (`PointDeVente`) : nom unique, icône, **comportement** (direct, adhésions, cashless, billetterie, avancé/restaurant, tireuse), service direct, affichage des prix, **moyens acceptés** (espèces, CB, chèque), commandes de table, ordre, masqué, **code journal**, produits proposés (N-N).

### 2.6 Stocks

- **Stock** (`Stock`) : 1-1 avec un produit ; quantité entière dans l'unité de base (pièce, cl, g) ; seuil d'alerte ; vente hors stock autorisée ; affichage en caisse ; actif.
- **Mouvement** (`MouvementStock`) : type (vente, réception, ajustement, offert, perte/casse, débitmètre), quantité signée, **quantité avant**, motif, ligne d'article, **clôture de rattachement**, auteur, date.
- **Règles** : décrément à la vente = quantité × contenance ; ajustement d'inventaire par écart avec le comptage ; réservation pour ventes en pause/tables ; les mouvements sont rattachés à une clôture (résumé). Pas de fournisseurs, commandes d'achat ni réceptions documentées.

### 2.7 Clients, comptes, fidélité, avoirs, cadeaux

- **Utilisateur** (`TibilletUser`) : identifiant, e-mail unique (connexion sans mot de passe), nom, téléphone, code postal, date de naissance, newsletter, **espèce** (humain, terminal, Android), **rôle de terminal** (caisse, tireuse, borne), lieux où il a acheté, **lieux qu'il administre**, droits (initier un paiement, créer un événement, gérer un financement participatif), **portefeuille** 1-1.
- **Adhésion** (`Membership`) : utilisateur, tarif, commande, monnaie associée, numéro de carte, dates (ajout, dernière/première contribution, **échéance**), itérations, valeur et moyen de contribution, coordonnées, **état** (attente de paiement, annulée, attente de validation admin, validée par l'admin, payée, validée par le système), formulaire personnalisé.
- **Avoir** : une **vente de nature AVOIR** liée à la vente d'origine, dont les lignes reprennent les montants opposés de la ligne d'origine (totale ou partielle, par quantité) ; règlements de remboursement par le moyen choisi. Pas de « bon d'avoir » réutilisable.
- **Carte cadeau** : monnaie « cadeau » créditée sur la carte NFC ; la part payée en jetons cadeau est vendue **hors TVA** et comptée au CA ; jetons perdus au vidage → produit système dédié.
- **Fidélité** : monnaie de **points** (`FID`) et monnaie **temps** (`TIM`) ; ventes en unités non monétaires (une seule unité par vente).

### 2.8 Utilisateurs, rôles, permissions

- **Responsable de caisse** (`ResponsableCaisse`) : 1-1 utilisateur ; points de vente autorisés (N-N) ; **mode gérant** (offrir, clôturer, éditer la caisse) ; **mode recharge** (créer de l'argent sur une carte : exige l'ouverture par carte NFC) ; ouverture par carte uniquement. Ancienne « carte primaire » conservée.
- Admin du lieu (lieux administrés) ; super-admin réseau. Aucun rôle personnalisable ni matrice de permissions fine.

### 2.9 Établissements, postes, périphériques

- **Lieu** (`Customers.Client`) = tenant (schéma PostgreSQL dédié) + domaines ; **configuration du lieu** (`Configuration`, singleton) : raison sociale, SIREN, n° TVA, adresse, e-mail, **fuseau horaire**, heure de fermeture, etc. ; **configuration de caisse** (`LaboutikConfiguration`) : taille de police, identifiants Sunmi chiffrés, **clé HMAC chiffrée**, fond de caisse, destinataires et périodicité des rapports, pied de ticket, perpétuel (doublon), compteur de tickets (non utilisé à l'impression), mode école (inactif), ouverture sans carte.
- **Terminal** (`Terminal`) : nom, rôle, compte terminal 1-1, imprimante, archivé ; **appairage par code PIN** (`TerminalPairingToken`) ; **TPE** (`TPEBancaire`) : type, terminal, code d'enregistrement Stripe, actif ; **imprimante** (`Printer`) : type (Sunmi cloud, interne, réseau…), largeur, n° de série, IP, active ; emplacement Stripe.
- **Borne** (`kiosk.Borne`, sous-type de terminal) et intentions de paiement ; **tireuse** (`controlvanne.TireuseBec`) : état, fût actif, débitmètre et étalonnage, réservoir, sessions RFID.

### 2.10 Restauration

- **Catégorie de table** et **table** (`Table`) : nom, catégorie, ordre, **statut** (libre, occupée, servie), **éphémère** (créée depuis la caisse), **archivée**, position sur le plan (haut/gauche).
- **Addition de table** = vente EN_ATTENTE liée à la table (prix figés, stock réservé) ; refus si « l'addition a changé depuis sa lecture » (verrou optimiste sur le total lu) ; abandon possible avec sortie de stock en perte.
- **Envoi en préparation** : imprimante choisie par **(catégorie × point de vente)** (`ImprimanteDeCategorie`, couple unique) ; impression tracée en type « commande » ; réimpression des envois.
- V1 : commande sauvegardée (ouverte, servie, payée, servie-payée, annulée) et lignes avec reste à payer / reste à servir et états de préparation (en préparation, prêt, servi, payé, annulé, offert) — plus riche que la V2 sur le suivi cuisine.

### 2.11 Paramétrage comptable

- **Compte comptable** (`CompteComptable`) : numéro, libellé, **nature** (vente cl. 7, TVA, trésorerie cl. 5, tiers, charge, produit exceptionnel, spécial), taux de TVA associé, actif.
- **Correspondance moyen → compte de trésorerie** ; **correspondance monnaie → compte** ; catégorie → compte de vente ; point de vente → **code journal**. Plan par défaut généré automatiquement.

### 2.12 Journal fiscal / audit

- **Journal des impressions** (`ImpressionLog`) : horodatage, ligne ou transaction ou clôture, opérateur, imprimante, **type** (ticket, clôture, commande, billet), **duplicata**, **format** (papier, électronique).
- **Journal des opérations** (`JournalOperation`) : type (archivage, vérification, export fiscal), horodatage, opérateur, détails JSON, empreinte.
- **Trace de correction** (`CorrectionPaiement`) : historique, sans rôle de décision.
- **Pas de JET générique** : connexions, ouverture/fermeture de caisse, changements de paramètres, de prix, de version, erreurs d'intégrité ne sont pas journalisés dans une table chaînée.

### 2.13 Diagramme (termes de notre modèle)

```mermaid
erDiagram
    LIEU ||--o{ POINT_DE_VENTE : possede
    LIEU ||--|| PARAMETRES_CAISSE : configure
    LIEU ||--o{ TERMINAL : appaire
    TERMINAL }o--o| IMPRIMANTE : utilise
    TERMINAL ||--o| TPE : pilote
    POINT_DE_VENTE }o--o{ PRODUIT : propose
    CATEGORIE ||--o{ PRODUIT : classe
    CATEGORIE }o--o| COMPTE_COMPTABLE : impute
    PRODUIT ||--o{ TARIF : decline
    PRODUIT ||--o| STOCK : suit
    STOCK ||--o{ MOUVEMENT_STOCK : journalise
    TARIF ||--o{ TARIF_VENDU : instantane
    VENTE ||--o{ LIGNE_VENTE : contient
    VENTE ||--o{ REGLEMENT : soldee_par
    VENTE }o--o| VENTE : corrige_ou_annule
    VENTE }o--o| POINT_DE_VENTE : realisee_sur
    VENTE }o--o| TABLE_SALLE : addition_de
    LIGNE_VENTE }o--|| TARIF_VENDU : reference
    LIGNE_VENTE }o--o| LIGNE_VENTE : avoir_de
    REGLEMENT ||--o{ PART_ADDITION : couvre
    PART_ADDITION }o--|| LIGNE_VENTE : unites_de
    REGLEMENT }o--o| CARTE_NFC : debite
    REGLEMENT }o--o| MONNAIE : libelle_en
    CLOTURE ||--o{ VENTE : couvre_plage
    CLOTURE }o--o| CLOTURE : chainee_a
    UTILISATEUR ||--|| PORTEFEUILLE : detient
    UTILISATEUR ||--o{ CARTE_NFC : lie
    CARTE_NFC ||--o| PORTEFEUILLE : ephemere
    PORTEFEUILLE ||--o{ SOLDE : agrege
    MONNAIE ||--o{ SOLDE : unite
    TRANSACTION_PORTEFEUILLE }o--|| MONNAIE : en
    UTILISATEUR ||--o| RESPONSABLE_CAISSE : habilite
    RESPONSABLE_CAISSE }o--o{ POINT_DE_VENTE : ouvre
    UTILISATEUR ||--o{ ADHESION : souscrit
    EVENEMENT ||--o{ RESERVATION : recoit
    RESERVATION ||--o{ BILLET : emet
    SORTIE_ESPECES }o--o| POINT_DE_VENTE : depuis
    JOURNAL_IMPRESSION }o--o| VENTE : trace
    JOURNAL_OPERATIONS }o--o| UTILISATEUR : par
```

---

## 3. Mécanismes de conformité fiscale implémentés

### 3.1 Ce qui existe

| Mécanisme | Implémentation constatée | Repère |
|---|---|---|
| Ajout seul (vente) | Garde applicative : une vente réglée, ses règlements et les champs monétaires de ses lignes refusent toute modification ; suppression d'une ligne de vente réglée refusée. | `BaseBillet/models_vente.py`, `BaseBillet/models.py` |
| Corrections | Avoir (vente AVOIR liée), correction de moyen (vente CORRECTION liée), vidage de carte (vente dédiée). Correction de moyen interdite si la vente est couverte par une J. | `services_vente.py`, `laboutik/views.py`, `laboutik/integrity.py` |
| Numérotation | Numéro de vente continu par lieu, posé à l'encaissement sous verrou consultatif ; numéro de clôture continu, partagé par J/H/M/A, sous un second verrou. | `services_vente.encaisser_vente`, `comptabilite/tasks.py` |
| Chaînage des ventes | HMAC-SHA256 sur un **JSON canonique** (clés triées, sans espace, dates en UTC, numéro de format) : en-tête de la vente, totaux, **toutes ses lignes et tous ses règlements** relus en base et triés, empreinte précédente (vente n − 1). | `laboutik/integrity.py` |
| Chaînage des clôtures | Même principe ; inclut le **rapport complet**, les perpétuels et l'empreinte de la dernière vente couverte. | `comptabilite/integrite.py` |
| Vérification | Parcours par numéro : trou, maillon cassé, empreinte fausse, égalités rompues ; vérification par plage (ancrée sur l'empreinte stockée de la vente précédente) ; continuité des J. Commandes `verify_integrity`, `verify_clotures`, `verifier_archive`. | idem + `management/commands/` |
| Clé | Clé HMAC 256 bits par lieu, **chiffrée (Fernet) dans la base du lieu**, relue en base (jamais depuis le cache). | `laboutik/models.py` |
| Clôtures | J manuelle (mode gérant) ou automatique, H/M/A automatiques, rattrapage ; rapport figé ; X = même moteur sans enregistrement. | `comptabilite/tasks.py`, `rapport.py` |
| Archive | ZIP : ventes, articles, règlements, clôtures (rapport en JSON canonique), impressions, sorties, historique du fond (CSV « ; » UTF-8 BOM + JSON complet) + métadonnées (identité, SIREN, TVA, période, compteurs) + fichier d'empreintes HMAC par fichier et global ; période ≤ 365 jours ; journalisée. Notice fiscale générée. | `laboutik/archivage.py` |
| Duplicata | Mention sur réimpression, tracée au journal des impressions. | `laboutik/printing/` |
| Mode école | Drapeau présent, **inactif** ; mention « SIMULATION » encore codée dans le générateur ESC/POS. | `laboutik/models.py`, `printing/escpos_builder.py` |

### 3.2 Faiblesses constatées dans le code

1. **Secret symétrique stocké avec les données** : la clé HMAC est dans la même base, chiffrée par une clé du serveur. Un administrateur du serveur peut **recalculer toute la chaîne** après modification ; un contrôleur ne peut rien vérifier sans la clé. Aucune signature asymétrique, aucun horodatage externe.
2. **Immutabilité seulement applicative** : les gardes passent par la méthode d'enregistrement de l'ORM ; une mise à jour en masse ou du SQL brut les contourne (c'est assumé : « l'empreinte couvre ce cas »). Aucun déclencheur, aucun droit de base restreint.
3. **Chaîne héritée par ligne** encore alimentée : ordre par horodatage + identifiant aléatoire (ordre ambigu), séparation par origine (chaînes parallèles), et empreinte écrite par **mise à jour après insertion**. Elle utilise aussi un calcul de HT en **flottant avec arrondi bancaire** (fonction `calculer_total_ht`) — le code lui-même le signale comme faux.
4. **Journal des opérations** : pas de numéro de séquence, empreinte précédente non stockée, ordre par horodatage, empreinte posée par mise à jour ; périmètre réduit à trois types.
5. **Numérotation « max + 1 »** au lieu d'une séquence : sûre tant que le verrou consultatif est pris partout ; le numéro est global au lieu (pas par poste), ce qui **interdit le hors ligne**.
6. **Suppression physique** : ventes en attente (paniers en pause, additions abandonnées par « tout clôturer quand même ») supprimées sans trace fiscale ; **commande de remise à zéro** de production qui supprime ventes, billets, adhésions, jetons et stock.
7. **Transactions de portefeuille non chaînées** (empreinte vide) : les mouvements d'argent cashless, qui alimentent les règlements, ne sont protégés que par la chaîne des ventes, pas à la source.
8. **FEC non figé** : recalculé à chaque export avec le plan comptable **du moment** ; un changement de compte modifie rétroactivement les FEC regénérés.
9. **Doublons de vérité** : perpétuel dans la configuration et dans la clôture ; codes TVA sur le tarif et modèle TVA ; ancienne et nouvelle clôture ; compteur de tickets inutilisé.
10. **Stock** : décrément atomique mais « quantité avant » lue hors verrou (journal potentiellement faux en concurrence).
11. **V1** : aucune chaîne ; commande `remplacer_articles_vendus` qui **modifie en masse l'historique des ventes** puis relance les clôtures (recalcul des Z) — l'exact contre-exemple d'une caisse inaltérable.

---

## 4. Fonctionnalités vérifiées dans le code (V2)

| Domaine | Fonction | Repère |
|---|---|---|
| Vente | Panier, tuiles par catégorie, multi-tarifs, prix libre (minimum), vente au poids/volume | `laboutik/views.py` |
| Vente | Ventes en pause (ouvrir, reprendre, supprimer, tout supprimer) | `laboutik/services_ventes_en_pause.py` |
| Vente | OFFRIR (part offerte) en mode gérant | `services_vente.calculer_montants_article` |
| Vente | Consigne et retour de consigne | `Product.consigne_remboursee`, méthode « retour consigne » |
| Vente | Anti-double-clic / idempotence (vente et ligne) | contraintes d'unicité conditionnelles |
| Paiement | Espèces avec somme donnée et rendu, CB (saisie), chèque, virement reçu, cashless NFC multi-monnaies, QR, paiement en cascade, points/temps | `laboutik/views.py`, `fedow_core/services.py` |
| Paiement | Correction de moyen (espèces/CB/chèque) avant J, par vente CORRECTION | `laboutik/views.py` |
| Avoirs | Avoir total, avoir par ligne et quantité, remboursement par moyen | `services_vente.ecrire_la_vente_d_avoir_*` |
| Cashless | Recharge (euros, cadeau, temps), vidage de carte, fusion carte anonyme → compte, check carte, borne de recharge | `fedow_core/services.py`, `kiosk/` |
| Restauration | Plan de salle, tables éphémères, addition de table, envoi en préparation par imprimante de catégorie, réimpression | `laboutik/services_table.py` |
| Restauration | Addition partagée (par articles, montant, reste) | `laboutik/services_addition_partagee.py` |
| Tiroir | Fond de caisse + historique, sorties par coupure, solde théorique | `laboutik/views.py`, `comptabilite/rapport.py` |
| Clôtures | J/H/M/A, filet automatique, reprise, rapport figé, X | `comptabilite/tasks.py` |
| Rapports | Rapport unique : CA par moyen/taux/catégorie/origine/journal/PV, règlements, tiroir, réconciliation, offerts, annexes (avoirs, recharges, écarts, corrections), points, marge brute, détail billets/adhésions/produits, intégrité, indicateurs, habitudes cartes, opérateurs ; PDF, Excel, CSV, e-mail | `comptabilite/rapport.py` et exports |
| Comptabilité | Plan comptable par défaut, FEC 18 colonnes par J (une écriture par journal, équilibrée) | `laboutik/plan_comptable*.py`, `comptabilite/fec.py`, `ventilation.py` |
| Archivage | Archive ZIP, vérification, accès administration fiscale, export depuis la caisse | `laboutik/archivage.py`, commandes |
| Stock | Stock, alertes, mouvements, ajustement, suspension/reprise du suivi, rattachement aux clôtures | `inventaire/` |
| Billetterie | Événements, réservations (9 états), billets (créé, inactif, valide non scanné, scanné, annulé), pass multi-événements, codes promo, vente de billets en caisse | `BaseBillet/models.py` |
| Adhésions | Durées multiples, récurrence Stripe, validation manuelle, tarifs réservés aux adhérents, vente en caisse | `Price`, `Membership` |
| Postes | Appairage PIN, rôles de terminal, TPE Stripe, imprimantes Sunmi/ESC-POS | `laboutik/models.py`, `AuthBillet/models.py` |
| Tireuses | Facturation au volume, écart si solde insuffisant | `controlvanne/` |
| **Absent** | Hors ligne, codes-barres, menus/compositions, modificateurs, remises % au comptoir, titres-restaurant, balance, session par caissier, comptage avec écart, JET générique, mode école actif | — |

---

## 5. Calculs sensibles

### 5.1 Montants d'une ligne (formule unique)
1. **Total catalogue** = prix unitaire TTC (centimes) × quantité (décimale exacte), **arrondi une seule fois au centime, demi vers le haut** (pour un négatif, 0,5 s'éloigne de zéro : l'avoir est le miroir exact de la vente).
2. **Net TTC** = total catalogue − part offerte (bornée entre 0 et le catalogue, même signe).
3. **HT** = part payée en jetons cadeau (sans TVA) + arrondi demi-haut de (net − jetons) × 100 / (100 + taux).
4. **TVA** = net − HT (toujours par différence : HT + TVA = net garanti).
5. **Coût d'achat** = quantité × prix d'achat, arrondi ; vide si prix d'achat inconnu.
Garde de types : centimes en entiers uniquement, quantité et taux en décimaux exacts — **un flottant est refusé**.

### 5.2 TVA : par ligne, prix TTC
Les prix sont **TTC** ; la TVA est calculée **par ligne** puis sommée (vente, puis clôture par taux). Il n'y a pas de recalcul de la TVA sur le total par taux : la somme des TVA de lignes peut différer de quelques centimes d'une TVA recalculée sur le total HT par taux. Le choix est cohérent et figé, mais doit être documenté.

### 5.3 Remises
Seulement par **montant offert** sur la ligne, réduisant le net (et donc la base de TVA), avec un règlement « offert » qui équilibre le total catalogue. Pas de remise proportionnelle au comptoir, pas de remise sur le total à ventiler entre taux.

### 5.4 Rendu de monnaie
Somme donnée (centimes, saisie convertie **via un flottant** puis arrondie) ; si elle couvre le total, rendu = somme donnée − total ; le règlement enregistré est le **total**, pas la somme donnée ; le rendu n'est **pas** stocké comme règlement négatif (il est affiché, converti en euros par division flottante). Les espèces rendues au sens du tiroir sont les règlements négatifs (avoirs, vidages).

### 5.5 Totaux de clôture
- CA TTC/HT/TVA = sommes des lignes **dans le CA** (hors recharges, écarts, virements) des ventes réglées dont l'**heure d'encaissement** tombe dans [début, fin[.
- Argent reçu = tout l'argent entré − sorti (règlements monétaires).
- Perpétuel = perpétuel de la dernière J + CA TTC de la J (J seulement).
- J figée en trois temps : borne de fin fixée sous le verrou des ventes (toute vente postérieure aura une heure plus tardive), rapport calculé **sans verrou**, puis numérotation/chaînage sous le verrou des clôtures avec abandon si une autre J est apparue entre-temps.

### 5.6 Pièges observés
- Arrondi bancaire du langage utilisé à la place du demi-haut (ancienne fonction HT).
- Conversion des tarifs stockés en **euros décimaux** vers les centimes à chaque lecture.
- Quantités à 6 décimales réparties sur plusieurs moyens : risque de troncature (le code arrondit explicitement).
- Normalisation des décimaux dans le message haché (nombre fixe de décimales) indispensable pour qu'une valeur lue en base et en mémoire donne la même empreinte.
- Cache de configuration contenant une **clé différente** de la base → empreintes invérifiables (d'où la relecture forcée).
- Périmètres de rapport longtemps définis par origine de vente → oublis (tireuse, chèque, remboursements) ; résolu par un moteur unique lisant ventes réglées + règlements.
- Date comptable d'une J à cheval sur minuit : rattachée au jour de début de service.

---

## 6. Enseignements pour notre modèle

### 6.1 À reprendre (concepts)
- **Vente / Ligne / Règlement** en centimes entiers avec les **deux égalités** (règlements = catalogue ; règlements hors offert = net) vérifiées à l'encaissement **et** à la vérification ; contraintes de base « net = catalogue − offert » et « HT + TVA = net ».
- **Formule d'argent unique** : arrondi demi-haut une seule fois par ligne, TVA par différence, refus des flottants à l'entrée.
- **Statuts brouillon → réglée** : le numéro et l'empreinte ne sont posés qu'à la validation ; les paniers/additions restent hors chaîne. Chez nous : brouillons dans un espace **non fiscal** distinct, et événement JET pour toute suppression de brouillon contenant des lignes.
- **Corrections comme nouvelles pièces** (avoir, correction de moyen, vidage) liées à l'original ; correction de moyen bloquée après clôture J.
- **Message canonique versionné** (champ « format ») couvrant en-tête + lignes + règlements triés ; clôture couvrant l'empreinte de la dernière pièce et le rapport intégral figé.
- **Clôture en trois temps** (borne sous verrou court, calcul sans verrou, enregistrement sous verrou des clôtures) ; **filet automatique** après l'heure de fermeture ; continuité J vérifiée (bornes et plage de numéros).
- **Instantanés de tarif vendu** ; tarifs **archivés** et non supprimés ; méthode de vente figée.
- **Écart d'encaissement** comme article système hors CA plutôt que de fausser un prix.
- **Une seule unité monétaire par vente** ; monnaies non monétaires (points, temps) hors CA mais tracées.
- **Plan comptable** : compte par taux, par moyen **et par monnaie**, journal par point de vente ; FEC par J équilibré.
- **Moteur de rapport unique** pour X, Z, exports et e-mails.
- Sortie d'espèces par coupures, historique du fond, verrou optimiste « l'addition a changé ».

### 6.2 À éviter
- Clé **symétrique** stockée avec les données → chez nous double signature **ML-DSA-87 + ECDSA P-384** avec clés hors base (TECH crypto, ADR 0001), hachage **SHA-512**, vérification par tiers avec la clé publique.
- Immutabilité purement applicative → ajouter droits restreints et déclencheurs refusant UPDATE/DELETE sur les tables fiscales.
- Numéro « max + 1 » global → séquence **par poste** (`<etablissement>-<poste>-<sequence>`), compatible hors ligne.
- Chaînes ordonnées par horodatage, empreintes posées par mise à jour, empreinte précédente non stockée.
- Plusieurs chaînes héritées en parallèle et doublons de vérité (perpétuel, TVA, clôtures).
- FEC recalculé avec le plan du moment → **figer** les écritures (ou la version du plan) dans la clôture.
- Toute commande de suppression/remise à zéro en production ; modification en masse de l'historique (V1).
- Transactions de portefeuille non chaînées : si nous faisons du cashless, ses mouvements sont des enregistrements fiscaux chaînés et signés.
- Saisie monétaire via flottant (somme donnée) ; prix catalogue en euros décimaux.
- JET limité à quelques opérations.

### 6.3 Idées
- Champ **« hors chiffre d'affaires » figé** sur la ligne (recharges, écarts) plutôt que déduit du produit au moment du rapport.
- Part payée en **jetons cadeau** distincte de l'offert (sémantique fiscale différente : dette soldée vs gratuité).
- Imprimante de préparation par **(catégorie × point de vente)**.
- Clôture « de reprise » marquant la mise en service et bornant les exports.
- Règle « une J couvre une vente si son numéro ≤ dernier numéro couvert » pour décider des corrections autorisées.
- Responsable de caisse avec droits portés par le compte (pas par la carte) et ouverture par badge obligatoire pour les rôles sensibles (recharge).
