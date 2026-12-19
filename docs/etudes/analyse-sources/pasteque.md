# Analyse du code source : Pastèque (serveur, Desktop, Android, JSAdmin)

> **Clean room.** Ce document décrit en nos propres mots ce que fait le code de Pastèque (GPL-3.0 ; JSAdmin sans licence déclarée, traité comme copyleft). Aucun code, DDL, requête ni texte du projet n'est reproduit. Les chemins et noms de classes ou de tables ne servent que de repères.
>
> Date de l'analyse : 18/12/2026. Ce document complète l'étude fonctionnelle [../solutions-existantes/pasteque.md](../solutions-existantes/pasteque.md), fondée sur la documentation, et **la corrige** sur plusieurs points marqués « Correction ».
> Exigences citées : [../../legal/obligations-caisse.md](../../legal/obligations-caisse.md). Conception cible : [../../conception/modele-stockage.md](../../conception/modele-stockage.md).

---

## 1. Cartographie du code et versions analysées

| Dépôt | Commit (date) | Version déclarée | Techno | Rôle |
|---|---|---|---|---|
| `pasteque-server` | `bad37b9` (20/03/2024) | 8.9 (CHANGELOG du 15/09/2022, `VersionAPI`) | PHP, Slim, Doctrine ORM ; MySQL, PostgreSQL ou SQLite | API REST, source de vérité, enregistrements fiscaux, archives, interface « fiscal » en lecture, mode miroir |
| `pasteque-desktop` | `2ced38d` (12/08/2026) | 8.25 (11/08/2026) | Java Swing, base locale H2 | Poste de caisse principal (le plus actif) |
| `pasteque-android` | `1c4ffdb` (09/07/2020) | 8.2.6 (manifeste) | Java Android | Poste mobile, **figé depuis 2020** |
| `pasteque-jsadmin` | `52e59f2` (07/08/2024) | 8.25 (06/08/2024) | Vue 2, IndexedDB comme cache | Back-office web : catalogue, clients, Z, rapports, export comptable |

### 1.1 Serveur (`pasteque-server/`)

| Emplacement | Contenu |
|---|---|
| `src/lib/Model/` | Entités Doctrine. Chaque classe déclare ses champs simples et ses associations. Une association « embarquée » est une composition (ligne de ticket, paiement, taxe de ticket, sous-totaux de session). |
| `src/lib/Model/FiscalTicket.php` | Enregistrement fiscal autonome et chaîné (voir § 3) |
| `src/lib/Model/Archive.php`, `ArchiveRequest.php` | Archives signées et file des demandes d'archivage |
| `src/lib/API/*API.php` | Logique métier par ressource. Les plus sensibles : `TicketAPI` (écriture d'un ticket et de son double fiscal), `CashsessionAPI` (ouverture, clôture, Z, résumé de session), `FiscalAPI` (lecture des séquences fiscales), `SyncAPI` (téléchargement groupé des données de référence vers les postes) |
| `src/lib/CommonAPI/ArchiveAPI.php` | Création des archives (ZIP signé GPG) |
| `src/lib/FiscalMirrorAPI/FiscalAPI.php` | Import des enregistrements fiscaux sur un serveur miroir |
| `src/lib/System/` | DAO Doctrine, authentification (JWT), modules d'identité et de base (une base par compte : multi-locataire via fichier ini) |
| `src/http/routes/` | Routes Slim : `ticket.php`, `cash.php`, `fiscal.php` (consultation, export, import miroir, archives), `sync.php`, etc. |
| `res/database/*/schema.sql` | Schémas générés (légèrement en retard sur les modèles : par ex. le libellé des remises est absent du schéma) |
| `bin/` | Scripts CLI : `createarchive.php` (traitement des demandes d'archive), `check/fiscalstatus.php` (vérification des chaînes), `check/failures.php`, `check/file_checksums.php` (empreintes des sources), `backup/mirror_ftickets.php` et `export_ftickets.php` |
| `tests/` | PHPUnit : modèles, API, HTTP, miroir fiscal |

### 1.2 Desktop (`pasteque-desktop/src/fr/pasteque/pos/`)

| Paquet | Contenu |
|---|---|
| `ticket/` | Modèles côté poste : `TicketInfo`, `TicketLineInfo`, `TicketTaxInfo`, `CashSession`, `ZTicket`, `CashMove`, `ProductInfoExt`, `TariffInfo`… |
| `sales/` | Écran de vente, `OrderManager` (commande en cours), `CompositionManager` (menus), `TaxesLogic` (ventilation de la TVA), `JRefundLines` (remboursements), `ReceiptSplit` (partage d'addition), `restaurant/` (plans de salle, tables) |
| `panels/` | Ouverture (`JPanelOpenMoney`) et clôture de caisse (`JPanelCloseMoney`, `JClosePeriodDialog`), mouvements d'espèces (`JPanelPayments`), modèle du Z (`PaymentsModel`) |
| `payment/` | Modes de paiement, rendu monnaie (`PaymentInfo` et paiement « retour ») |
| `caching/` | Base locale H2 : cache des données de référence, file d'envoi des tickets (`CallQueue`), commandes en attente (`TicketsCache`), mouvements d'espèces (`CashMoveCache`) |
| `printer/` | ESC/POS, JavaPOS, afficheur client ; gabarits d'impression XML et scripts (`printer/document/*PrintScript`) |
| `scale/` | Balances (protocoles Dialog 06 « 8217 », Adam, Samsung/CAS) |
| `terminal/yavin/` | TPE Yavin via API locale (8.25) |
| `scripting/` | Moteurs BeanShell et Velocity, qui exécutent des ressources téléchargées du serveur |
| `util/Price.java` | Arithmétique monétaire (en `double`) |

### 1.3 Android (`pasteque-android/app/src/main/java/fr/pasteque/client/`)

`models/` (Ticket, TicketLine, Session, ZTicket, Composition, Stock, Inventory…), `data/DataSavable/` (persistance par fichiers sérialisés), `sync/` (envoi des tickets et des sessions), `drivers/` (imprimantes Epson, Woosim, LKP, Star mPOP, Powa), `payment/` (processeurs Atos, Payleven). Le modèle `Stock`/`Inventory` est un **reste d'une API antérieure** : le serveur 8.9 n'a aucune ressource de stock.

### 1.4 JSAdmin (`pasteque-jsadmin/src/`)

`models/` (définitions de formulaires par ressource), `screens/` et `views/` (un écran par ressource) : catégories, produits, étiquettes produit (code-barres, PDF), zones tarifaires, taxes, modes de paiement, devises, clients, profils de remise, rôles, utilisateurs, caisses, plans de salle, ressources, préférences, tickets, **Z**, ventes par produit, par catégorie, détail des ventes, **export comptable** (`screens/accounting.js`). Import CSV (`csvparser.js`, `doc/csv_import.md`).

---

## 2. Modèle de données conceptuel extrait du code

Conventions : « réf. » = identifiant métier texte unique ; montants en `double` partout dans le code (voir § 5). Les noms d'entités ci-dessous sont les nôtres.

### 2.1 Vente

**Ticket (vente encaissée)** (repère `Model/Ticket.php`, table `tickets`)

| Attribut conceptuel | Type | Rôle |
|---|---|---|
| identifiant technique | entier | clé interne, sans valeur métier |
| caisse | réf. Caisse | poste émetteur |
| numéro de session | entier | séquence de la session de caisse du poste |
| numéro de ticket | entier | **attribué par le poste** ; unique par caisse ; 0 réservé |
| date | horodatage | date du paiement, **fournie par le poste** |
| vendeur | réf. Utilisateur | obligatoire |
| client | réf. Client, facultatif | |
| zone tarifaire, profil de remise | facultatifs | contexte de prix appliqué |
| nombre de couverts | entier, facultatif | restauration |
| total HT avant remise ticket, total TTC avant remise ticket | décimal, facultatifs | |
| taux de remise ticket | décimal (fraction) | remise globale en pourcentage |
| total HT final, total TTC final | décimal | après remise |
| variation de solde client | décimal | positif = recharge ou avoir, négatif = dette ou consommation de prépayé |
| lignes, taxes, paiements | compositions | voir ci-dessous |

Règles d'intégrité constatées :
- unicité (caisse, numéro) ;
- écriture refusée si la session (caisse, séquence) n'existe pas ou n'est pas ouverte ;
- réécriture refusée sauf si le contenu est strictement identique (envoi idempotent) ;
- **aucune vérification des montants côté serveur** : ni recalcul des lignes, ni contrôle de la somme des taxes, ni contrôle que les paiements soldent le ticket ;
- **pas de type de ticket ni de lien vers un ticket d'origine** : le poste connaît un type « remboursement » (`TicketInfo.RECEIPT_REFUND`), mais ce type n'est pas transmis. Un remboursement est donc un ticket ordinaire avec des quantités négatives, sans référence au ticket remboursé.

Cycle de vie côté serveur : un seul état, « enregistré », immuable. Côté poste : commande en cours (modifiable, locale) → payée → mise en file d'envoi → envoyée (supprimée de la file).

**Ligne de ticket** (`Model/TicketLine.php`, `ticketlines`) : rang d'affichage (clé avec le ticket), produit (facultatif : ligne libre possible), **libellé copié**, prix unitaire HT **ou** TTC (un seul des deux est renseigné, selon le mode de saisie du poste), quantité (décimale, négative pour un retour), prix HT ou TTC avant remise, **taux de TVA copié** et référence de taxe, taux de remise de ligne, prix final HT ou TTC. Le champ renseigné, HT ou TTC, indique le mode de calcul de la ligne.

**Taxe de ticket** (`TicketTax`) : par (ticket, taxe), avec le taux copié, la base HT et le montant de TVA. Ce sont les **valeurs de référence** pour la TVA (calculées par le poste, § 5).

**Paiement de ticket** (`TicketPayment`) : rang, mode de paiement, devise, montant en devise principale, montant dans la devise du paiement. **Le rendu monnaie est un paiement supplémentaire de montant négatif**, dans le mode « retour » choisi (voir § 2.2).

**Modificateurs** : il n'en existe pas (pas d'options, suppléments ni commentaires de ligne structurés). Les compositions (§ 2.5) en tiennent lieu.

**Remises** : trois mécanismes, tous exprimés en **taux** (jamais en montant fixe) :
- taux par défaut du produit (si la remise est activée sur le produit) ;
- remise de ligne manuelle ;
- remise de ticket, issue d'un profil client ou saisie manuellement.

La « remise » (`Model/Discount.php`) est une règle datée (début et fin facultatifs) avec un taux et un code-barres (coupon scannable). Le profil de remise est un libellé et un taux, rattaché à un client.

**Commande en attente / table** : **uniquement locale au poste** (`SharedTicketInfo`, table H2 `sharedTickets` ; le commentaire de `DataLogicReceipts` indique qu'elles ne sont plus partagées). Côté serveur, `OrderAPI` pointe vers un modèle `Order` qui n'existe pas : c'est du code mort. *Correction de l'étude : les commandes partagées entre postes n'existent pas en v8 ; il n'y a pas non plus de commande externe (v9) dans ce code.*

### 2.2 Paiements

**Mode de paiement** (`PaymentMode`) : réf., libellé, libellé de retour (pour le rendu), type (standard, rattaché à un client, dette, prépayé), visible, ordre, image. Il porte :
- des **valeurs faciales** (`PaymentModeValue`) : billets, pièces ou titres prédéfinis, avec image ;
- des **règles de retour** (`PaymentModeReturn`) : « à partir d'un excédent de X, rendre dans le mode Y ». Par exemple, un excédent de titre-restaurant sous un seuil n'est pas rendu (ou est rendu en avoir), au-delà il est rendu en espèces. Le poste retient la dernière règle dont le seuil est atteint (`PaymentMode.getReturnModeId` côté Desktop).

Les codes `cash`, `cashrefund`, `debt`, `debtpaid` et `prepaid` sont interprétés en dur par le poste.

**Devise** (`Currency`) : réf., symbole, séparateurs, format, **taux vers la devise principale**, indicateur « principale ». Un paiement en devise stocke les deux montants.

Les permissions par mode de paiement sont gérées côté poste : la clé du mode est une permission du rôle (`JPaymentSelect`).

### 2.3 Sessions de caisse, fond, mouvements d'espèces

**Session de caisse** (`Model/CashSession.php`, `sessions`), identifiée par (caisse, séquence) :

| Attribut | Rôle |
|---|---|
| séquence | numéro perpétuel par caisse ; 0 réservé |
| continue | indique si la séquence a été suivie sans interruption (indicateur fourni par le poste) |
| date d'ouverture, date de clôture | **écriture unique** (refus de modification) |
| fond d'ouverture, espèces comptées à la clôture, espèces attendues | |
| nombre de tickets, nombre de couverts | écriture unique |
| CA de la session (« cs ») | **HT**, écriture unique |
| cumul période, cumul exercice, cumul perpétuel | « grands totaux » **HT** |
| sous-totaux embarqués | par mode de paiement et devise ; par taxe (base et montant de la session, de la période, de l'exercice) ; par catégorie (montant HT) ; par catégorie et taxe ; par client (variation de solde) |

Cycle de vie : *créée vide* (à la première demande, ou automatiquement à la clôture de la précédente) → *ouverte* (date et fond d'ouverture) → *clôturée* (date de clôture et totaux ; elle devient en lecture seule) → la session suivante est créée avec les cumuls reportés.

Type de clôture (simple, période, exercice) : choisi par l'opérateur à chaque clôture (`JClosePeriodDialog`). Il détermine la remise à zéro des cumuls de la session suivante : une clôture « période » remet à zéro le cumul période ; une clôture « exercice » remet à zéro les cumuls période et exercice, ainsi que les cumuls de taxes. **Ce type n'est pas persisté** : c'est un attribut transitoire, absent de la table et du contenu fiscal.

**Mouvements d'espèces** (`CashMove`, Desktop) : montant signé, date, session. **Ils restent stockés dans la base locale H2 du poste et ne sont jamais envoyés au serveur.** Ils ne servent qu'à calculer les espèces attendues dans le tiroir et apparaissent sur le Z imprimé, mais pas dans le Z enregistré. Le comptage des pièces à la clôture est lui aussi local (rappel lors de l'ouverture suivante).

### 2.4 Clôtures et totaux

Il n'existe pas d'entité « clôture » distincte : **le Z est la session clôturée**, figée dans un enregistrement fiscal de type « z » (voir § 3).
- Les totaux du Z (paiements, taxes, catégories, soldes clients, nombre de tickets, CA) sont **calculés par le poste** et transmis tels quels. Le serveur propose un calcul de contrôle (`CashsessionAPI::summary`) qui sert seulement d'aperçu au Desktop : il n'est pas comparé aux valeurs reçues.
- Les cumuls période et exercice sont aussi fournis par le poste (`CashSession.close` côté Desktop) ; seul le cumul perpétuel est recalculé par le serveur, et seulement s'il est absent de la requête.
- **Il n'y a pas d'enregistrement de clôture mensuelle ou annuelle autonome** : une clôture « période » ou « exercice » est un Z journalier dont l'effet sur les cumuls de la session suivante diffère. *Correction de l'étude : la clôture mensuelle ou annuelle existe sous cette forme minimale, sans enregistrement propre et par caisse (aucun cumul multi-caisses).*

### 2.5 Catalogue

| Entité | Attributs clés | Relations, règles |
|---|---|---|
| **Catégorie** | réf. unique, libellé, ordre, image | parent facultatif (arbre) |
| **Produit** (`Product`) | réf. unique, libellé, **un seul code-barres** (texte, sans unicité imposée en base), prix d'achat HT facultatif, **prix de vente HT** (le poste en déduit le TTC), visible, vente au poids, à la contenance ou au temps (type et contenance de référence pour le prix unitaire), ordre, remise activée et taux par défaut, **prépaiement** (le produit recharge le compte client), **composition** (menu), image | 1 catégorie, 1 taxe ; les groupes de composition sont embarqués |
| **Groupe de composition** | libellé, ordre, image | appartient à un produit composition ; contient n produits proposés (ordre) |
| **Taxe** | libellé, taux (fraction) | pas de date de validité ni de code légal (ex. code de régime) |
| **Zone tarifaire** | réf., libellé, ordre | prix par produit : prix HT facultatif et taxe de substitution facultative (par ex. vente à emporter ou sur place) |
| **Variantes** | absentes | il faut créer un produit par déclinaison |
| **Image** | (modèle, identifiant) → binaire et type MIME | stockage générique en base |

Le Desktop gère aussi un client portant une **taxe de substitution** (`TaxesLogic.getTaxInfo`) : par exemple un client exonéré ou soumis à un taux particulier.

### 2.6 Stocks

**Inexistants** dans le serveur 8.9 et dans le Desktop. Le modèle Android (stock, seuil de sécurité, maximum, inventaire disponible, perdu ou défectueux) date d'une API antérieure et n'est plus alimenté. *Correction de l'étude : aucune gestion de stock n'est implémentée dans le code actuel.*

### 2.7 Clients, comptes, fidélité, avoirs

**Client** (`Customer`) : nom d'affichage, numéro de carte (préfixe et longueur fixes côté serveur), identité, coordonnées, **solde unique** (positif = prépayé, négatif = dette), **plafond de dette**, note, visible, date d'expiration, image. Relations facultatives : zone tarifaire, profil de remise, taxe de substitution.
- Le solde est **mis à jour (en place) par le serveur** à chaque ticket qui comporte une variation de solde. Un historique par session existe dans les sous-totaux du Z.
- Pas de points de fidélité, pas de carte cadeau, pas d'avoir nominatif distinct : l'avoir et le prépayé se confondent dans le solde. Un script de correction (`bin/fixes/recomputepre8.3custbalances.php`) révèle que des soldes faux ont déjà dû être recalculés.

### 2.8 Utilisateurs, rôles, permissions

**Utilisateur** : nom, mot de passe haché (facultatif), actif, carte (badge), image, 1 rôle. **Rôle** : nom et liste de permissions sous forme de texte libre (noms de classes d'écran, clés `button.*` et `sales.*`, clés des modes de paiement).
- **Le serveur ne vérifie aucune permission** : la fonction prévue pour le faire (`APICaller::checkPermission`) accepte tout utilisateur authentifié. Le contrôle n'existe que dans l'interface des postes (`AppUser.hasPermission`).
- L'authentification à l'API se fait par un seul identifiant par compte (base), sous la forme d'un jeton JWT HMAC renouvelé à chaque réponse. Le vendeur d'un ticket est une donnée déclarative envoyée par le poste.

### 2.9 Établissements, postes, caisses

**Caisse** : réf. unique, libellé, prochain numéro de ticket et prochain numéro de session (indicatifs, mis à jour par le serveur après coup). **Il n'y a pas d'entité établissement ou magasin** : un compte, c'est-à-dire une base, représente un commerçant, et plusieurs caisses se partagent le catalogue. Le multi-établissements passe par plusieurs comptes.

### 2.10 Restauration

**Salle** (`Floor`) : libellé, ordre, image de fond. **Table** (`Place`) : libellé, coordonnées x/y, rattachée à une salle. Une table ouverte est une commande locale du poste. L'envoi en cuisine est une **impression de la commande** sur une imprimante dont le filtre « commandes » est activé (`JPanelTicket.printOrder`, configuration des périphériques). Il n'y a ni suivi des lignes déjà envoyées, ni écran cuisine, ni état de préparation. Les réservations existent dans le code mais leur bouton est désactivé (code mort).

### 2.11 Paramétrage

**Option** (nom, contenu texte, indicateur « système ») : transmise aux postes par la synchronisation (par ex. l'URL du back-office). **Ressource** (libellé, type texte, image ou binaire, contenu) : logos, en-têtes et pieds de ticket, **gabarits d'impression et scripts BeanShell ou Velocity exécutés par le Desktop**. La configuration locale du poste (périphériques, raccourcis, zone tarifaire par défaut) est stockée dans un fichier de propriétés.

### 2.12 Journal fiscal et audit

**Enregistrement fiscal** (`FiscalTicket`, `fiscaltickets`) : clé composite (type, séquence, numéro), date d'enregistrement (horloge du serveur), contenu JSON autonome, empreinte chaînée.
- Types : `tkt` (ticket) et `z` (session clôturée). Le champ est libre et des types personnalisés sont prévus.
- Séquences : identifiant de caisse sur 10 chiffres (complété par des zéros) ; `failure-<caisse>` pour les rejets d'une caisse ; `failure-general` pour les rejets illisibles.
- Numéro : continu dans (type, séquence), attribué par le serveur. Le **numéro 0 est un enregistrement sentinelle de fin de séquence** (« EOS »), voir § 3.

**Archive** : numéro, informations (JSON : compte, période, date de génération, numéro, indicateur de purge), contenu binaire (ZIP signé GPG), « empreinte » du contenu, empreinte chaînée. **Demande d'archive** : période (au plus 1 an, dans le passé), indicateur « en cours ».

**Il n'y a pas de JET** : aucun journal des connexions, ouvertures de tiroir, réimpressions, changements de paramètres, de prix ou de version. Les seuls événements tracés sont les rejets (séquences `failure-*`).

### 2.13 Diagramme (nos termes)

```mermaid
erDiagram
    COMPTE ||--o{ CAISSE : regroupe
    COMPTE ||--o{ PRODUIT : catalogue
    CAISSE ||--o{ SESSION_CAISSE : "séquence perpétuelle"
    SESSION_CAISSE ||--o{ VENTE : contient
    SESSION_CAISSE ||--o{ SOUS_TOTAL_SESSION : "par paiement, taxe, catégorie, client"
    SESSION_CAISSE ||--o| ENREG_FISCAL : "figée en Z"
    VENTE ||--|{ LIGNE_VENTE : comporte
    VENTE ||--|{ TAXE_VENTE : "ventilation TVA"
    VENTE ||--o{ REGLEMENT : "dont rendu négatif"
    VENTE ||--|| ENREG_FISCAL : "doublée par"
    VENTE }o--|| UTILISATEUR : vendeur
    VENTE }o--o| CLIENT : "client facultatif"
    VENTE }o--o| ZONE_TARIFAIRE : contexte
    LIGNE_VENTE }o--o| PRODUIT : "copie libellé et taux"
    LIGNE_VENTE }o--|| TAXE : taux
    REGLEMENT }o--|| MODE_PAIEMENT : mode
    REGLEMENT }o--|| DEVISE : devise
    MODE_PAIEMENT ||--o{ VALEUR_FACIALE : propose
    MODE_PAIEMENT ||--o{ REGLE_RETOUR : "rendu selon excédent"
    PRODUIT }o--|| CATEGORIE : classe
    PRODUIT }o--|| TAXE : "taxe par défaut"
    PRODUIT ||--o{ GROUPE_COMPOSITION : "si menu"
    GROUPE_COMPOSITION ||--o{ PRODUIT : "choix proposés"
    CATEGORIE }o--o| CATEGORIE : parent
    ZONE_TARIFAIRE ||--o{ PRIX_ZONE : "prix et taxe de substitution"
    PRIX_ZONE }o--|| PRODUIT : concerne
    CLIENT }o--o| PROFIL_REMISE : remise
    CLIENT }o--o| ZONE_TARIFAIRE : tarif
    UTILISATEUR }o--|| ROLE : "permissions texte"
    SALLE ||--o{ TABLE_RESTO : place
    ENREG_FISCAL }o--o{ ARCHIVE : "exporté dans"
    ARCHIVE ||--o| ARCHIVE : "chaînée à la précédente"
```

---

## 3. Mécanismes de conformité fiscale réellement implémentés

### 3.1 Double stockage : base métier et enregistrements fiscaux

À chaque ticket reçu (`TicketAPI::write`) :
1. contrôles (numéro différent de 0, absence de doublon, session ouverte) ; en cas d'échec, un **enregistrement de rejet** est écrit dans la séquence `failure-<caisse>` avec le contenu reçu et le motif, puis l'erreur est renvoyée ;
2. écriture du ticket métier et mise à jour du solde client, **validées dans une première transaction** ;
3. **dans une seconde transaction**, création de l'enregistrement fiscal : lecture du dernier numéro de la séquence, numéro + 1, date du serveur, contenu JSON « pierre » (ticket dénormalisé : libellés de caisse, de mode de paiement et de devise, nom du vendeur, identité du client, **version du serveur**), empreinte, écriture, mise à jour de la sentinelle EOS. Si l'unicité est violée, le serveur réessaie avec le numéro suivant (gestion de la concurrence ajoutée en 8.8) ;
4. mise à jour du « prochain numéro de ticket » de la caisse.

La clôture d'une session (`CashsessionAPI::write`) suit le même principe pour le type `z`, mais dans **une seule transaction** qui écrit la session, l'enregistrement fiscal, la sentinelle EOS et la session suivante.

### 3.2 Chaînage et « signature »

- L'empreinte de l'enregistrement n est un **hachage SHA3-512 sans clé**, calculé sur la concaténation de l'empreinte de n-1, de la séquence, du numéro, de la date (horodatage Unix) et du contenu JSON. Elle est préfixée par le nom de l'algorithme (agilité minimale). Avant la version 8.7, l'empreinte était un **bcrypt** (`password_hash`).
- La vérification (`FiscalTicket::checkSignature`, `bin/check/fiscalstatus.php`) recalcule la chaîne, détecte les numéros manquants et les empreintes fausses, et contrôle que la sentinelle EOS pointe bien vers le dernier enregistrement (détection d'une troncature de fin de chaîne).
- La sentinelle EOS (numéro 0) est **réécrite à chaque nouvel enregistrement** (son empreinte et sa date changent). C'est donc un enregistrement modifiable dans la table fiscale, par conception.

### 3.3 Clôtures

Voir § 2.3 et 2.4 : il s'agit d'un Z par session et par caisse, avec cumuls période, exercice et perpétuel HT, chaînés dans la séquence `z` de la caisse. La date d'ouverture, la date de clôture, le CA et les compteurs sont protégés contre la modification au niveau du modèle.

### 3.4 Archives

- Demande d'archive sur une période d'au plus 1 an, traitée par un script CLI (`bin/createarchive.php`) ou depuis l'interface « fiscal ».
- Contenu : pour chaque (séquence, type), des fichiers JSON par lots de 100 enregistrements, avec un indicateur « empreinte vérifiée » calculé au moment de l'export, plus un fichier de métadonnées. Le tout est zippé, puis **signé GPG** (signature binaire attachée) avec la clé désignée par son empreinte dans la configuration, sans phrase de passe.
- L'archive est stockée **dans la base** (colonne binaire) et chaînée à l'archive précédente ; une sentinelle EOS existe aussi pour les archives. La demande traitée est **supprimée** (DELETE).
- L'indicateur « purgé » est toujours faux : **aucune purge n'est implémentée**.

### 3.5 Miroir fiscal

Un serveur configuré en mode miroir accepte l'import d'enregistrements fiscaux (JSON ou ZIP, via l'API ou par téléversement). Il refuse d'écraser un enregistrement existant dont le contenu ou l'empreinte diffère. Le script `mirror_ftickets.php` pousse les enregistrements vers le miroir (avec un mot de passe lu sur l'entrée standard, prévu pour un cron).

### 3.6 Mode école

**Absent** du serveur et du Desktop. Android possède un « mode démo » : une connexion à un compte de démonstration prévu à la compilation (désactivé par défaut). Ce n'est pas un mode formation isolé.

### 3.7 Faiblesses constatées dans le code

| # | Faiblesse | Repère | Conséquence |
|---|---|---|---|
| F1 | L'empreinte est un **hachage sans clé** : toute personne qui a accès à la base peut recalculer une chaîne falsifiée cohérente, sentinelle EOS comprise | `FiscalTicket::sign` | L'inaltérabilité repose sur la confiance envers l'hébergeur (déjà relevé dans l'étude, confirmé ici) |
| F2 | **bcrypt tronque son entrée à 72 octets** : avec l'ancien algorithme, seuls le début de l'empreinte précédente (60 caractères) et quelques caractères de la séquence étaient effectivement couverts. **Les contenus des enregistrements antérieurs à la 8.7 ne sont pas protégés** | `FiscalTicket::sign` (mode bcrypt) | Historique 2017-2021 falsifiable sans casser la chaîne |
| F3 | Même défaut pour les **archives** : l'« empreinte du contenu » et le chaînage reposent encore sur bcrypt, donc ne couvrent que les 72 premiers octets. Seule la signature GPG, détachable et non vérifiée par le serveur, protège réellement le contenu | `Archive::setContent`, `Archive::sign` | Le chaînage des archives est sans valeur probante |
| F4 | Ticket métier et enregistrement fiscal sont écrits dans **deux transactions distinctes** : une panne entre les deux laisse un ticket sans double fiscal, sans détection automatique (le poste considère l'envoi réussi) | `TicketAPI::write` | Trou fiscal silencieux possible |
| F5 | **Le numéro de ticket du poste n'est pas contrôlé** : ni continuité, ni croissance. Seule la numérotation fiscale côté serveur est continue, et elle ne reflète que l'ordre d'arrivée | `TicketAPI::write` | Un ticket détruit sur le poste avant l'envoi ne laisse aucune trace |
| F6 | **Montants et totaux du Z fournis par le poste et non recalculés** ; cumuls période et exercice fournis par le client ; cumul perpétuel accepté s'il est fourni | `CashSession::merge`, `CashsessionAPI::write` | Un poste modifié peut déclarer n'importe quel total |
| F7 | Le **type de clôture** (période, exercice) n'est pas persisté : impossible de savoir a posteriori quelle clôture a remis les cumuls à zéro, et il n'existe pas d'enregistrement mensuel ou annuel autonome | `CashSession` (attribut transitoire) | Grand total « période » invérifiable |
| F8 | **Grands totaux en HT seulement**, sans TTC ni total des annulations ou remboursements séparé | `sessions` | Écart avec la doctrine (totaux TTC et par taux attendus) |
| F9 | Mises à jour en place de données métier : solde client, prochain numéro de la caisse, **sentinelles EOS**, suppression des demandes d'archive. Aucune protection en base (droits, déclencheurs) | divers | La table fiscale n'est pas en ajout seul au sens strict |
| F10 | **Remboursement sans référence** au ticket d'origine, sans type distinct | `Ticket` | Pas de contre-passation traçable |
| F11 | **Pas de JET** : réimpressions (marquées « duplicata » à l'impression seulement, `TicketPrintScript`), ouvertures de tiroir sans vente, connexions, paramètres, versions : rien n'est journalisé | — | Exigence JET non couverte |
| F12 | **Mouvements d'espèces et comptages locaux au poste**, jamais transmis | `CashMoveCache` | Écarts de caisse non auditables |
| F13 | File d'envoi hors ligne du Desktop dans une base H2 **modifiable** (les lignes sont supprimées après l'envoi) ; les commandes en attente sont mises à jour en place | `CallQueue`, `TicketsCache` | Rien ne protège les ventes non encore envoyées |
| F14 | Le **miroir ne vérifie pas les empreintes** à l'import (il refuse seulement l'écrasement) et accepte une sentinelle EOS | `FiscalMirrorAPI` | Le miroir ne prouve que la copie, pas la cohérence |
| F15 | **Permissions non vérifiées par le serveur** ; identifiant unique par compte ; vendeur déclaratif | `APICaller::checkPermission` | Imputabilité faible |
| F16 | Date du ticket fournie par le poste, sans fuseau horaire (colonnes sans fuseau) ; seule la date fiscale vient du serveur | modèles | Horodatage fragile |
| F17 | Le Desktop **exécute des scripts BeanShell et Velocity téléchargés du serveur** pour l'impression | `scripting/`, ressources | Surface d'attaque : impression ou calcul altérables à distance |
| F18 | Numérotation de la séquence fiscale fondée sur l'identifiant technique de la caisse, et non sur sa référence | `getTicketSequence` | Fragile en cas de restauration ou de migration |

---

## 4. Fonctionnalités réellement implémentées (vérifiées dans le code)

| Domaine | Fonctionnalité | Repère |
|---|---|---|
| Vente | Saisie par catalogue, recherche et code-barres ; quantités décimales ; ligne libre (sans produit) ; modification du prix, du libellé et de la taxe de ligne (selon les permissions) | `sales/JPanelTicket`, `JProductLineEdit` |
| Vente | Remise de ligne et remise de ticket (taux) ; profils de remise ; coupons datés par code-barres | `OrderManager`, `DiscountProfilePicker`, `Model/Discount` |
| Vente | Menus ou compositions à groupes de choix ; composants à prix nul | `CompositionManager`, `OrderManager.addSubproduct` |
| Vente | Vente au poids, à la contenance ou au temps ; balances série | `scale/`, `ProductScaleDialog` (Android) |
| Vente | Zones tarifaires (prix et taxe de substitution), zone par défaut par poste (8.25) | `TariffInfo`, `Model/TariffArea` |
| Vente | Commandes en attente multiples, renommables (locales) | `TicketsCache`, `JOrderRenameDialog` |
| Vente | Partage d'addition | `ReceiptSplit` |
| Vente | Remboursement par sélection de lignes (une unité, une ligne, tout) en quantités négatives | `JRefundLines` |
| Vente | Réimpression d'un ticket, avec mention de réimpression | `JTicketsBagTicket`, `TicketPrintScript` |
| Paiement | Multi-paiement, multi-devise, valeurs faciales, règles de rendu par seuil, blocage des paiements excessifs | `payment/`, `PaymentInfo` |
| Paiement | Compte client : prépayé (recharge par produit « prépaiement »), dette avec plafond, remboursement de dette | `Customer::addPrepaid/addDebt`, `PaymentMode` types |
| Paiement | TPE Yavin (Desktop) ; Atos et Payleven (Android, anciens) | `terminal/yavin`, `payment/` Android |
| Caisse | Ouverture avec fond, clôture avec comptage des pièces, espèces attendues, écart ; mouvements d'espèces (locaux) ; Z partiel (X) imprimable ; Z sur 3 imprimantes | `JPanelOpenMoney`, `JPanelCloseMoney`, `JPanelPayments` |
| Caisse | Clôture refusée tant que la file d'envoi n'est pas vide | `JPanelCloseMoney` (contrôle de `CallQueue`) |
| Clôture | Type simple, période ou exercice ; cumuls HT de période, d'exercice et perpétuel | `JClosePeriodDialog`, `CashSession` |
| Fiscal | Enregistrements fiscaux chaînés, rejets tracés, sentinelle EOS, vérification CLI, consultation web paginée, export JSON par période, archives GPG, miroir | § 3 |
| Restauration | Salles et tables sur plan, couverts, impression de commande sur imprimantes filtrées | `sales/restaurant`, `printOrder` |
| Clients | Fiche, carte, recherche fusionnée, historique des tickets (JSAdmin), expiration, solde affiché avant clôture et sur le Z (8.25) | `customers/`, `screens/customers.js` |
| Back-office | CRUD complet du référentiel ; import CSV des produits et clients ; étiquettes code-barres en PDF | `jsadmin/src/screens/*`, `csvparser.js`, `producttags.js` |
| Rapports | Liste des tickets (montants par taxe, par mode et remises), Z (avec cumuls), ventes par produit, par catégorie, détail des ventes | `tickets.js`, `ztickets.js`, `salesby*.js`, `salesdetails.js` |
| Comptabilité | **Export d'écritures depuis les Z** : comptes de ventes par taxe, de TVA, de modes de paiement et de clients, configurables ; « ??? » si un compte manque. Pas de FEC normé | `screens/accounting.js` |
| Périphériques | ESC/POS, JavaPOS, afficheur client, tiroir, 3 imprimantes à filtres (tickets, commandes, Z) | `printer/`, `JPanelConfigPeripherals` |
| Hors ligne | Cache complet du référentiel ; file d'envoi des tickets avec reprise toutes les 10 s, par lots de 10 | `caching/`, `CallQueue` |
| Multi-compte | Une base par compte (fichier ini), identité unique par compte | `SysModules/` |
| Absents | Stocks, variantes, fidélité à points, cartes cadeaux, établissements, JET, mode formation, FEC, écran cuisine, modificateurs, facturation | — |

---

## 5. Calculs sensibles

### 5.1 Arithmétique

Tous les montants sont des **flottants binaires** (`double` en Java, `DOUBLE PRECISION` en base, `float` en PHP). Un utilitaire central (`util/Price.java`, équivalent `CalculPrice` sur Android) arrondit **chaque opération** au centime en multipliant par 100, en arrondissant, puis en divisant. L'arrondi est celui de la bibliothèque (demi vers le haut sur la valeur flottante), avec les erreurs de représentation habituelles (une valeur à ,xx5 peut s'arrondir dans le mauvais sens). Le serveur arrondit à 2 décimales les totaux et à 5 décimales les prix unitaires, les quantités et les cumuls. Les comparaisons d'égalité utilisent des tolérances de 0,005.

### 5.2 TVA (Desktop, mode TTC, le seul utilisé en pratique)

1. **Ligne** : prix unitaire TTC × quantité, arrondi au centime ; puis × (1 − remise de ligne), arrondi. On obtient le TTC final de la ligne. Le HT de ligne n'est qu'indicatif (TTC ÷ (1 + taux), arrondi).
2. **Regroupement par taux** : somme des TTC finaux des lignes pour chaque taxe.
3. **Remise de ticket** : pour chaque taux, TTC du taux × (1 − remise), arrondi. Le total du ticket est calculé séparément (TTC total × (1 − remise), arrondi). L'écart entre ce total et la somme des taux arrondis est **réparti centime par centime** sur les taux dont l'arrondi a été le plus défavorable (`TaxesLogic.calculateTaxes`), pour que la somme des taux égale exactement le total.
4. **Extraction par taux** : base HT = TTC du taux ÷ (1 + taux), arrondi ; TVA = TTC du taux − base HT, arrondi. La TVA est donc **calculée sur le total par taux** et non ligne par ligne, ce qui limite les écarts.
5. Le mode HT (prix HT, TVA = HT × taux) existe dans le code de ligne et de taxe, mais il est marqué peu fiable sur Android (« à ressusciter pour le B2B »).

Pièges observés :
- les catégories du Z (serveur, `summary`) recalculent un HT **par ligne** (TTC ÷ (1 + taux), arrondi) et une TVA par ligne : la somme par catégorie ne correspond pas à la ventilation par taux (le code l'assume en commentaire) ;
- les composants d'un menu sont à prix nul : **toute la TVA du menu suit le taux du produit menu**, ce qui pose problème pour un menu mêlant des taux différents (par exemple 10 % et 20 % pour un alcool) ;
- le taux est un flottant (0.055, 0.1, 0.2) et non un taux exact en points de base ;
- le prix catalogue est stocké en HT alors que la vente B2C raisonne en TTC : la conversion HT → TTC (arrondi) peut produire un TTC « non rond » par rapport au prix affiché.

### 5.3 Remises

Toujours exprimées en taux, appliquées sur le TTC, avec un arrondi à chaque étape. Ordre : remise produit ou de ligne, puis remise de ticket. La remise en montant est absente : un « −2 € » doit être converti en taux, avec un risque d'écart d'un centime. Le montant de la remise de ticket est déduit (total avant remise − total après remise).

### 5.4 Rendu monnaie

Excédent = total payé − total dû. Le mode de retour est déterminé par les règles du mode utilisé (seuils croissants : la dernière règle atteinte gagne ; sans règle, pas de rendu). Le rendu est enregistré comme un **paiement négatif** dans le mode de retour, juste après le paiement qui l'a provoqué. Les espèces attendues à la clôture = fond d'ouverture + paiements `cash` et `cashrefund` en devise principale (rendus négatifs inclus) ; on y ajoute les mouvements d'espèces pour obtenir le montant attendu dans le tiroir.

### 5.5 Totaux de clôture

- CA de la session = somme des **HT finaux** des tickets, **moins les recharges de prépaiement** (exclues aussi des catégories et des taxes, car comptées dans les soldes clients).
- Taxes : somme des bases et des montants des taxes de ticket ; cumuls période et exercice reportés selon le type de la clôture précédente.
- Cumul perpétuel = cumul de la session précédente + CA ; il n'est jamais remis à zéro.
- Pièges : la vente de prépaiement est exclue du CA, mais sa consommation ultérieure (ticket réglé par le solde) entre dans le CA, ce qui est cohérent fiscalement mais **non documenté dans le Z**. Les remboursements diminuent le CA sans total distinct. Comme tous les totaux sont calculés par le poste, le serveur ne garantit pas la cohérence du Z avec les tickets.

---

## 6. Enseignements pour notre modèle

### 6.1 À reprendre (concepts)

1. **Enregistrement fiscal autonome et dénormalisé** (copie des libellés, des taux, du nom du vendeur et de la version), lisible sans le schéma métier : c'est notre « pierre » sérialisée canoniquement (`TECH-CHAIN-*`), en y ajoutant **ML-DSA-87 et ECDSA P-384** (ADR 0001) à la place d'un simple hachage.
2. **Traçage des rejets dans une séquence dédiée** (« un ticket refusé laisse une trace ») : à transposer en événements du JET `REJET_SYNCHRO` avec le contenu reçu.
3. **Idempotence de l'envoi** : un renvoi identique est accepté, un renvoi différent est refusé et journalisé.
4. **Données de session en écriture unique** (date d'ouverture, de clôture, fond, CA) et création automatique de la session suivante avec report des cumuls.
5. **Sous-totaux du Z** par mode de paiement et devise, par taux, par catégorie × taux et par variation de solde client : un bon gabarit pour notre Z.
6. **Règles de rendu par seuil et mode de retour**, valeurs faciales, rendu enregistré comme règlement négatif explicite.
7. **Zone tarifaire avec taxe de substitution** (sur place ou à emporter) et taxe de substitution par client.
8. **Clôture refusée tant que la file d'envoi n'est pas vide** (pour un Z serveur), et **sentinelle de fin de chaîne** : l'idée de détecter la troncature est bonne, mais il faut la réaliser **sans enregistrement modifiable**, par exemple avec une tête de chaîne signée et publiée (point de contrôle signé, horodaté ou ancré au serveur).
9. **Miroir fiscal** : à reprendre sous la forme du stockage WORM avec vérification complète des signatures à l'import.
10. **Export comptable paramétrable depuis les Z** (comptes par taux, par mode, par client) : à compléter par un FEC.

### 6.2 À éviter

1. Les flottants, l'arrondi à chaque opération et les taux flottants : nous utiliserons `rust_decimal`, des taux exacts et une règle d'arrondi unique et figée (`TECH-CALC-*`).
2. **Le serveur qui fait confiance aux totaux du poste** : le serveur et le poste partagent `caisse-domain` et **recalculent** ; toute divergence est rejetée et journalisée.
3. **Deux transactions** pour l'écriture métier et l'écriture fiscale : une seule écriture atomique (l'enregistrement fiscal **est** la donnée, la vue métier en dérive).
4. Une numérotation de poste non contrôlée : séquence par poste sans trou, vérifiée par le serveur (`LEG-INALT-*`).
5. Le type de clôture non persisté et l'absence de clôture mensuelle ou annuelle autonome : nous produisons des **enregistrements de clôture J, M et exercice distincts**, signés, avec grands totaux **TTC et HT par taux**, et un total perpétuel (voir [../../conception/clotures-grands-totaux.md](../../conception/clotures-grands-totaux.md)).
6. Un remboursement sans type ni référence : une **contre-passation typée** qui référence la vente d'origine (et la ligne) et contrôle les quantités déjà remboursées.
7. Des mouvements d'espèces, comptages et réimpressions hors du périmètre probant : tous deviennent des événements du JET signés et synchronisés.
8. Des soldes clients mis à jour en place : soldes **dérivés d'un journal de mouvements** de compte (prépayé, dette, avoir) en ajout seul.
9. Des permissions vérifiées seulement par l'interface : contrôle côté serveur et côté crate de domaine, vendeur authentifié (badge ou code) et signé.
10. bcrypt (ou tout hachage à entrée tronquée) pour l'intégrité, et le hachage sans clé comme seule preuve.
11. Exécuter des scripts téléchargés pour l'impression : gabarits déclaratifs sans code.
12. Une file hors ligne modifiable : notre SQLite local est en ajout seul avec déclencheurs bloquants et sa propre chaîne signée par le poste.
13. Des composants de menu à prix nul : nous **ventilons le prix du menu par composant et par taux** (règle de ventilation à formaliser dans le document légal).

### 6.3 Idées

- Pour l'interface « fiscal » en lecture seule séparée du back-office (consultation des chaînes, état « empreinte vérifiée », export par période), il faut prévoir l'équivalent pour le contrôleur dans `caisse-verify`.
- Les 3 imprimantes à filtres (tickets, commandes, Z) offrent un routage simple de l'envoi en cuisine ; à enrichir avec le suivi des lignes envoyées et un JET « réimpression commande ».
- La vente au temps (type d'échelle « temps ») convient aux locations et aux salles.
- Le rappel du dernier comptage de pièces à l'ouverture suivante est un confort utile (à journaliser).
- Un indicateur de « continuité » de session (poste resté sous la même chaîne) est à transformer en contrôle vérifiable de la chaîne du poste.
- Le contrôle d'intégrité des fichiers sources (`file_checksums.php`) est intéressant : chez nous, il prend la forme du hash de build inscrit dans chaque événement et chaque clôture.
