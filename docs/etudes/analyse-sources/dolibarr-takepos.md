# Analyse du code source : Dolibarr TakePOS, BlockedLog et contrôle de caisse

> Analyse de **code source** (lecture seule) destinée à alimenter la conception du modèle de données et du périmètre fonctionnel de notre caisse française en Rust.
> Date : 2026-12-18. Complète et corrige l'étude documentaire [docs/etudes/solutions-existantes/dolibarr-takepos.md](../solutions-existantes/dolibarr-takepos.md), sans la répéter.
>
> **Clean room.** Dolibarr est sous GPL-3.0+. Aucun code, aucune requête, aucun DDL, aucun texte ni commentaire n'est repris ici. Les entités, règles et algorithmes sont décrits avec nos propres mots. Les chemins de fichiers, noms de tables, de classes et de constantes ne sont cités que comme **références de traçabilité**. Rien n'a été exécuté ni compilé dans `references/`.
>
> Convention : « **[constaté]** » = vérifié dans le code ; « **[déduit]** » = conséquence logique du code, non testée à l'exécution.

---

## 1. Cartographie du code et version analysée

### 1.1 Version

| Élément | Valeur |
|---|---|
| Dépôt | https://github.com/Dolibarr/dolibarr |
| Branche | `24.0` (stable la plus récente au 18/12/2026) |
| Commit | `c98b0304569edf94be8391328f4a28e1190286df` (voir `references/README.md`) |
| Format du journal inaltérable | `V2` (HMAC) pour les nouvelles lignes ; `V1` et format vide encore relus |
| Mode « candidat LNE » | piloté par la constante `CERTIF_LNE` dans `htdocs/blockedlog/versionmod.inc.php` (valeur `0` dans le dépôt) |

### 1.2 Où se trouve quoi

Tous les chemins sont relatifs à `references/dolibarr/htdocs/`.

| Domaine | Emplacement | Contenu |
|---|---|---|
| Écran de caisse | `takepos/index.php` | Coquille de l'écran tactile : catégories, produits, panier, boutons d'action (fonctions JS d'interface) |
| Logique de vente | `takepos/invoice.php` (≈ 2 500 lignes) | Contrôleur unique : création de la vente brouillon, ajout/modification/suppression de lignes, remises, encaissement, validation, avoir, envoi en cuisine, impression |
| Paiement | `takepos/pay.php` | Pavé de paiement, choix du mode, calcul du rendu (côté navigateur), paiement fractionné, SumUp |
| Remise globale | `takepos/reduction.php` | Saisie d'une remise en % ou en montant |
| Séparation d'addition | `takepos/split.php` | Déplacement de lignes entre deux ventes brouillons |
| Plan de salle | `takepos/floors.php`, table `llx_takepos_floor_tables` | Tables positionnées par étage |
| Saisie libre | `takepos/freezone.php` | Ligne à prix libre (ou remise en montant négatif) |
| Ticket | `takepos/receipt.php`, `takepos/send.php`, `takepos/printbox.php` | Ticket HTML, mention duplicata, identifiant de signature, envoi par courriel |
| Imprimantes ESC/POS | `takepos/class/dolreceiptprinter.class.php` | Gabarits, impulsion d'ouverture du tiroir |
| Recherche / AJAX | `takepos/ajax/ajax.php` | Recherche produit, codes-barres composés, ouverture du tiroir, impression |
| Commande mobile / QR | `takepos/phone.php`, `takepos/public/auto_order.php`, `takepos/public/menu.php` | Prise de commande sur mobile, commande client par QR, menu public |
| Paramétrage | `takepos/admin/` (`setup.php`, `terminal.php`, `bar.php`, `receipt.php`, `orderprinters.php`, `appearance.php`, `printqr.php`) | Environ 110 constantes `TAKEPOS_*` / `CASHDESK_*`, dont beaucoup suffixées par le numéro de terminal |
| Numérotation des tickets | `core/modules/takepos/mod_takepos_ref_simple.php`, `mod_takepos_ref_universal.php` | Modèles de référence des ventes de caisse |
| Droits du module | `core/modules/modTakePos.class.php` | 3 permissions (`run`, `editlines`, `editorderedlines`) |
| Vente = facture | `compta/facture/class/facture.class.php`, `factureligne.class.php`, `core/class/commoninvoice.class.php` | Cycle de vie, validation, numérotation, règles d'effacement/modification |
| Calcul des montants | `core/lib/price.lib.php` (fonction de calcul de prix de ligne), `core/class/commonobject.class.php` (recalcul des totaux d'entête) | TVA, remises, arrondis |
| Paiements | `compta/paiement/`, tables `llx_paiement`, `llx_paiement_facture`, `llx_c_paiement`, `llx_bank` | Règlement ventilé sur factures, écriture de trésorerie |
| Clôture de caisse | `compta/cashcontrol/` (`cashcontrol_card.php`, `report.php`, `class/cashcontrol.class.php`), table `llx_pos_cash_fence` | Ouverture (fond), clôture J/M/A, montants théoriques/déclarés/perpétuels |
| Journal inaltérable | `blockedlog/class/blockedlog.class.php` (≈ 2 500 lignes), `blockedlog/lib/`, `blockedlog/admin/`, table `llx_blockedlog` | Chaînage HMAC, drapeau de fin de chaîne, contrôle, archives, totaux perpétuels, enregistrement auprès de l'éditeur |
| Déclencheur fiscal | `core/triggers/interface_99_modBlockedlog_ActionsBlockedLog.class.php` | Filtre les événements, calcule les montants, bloque certaines modifications |
| Intégrité des fichiers | `blockedlog/admin/filecheck.php`, `filecheck_diff.php` | Comparaison des fichiers installés avec une liste d'empreintes publiée par version |
| Catalogue | `product/`, `variants/`, `categories/`, tables `llx_product`, `llx_product_price`, `llx_product_customer_price`, `llx_product_attribute*`, `llx_product_association`, `llx_categorie_product`, `llx_c_tva` | Produits, tarifs, variantes, kits, catégories, taux |
| Stocks | `product/stock/`, tables `llx_entrepot`, `llx_product_stock`, `llx_stock_mouvement`, `llx_product_lot` | Entrepôts, quantités, mouvements, lots |
| Clients | `societe/`, tables `llx_societe`, `llx_societe_remise`, `llx_societe_remise_except`, `llx_societe_account` | Tiers, remise par défaut, crédits disponibles (avoirs) |
| Utilisateurs | `user/`, tables `llx_user`, `llx_usergroup*`, `llx_rights_def` | Comptes, groupes, droits |

Il n'existe **plus de répertoire `cashdesk/`** dans la v24 : seules subsistent les constantes historiques `CASHDESK_*` réutilisées par TakePOS. **[constaté]**

---

## 2. Modèle de données conceptuel extrait du code

Notation des types : *texte*, *entier*, *décimal* (dans Dolibarr : **flottant double** stocké en `double(24,8)`), *date*, *horodatage*, *booléen*, *énuméré*, *JSON*.

### 2.1 Vente : ticket = facture client

TakePOS ne possède **aucune entité ticket propre**. Une vente est une **facture client** (`llx_facture`) marquée par son module d'origine et son terminal. **[constaté]**

**Vente (facture)**

| Attribut conceptuel | Type | Rôle |
|---|---|---|
| référence | texte | Brouillon : référence provisoire qui **encode le terminal et la table** (« PROV-POS‹terminal›-‹table› »). Validée : référence définitive ‹préfixe›‹terminal›-‹AAMM›-‹compteur› |
| type | énuméré | standard, avoir, remplacement, acompte… |
| statut | énuméré | brouillon (0), validée (1), close/payée (2), abandonnée (3) ; un code de clôture précise la raison d'une clôture sans paiement complet |
| module_source / pos_source | texte | Module d'origine (« takepos ») et numéro de terminal ; pour le web : session et site |
| client | réf. tiers | Obligatoire ; client générique par terminal par défaut |
| date de facture, date de création, date de validation, date de clôture | date / horodatage | La date de facture est le **jour local de l'utilisateur** |
| totaux HT, TVA, taxes locales 1 et 2, TTC | décimal | Recalculés à partir des lignes |
| facture source | réf. vente | Pour un avoir : la vente d'origine |
| compteur d'impressions, compteur d'envois par courriel | entier | **Mis à jour en place** à chaque impression ; sert à décider « DUPLICATA » |
| mode et condition de règlement, compte bancaire | réf. | Pré-remplissage |
| auteur, valideur, clôtureur, dernier modificateur | réf. utilisateur | |
| devise étrangère, taux et totaux en devise | texte / décimal | Multidevise |
| notes publique / privée | texte | |

Cycle de vie **[constaté]** : *brouillon* (librement modifiable, lignes supprimables sans trace) → *validée* (numéro définitif attribué, événement chaîné) → *payée/close* quand le reste à payer atteint zéro. La validation et le premier paiement se font dans **la même action** de caisse (`invoice.php`, action « valid »). Un ticket peut rester validé non soldé (paiement différé).

**Ligne de vente** (`llx_facturedet`)

| Attribut | Type | Rôle |
|---|---|---|
| vente | réf. | Parent |
| ligne parente | réf. ligne | Utilisée pour les **suppléments** rattachés à un produit et pour les titres/sous-totaux |
| produit | réf. (facultative) | Absent pour une saisie libre |
| libellé, description | texte | La description porte aussi la **note de ligne** (envoi cuisine) |
| quantité | décimal | Pour un avoir, la quantité reste positive et c'est le **prix qui devient négatif** |
| prix unitaire HT, prix unitaire TTC saisi | décimal | Conserve la base de saisie |
| taux de TVA, code de taux, taux et types des taxes locales, bit « NPR » | décimal / texte | Copie figée du taux au moment de la vente |
| remise % de ligne | décimal | Seule forme de remise de ligne utilisée par TakePOS |
| lien vers crédit consommé | réf. | Ligne issue d'un avoir/crédit client |
| totaux HT, TVA, taxes locales, TTC | décimal | Arrondis à la ligne |
| type produit / service, code spécial | entier | Le code spécial « 4 » signale une ligne **déjà envoyée en cuisine** |
| prix d'achat HT | décimal | Marge ; toujours positif, même sur un avoir |
| lot, entrepôt | texte / réf. | Lot et entrepôt à décrémenter (spécifique caisse) |
| rang | entier | Ordre d'affichage |

**Remises.** Trois mécanismes coexistent **[constaté]** :
1. remise % de ligne ;
2. « remise globale » en % : elle **écrase** la remise de chaque ligne par la valeur saisie ;
3. « remise globale » en montant : elle crée une **ligne libre négative** portant un taux de TVA unique (taux par défaut ou choisi), sans répartition par taux.

**Modificateurs.** Pas d'entité dédiée. Un produit appartenant à une catégorie « suppléments » (constante `TAKEPOS_SUPPLEMENTS_CATEGORY`) est ajouté comme ligne enfant de la ligne sélectionnée ; un supplément de supplément est rattaché au produit principal. Les notes de ligne servent d'options texte (cuisson…). **[constaté]**

**Regroupement.** Option de cumul des quantités sur une ligne existante du même produit, sauf si la ligne a déjà été envoyée en cuisine. **[constaté]**

### 2.2 Paiements

**Paiement** (`llx_paiement`) : référence, date de paiement, montant total, mode (réf. dictionnaire), numéro (chèque…), note, identifiant externe (TPE en ligne), compte bancaire (via l'écriture de trésorerie), statut, **monnaie rendue** (« excédent reçu en espèces » propre à TakePOS), auteur.

**Ventilation** (`llx_paiement_facture`) : association N–N paiement ↔ facture avec le montant imputé (et sa contre-valeur en devise). Un paiement peut couvrir plusieurs factures, une facture peut recevoir plusieurs paiements (paiement fractionné en caisse). **[constaté]**

**Mode de paiement** (`llx_c_paiement`) : code court (LIQ, CB, CHQ, VIR…), libellé, sens (entrée, sortie, les deux), compte comptable, actif, rang.

**Écriture de trésorerie** (`llx_bank`) : chaque paiement de caisse crée une écriture sur le compte bancaire associé au couple (mode, terminal) défini par les constantes `CASHDESK_ID_BANKACCOUNT_‹MODE›‹terminal›`. Le « tiroir espèces » est donc un **compte bancaire** de l'ERP. **[constaté]**

Règles : le montant imputé est plafonné au reste à payer ; la monnaie rendue est stockée à part ; un paiement « différé » ne crée pas de paiement mais applique une condition de règlement ; en mode candidat LNE, seuls **LIQ, CB et CHQ** sont proposés et acceptés en caisse (le déclencheur refuse les autres modes sur une vente issue de TakePOS). **[constaté]**

### 2.3 Sessions de caisse, fond, mouvements d'espèces, clôtures

**Contrôle de caisse** (`llx_pos_cash_fence`, classe `CashControl`)

| Attribut | Type | Rôle |
|---|---|---|
| module de caisse, numéro de terminal | texte | Portée |
| fond d'ouverture | décimal | Saisi à l'ouverture |
| période | entiers séparés **année / mois / jour** (+ heure, minute, seconde de fin) | Jour absent = clôture mensuelle ; mois absent = clôture annuelle |
| montants théoriques espèces / CB / chèque | décimal | Calculés au moment de la clôture |
| montants déclarés espèces / CB / chèque | décimal | Comptage saisi par le caissier |
| montants perpétuels espèces / CB / chèque + date de début du perpétuel | décimal / horodatage | Cumul de tous les paiements du terminal depuis l'origine jusqu'à la fin de période |
| statut | énuméré | brouillon (0) ; **validée = close = 1** (les deux constantes ont la même valeur) |
| créateur, valideur, dates | | |

Cycle de vie **[constaté]** : *ouverture* (création avec fond) → *clôture* (saisie du déclaré, calcul du théorique et du perpétuel, passage au statut 1, événement chaîné `CASHCONTROL_CLOSE`) → **réouverture possible** (retour en brouillon) par tout utilisateur ayant le droit « utiliser la caisse ». Une clôture close ne peut pas être supprimée, mais une clôture **rouverte** redevient supprimable. La réouverture émet un événement `CASHFENCE_MODIFY` **qui n'est pas dans la liste des événements chaînés**.

Il **n'y a pas d'entité de session caissier (shift)** ni d'entité de **mouvement d'espèces** (apport, retrait, prélèvement) : ces opérations passent par des écritures bancaires hors du périmètre du contrôle de caisse. **[constaté]**

Une fois une clôture **journalière, mensuelle ou annuelle** close pour le terminal et la période courante, l'encaissement est refusé sur ce terminal (contrôle en tête de `invoice.php`). **[constaté]**

### 2.4 Catalogue

| Entité | Attributs clés | Relations / règles |
|---|---|---|
| Produit/service (`llx_product`) | référence, libellé, type (bien/service), prix HT, prix TTC, base de prix (HT ou TTC), prix minimum, taux de TVA par défaut et code de taux, code-barres + type, unité, poids, à vendre / à acheter, gestion de lot | N–N catégories ; stock par entrepôt |
| Historique de prix (`llx_product_price`) | produit, date d'effet, **niveau de prix** (1..N), HT, TTC, minimum, base, TVA, libellé, prix par quantité | Une ligne par changement : historique conservé |
| Prix par quantité (`llx_product_price_by_qty`) | seuil de quantité, prix, remise | Dégressif |
| Prix client (`llx_product_customer_price` + journal) | produit, client, prix HT/TTC, minimum, TVA | Prioritaire sur le niveau de prix du client |
| Variantes (`llx_product_attribute`, `_value`, `_combination`, `_combination2val`, `_combination_price_level`) | attribut (ex. taille), valeurs, combinaison = produit enfant avec variation de prix/poids | Chaque variante est un **produit à part entière** |
| Kit / nomenclature (`llx_product_association`) | produit parent, produit composant, quantité | **Non exploité par l'écran TakePOS** (aucune référence dans `takepos/`) |
| Catégorie (`llx_categorie` + `llx_categorie_product`) | libellé, parent, type (produit, client…), image, couleur, description | Arborescence ; une **catégorie racine** par caisse ; catégories d'impression cuisine 1/2/3 |
| Taux de TVA (`llx_c_tva`) | pays, taux, code, taxes locales, NPR, actif | Dictionnaire national |
| Règle de code-barres composé (constante) | découpage positionnel : référence produit, quantité/poids, prix | Interprétée dans `ajax.php` (balance étiqueteuse) |

Sélection du prix **[constaté]** (`Product::getSellPrice`) : prix client s'il existe, sinon prix du **niveau** du client (multi-prix), sinon prix unique ; la TVA peut dépendre du niveau (option). Le prix minimum peut bloquer une remise.

### 2.5 Stocks

**Entrepôt** (`llx_entrepot`), **stock par produit et entrepôt** (`llx_product_stock`, valeur dénormalisée), **mouvement de stock** (`llx_stock_mouvement` : date, produit, entrepôt, quantité signée, prix d'entrée, type entrée/sortie manuelle/automatique, lot, code d'opération, origine polymorphe type + id), **lot** (`llx_product_lot`). **[constaté]**

En caisse : décrément à la **validation** de la vente dans l'entrepôt du terminal (`CASHDESK_ID_WAREHOUSE‹terminal›`), sauf option de non-décrément par terminal ; pour les produits à lot, mouvements créés ligne par ligne après validation ; un avoir réintègre le stock avec l'avoir comme origine. Contrôle facultatif « quantité ≤ stock réel » à l'ajout. **[constaté]**

### 2.6 Clients, comptes, fidélité, avoirs, cartes cadeaux

| Entité | Rôle |
|---|---|
| Tiers (`llx_societe`) | Client ; **niveau de prix** ; remise par défaut ; un tiers générique par terminal |
| Remise client par défaut (`llx_societe_remise`) | Historique du % de remise du client |
| Crédit disponible (`llx_societe_remise_except`) | Montant HT/TVA/TTC + taux, issu d'un avoir ou d'un acompte, consommable sur une ligne ou une facture ultérieure |
| Compte client externe (`llx_societe_account`) | Identifiants sur sites/portails |

**Fidélité, cartes cadeaux, porte-monnaie : absents** du code TakePOS. Le « ticket cadeau » est seulement une **mise en forme sans prix** (désactivée de force en mode LNE). **[constaté]**

### 2.7 Utilisateurs, rôles, permissions

Utilisateur, groupe, droits atomiques (`llx_rights_def`, `llx_usergroup_rights`). Le module de caisse ne définit que **trois droits** : utiliser la caisse (inclut aussi clôturer, **rouvrir** et supprimer une clôture brouillon), modifier les lignes (prix, remise, suppression), modifier les lignes déjà envoyées en cuisine. Pas de code PIN caissier, pas de changement rapide d'utilisateur, pas de droit séparé pour les avoirs, la remise ou l'ouverture du tiroir. **[constaté]**

### 2.8 Établissements, postes, caisses

- **Entité** (multi-société) = périmètre fiscal ; le journal chaîné est **un seul flux par entité** (et non par poste). **[constaté]**
- **Terminal** : pas de table ; c'est un **numéro** (1..`TAKEPOS_NUM_TERMINALS`) stocké en session et utilisé comme suffixe de constantes (client générique, entrepôt, comptes par mode, imprimante, gabarit, nom). **[constaté]**
- Pas d'entité « établissement » distincte de l'entité.

### 2.9 Restauration

| Entité | Attributs | Règles |
|---|---|---|
| Table (`llx_takepos_floor_tables`) | libellé, position gauche/haut (flottants), numéro d'étage | Création, déplacement, renommage, **suppression physique** |
| Commande de table | **Pas d'entité** : la vente brouillon d'une table est retrouvée par sa **référence provisoire** qui contient le numéro de table | Une table ↔ au plus une vente brouillon par terminal |
| Envoi cuisine | Pas d'entité ; marquage des lignes envoyées par un code spécial ; routage vers jusqu'à 3 imprimantes selon la catégorie du produit | Après envoi, la modification exige un droit supplémentaire |
| Séparation d'addition | Déplacement des lignes vers une vente brouillon « SPLIT » par **mise à jour directe** de la vente parente des lignes | |

### 2.10 Paramétrage

Paramétrage plat dans la table de constantes globales (`llx_const`), clé + valeur texte, par entité, **suffixée par le terminal** quand c'est un réglage de poste. Aucune trace chaînée des changements de paramètres (le journal ne contient pas d'événement de paramétrage). **[constaté]**

### 2.11 Journal fiscal (BlockedLog)

**Entrée de journal** (`llx_blockedlog`)

| Attribut | Type | Signé ? | Rôle |
|---|---|---|---|
| identifiant | entier auto-incrémenté | non (mais ordre de chaînage) | Ordre de la chaîne |
| entité | entier | oui (V2) | Périmètre |
| date de l'événement | horodatage (UTC en V2, heure serveur en V1) | oui | |
| action | texte | oui | Code d'événement |
| module source, terminal source | texte | oui (V2) | Origine caisse / back-office |
| montant HT, montant TTC | **flottants** | oui (HT en V2 seulement) | Montants dénormalisés |
| référence et date de l'objet | texte / horodatage | oui | |
| code de mode de paiement | texte | oui si non vide | |
| nom complet de l'utilisateur | texte | oui | |
| référence liée + type de lien | texte | oui (V2) | Ex. « avoir de » + référence d'origine ; liste des factures d'un paiement |
| note d'anomalie | texte | oui si non vide | Ex. suppression de fin de chaîne détectée |
| instantané de l'objet | JSON | oui | Liste blanche de champs de l'objet métier |
| signature | texte (64 hex) | — | HMAC de (signature précédente + données) |
| signature arrière | texte | — | Réservée, inutilisée |
| type d'objet, id objet, id utilisateur | | **non** | Liens techniques |
| version logicielle, **format de signature** | texte | **non** | Version applicative et version d'algorithme |
| certifié, unicité | | non | Réservés |
| horodatage de dernière modification, info de débogage | | non | La colonne d'horodatage technique se met à jour automatiquement à chaque écriture |

### 2.12 Diagramme entité-relation (termes propres)

```mermaid
erDiagram
    ENTITE ||--o{ TERMINAL_NUM : "configure (constantes)"
    ENTITE ||--o{ JOURNAL_CHAINE : "un seul flux"
    TIERS ||--o{ VENTE : "client"
    TERMINAL_NUM ||--o{ VENTE : "origine"
    VENTE ||--o{ LIGNE_VENTE : "contient"
    LIGNE_VENTE |o--o{ LIGNE_VENTE : "supplement de"
    PRODUIT |o--o{ LIGNE_VENTE : "vendu"
    VENTE |o--o{ VENTE : "avoir de"
    VENTE ||--o{ IMPUTATION : "reçoit"
    PAIEMENT ||--|{ IMPUTATION : "ventile"
    MODE_PAIEMENT ||--o{ PAIEMENT : "type"
    PAIEMENT ||--|| ECRITURE_TRESORERIE : "génère"
    COMPTE_TRESORERIE ||--o{ ECRITURE_TRESORERIE : "porte"
    TERMINAL_NUM ||--o{ CONTROLE_CAISSE : "clôtures J/M/A"
    TABLE_SALLE |o--o| VENTE : "via référence provisoire"
    PRODUIT }o--o{ CATEGORIE : "classé"
    PRODUIT ||--o{ HISTO_PRIX : "niveaux"
    PRODUIT ||--o{ PRIX_CLIENT : "spécifique"
    TIERS ||--o{ PRIX_CLIENT : ""
    PRODUIT ||--o{ VARIANTE : "combinaisons"
    PRODUIT ||--o{ STOCK_ENTREPOT : ""
    ENTREPOT ||--o{ STOCK_ENTREPOT : ""
    PRODUIT ||--o{ MOUVEMENT_STOCK : ""
    VENTE |o--o{ MOUVEMENT_STOCK : "origine"
    TIERS ||--o{ CREDIT_CLIENT : "avoirs disponibles"
    UTILISATEUR ||--o{ VENTE : "valide"
    UTILISATEUR }o--o{ GROUPE : ""
    JOURNAL_CHAINE ||--o| JOURNAL_CHAINE : "signature précédente"
    VENTE ||--o{ JOURNAL_CHAINE : "validation, impression"
    PAIEMENT ||--o{ JOURNAL_CHAINE : "création, suppression"
    CONTROLE_CAISSE ||--o{ JOURNAL_CHAINE : "clôture"
    ARCHIVE_CSV }o--|| JOURNAL_CHAINE : "extrait de"

    VENTE {
        texte reference "provisoire puis définitive"
        enum statut "brouillon validee payee abandonnee"
        enum type "standard avoir"
        texte module_source
        texte terminal
        decimal total_ht
        decimal total_tva
        decimal total_ttc
        entier nb_impressions "muté en place"
    }
    LIGNE_VENTE {
        decimal quantite
        decimal pu_ht
        decimal taux_tva
        decimal remise_pct
        decimal total_ht
        decimal total_tva
        decimal total_ttc
        entier code_special "4 = envoyé cuisine"
    }
    PAIEMENT {
        horodatage date
        decimal montant
        decimal monnaie_rendue
    }
    CONTROLE_CAISSE {
        decimal fond
        decimal theorique_par_mode
        decimal declare_par_mode
        decimal perpetuel_par_mode
        entier annee_mois_jour
        enum statut "0 brouillon, 1 close"
    }
    JOURNAL_CHAINE {
        entier ordre
        horodatage date
        texte action
        decimal montant_ht
        decimal montant_ttc
        json instantane
        texte signature "HMAC-SHA256"
        texte format "V1 V2 non signé"
    }
```

---

## 3. Mécanismes de conformité fiscale réellement implémentés

### 3.1 Chaînage et « signature »

**Algorithme (format V2) [constaté]** (`BlockedLog::create`, `buildKeyForSignature`, `buildFinalSignatureHash`) :
1. Ouverture d'une transaction ; lecture de la **dernière ligne de l'entité avec verrou exclusif**, ce qui sérialise toutes les écritures de l'entité.
2. Si la chaîne est vide, la « signature précédente » est une **empreinte de genèse** : 32 octets aléatoires tirés une fois et stockés en configuration.
3. Construction d'une chaîne de caractères : concaténation, séparée par des barres verticales, des champs signés (§ 2.11) puis de la sérialisation JSON de l'instantané.
4. Signature = **HMAC-SHA256** (clé secrète d'instance) de la concaténation « signature précédente + chaîne ».
5. Insertion de la ligne, puis contrôle et réécriture du **drapeau de fin de chaîne** (§ 3.2), puis validation de la transaction.

**Formats antérieurs** : format vide et V1 = **SHA-256 sans secret** ; le format vide sérialise l'instantané avec une représentation de débogage PHP. Ils restent vérifiables et coexistent dans la même chaîne.

**Clé secrète [constaté]** : chaîne aléatoire préfixée, stockée dans la table de configuration sous forme **chiffrée** (clé d'instance du fichier de configuration) ou, en mode candidat LNE pour la France, **obscurcie avec une clé obtenue à distance** auprès d'un serveur de l'éditeur, à partir du **SIREN** et d'une empreinte de l'identifiant d'instance. La clé distante est mise en cache dans la session utilisateur. En cas d'échec réseau, une exception annule la transaction : **aucune vente ne peut alors être validée** **[déduit]**. Une migration « à chaud » réécrit la clé stockée lors d'un passage d'un mode à l'autre.

### 3.2 Drapeau de fin de chaîne (détection de troncature)

Après chaque insertion, l'application stocke, chiffrés, l'identifiant, la date et la signature de la dernière ligne, soit dans la table de configuration (par défaut), soit dans un fichier `blockedlog-‹entité›.end` (option). À l'insertion suivante, si le drapeau est absent alors que la chaîne n'est pas vide, ou s'il désigne une ligne plus récente ou une autre signature que la dernière ligne trouvée, la nouvelle ligne reçoit une **note d'anomalie** incluse dans sa signature. Pour cela, la ligne fraîchement insérée est **mise à jour** dans la même transaction. **[constaté]**

### 3.3 Événements tracés

**[constaté]** (`loadTrackedEvents` et déclencheur) :

| Famille | Événements chaînés |
|---|---|
| Ventes | validation de facture (y compris avoir, avec lien « avoir de »), envoi par courriel, **aperçu et téléchargement du document** (utilisés pour l'impression de ticket et le duplicata) |
| Paiements clients | création, suppression (montant inversé) |
| Caisse | **clôture** (`CASHCONTROL_CLOSE`) ; validation de contrôle seulement en option héritée |
| Journal | export d'archive, activation du module, désactivation (signature spéciale « chaîne rompue ») |
| Optionnels | fournisseurs, dons, adhésions, paiements divers, salaires ; liste libre d'actions supplémentaires par constante |

**Non tracés** dans le journal chaîné **[constaté]** : connexion et déconnexion, **ouverture du tiroir** (impulsion ESC/POS sans écriture), **réouverture de clôture**, ouverture de caisse (fond), changement de paramètres, mise à jour de version (seule la version figure, non signée, dans chaque ligne), suppression de lignes ou de ventes brouillons, envoi cuisine, séparation d'addition, erreurs d'intégrité.

### 3.4 Garde-fous d'inaltérabilité

**[constaté]**
- Le déclencheur refuse, sur une facture non brouillon, toute modification de la référence, des totaux, du timbre fiscal, des identifiants professionnels ou des lignes ; il refuse la dévalidation d'une facture non éditable et la suppression d'une clôture close.
- En mode candidat LNE : suppression d'une facture validée interdite, modification d'une facture issue d'un module de caisse interdite, module non désactivable en France, HTTPS obligatoire, enregistrement préalable de l'instance auprès de l'éditeur obligatoire, impression d'un ticket non validé interdite, gabarits de ticket personnalisés interdits.
- Ces garde-fous sont **applicatifs** : aucune protection en base (ni trigger SQL, ni révocation de droits). La table du journal possède même une colonne d'horodatage mise à jour automatiquement à chaque écriture.

### 3.5 Clôtures et grands totaux

**[constaté]**
- Clôture J/M/A par terminal, avec théorique, déclaré et perpétuel **par mode de paiement seulement** (espèces, CB, chèque) ; montant chaîné = somme des trois théoriques.
- En mode LNE, le théorique est calculé à partir des montants **du journal** (jointure sur les événements de paiement), sinon à partir des tables de paiement.
- Le **grand total perpétuel de chiffre d'affaires** (HT, TVA, TTC) n'est **pas stocké** : il est recalculé à la demande par somme des événements de validation de facture et de paiement du journal, par module source, éventuellement depuis le seul format V2 (`blockedlog/admin/lifetimeamount.inc.php`).
- Le rapport de clôture (`compta/cashcontrol/report.php`) ventile HT et TVA **par taux à l'affichage**, mais cette ventilation **n'est pas enregistrée** dans la clôture ni dans le journal.

### 3.6 Archives

**[constaté]** (`blockedlog/admin/blockedlog_archives.php`)
- Export CSV par mois ou année : une ligne d'en-tête (empreinte d'enregistrement tronquée, date, période, entité, format d'export, utilisateur), une ligne par événement (tous les champs signés, l'instantané brut, la signature et un **statut de vérification calculé à l'export**), des lignes de détection de suppression en fin de chaîne, des **totaux de période et perpétuels** par terminal, puis une ligne finale portant le **SHA-256** et le **HMAC-SHA256** du fichier.
- L'export est lui-même chaîné comme événement.
- Une page de **contrôle par téléversement** relit l'archive, recalcule chaque signature de ligne et les deux empreintes du fichier, et distingue « fichier corrompu » de « fichier ne provenant pas de cette instance ».

### 3.7 Intégrité du logiciel

Comparaison des fichiers installés avec une liste d'empreintes par version (XML local ou distant), et liste des fichiers du périmètre certifié (journal, contrôle de caisse, déclencheurs, ticket) déclarée dans `versionmod.inc.php`. **[constaté]**

### 3.8 Duplicata

Le ticket incrémente en place le **compteur d'impressions** de la facture ; à partir de la deuxième impression d'une vente payée, il affiche « DUPLICATA » (et le numéro d'exemplaire en option). L'événement chaîné d'aperçu est émis par un **appel AJAX depuis le navigateur**. Le ticket affiche les dix premiers caractères de la signature de validation. **[constaté]**

### 3.9 Mode école / formation

**Absent du code** : aucune constante, aucune numérotation ni aucun marquage dédiés. **[constaté]** (confirme l'étude documentaire)

### 3.10 Faiblesses constatées dans le code

| # | Faiblesse | Gravité pour nous |
|---|---|---|
| F1 | **Algorithme choisi selon un champ non signé** : le format (V1/V2) n'entre pas dans la signature et pilote la vérification. Passer une ligne en V1 permet de la « re-signer » en SHA-256 **sans clé** **[déduit]** | Critique : attaque de rétrogradation |
| F2 | **Signature symétrique** (HMAC) : vérifier exige la clé, qui vit sur le même serveur que les données ; un administrateur qui récupère la clé recalcule toute la chaîne ; un tiers ne peut pas vérifier hors de l'instance | Critique |
| F3 | Clé dépendante d'un **service distant** de l'éditeur et du SIREN : panne réseau = impossibilité de valider des ventes ; changement de SIREN = clé indéchiffrable | Élevée |
| F4 | **Montants en flottants** dans les données et dans la chaîne signée (représentation textuelle variable) | Élevée |
| F5 | **Clôture falsifiable** : les montants théoriques enregistrés à la clôture proviennent de **champs cachés du formulaire** renvoyés par le navigateur, et non d'un recalcul serveur à la validation | Critique |
| F6 | **Réouverture de clôture** sans événement chaîné, puis **suppression possible** de la clôture rouverte, avec le droit de base du caissier | Critique |
| F7 | Clôtures non chaînées entre elles, sans ventilation TVA enregistrée, sans grand total de CA stocké ; « validée » et « close » confondues | Élevée |
| F8 | **Numérotation par maximum + 1** sur la chaîne de référence (pas de séquence atomique) : risque de collision sous concurrence ; compteur remis en forme selon AAMM | Élevée |
| F9 | Journal **unique par entité**, verrou global : goulot d'étranglement, incompatible avec le hors-ligne multi-poste | Élevée (architecture) |
| F10 | Mutations en place sur des données fiscales : compteur d'impressions, recalcul « correctif » des totaux de lignes par le recalcul d'entête, mise à jour de la ligne de journal juste insérée | Moyenne |
| F11 | Duplicata chaîné **dépendant du JavaScript** client ; impression sans trace si l'appel échoue | Moyenne |
| F12 | Périmètre d'événements étroit (§ 3.3) : pas de JET au sens NF525 | Élevée |
| F13 | Avoir automatique sur ticket négatif rattaché à la **dernière facture validée du même client**, souvent le client générique : lien d'origine arbitraire | Élevée |
| F14 | Horodatage : V1 en heure du serveur, V2 en UTC, date de facture en heure de l'utilisateur ; trois référentiels | Moyenne |
| F15 | Garde-fous seulement applicatifs, désactivables par constantes cachées ou par modules tiers à crochets | Élevée |

---

## 4. Inventaire des fonctionnalités vérifiées dans le code

| Fonctionnalité | Repère | Remarque |
|---|---|---|
| Grille catégories → produits, catégorie racine, pagination | `takepos/index.php` (chargement des catégories et produits) | |
| Recherche texte et code-barres ; code-barres composé (référence + quantité/poids + prix) | `takepos/ajax/ajax.php` (recherche) | Règle positionnelle paramétrable |
| Balance connectée | `takepos/index.php` (fonction de pesée), constantes `TAKEPOS_WEIGHING_SCALE`, `TAKEPOS_CONNECTOR_TO_WHB_SCALE` | Via pont matériel |
| Plusieurs ventes parallèles par terminal | `takepos/invoice.php` (référence provisoire par « place ») | |
| Ajout, quantité, prix, remise %, note, suppression de ligne | `takepos/invoice.php` (actions addline, updateqty, updateprice, updatereduction, addnote, deleteline) | Droits `run` / `editlines` |
| Remise globale % (écrase les lignes) ou montant (ligne négative) | `takepos/reduction.php`, action update_reduction_global / freezone | |
| Saisie libre à prix et TVA choisis | `takepos/freezone.php` | Désactivable |
| Suppléments rattachés à une ligne | `takepos/invoice.php` (catégorie suppléments) | |
| Regroupement des produits identiques | `takepos/invoice.php` | |
| Choix du client, du contact, client obligatoire non générique | `takepos/index.php`, constantes `TAKEPOS_CHOOSE_CONTACT`, `TAKEPOS_FORBID_SALES_TO_DEFAULT_CUSTOMER` | |
| Prix par niveau client et prix client | `product/class/product.class.php` (sélection du prix de vente) | Utilisé à l'ajout de ligne |
| Encaissement multi-mode, paiement fractionné, rendu monnaie | `takepos/pay.php`, action « valid » | Rendu calculé côté navigateur |
| Paiement direct en un clic, paiement différé | constantes `TAKEPOS_DIRECT_PAYMENT`, `TAKEPOS_DELAYED_PAYMENT` | |
| TPE SumUp, terminal Stripe | `takepos/pay.php`, `takepos/smpcb.php` | Intégrations tierces |
| Multidevise à l'affichage | `takepos/pay.php` | |
| Avoir total depuis l'historique | `takepos/invoice.php` (action creditnote) | Copie négative de toutes les lignes, stock réintégré |
| Historique des ventes | `takepos/invoice.php` (action history) | |
| Ticket : en-tête/pied, TVA groupée, HT, mode de paiement, date d'impression, identifiant de signature, duplicata, ticket cadeau, ticket sans détail | `takepos/receipt.php` | Options forcées en mode LNE |
| Envoi du ticket par courriel (HTML ou PDF) | `takepos/send.php` | |
| Impression navigateur, serveur ESC/POS, pont local | `takepos/invoice.php`, `dolreceiptprinter.class.php` | |
| Ouverture du tiroir | `takepos/ajax/ajax.php` (opendrawer) | **Non journalisée** |
| Afficheur client | constantes `TAKEPOS_CUSTOMER_DISPLAY`, `TAKEPOS_CONNECTOR_TO_WHB_CUSTOMER_DISPLAY` | |
| Bar/restaurant : étages, tables, plan glisser-déposer | `takepos/floors.php` | |
| Envoi cuisine vers 3 imprimantes par catégorie, notes de commande | `takepos/invoice.php` (action order) | |
| Séparation d'addition | `takepos/split.php` | |
| Prise de commande mobile, commande client par QR, menu QR | `takepos/phone.php`, `takepos/public/` | |
| Décrément de stock à la validation, lots, contrôle de stock | `takepos/invoice.php` | |
| Ouverture de caisse avec fond, clôture J/M/A, rapport | `compta/cashcontrol/` | 3 modes seulement |
| Blocage des ventes après clôture du jour | `takepos/invoice.php` (en-tête) | |
| Journal chaîné, contrôle de chaîne, liste filtrable | `blockedlog/admin/blockedlog_list.php`, `blockedlog_control.php` | |
| Archive CSV signée et vérification par téléversement | `blockedlog/admin/blockedlog_archives.php` | |
| Contrôle d'intégrité des fichiers | `blockedlog/admin/filecheck.php` | |
| Multi-terminal | constante `TAKEPOS_NUM_TERMINALS` + suffixes | Pas d'entité terminal |
| Mode école | — | **Absent** |
| Fidélité, cartes cadeaux, avoirs partiels par ligne | — | **Absents** |
| Hors ligne | — | **Absent** (chaque action est un aller-retour serveur) |

---

## 5. Calculs sensibles

### 5.1 TVA et prix d'une ligne

**[constaté]** (fonction de calcul de prix de ligne de `core/lib/price.lib.php`)
1. Total brut = prix unitaire × quantité (× pourcentage d'avancement, sans objet en caisse).
2. Remise de ligne : par défaut appliquée sur le **total de ligne** ; en option, appliquée au prix unitaire **arrondi avant** multiplication par la quantité.
3. **Base HT** : TTC = HT × (1 + taux), arrondi au nombre de décimales des totaux ; **TVA = TTC − HT** (déduite par différence).
4. **Base TTC** : HT = TTC ÷ (1 + taux), arrondi ; **TVA = TTC − HT**.
5. Le bit « NPR » (TVA non perçue récupérable) met la TVA collectée à zéro tout en la calculant pour information.
6. Option d'arrondi non décimal (au pas de 0,05 par exemple) appliquée ensuite sur HT, TVA et TTC.
7. Deux précisions configurables : unitaire et totaux, **éventuellement différentes par devise** (les réglages globaux sont temporairement modifiés pendant le calcul).

**Totaux de la vente** (recalcul d'entête de `core/class/commonobject.class.php`) : par défaut **somme des lignes arrondies** ; en option, recalcul par taux à partir du total HT puis répartition de l'écart sur les lignes. Les lignes sont toujours relues dans le même ordre pour une répartition déterministe. Si des incohérences sont détectées (TTC ≠ HT + TVA + taxes), le recalcul **corrige les lignes en base** de façon silencieuse.

Sur le ticket, la ventilation par taux est la **somme des TVA de lignes** regroupées par taux. **[constaté]**

**Pièges observés**
- Flottants partout : multiplications et divisions en double précision, arrondis par conversion texte ; risque d'écarts d'un centime.
- La base (HT ou TTC) change selon des options (`TAKEPOS_CHANGE_PRICE_HT`, `TAKEPOS_DISCOUNT_TTC`) : un même prix saisi produit des totaux différents.
- Le prix unitaire HT stocké est arrondi lorsque la saisie est TTC : un recalcul depuis l'unitaire HT ne redonne pas forcément la même TVA (cas explicitement traité par le code correctif).
- La TVA déduite par différence absorbe toutes les erreurs d'arrondi.

### 5.2 Remises

- Remise globale % : **remplace** toutes les remises de ligne (perte des remises individuelles).
- Remise globale en montant : ligne négative à **taux unique**, donc TVA fausse dès qu'il y a plusieurs taux dans la vente ; aucune répartition au prorata.
- Prix minimum : contrôle à la modification du prix ou de la remise.

### 5.3 Rendu monnaie

Calculé **dans le navigateur** : reçu + déjà payé − total TTC (pour un avoir, signe inverse) ; affichage en couleur. Le serveur reçoit le montant reçu et l'excédent, **plafonne le paiement au reste à payer** et stocke l'excédent dans le champ de monnaie rendue du paiement. Aucun contrôle serveur de cohérence reçu = imputé + rendu ; arrondi espèces non géré. **[constaté]**

### 5.4 Avoirs

Copie de chaque ligne avec prix unitaire et totaux **négatés** (pas de recalcul), prix d'achat laissé positif, puis recalcul d'entête et validation (événement chaîné avec lien « avoir de »). Avoir **total uniquement** depuis l'écran. Ticket à total négatif : bascule automatique en avoir rattaché à la dernière facture validée du client (F13). **[constaté]**

### 5.5 Totaux de clôture

- Théorique par mode = somme des montants imputés (ventilation paiement ↔ facture) dont la facture vient du module de caisse et du terminal, pour la période ; filtrage par date de paiement (ou date d'événement du journal en mode LNE).
- Espèces attendues = fond + théorique espèces ; écart = déclaré − attendu, **non enregistré** comme écriture (« à faire » dans le code).
- Perpétuel par mode = même somme **sans borne de début**, jusqu'à la fin de période.
- Montant chaîné = somme des trois théoriques.

**Pièges** : la période est découpée en champs année/mois/jour et la fin de jour est fixée à 23:59:59 ; les modes hors LIQ/CB/CHQ sont ignorés ; les entrées/sorties d'espèces sont invisibles ; le théorique transite par le navigateur (F5).

---

## 6. Enseignements pour notre modèle

### 6.1 À reprendre (concepts)

1. **Instantané figé** de l'objet métier dans chaque entrée de journal (liste blanche de champs) avec **dénormalisation des montants clés** (HT, TTC, mode de paiement, références liées) pour des totaux recalculables sans relire les tables métier.
2. **Lien typé vers l'origine** (« avoir de », liste des tickets couverts par un paiement) inclus dans la signature.
3. **Empreinte de genèse aléatoire** par chaîne, et marqueur explicite de rupture de chaîne (désactivation, anomalie).
4. **Drapeau de tête de chaîne** stocké hors de la table pour détecter une troncature de queue. Chez nous : tête de chaîne signée, recopiée au serveur et dans le JET, et non un simple chiffrement.
5. **Version d'algorithme** par enregistrement (crypto-agilité), mais **incluse dans les données signées** (voir 6.2).
6. Archive autoportante : totaux de période et perpétuels dans le fichier, statut de vérification par ligne, outil de contrôle qui distingue corruption et provenance.
7. Blocage des ventes d'une période déjà clôturée.
8. Copie figée dans la ligne de vente du taux de TVA, du prix d'achat, du lot et de l'entrepôt.
9. Prix par niveau client, prix spécifique client, historique de prix daté : utile pour le catalogue et le back-office.
10. Liste déclarative des fichiers du périmètre fiscal avec empreintes par version, à transposer en empreinte de build signée.

### 6.2 À éviter

1. Signature **symétrique** et clé sur le serveur de données → nous : ML-DSA-87 + ECDSA P-384, clés hors base, vérification publique.
2. Choix d'algorithme par un champ **non signé** → nous : `hash_alg`, `alg_id`, `key_id`, version de format et version logicielle **dans le périmètre signé**, politique de vérification versionnée qui refuse toute rétrogradation.
3. Flottants → `rust_decimal`, sérialisation canonique des montants (échelle fixe).
4. Ticket = facture ERP, brouillons fiscaux mutables, table encodée dans une référence → entités distinctes : **commande/panier** (mutable, hors périmètre fiscal, mais lignes annulées journalisées au JET) et **ticket** (immuable dès validation).
5. Numérotation par maximum + 1 → séquence atomique **par poste** sans trou.
6. Journal **unique par entité** avec verrou global → une chaîne par poste, fusion par ajout au serveur.
7. Clôture recalculée **côté client**, rouvrable et supprimable → clôture calculée par `caisse-fiscal`, signée, chaînée à la précédente, **jamais rouvrable** (correction = clôture rectificative).
8. Compteur d'impressions **muté** → chaque impression ou duplicata est un **événement JET** ajouté, le numéro d'exemplaire en découle.
9. Mutation de la ligne de journal juste insérée → calculer l'anomalie avant d'insérer.
10. Dépendance à un service distant pour signer → signature locale, hors ligne.
11. Périmètre réduit à trois modes de paiement → modes de paiement extensibles, chacun ventilé dans les clôtures.
12. Remise globale en montant à taux unique et remise % qui écrase → remise de ticket **répartie au prorata par taux**, remises de ligne conservées et tracées.
13. Avoir rattaché « au dernier ticket du client » → l'avoir référence **explicitement** le ticket et les lignes d'origine ; avoir partiel par ligne.
14. Rendu monnaie calculé dans l'IHM seule → calcul dans `caisse-domain`, invariant « reçu = imputé + rendu » vérifié et signé.
15. Garde-fous seulement applicatifs → en plus : triggers SQLite/PostgreSQL bloquants, rôles séparés, `REVOKE`.

### 6.3 Idées

- **Entité Terminal** explicite (identifiant, établissement, entrepôt, comptes par mode, imprimantes, gabarit, client par défaut) au lieu de constantes suffixées : réutilisable pour les « postes virtuels » web.
- **Grand total perpétuel stocké** dans chaque clôture (CA HT, TVA par taux, TTC, et par mode de paiement), recalculable à partir du journal pour contrôle croisé, comme le fait Dolibarr à la volée.
- **Événement de suppression de paiement** avec montant négatif (contre-passation) : bon modèle pour nos annulations de règlement.
- **Code-barres composé** (poids ou prix) et routage cuisine par catégorie : fonctions simples à forte valeur.
- **Suppléments** comme lignes enfants : base possible de nos modificateurs, à enrichir (groupes d'options, min/max, prix).
- Statut de vérification **par ligne** dans l'archive, utile pour l'outil `caisse-verify`.

### 6.4 Corrections apportées à l'étude documentaire

| Point de l'étude existante | Constat dans le code v24 |
|---|---|
| « Clôture rouvrable sans trace » | Confirmé, et aggravé : la clôture rouverte devient **supprimable**, avec le seul droit « utiliser la caisse » ; le théorique est en outre fourni par le navigateur |
| « Ticket Z sans ventilation par TVA » | Le rapport **affiche** HT et TVA par taux, mais ces montants ne sont **ni stockés ni chaînés** |
| « Clé HMAC en clair, réécrite à chaque événement » | En v24, clé chiffrée ou obscurcie par une clé distante ; la réécriture n'a lieu qu'à la migration de mode. Nouvelle faiblesse : dépendance réseau (F3) |
| « Le JET n'existe pas » | Confirmé ; liste exacte des événements en § 3.3 |
| « Multi-tarifs [à vérifier] » | Confirmé : niveau de prix et prix client appliqués à l'ajout de ligne |
| « Modificateurs absents » | Partiellement faux : suppléments en lignes enfants (catégorie dédiée) |
| « Outil de vérification autonome [à vérifier] » | Vérification seulement **dans l'instance** (HMAC = secret requis) |
| Non mentionné | Restriction aux modes LIQ/CB/CHQ en mode LNE ; numérotation par maximum + 1 ; rétrogradation possible du format de signature (F1) |
