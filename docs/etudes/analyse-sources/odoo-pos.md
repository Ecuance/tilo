# Analyse du code source : Odoo Point of Sale 19.0 (Community) et l10n_fr_pos_cert

> Date : 2026-12-18. Analyse **en lecture seule** du code source cloné dans `references/odoo/` (démarche clean room).
> Aucun code, aucune requête SQL, aucun texte ni commentaire du projet n'est reproduit : les entités, règles et algorithmes sont **décrits avec nos propres mots**. Les chemins de fichiers et les noms de modèles Odoo sont cités seulement comme repères. Licence du projet analysé : LGPL-3.0.
>
> Ce document **complète et corrige** l'étude fonctionnelle `docs/etudes/solutions-existantes/odoo-pos.md` (faite à partir de la documentation publique). Les corrections sont signalées par **[CORRECTION]**. Les points non vérifiables dans le clone sont marqués **[hors clone]**.

---

## 1. Cartographie du code

### 1.1 Version analysée

| Élément | Valeur |
|---|---|
| Dépôt | https://github.com/odoo/odoo, branche `19.0` |
| Commit | `e04063256e48b43757916eb05dc9dbdfa912f78b` (voir `references/README.md`) |
| Mode de clone | Partiel et clairsemé (sparse) : seuls les modules POS et la localisation française sont présents |
| Absents du clone | `account` (moteur de taxes, écritures, arrondis de TVA), `loyalty` (programmes, cartes), `product`, `stock`, `hr`, `sale`, `payment`. Leur comportement n'est connu ici qu'à travers les appels faits par les modules POS **[hors clone]** |

### 1.2 Modules et rôle

| Module (sous `references/odoo/addons/`) | Rôle | Où regarder |
|---|---|---|
| `point_of_sale` | Cœur : configuration de caisse, sessions, commandes, lignes, paiements, moyens de paiement, catégories, combos, préréglages (sur place / à emporter), imprimantes, contrôle de caisse, écritures de clôture de session, rapport des ventes | `models/pos_order.py` (≈2100 lignes), `models/pos_session.py` (≈2000), `models/pos_config.py` (≈1300), `models/pos_payment*.py`, `models/report_sale_details.py` |
| `point_of_sale` (client JS) | Application monopage OWL : écrans, calcul des prix côté client, file de synchronisation, stockage IndexedDB, numérotation par appareil | `static/src/app/services/pos_store.js` (≈3300 lignes), `static/src/app/services/data_service.js`, `static/src/app/models/` (modèles miroirs), `static/src/app/models/accounting/` (calcul des prix), `static/src/app/models/utils/indexed_db.js`, `static/src/app/utils/devices_identifier_sequence.js` |
| `l10n_fr_pos_cert` | Conformité CGI 286 I 3° bis : chaînage des commandes, blocage des modifications, clôtures périodiques, rapport d'intégrité | `models/pos.py`, `models/account_closing.py`, `models/res_company.py`, `models/account_fiscal_position.py`, `report/pos_hash_integrity.py`, `data/account_sale_closure_cron.xml`, `static/src/` |
| `l10n_fr` | Détection « société française » (liste de codes pays France + DOM-TOM), séquence sans trou des clôtures | `models/res_company.py` |
| `pos_restaurant` | Plans de salle, tables (regroupement), couverts, « courses » (envoi par service en cuisine), addition, partage d'addition, pourboire après paiement | `models/pos_restaurant.py`, `models/restaurant_order_course.py`, `static/src/app/screens/split_bill_screen`, `floor_screen` |
| `pos_hr` | Connexion des employés (badge, code PIN), trois niveaux de rôle par caisse | `models/hr_employee.py`, `models/pos_config.py`, `static/src/app/` |
| `pos_loyalty` | Fidélité, coupons, promotions, codes promo, cartes cadeaux, porte-monnaie électronique (eWallet) appliqués dans la caisse | `models/pos_order.py`, `models/loyalty_card.py`, `static/src/app/models/pos_order.js` |
| `pos_discount` | Remise globale sur la commande via un article « remise » | `models/pos_config.py` |
| `pos_self_order` | Bornes et commande à table par QR code (mode kiosque / mobile) | `models/pos_config.py` |
| `pos_sale` | Reprise de devis/commandes clients ERP, acomptes | `models/pos_order.py`, `models/sale_order.py` |
| `pos_online_payment` | Paiement en ligne d'une commande POS (QR, lien) | `models/pos_payment_method.py`, `models/pos_order.py` |

### 1.3 Architecture d'exécution (constatée)

- **Serveur** Python (ORM) + PostgreSQL : source de vérité ; les contraintes métier sont dans des surcharges de création/écriture/suppression de l'ORM (aucune contrainte en base pour l'inaltérabilité).
- **Client** navigateur : au chargement, la session télécharge les données de référence (mécanisme de chargement générique `pos.load.mixin` : chaque modèle déclare son domaine et ses champs) ; les commandes, lignes et paiements sont des modèles « dynamiques » conservés dans IndexedDB.
- **Synchronisation** : un appel RPC (`sync_from_ui`) par commande ; notifications temps réel par bus (`pos.bus.mixin`) pour les autres terminaux de la même caisse et les caisses « de confiance ».

---

## 2. Modèle de données conceptuel extrait du code

Les noms entre parenthèses sont les modèles Odoo de référence. Les types sont conceptuels.

### 2.1 Vente : commande (ticket) et lignes

**Commande** (`pos.order`, `point_of_sale/models/pos_order.py`)

| Attribut conceptuel | Type | Rôle |
|---|---|---|
| identifiant universel | UUID texte | Généré par le client à la création ; clé d'idempotence de la synchronisation (une commande renvoyée avec le même UUID met à jour le brouillon existant, une commande déjà payée est ignorée) |
| référence de ticket | texte | Format « 2 chiffres de l'année + identifiant d'appareil – identifiant de caisse – numéro sur 6 chiffres » ; calculée **côté client** |
| numéro court de suivi | texte | Numéro d'appel (identifiant d'appareil + 3 derniers chiffres du numéro), pour l'affichage client et la cuisine |
| nom | texte | Attribué **seulement au passage à « payée »** : préfixe de séquence ou nom de la caisse + dernière partie de la référence ; suffixe « REFUND » pour un remboursement |
| numéro de séquence | entier | Tiré d'une séquence sans trou par caisse, à la création côté serveur |
| date de commande | horodatage | Date du client ; remplacée par l'heure serveur uniquement pour la commande « en cours » au moment de la synchronisation |
| état | énumération | brouillon → payée → comptabilisée (« done ») ; brouillon → annulée |
| caissier (utilisateur), employé (pos_hr) | réf. | Auteur de la vente |
| client | réf. optionnelle | Partenaire |
| session, caisse, société, devise, taux de change | réf. | Rattachement |
| liste de prix, position fiscale, préréglage | réf. | Contexte de prix et de TVA (sur place / à emporter) |
| montant TTC, montant de taxe, montant payé, montant rendu, écart payé − total | décimal (flottant en base) | Totaux ; **envoyés par le client** puis partiellement recalculés |
| remboursement ? | booléen | Marque un ticket de retour |
| nombre d'impressions | entier | Compteur incrémenté à chaque impression du ticket |
| à facturer, facture liée, statut de facturation | | Lien comptable |
| pourboire, pourboire déjà saisi | | Restaurant |
| notes client / interne, dernier état envoyé en préparation | texte / JSON | Envoi cuisine |
| a une ligne supprimée, édité | booléens | Suivi optionnel des modifications |
| code ticket (5 caractères) | texte | Permet au client de demander une facture via le portail |
| origine | énumération | caisse, borne, en ligne |
| **Ajouts FR** : empreinte, numéro de séquence d'inaltérabilité, commande précédente, version logicielle | texte / entier / réf. / texte | Voir §3 |

**Ligne de commande** (`pos.order.line`)

| Attribut | Type | Rôle |
|---|---|---|
| UUID, libellé de ligne (séquence par caisse) | texte | Identité |
| article (variante), libellé complet figé, valeurs d'attributs choisies, valeurs personnalisées | réf. / texte | Ce qui est vendu ; le libellé complet est **figé** dans la ligne |
| quantité | décimal | Négative pour un retour |
| prix unitaire | décimal (flottant sans précision imposée) | Prix saisi ou calculé |
| type de prix | énumération : d'origine, manuel, automatique | Permet d'imprimer l'ancien prix barré quand le prix a été modifié à la main (ajout FR) |
| supplément de prix (attributs) | décimal | |
| remise | pourcentage | Remise ligne |
| motif de remise | texte | **Inclus dans l'empreinte FR** |
| taxes, taxes après position fiscale | N-N | Les secondes sont **calculées à la volée** (non stockées) |
| sous-total HT, sous-total TTC | décimal | Résultat du moteur de taxes |
| ligne parente / lignes enfants, élément de combo | réf. | Menus/compositions |
| ligne remboursée / lignes de remboursement, quantité déjà remboursée | réf. / calculé | Chaînage des retours ligne à ligne |
| lots / numéros de série | 1-N | Traçabilité stock |
| note produit, note client | texte | Cuisine |
| coût total, marge | décimal | Analyse |
| données fiscales supplémentaires | JSON | Taxes particulières |
| course (restaurant) | réf. | Service d'envoi en cuisine |
| ligne de récompense, coupon, récompense, points consommés (fidélité) | | `pos_loyalty` |

**Règles d'intégrité constatées**
- Suppression d'une commande autorisée seulement à l'état brouillon ou annulée ; suppression de lignes idem.
- Retour d'état interdit : une commande payée/comptabilisée/facturée ne peut pas revenir en brouillon.
- Une commande ne peut rembourser que des articles d'**une seule** commande d'origine ; on ne peut pas rembourser plus que la quantité restante.
- Montant payé inférieur au total sur une commande payée : refus. Supérieur : simple avertissement journalisé.
- Paiements non modifiables après impression du ticket (sauf annulation de transaction TPE) ; en France, la modification de paiement est **masquée côté client** et le champ est en lecture seule dans le back-office.

**Cycle de vie** : brouillon (panier ou table ouverte, éventuellement synchronisé pour le partage entre terminaux) → payée (réception du dernier paiement, attribution du nom, et en France de l'empreinte) → comptabilisée (à la clôture de session, écritures générées) ; ou brouillon → annulée (puis supprimable).

**Remise globale** (`pos_discount`) : pas d'entité dédiée ; ajout d'une ligne d'un article « remise » à prix négatif, ventilée par jeu de taxes.

**Modificateurs** : attributs d'article (valeurs avec supplément), valeurs personnalisées texte, articles optionnels proposés, notes prédéfinies (`pos.note`).

### 2.2 Paiements

**Paiement** (`pos.payment`) : UUID, commande (obligatoire, suppression en cascade), montant, moyen de paiement, date, session (stockée), indicateur « rendu monnaie », données TPE (type et marque de carte, 4 derniers chiffres, titulaire, référence de transaction, code d'autorisation, banque émettrice, statut, ticket TPE), écriture comptable liée (paiements ventilés par client).

**Moyen de paiement** (`pos.payment.method`) : nom, ordre, type calculé (espèces / banque / compte client « payer plus tard » / en ligne), journal, compte d'attente, compte client, « identifier le client » (ventilation par client), terminal intégré (liste extensible), QR code de virement, image, actif, caisses autorisées.

**Règles** :
- Le **rendu monnaie** n'est pas seulement un champ de la commande : à la synchronisation, le serveur crée un **paiement négatif** sur le premier moyen « espèces » de la session, marqué « rendu ».
- Le montant payé est recalculé par le serveur à partir des paiements (le client n'est pas cru sur ce point).
- Des paiements peuvent être **supprimés** (nettoyage des paiements, suppression des paiements des brouillons retirés).

### 2.3 Sessions de caisse, fond et mouvements d'espèces

**Session** (`pos.session`, `point_of_sale/models/pos_session.py`)

| Attribut | Rôle |
|---|---|
| nom | Séquence de session (préfixée du nom de caisse) attribuée à l'ouverture |
| caisse, société, responsable, devise | Rattachement |
| état | contrôle d'ouverture → en cours → contrôle de fermeture → fermée et comptabilisée |
| ouverture / fermeture | horodatages |
| notes d'ouverture / de fermeture | texte |
| fond de caisse initial | pré-rempli avec le **montant compté** à la fermeture de la session précédente ; l'écart à l'ouverture est journalisé dans le fil de discussion |
| solde théorique final | fond initial + paiements espèces + mouvements d'espèces |
| solde compté final, écart | saisis à la fermeture |
| « session de secours » | créée pour recevoir des commandes d'une session déjà fermée |
| écriture comptable de clôture, paiements bancaires agrégés | lien comptable |
| mise à jour du stock à la clôture | option (sinon temps réel) |

**Mouvement d'espèces** : pas d'entité POS propre ; ce sont des lignes de relevé bancaire comptable (`account.bank.statement.line`) rattachées à la session, avec motif, sens (entrée/sortie), partenaire, employé (pos_hr). **Elles sont supprimables** par un utilisateur ayant le droit dédié ; la suppression est seulement mentionnée dans le fil de discussion de la session.

**Coupures** (`pos.bill`) : valeurs faciales de pièces et billets proposées pour le comptage, par caisse.

**Règles** :
- Une seule session non fermée (hors secours) par caisse.
- Pas d'ouverture avant la date de verrouillage comptable.
- Fermeture refusée s'il reste des brouillons du jour (les commandes programmées à une date future sont détachées de la session).
- Écart de caisse maximal autorisé paramétrable ; au-delà, fermeture réservée au responsable ; l'écart est passé en compte de profits/pertes.
- La fermeture génère les écritures comptables de la session (ventes par compte et taxe, paiements par moyen, rapprochements).

### 2.4 Clôtures et totaux

- **Clôture de session** : comptable (écritures), pas fiscale. Le « rapport des ventes » (`report_sale_details.py`) agrège par période/caisse/session : articles vendus, remboursements, taxes par taux (base et montant), paiements par moyen, remises, factures, comptage espèces.
- **Clôture fiscale périodique** (`account.sale.closing`, `l10n_fr_pos_cert/models/account_closing.py`) : société, fréquence (journalière, mensuelle, annuelle), date de début, date de fin, **total de la période**, **grand total cumulé**, numéro de séquence (séquence sans trou de la société), dernière commande incluse, « empreinte de la dernière commande », devise. Écriture et suppression interdites au niveau ORM. Détails et faiblesses au §3.

### 2.5 Catalogue

| Entité | Points clés constatés |
|---|---|
| Modèle d'article / variante (`product.template` / `product.product`, extensions POS) | disponible en caisse, à peser (balance), catégories POS (N-N), description publique, articles optionnels, couleur, ordre d'affichage ; variantes par attributs **[modèle de base hors clone]** |
| Catégorie POS (`pos.category`) | arborescence (parent/enfants), ordre, image, couleur, **plage horaire de disponibilité** (borne/en ligne) |
| Attributs (valeurs avec supplément de prix) | création de variante « toujours » ou « dynamique/jamais » ; valeurs personnalisées texte |
| Combo / menu (`product.combo`, `product.combo.item`) | un combo = un groupe de choix avec **prix de base**, quantité maximale et quantité gratuite ; un élément = un article + supplément ; un article « menu » référence plusieurs combos |
| Taxes (`account.tax`) | prix TTC ou HT selon la taxe, taxes groupées, montant fixe possible **[moteur hors clone]** |
| Position fiscale (`account.fiscal.position`) | correspondance taxe → taxe (et compte → compte) ; sert notamment à la TVA sur place / à emporter ; en France, une position fiscale utilisée ne peut plus voir ses taxes modifiées (il faut l'archiver et en créer une autre) |
| Préréglage (`pos.preset`) | « sur place », « à emporter », « livraison » : liste de prix + position fiscale + identification requise (aucune/nom/adresse) + mode retour (quantités négatives) + créneaux horaires avec capacité |
| Liste de prix (`product.pricelist`) | règles par article/catégorie/quantité/dates **[hors clone]** ; chargées par caisse |
| Codes-barres | nomenclature par société avec nomenclature de secours par caisse ; règles (poids, prix, client, employé, coupon) (`barcode_rule.py`) |
| Unités de mesure | quantité décimale, unité de l'article reprise sur la ligne |
| Notes prédéfinies (`pos.note`) | pour la cuisine |

### 2.6 Stocks

Livraisons générées par commande (temps réel) ou en fin de session ; option « expédier plus tard » avec date d'expédition et politique (en une fois / au fur et à mesure) ; lots et numéros de série par ligne ; calcul du coût (FIFO/moyen) pour la marge (`stock_picking.py`). Le stock relève de l'ERP **[hors clone]**.

### 2.7 Clients, comptes, fidélité, avoirs, cartes cadeaux

- **Client** (`res.partner`) : adresse, courriels de facturation, position fiscale propre, liste de prix propre, nombre de commandes, code-barres.
- **Compte client** : moyen de paiement « payer plus tard » (créance).
- **Avoir** : pas d'avoir « ticket » en caisse ; un retour est une **commande négative** liée ligne à ligne à l'originale ; si l'originale était facturée, le retour est facturé (avoir comptable).
- **Fidélité** (`pos_loyalty`, modèles `loyalty.*` hors clone) : programmes de type fidélité (points), coupons, promotion, achetez X obtenez Y, coupons pour la prochaine commande, code promo, **carte cadeau**, **eWallet**. Carte (`loyalty.card`) : code, points/solde, client, commande POS d'origine. Ligne de récompense : récompense, coupon, code d'identification, points consommés.
- **Constat important** : cartes cadeaux et eWallet utilisés en paiement sont modélisés comme des **lignes de récompense négatives ventilées par taxe** (et non comme un moyen de paiement). Voir les pièges au §5.

### 2.8 Utilisateurs, rôles, permissions

- Groupes ERP « utilisateur POS » / « responsable POS ».
- `pos_hr` : employés autorisés par caisse en **trois listes** : minimal, de base (caissier), avancé (responsable) ; un administrateur ERP est responsable de fait. Le rôle « minimal » ne peut pas saisir de quantité négative ; seul le responsable voit les entrées/sorties d'espèces ; certaines actions de fermeture sont réservées.
- Connexion par badge ou code PIN : **les codes sont envoyés au client sous forme d'empreinte SHA-1 sans sel** (`pos_hr/models/hr_employee.py`), donc un PIN de 4 chiffres se retrouve instantanément à partir des données locales.
- Options de caisse : modification de prix réservée aux responsables, remises de ligne autorisées ou non, marges visibles ou non.

### 2.9 Établissements, postes, caisses

- **Société** : entité juridique ; son pays déclenche le mode France.
- **Caisse** (`pos.config`) : configuration d'un point de vente. Pas d'entité « établissement » distincte : l'entrepôt sert de rattachement physique.
- Plusieurs **appareils** peuvent partager une caisse : chaque navigateur reçoit un **identifiant d'appareil** (séquence par caisse) conservé en stockage local.
- **Caisses de confiance** : caisses qui partagent leurs commandes payées et leurs notifications.
- Séquences créées par caisse : commandes, commandes back-office/borne, lignes, appareils (toutes « sans trou » au sens de la base).

### 2.10 Restauration

- **Salle** (`restaurant.floor`) : nom, caisses, image/couleur de fond, ordre, actif.
- **Table** (`restaurant.table`) : salle, numéro, forme, position, dimensions, nombre de places, couleur, **table parente** (regroupement), active.
- Commande : table, nombre de couverts, **courses** (`restaurant.order.course` : rang, « envoyée » + date d'envoi, lignes).
- Envoi en cuisine : le client calcule le **différentiel** entre l'état actuel et le dernier état envoyé (stocké en JSON dans la commande) et l'imprime par catégories sur les imprimantes de préparation (`pos.printer` : type Epson ePOS ou IoT, catégories imprimées).
- Addition imprimable avant paiement, partage d'addition (création de commandes filles), pourboire après paiement (ajustement de l'autorisation TPE).

### 2.11 Paramétrage

Concentré dans la caisse (`pos.config`, plus de 100 champs) : affichage TTC/HT, impression automatique, en-tête/pied de ticket, ticket « sans prix » (cadeau), contrôle de caisse, écart maximal, arrondi espèces (méthode et option « espèces seulement »), pourboires, remises, préréglages, catégories limitées, imprimantes, afficheur client, paiement rapide, suivi des modifications de commandes (désactivé par défaut), etc.

### 2.12 Journal fiscal / audit

- **Pas de JET** : aucun modèle d'événements techniques. La traçabilité passe par le **fil de discussion** générique (`mail.thread`) des sessions et commandes : écart à l'ouverture et à la fermeture, ouverture du tiroir, suppression de mouvement d'espèces, changements de paiements, quantités réduites et lignes supprimées (si le suivi est activé). Ces messages sont **modifiables et supprimables** comme tout message de l'ERP, non chaînés, non signés.
- Les journaux techniques (fichier de log serveur) tracent la synchronisation et l'empreinte calculée.

### 2.13 Diagramme entité-association (nos propres termes)

```mermaid
erDiagram
    SOCIETE ||--o{ CAISSE : possede
    SOCIETE ||--o{ CLOTURE_PERIODIQUE : produit
    CAISSE ||--o{ APPAREIL : identifie
    CAISSE ||--o{ SESSION : ouvre
    CAISSE }o--o{ MOYEN_PAIEMENT : accepte
    CAISSE }o--o{ PREREGLAGE : propose
    CAISSE }o--o{ IMPRIMANTE_PREPARATION : utilise
    CAISSE }o--o{ SALLE : sert
    SALLE ||--o{ TABLE_RESTO : contient
    TABLE_RESTO |o--o{ TABLE_RESTO : regroupe
    SESSION ||--o{ COMMANDE : contient
    SESSION ||--o{ MOUVEMENT_ESPECES : enregistre
    SESSION |o--|| ECRITURE_CLOTURE_SESSION : genere
    COMMANDE ||--|{ LIGNE : comporte
    COMMANDE ||--o{ PAIEMENT : reglee_par
    COMMANDE |o--o| COMMANDE : precede_chaine_FR
    COMMANDE }o--o| CLIENT : pour
    COMMANDE }o--o| TABLE_RESTO : servie_a
    COMMANDE ||--o{ COURSE : envoie
    COMMANDE }o--|| PREREGLAGE : selon
    COMMANDE }o--|| POSITION_FISCALE : applique
    COMMANDE }o--|| LISTE_PRIX : tarifee_par
    LIGNE }o--|| ARTICLE_VARIANTE : vend
    LIGNE |o--o{ LIGNE : compose_menu
    LIGNE |o--o{ LIGNE : rembourse
    LIGNE }o--o{ TAXE : soumise_a
    LIGNE }o--o| COURSE : appartient
    LIGNE }o--o| CARTE_FIDELITE : consomme
    PAIEMENT }o--|| MOYEN_PAIEMENT : via
    ARTICLE_VARIANTE }o--o{ CATEGORIE_CAISSE : classe
    ARTICLE_VARIANTE }o--o{ COMBO : propose_menu
    COMBO ||--|{ ELEMENT_COMBO : offre
    ELEMENT_COMBO }o--|| ARTICLE_VARIANTE : designe
    POSITION_FISCALE ||--o{ CORRESPONDANCE_TAXE : mappe
    CLOTURE_PERIODIQUE }o--o| COMMANDE : derniere_incluse
    CARTE_FIDELITE }o--o| CLIENT : detenue_par
```

---

## 3. Conformité fiscale réellement implémentée (l10n_fr_pos_cert)

### 3.1 Activation

Le mode « comptabilité inaltérable » est actif si la société a un pays dans la liste France + DOM-TOM (`l10n_fr/models/res_company.py`). Aucune option pour le désactiver, mais **un changement du pays de la société le désactive** (l'empreinte cesse d'être calculée). Le module est installé automatiquement avec la localisation française.

### 3.2 Chaînage des commandes

- **Moment** : au passage à l'état « payée » (ou « comptabilisée »), **côté serveur**, dans la surcharge d'écriture de la commande. Une commande émise hors ligne n'a donc **ni numéro sécurisé ni empreinte** tant qu'elle n'est pas synchronisée ; le ticket imprimé hors ligne ne porte pas d'empreinte (le gabarit ne l'affiche que si elle existe).
- **Numéro sécurisé** : séquence sans trou **par société** (pas par caisse ni par appareil), attribuée dans l'ordre d'arrivée au serveur, pas dans l'ordre de vente.
- **Commande précédente** : la commande payée de la même société dont le numéro sécurisé vaut n − 1 (champ calculé et stocké).
- **Algorithme** : empreinte = SHA-256 (hexadécimal) de la concaténation textuelle « empreinte précédente + chaîne à hacher » ; la première commande part d'une empreinte précédente vide.
- **Chaîne à hacher** : objet JSON trié par clé, ASCII, sans espaces, construit à partir de :
  - champs de la commande : date, utilisateur, **identifiants** des lignes, **identifiants** des paiements, liste de prix, session, référence de ticket, journal de vente, position fiscale, et version logicielle (depuis la 17.4 ; avant, le client figurait à la place de la version) ;
  - pour chaque ligne (clé préfixée par l'identifiant technique de la ligne) : motif de remise, article, quantité, prix unitaire, remise, taxes, taxes après position fiscale ;
  - chaque valeur est la **représentation textuelle Python** de la valeur (flottants, listes d'identifiants triées selon l'ordre par défaut du modèle).
- **Version** : la version Odoo est inscrite dans chaque commande à sa création.

### 3.3 Blocages (inaltérabilité applicative)

- Commande payée/comptabilisée : écriture refusée sur les champs hachés ; réécriture de l'empreinte ou du numéro sécurisé refusée ; suppression refusée.
- Ligne : écriture des champs hachés refusée **seulement si la commande est comptabilisée ou facturée** (pas à l'état « payée »).
- Position fiscale : modification des correspondances de taxes refusée si elle a servi.
- Clôture périodique : écriture et suppression refusées.
- Paiements : non modifiables dans l'interface en France ; **aucune protection sur le modèle paiement lui-même**.

### 3.4 Vérification

Rapport PDF « intégrité des données » (`report/pos_hash_integrity.py`) : relit toutes les commandes chaînées par numéro sécurisé croissant, recalcule chaque empreinte avec l'empreinte **stockée** de la précédente, liste les commandes corrompues, affiche la première et la dernière commande (date, empreinte, nom). Pas d'outil externe ; pas de contrôle explicite de continuité de la séquence.

### 3.5 Clôtures périodiques

- Trois tâches planifiées (journalière, mensuelle, tous les 12 mois) créent une clôture par société française.
- **[CORRECTION]** Le total est la **somme des totaux TTC des commandes POS** payées/comptabilisées de la société postérieures à la dernière commande de la clôture précédente de même fréquence (ou, la première fois, depuis 24 h / 1 mois / 1 an avant l'exécution). L'étude existante indiquait un calcul sur les écritures des journaux de ventes : une méthode de requête sur les écritures existe dans le fichier mais **n'est pas appelée**.
- Grand total = grand total de la clôture précédente de même fréquence + total de la période. Il existe donc **trois grands totaux indépendants** (un par fréquence).
- Les périodes sont « glissantes » à partir de l'heure d'exécution de la tâche (24 h, 1 mois, 12 mois), pas des jours, mois ou exercices calendaires.

### 3.6 Session de plus de 24 h

- **[CORRECTION]** La vérification serveur de la durée de session est **neutralisée** (la méthode de contrôle répond toujours « conforme »). Seul le client affiche, à l'ouverture de l'interface, la fenêtre de fermeture si la session a plus de 24 h et empêche de l'annuler ; rien n'empêche côté serveur de continuer à vendre dans une vieille session.

### 3.7 Ce qui n'existe pas dans le code

- **Aucune signature** (ni clé secrète, ni signature asymétrique) : la chaîne est recalculable par quiconque a accès à la base.
- **Aucune archive fiscale** (export figé, scellé, horodaté) ; pas de format d'export de contrôle.
- **Aucun JET** (voir §2.12).
- **Aucun mode école / formation** : recherche négative dans tout le code POS.
- **Aucune mention « DUPLICATA »** : la réimpression incrémente seulement un compteur d'impressions ; le ticket réimprimé est identique à l'original.
- Aucun chaînage des clôtures, des paiements, des mouvements d'espèces ni des sessions.

### 3.8 Faiblesses constatées dans le code

| # | Faiblesse | Conséquence |
|---|---|---|
| F1 | Montants des paiements, moyens de paiement, montant total, montant de taxe **non hachés** (seuls les identifiants des paiements le sont) | Un paiement espèces peut être transformé en carte (ou son montant modifié) via l'ORM ou en SQL sans casser la chaîne |
| F2 | Le modèle paiement n'a aucune protection d'écriture/suppression | Idem F1, même par l'API standard |
| F3 | Valeurs hachées = identifiants techniques et représentations textuelles Python des flottants | Chaîne non reproductible hors d'Odoo (dépend des identifiants de base, de l'ordre par défaut des modèles, du formatage des flottants) ; impossible d'écrire un vérificateur indépendant fiable |
| F4 | « Taxes après position fiscale » est un champ **calculé non stocké** | L'empreinte dépend du paramétrage courant ; d'où l'interdiction de modifier une position fiscale utilisée ; toute autre évolution du paramétrage peut créer de faux positifs |
| F5 | Pas de signature ni de secret | Recalcul complet de la chaîne indétectable |
| F6 | Chaînage au serveur, dans l'ordre d'arrivée | Ticket hors ligne non sécurisé à l'émission ; l'ordre de la chaîne ne reflète pas l'ordre de vente |
| F7 | Champ « empreinte de la dernière commande » de la clôture rempli avec le **numéro de séquence** et non l'empreinte | La clôture ne scelle pas l'état de la chaîne |
| F8 | Clôture : la « dernière commande » est la plus récente **par date de commande**, alors que la reprise suivante filtre **par numéro sécurisé** | Une commande hors ligne synchronisée tard (date ancienne, numéro élevé) peut être **comptée deux fois** dans le grand total, ou des commandes peuvent être sautées |
| F9 | Clôture = un seul total TTC par société | Ni HT, ni TVA par taux, ni ventilation par caisse/établissement, ni par moyen de paiement |
| F10 | Clôtures non chaînées, non signées ; protection seulement ORM | Modifiables en SQL sans trace |
| F11 | Commande reçue pour une session fermée : rattachée silencieusement à la session ouverte de la caisse | La vente bascule dans une autre session que celle où elle a été faite |
| F12 | Brouillons (paniers, tables) supprimables avec leurs paiements, sans trace si le suivi des modifications est désactivé (défaut) | Annulations de commandes en cours non tracées |
| F13 | Numéros de ticket **réutilisés** : un numéro libéré par la suppression d'un brouillon non synchronisé est remis dans une pile et réattribué | La référence de ticket n'est pas une séquence fiable |
| F14 | Mouvements d'espèces supprimables | Fond de caisse altérable |
| F15 | Désactivation par changement de pays ; suppressions permises lors de la désinstallation du module | Contournement administratif possible |
| F16 | PIN employés en SHA-1 sans sel dans le client | Usurpation d'identité de caissier triviale |

---

## 4. Inventaire des fonctionnalités vérifiées dans le code

| Domaine | Fonctionnalité | Repère |
|---|---|---|
| Vente | Paniers multiples simultanés, notes de ligne et générales, prix manuel (option réservée responsable), remise de ligne, articles optionnels, configurateur de variantes et de combos | `static/src/app/services/pos_store.js` (ajout de ligne, combos), `components/popups/*configurator*` |
| Vente | Fusion automatique de lignes identiques | `pos_store.js` |
| Vente | Préréglages sur place / à emporter / livraison avec TVA et tarifs différents, créneaux horaires et capacité | `models/pos_preset.py` |
| Vente | Paiement rapide depuis l'écran produits | `models/pos_config.py` |
| Retour | Remboursement depuis l'historique, ligne à ligne, quantité restante contrôlée, mode retour par préréglage | `models/pos_order.py`, `static/src/app/models/pos_order_line_refund.js` |
| Paiement | Multi-paiements, rendu monnaie, arrondi espèces (global ou espèces seulement), TPE intégrés (extensible), QR code de virement, paiement en ligne, compte client | `models/pos_payment_method.py`, `models/accounting/pos_order_accounting.js`, `pos_online_payment` |
| Facturation | Facture depuis la caisse ou depuis le portail via code ticket | `models/pos_order.py` |
| Session | Ouverture avec comptage par coupures, entrées/sorties d'espèces avec motif, fermeture avec comptage, écarts par moyen, écart maximal, session de secours | `models/pos_session.py`, `components/popups/opening_control_popup`, `closing_popup`, `cash_move_popup` |
| Rapports | Rapport des ventes par période/caisse/session (articles, taxes par taux, paiements, remises, remboursements) | `models/report_sale_details.py` |
| Hors ligne | Vente, paiement espèces, impression sans réseau ; file de commandes à envoyer ; renvoi automatique au retour du réseau ; export manuel des données locales ; demande de stockage persistant au navigateur ; contrôle qu'une commande payée a bien été écrite en local | `services/data_service.js`, `models/utils/indexed_db.js`, `services/pos_store.js` |
| Multi-terminaux | Identifiant d'appareil par navigateur, numérotation locale par appareil, synchronisation temps réel des commandes ouvertes entre appareils et caisses de confiance | `utils/devices_identifier_sequence.js`, `models/pos_config.py` |
| Restaurant | Plans de salle, tables regroupables, couverts, courses, envoi cuisine différentiel par catégorie, réimpression des envois, addition, partage, pourboires | `pos_restaurant/` |
| Bornes | Commande en libre-service (kiosque, mobile), langues, images, paiement avant/après | `pos_self_order/` |
| Fidélité | Points, coupons, promotions, codes promo, cartes cadeaux, eWallet | `pos_loyalty/` |
| Employés | Connexion badge/PIN, rôles minimal/caissier/responsable | `pos_hr/` |
| Périphériques | Tiroir-caisse (ouverture journalisée), balance, lecteur code-barres, imprimantes Epson ePOS et IoT, afficheur client | `services/hardware_proxy_service.js`, `models/pos_printer.py`, `customer_display/` |
| Stock | Livraisons temps réel ou à la clôture, lots/séries, expédier plus tard | `models/stock_picking.py` |
| Conformité FR | Empreinte chaînée, numéro sécurisé, blocage des modifications, rapport d'intégrité, clôtures J/M/A, empreinte et ancien prix barré sur le ticket | `l10n_fr_pos_cert/` |

---

## 5. Calculs sensibles

### 5.1 TVA

- **Moteur unique** partagé par le serveur et le client : le module comptable fournit des « lignes de base » (prix unitaire, quantité, remise, taxes, signe) auxquelles on ajoute le détail des taxes, qu'on arrondit, puis qu'on résume en totaux **[moteur hors clone]**. Le client JS utilise un portage du même moteur pour que l'écran et le serveur concordent.
- **Arrondi** : la méthode (par ligne ou globale) est un paramètre de la **société** dans le module comptable **[hors clone]**. Le POS appelle la même séquence « détails → arrondi → résumé », donc il suit ce réglage.
- **TTC/HT** : porté par chaque taxe (prix incluant la taxe ou non). L'affichage caisse peut être en TTC ou en HT (option de caisse) sans changer le calcul.
- **Pièges observés** :
  - **Montants en flottants** partout (champs flottants/monétaires en base, nombres JS côté client) ; le prix unitaire de ligne a une précision illimitée.
  - **Trois chemins de calcul** coexistent : (1) le calcul des prix de la commande (moteur complet avec arrondi société) ; (2) un calcul ligne par ligne plus ancien (prix remisé puis calcul des taxes) utilisé pour les sous-totaux de ligne côté serveur ; (3) le **rapport des ventes**, qui recalcule les taxes ligne par ligne, additionne des montants de taxe non arrondis et n'arrondit que les bases. Avec l'arrondi global, la TVA par taux du rapport peut différer de quelques centimes de la somme des tickets.
  - Les totaux de la commande (TTC, taxe) sont **envoyés par le client** ; le serveur ne les recalcule que s'il y a un rendu monnaie ou une modification des paiements. La cohérence repose sur l'identité des deux moteurs.
  - Le **signe** des remboursements est déduit soit de l'indicateur « remboursement », soit d'un total négatif : double source de vérité.

### 5.2 Remises

- Remise de ligne : pourcentage appliqué au prix unitaire **avant** taxes ; le montant de remise affiché = total TTC sans remise − total TTC avec remise (les prix sont calculés deux fois : avec et sans remise).
- Remise globale : ligne négative d'un article « remise » par groupe de taxes, ce qui répartit la remise au prorata par taux.
- Récompenses fidélité : lignes négatives ventilées par taux de taxe des lignes concernées.
- **Combos / menus** : le prix du menu est réparti entre les composants **au prorata du prix de base de chaque groupe de choix** ; chaque part est arrondie, le reliquat est ajouté au dernier composant ; on ajoute ensuite les suppléments (attributs, supplément d'élément). Chaque composant garde **sa propre TVA** : un menu mixte (par exemple boisson alcoolisée à 20 % et plat à 10 %) est ventilé correctement (`static/src/app/models/utils/compute_combo_items.js`).
- **Piège** : cartes cadeaux et eWallet consommés deviennent des lignes négatives **par taux de TVA**, donc réduisent la base taxable du ticket. Pour un bon à usage multiple (TVA due à l'utilisation, pas à l'émission), cela minore la TVA collectée si la carte a été vendue sans TVA **[effet exact à vérifier selon le paramétrage ; le mécanisme est confirmé dans `pos_loyalty/static/src/app/models/pos_order.js`]**.

### 5.3 Rendu monnaie et arrondi espèces

- Paramètres : méthode d'arrondi (pas, sens : supérieur, inférieur, au plus proche) et option « arrondir seulement les paiements en espèces ».
- Sans l'option : le total entier de la commande est arrondi (une ligne d'arrondi apparaît dans le résumé des taxes).
- Avec l'option : seule la part réglée en espèces est arrondie ; les paiements non-espèces paient leur montant exact. Un commentaire du code reconnaît que le cas mixte espèces + autre moyen n'est **pas entièrement pris en charge** à la validation serveur, qui tolère alors un écart d'un demi-pas (ou d'un pas selon la méthode).
- Rendu = |total| − |payé| (± arrondi appliqué), éventuellement arrondi au pas espèces ; le serveur l'enregistre comme **paiement négatif « rendu »** sur le premier moyen espèces.

### 5.4 Totaux de clôture

- **Session** : solde espèces théorique = fond initial + paiements espèces + mouvements ; écart = compté − théorique ; écritures comptables agrégées par compte de vente, taxe et moyen de paiement.
- **Clôture fiscale** : somme des totaux TTC des commandes (remboursements négatifs inclus, annulées exclues), cumul par fréquence. Pièges : F7, F8, F9 ci-dessus ; trois grands totaux séparés ; périodes glissantes ; pas de séparation par caisse.

---

## 6. Enseignements pour notre modèle

### 6.1 À reprendre (concepts)

1. **UUID généré par le poste** comme clé d'idempotence de la synchronisation (renvoyer ne crée pas de doublon).
2. **Identifiant d'appareil** attribué par le serveur et persistant, intégré à la référence du ticket : brique de notre numérotation « établissement-poste-séquence ».
3. **Libellé d'article figé** dans la ligne, **type de prix** (origine / manuel / automatique) et prix catalogue conservé pour imprimer l'ancien prix en cas de prix manuel.
4. **Retours liés ligne à ligne** à l'original avec contrôle de la quantité restante remboursable.
5. **Rendu monnaie matérialisé** comme un mouvement négatif sur le moyen espèces (le tiroir se calcule par simple somme).
6. **Préréglages** (sur place / à emporter / livraison) qui portent position fiscale et tarif : solution propre pour la TVA en restauration.
7. **Répartition du prix des menus** au prorata avec reliquat sur le dernier composant, chaque composant gardant son taux de TVA.
8. **Envoi cuisine différentiel** (mémoriser le dernier état envoyé) et courses.
9. **Contrôle de fermeture** : comptage par coupures, écart maximal autorisé, écart par moyen de paiement, blocage s'il reste des commandes ouvertes.
10. **Interdiction de modifier un paramètre fiscal utilisé** (position fiscale) : à généraliser par un **versionnement** des taxes et règles fiscales (on crée une nouvelle version, on ne modifie jamais).
11. **Version logicielle inscrite dans chaque ticket** (chez nous aussi dans le JET, les clôtures et les archives).
12. Moteur de calcul **unique partagé** par le poste et le serveur (chez nous : une crate Rust commune, sans double portage).

### 6.2 À éviter

1. Chaîner **côté serveur à la réception** : chez nous, chaque poste chaîne et signe **au moment de la vente**, y compris hors ligne (SHA-512, ML-DSA-87 + ECDSA P-384), et le ticket imprimé porte déjà sa preuve.
2. Hacher des **identifiants techniques** et des représentations textuelles de flottants : hacher une **sérialisation canonique** de valeurs métier (montants décimaux, codes, libellés figés), reproductible par `caisse-verify`.
3. Laisser des données fiscales **hors empreinte** : paiements (montant, moyen), totaux HT/TVA/TTC, remises, référence de l'original pour les retours doivent être couverts.
4. Hacher des champs **calculés à partir du paramétrage courant** : figer dans l'enregistrement les valeurs utilisées (taux, code TVA).
5. **Supprimer des brouillons, des paiements ou des mouvements d'espèces** : chez nous, une commande en cours abandonnée devient un événement JET, et les mouvements d'espèces sont en ajout seul avec contre-passation.
6. **Réutiliser des numéros** de ticket ou en attribuer dans l'ordre d'arrivée : la séquence est par poste, strictement croissante, attribuée à la validation locale, jamais réutilisée.
7. **Réaffecter une vente à une autre session** : le serveur accepte la vente dans sa session d'origine ou la rejette avec un événement JET, sans jamais la déplacer.
8. Clôture calculée sur un **critère de date** et reprise sur un **critère de séquence** : une clôture référence un **intervalle de séquences par poste** (premier et dernier numéro, empreinte du dernier enregistrement) et n'est jamais recalculée.
9. Clôture à **un seul total TTC** : il faut HT, TVA par taux, TTC, ventilation par moyen de paiement, nombre de tickets, annulations, remises et grand total perpétuel ; le tout chaîné et signé.
10. Périodes glissantes « 24 h depuis la tâche » : utiliser des **périodes calendaires** explicites (jour d'exploitation, mois, exercice).
11. Contrôles de durée de session **seulement côté client** : la règle doit être imposée par le noyau.
12. **Flottants** : `rust_decimal` partout, avec une précision de prix unitaire bornée et documentée.
13. Traçabilité dans un **fil de discussion modifiable** : JET dédié en ajout seul, chaîné, signé.
14. PIN en **SHA-1 non salé** côté client : dérivation lente avec sel (Argon2id), sans livrer l'empreinte au poste sans protection.
15. Cartes cadeaux traitées comme une **remise par taux de TVA** : modéliser le bon à usage multiple comme **moyen de paiement** (TVA calculée sur le prix plein) et le bon à usage unique selon sa règle propre.
16. Activation de la conformité dépendant d'un **paramètre modifiable** (pays de la société) : chez nous, la conformité est permanente et non désactivable.

### 6.3 Idées

- **Contrôle local de persistance** : Odoo vérifie qu'une commande payée a bien été écrite en local avant de considérer la vente sûre ; chez nous, la validation n'est acquittée qu'après écriture durable (fsync) de l'enregistrement chaîné et signé.
- **Export de secours** des données locales non synchronisées (fichier signé, rechargeable par le serveur avec contrôle de chaîne).
- **Code ticket court** imprimé, permettant au client de demander une facture en ligne (utile pour la facturation électronique 2026-2027).
- **Caisses de confiance** : partage contrôlé des commandes ouvertes entre postes d'un même établissement (restaurant), à condition que le transfert d'une commande d'un poste à l'autre soit lui-même un événement tracé.
- **Rapport d'intégrité** à l'écran et en PDF, mais aussi en ligne de commande (`caisse-verify`) et automatique à chaque démarrage et à chaque synchronisation, avec inscription au JET.
- Plages horaires de disponibilité par catégorie (bornes, vente en ligne).

---

## Annexe : corrections apportées à l'étude fonctionnelle existante

| Sujet | Étude existante | Constat dans le code |
|---|---|---|
| Base des clôtures | Écritures des journaux de ventes | Somme des totaux TTC des commandes POS ; la requête sur les écritures est du code mort |
| Contenu de la clôture | Total de période et grand total | Confirmé, mais **sans** HT ni TVA par taux, avec un grand total **par fréquence**, des périodes glissantes et un champ « empreinte » rempli avec un numéro |
| Session de plus de 24 h | Non précisé | Contrôle serveur neutralisé ; seulement une fenêtre côté client |
| Contenu de l'empreinte | « Données clés » | Identifiants techniques ; paiements et totaux non couverts en valeur |
| JET | « À vérifier » | Absent : seulement des messages du fil de discussion |
| Mode école | « À vérifier » | Absent du code |
| Duplicata | Non traité | Compteur d'impressions seulement, aucune mention sur le ticket |
| Numérotation | Non traitée | Référence calculée par appareil côté client, avec réutilisation des numéros libérés ; numéro sécurisé par société à l'arrivée au serveur |
| Cartes cadeaux / eWallet | Moyens de paiement | Lignes de récompense négatives par taux de TVA |
