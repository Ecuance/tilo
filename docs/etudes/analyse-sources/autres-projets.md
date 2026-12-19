# Analyse du code source — « Autres projets » (openpos, rustpos, PosKernel, OpenSourcePOS, POS Awesome V15)

> **Date** : 2026-12-18
> **Objet** : extraire du **code source** (et non de la documentation) le modèle de données, les mécanismes d'intégrité et le périmètre fonctionnel réellement implémentés par cinq caisses libres, pour alimenter la conception de notre caisse française 100 % Rust.
> **Démarche clean room** : lecture seule de C:\project\caisse-enregistreuse\references\autres\ ; rien n'a été exécuté, installé ni compilé. **Aucun code, aucune requête/DDL SQL, aucun texte ni commentaire de ces projets n'est reproduit** : entités, règles et algorithmes sont reformulés avec nos propres mots. Les noms de fichiers, tables et types ne servent que de repères.
> **Complète** (sans la répéter) l'étude fonctionnelle [../solutions-existantes/autres-solutions-libres.md](../solutions-existantes/autres-solutions-libres.md). Les corrections apportées à cette étude sont regroupées en §0.2.
> **Références internes** : [../../legal/obligations-caisse.md](../../legal/obligations-caisse.md), [../../conception/modele-stockage.md](../../conception/modele-stockage.md), [../../conception/inalterabilite-jet.md](../../conception/inalterabilite-jet.md), [../../conception/clotures-grands-totaux.md](../../conception/clotures-grands-totaux.md), [../../conception/archivage.md](../../conception/archivage.md), [../../adr/0001-cryptographie-post-quantique.md](../../adr/0001-cryptographie-post-quantique.md).

---

## 0. Synthèse

### 0.1 Verdict par projet

| Projet | Licence | Ce qui vaut d'être étudié | Conformité FR constatée dans le code |
|---|---|---|---|
| **openpos** | AGPL-3.0 | Cœur Rust unique (natif, WASM, serveur), argent en entiers vérifiés, journal local à trames, outbox idempotente, quarantaine serveur, droits plafonnés + autorisation superviseur | Aucune : ni chaînage, ni signature, ni grand total, ni mode formation ; numérotation **avec trous assumés** ; journal local **vidé** après acquittement |
| **rustpos** | GPL-2.0 | Application Leptos isomorphe (SSR + WASM), onglets ouverts partagés entre postes, écran cuisine, client d'impression déporté | Aucune ; montants en flottants, UPDATE/DELETE partout |
| **PosKernel** | Apache-2.0 | Idées : argent en unités mineures avec devise, lignes parent/enfant (modificateurs), catalogue de modificateurs récursifs, contre-passation de ligne (esquissée) | Aucune ; noyau actif **entièrement en mémoire** |
| **OpenSourcePOS** | MIT (+ pied de page imposé) | Modèle de taxes riche (code × catégorie × juridiction), kits, attributs typés, multi-emplacements, droits fins | Aucune ; suppression/édition de ventes, numérotation non verrouillée |
| **POS Awesome V15** | GPL-3.0 | Hors-ligne navigateur mature : identifiant de requête client, outbox à états, registre de soumission serveur, caissier hors-ligne par jeton signé | Aucune ; clôture annulable, suppression de brouillons et de tickets non imprimés |

**Constat central** : aucun des cinq projets n'implémente l'un quelconque des piliers fiscaux français (chaînage, signature, grand total perpétuel, clôtures J/M/A persistées et signées, JET, archive scellée, mode formation). Leur valeur pour nous est **architecturale** (openpos, POS Awesome) et **de modélisation métier** (PosKernel pour les modificateurs, OSPOS pour les taxes et kits).

### 0.2 Corrections à l'étude fonctionnelle existante

| Affirmation de autres-solutions-libres.md | Constat dans le code |
|---|---|
| openpos : « X/Z, documents fiscaux en cours » ; « sauvegarde quotidienne vérifiée par une commande de contrôle d'intégrité » | Les X/Z existent **par terminal** mais sans TVA, sans grand total ni signature ; le « Z commerce » est calculé à la volée et jamais persisté. Les fichiers nommés *proof* (core/src/till/proof.rs, server/src/http/back_office/proof.rs) sont des **jeux de données de démonstration**, pas une preuve cryptographique. Le contrôle d'intégrité local est un CRC32 de trame (détecte la corruption, pas la falsification). Les « documents fiscaux » visés sont ceux du **Bangladesh** (facture TVA Mushak 6.3, note de crédit), pas la France |
| openpos : « petit commerce » générique | Ciblage explicite Bangladesh : portefeuilles mobiles (bKash/Nagad), libellés bengalis, recherche vocale en bengali, seuils d'identification acheteur |
| rustpos : « Bar/tabs » | Exact, mais l'envoi en cuisine n'a lieu **qu'après encaissement** (modèle comptoir/fast-food), pas au fil de la commande |
| PosKernel : « noyau transactionnel Rust exposé en HTTP et FFI » | Seule l'ABI C est réelle ; le binaire HTTP déclaré dans le manifeste **n'existe pas** dans l'arbre ; gRPC n'est que spécifié (proto) ; le wrapper .NET déclare des fonctions natives absentes (ABI désynchronisée). L'ancienne version avec journal WAL (lib.rs.backup) n'est pas compilée |
| OSPOS : « tiroir hors périmètre », « pas de comptes clients » | Confirmé ; ajout : la **caisse (cash_up) n'est liée à aucune vente** (rapprochement par plage de dates) et reste modifiable/supprimable |
| POS Awesome : « échecs conservés en brouillon » | Plus précis : outbox à états avec reprises à délai croissant et file de « lettres mortes » après 5 échecs ; côté serveur, registre de soumission idempotent |

---

## 1. Cartographie du code

### 1.1 Versions analysées (cf. references/README.md)

| Projet | Branche | Commit | Taille |
|---|---|---|---|
| openpos | main | b0ce31f8a7a0782e6fb46cc90d0b70f1620b9cf4 | 12 Mo, ≈ 92 000 lignes Rust |
| rustpos | main | 205b9d65649c1173acc202dfc808ff529ccef92c | 5,8 Mo |
| PosKernel | master | 680d9144f8f809346ff430855552ca374b7e9191 | 3,9 Mo |
| OpenSourcePOS | master | 2a156eea3bfb7f72efafe47ed494016da7e6d9cf | 19 Mo |
| POS Awesome V15 | develop | caba6f842d0fda911625bdcc04976e642212fe00 | 48 Mo |

### 1.2 openpos (Rust, édition 2024)

Workspace de 4 crates : core, server, bindings, ffi ; lints de workspace très stricts (unsafe interdit, unwrap/expect interdits, arithmétique non vérifiée interdite, indexation directe interdite).

| Zone | Contenu |
|---|---|
| core/src/money.rs | Types monétaires entiers : unités mineures (i64), quantités en millièmes, taux en points de base ; opérations vérifiées, intermédiaires en i128 |
| core/src/ids.rs | Identifiants ULID produits par le terminal |
| core/src/domain/pricing.rs | Calcul de ligne, de ticket, remises, ventilation TVA, rendu |
| core/src/domain/mod.rs | Statut fiscal du commerce, règle de stock, seuils d'identification de l'acheteur |
| core/src/cart.rs | Machine d'état du panier, plafonds de droits, ticket figé |
| core/src/till.rs, till/{selling,drawer,opening,people}.rs | Façade « caisse » : vente, tiroir/shift/X/Z/attente/réimpression, démarrage à froid, opérateurs et autorisations |
| core/src/shift.rs | Session de caisse, mouvements d'espèces, rapports X/Z |
| core/src/accounts.rs | Ventes à crédit (dettes client) |
| core/src/lease.rs | Blocs de numéros de ticket loués par le serveur |
| core/src/auth.rs | PIN dérivés (PBKDF2-HMAC-SHA256), permissions, verrouillage, piste d'actions autorisées |
| core/src/storage/{frame,journal,backend,wire}.rs | Format de trame disque, journal (commit, récupération, instantanés), trait de stockage à 6 opérations, types disque versionnés |
| core/src/sync/{outbox,driver,mod}.rs | Outbox dérivée du journal, politique de relance sans horloge |
| core/src/protocol/mod.rs | Protocole réseau versionné et négocié, motifs de quarantaine |
| core/src/receipt/ | Mise en page du ticket, ESC/POS, mention de copie |
| core/src/replica/, voice/ | Catalogue en mémoire + recherche ; recherche vocale |
| server/src/ingest.rs | Réception des ventes, revalidation avec le même cœur, quarantaine |
| server/src/repo.rs, repo/memory.rs, pg.rs | Trait de dépôt, implémentation mémoire et Postgres |
| server/src/export.rs | Export/import JSON Lines par commerce |
| server/src/http/back_office/* | Back-office (consultation, argent, personnes, stock) |
| server/migrations/0001…0043 | Schéma Postgres incrémental (RLS par commerce) |
| bindings/src (opfs.rs, files.rs, sync.rs) | Pont JSON/wasm-bindgen ; stockage navigateur OPFS en Web Worker ; backend fichiers |
| ffi/src/lib.rs | ABI C minimale (commande JSON → vue JSON) pour clients mobiles |
| apps/till-web, admin, shared | Interfaces Svelte, sans règle métier |

### 1.3 rustpos (Rust, Leptos)

Workspace : common (ESC/POS, protocole WebSocket d'impression), frontend (application unique compilée en SSR Axum + sqlx/SQLite **et** en WASM d'hydratation), printclient (binaire d'impression déporté). Logique métier concentrée dans frontend/src/server_fns.rs (fonctions serveur Leptos), modèles partagés dans frontend/src/models.rs, pages dans frontend/src/pages/ (vente, cuisine, rapports, transactions, articles, catégories, groupes clients, admin, afficheur client, clavier tactile). Schéma créé au démarrage dans main.rs, migrations par altérations dont les erreurs sont ignorées.

### 1.4 PosKernel (Rust + .NET)

pos-kernel-rs/src/lib.rs : seule source active (version « minimale ») — magasin global en mémoire et exports C. Fragments non compilés : lib.rs.backup (WAL, états riches, coordination de terminaux), enhanced_line.rs, store_void_methods.rs, transaction_void_methods.rs. Côté .NET : PosKernel.Abstractions (Money, Contracts, Identifiers, Receipt), PosKernel.Core/TransactionService.cs (façade), PosKernel.Host (P/Invoke), PosKernel.Service (sessions en mémoire), PosKernel.Client (client REST vers un service absent), PosKernel.Extensions.Restaurant (catalogue SQLite + modificateurs ; schémas dans data/catalog/), PosKernel.AI* (caissier conversationnel, hors périmètre).

### 1.5 OpenSourcePOS (PHP 8, CodeIgniter 4, MySQL)

app/Controllers (Sales, Cashups, Giftcards, Item_kits, Items, Customers, Employees, Taxes et référentiels de taxe, Receivings, Expenses, Reports) ; app/Libraries/Sale_lib.php (panier en session, totaux, arrondi espèces), Tax_lib.php, Token_lib.php (numérotation) ; app/Models (Sale, Cashup, Giftcard, Rewards, Dinner_table, Item_quantity, Inventory, Stock_location, Employee, Permission, Grant, Attribute, Appconfig) ; schéma dans app/Database/Migrations/sqlscripts/.

### 1.6 POS Awesome V15 (Frappe/ERPNext + Vue 3)

posawesome/posawesome/doctype/ (sessions d'ouverture/clôture, mouvements d'espèces, offres, coupons, cartes cadeaux, registre de soumission, échanges) ; posawesome/posawesome/api/ (traitement des factures, idempotence, synchro hors-ligne, sessions, cartes cadeaux, offres, caissier hors-ligne) ; frontend/src/offline/ (base IndexedDB versionnée, outbox, file d'écritures, coordinateur de synchro, reprise après plantage). Le ticket est le document de facture ERPNext enrichi de champs propres.

---

## 2. Modèle de données conceptuel extrait du code

Notation : « type » = nature conceptuelle (entier mineur, décimal, texte, horodatage, énumération…). Les noms d'entités sont **les nôtres** ; le repère entre parenthèses indique où le concept a été observé.

### 2.1 Vente

**Ticket / Vente**
- openpos (TicketV1/SaleCommitV1 côté terminal, table sale côté serveur) : identifiant ULID généré sur le poste ; poste ; horodatage appareil (ms) ; numéro de ticket textuel optionnel + époque du poste ; client optionnel ; opérateur ; sens (vente | retour) ; remise ticket ; totaux net / TVA / remise / TTC ; rendu ; justifications de dépassement de droits ; référence au ticket d'origine pour un retour. **Le serveur conserve tels quels les octets bruts du ticket (sérialisation binaire + numéro de schéma), jamais modifiés mais non signés** : c'est le payload qui fait foi ; les colonnes de totaux, espèces nettes et coût sont dérivées. États serveur : stocké → éventuellement en quarantaine → décidé (gardé | biffé), décisions successives historisées.
- rustpos (transactions) : UUID ; nom client libre ; statut ouverte → clôturée | annulée ; total, payé, rendu en flottant. Une transaction ouverte = un onglet. Aucun numéro séquentiel.
- PosKernel : identifiant compteur remis à 1 au démarrage ; état en construction → validée (automatiquement dès que le montant remis couvre le total).
- OSPOS (sales) : auto-incrément ; statut terminée / suspendue / annulée ; type ticket / facture / bon de travail / devis / retour ; trois numéros (facture, devis, bon) uniques mais nullables ; table de restaurant optionnelle.
- POS Awesome : facture ERPNext brouillon → soumise → annulée ; correction = nouveau document « amendé depuis » ; identifiant de requête client ; session de rattachement ; caissier déterminé côté serveur.

**Ligne de vente**
- openpos (CartLine/LineV1) : article, code, libellé, prix unitaire (mineur), quantité (millièmes, signée), remise (aucune | taux | montant), taux de TVA, mode de prix (TTC | HT), base de TVA (remisée | non remisée), nature (standard | taux zéro | exonéré), unité, coût. **Toutes les valeurs sont figées à l'ajout** (une modification catalogue n'affecte pas un panier ouvert). Côté serveur les lignes restent dans le payload ; on en dérive une ventilation TVA par (taux, nature) et des mouvements de stock.
- rustpos : une seule ligne par (transaction, article), quantité modifiée en place, supprimée à 0 ; **prix ré-lu depuis le catalogue à chaque modification**.
- PosKernel : article, quantité entière, prix unitaire mineur, **parent optionnel** (arbre de modificateurs/compositions). Annulation active = mise à zéro destructrice en cascade ; cible esquissée non branchée = ligne de contre-passation (type vente | annulation | ajustement, quantité négative, référence à l'originale, motif, opérateur, horodatage, interdiction de double annulation).
- OSPOS (sales_items) : clé (vente, article, rang) ; libellé figé ; n° de série ; quantité décimale ; prix de revient et de vente ; remise + type (pourcentage | montant) ; emplacement de stock. Pas de lien vers une ligne d'origine pour les retours.

**Remises** : openpos distingue remise de ligne et remise de ticket (taux ou montant), plafonnées par droit de l'opérateur. OSPOS : remise de ligne (pourcentage ou fixe par unité), remise de kit, remise client. POS Awesome : offres (article, groupe, marque ou transaction ; seuils ; prix, produit offert, total, points ; automatiques ou par coupon) et coupons (code unique, utilisations max., compteur).

**Modificateurs / compositions** (PosKernel, schémas de l'extension restaurant) : modificateur typé (ingrédient, taille, préparation, supplément, inclus) avec ajustement de prix (fixe | pourcentage | gratuit) ; disponibilité polymorphe (sur un produit **ou** sur un autre modificateur → récursivité) avec maximum, valeur par défaut, caractère obligatoire ; groupes de choix (unique | multiple | optionnel, min/max) ; formules (composant principal + choix boisson/accompagnement + inclus, prix propre). Une table de ligne-modificateur fige **prix et traitement fiscal au moment de la vente** et porte un drapeau d'annulation avec auteur et motif (définie mais non utilisée par le noyau). Ni openpos ni rustpos n'ont de modificateurs.

### 2.2 Paiements

- openpos : règlement = (type : espèces | portefeuille nommé | carte | crédit client | autre nommé ; montant ; référence non vérifiée), plusieurs par ticket, dans le payload.
- OSPOS (sales_payments) : type en texte libre (la carte cadeau est encodée dans le libellé), montant, rendu espèces stocké sur la ligne espèces (ligne à 0 créée si besoin), indicateur d'ajustement d'arrondi espèces, employé, date, référence.
- POS Awesome : lignes de paiement ERPNext par moyen ; rendu en devise étrangère sur lignes dédiées ; crédit d'échange déduit du dû.
- rustpos / PosKernel : espèces implicites, un seul cumul « remis ».

### 2.3 Sessions de caisse, fond, mouvements d'espèces

- openpos : **session par poste, jamais partagée** (choix explicite pour éviter les conflits hors-ligne) : fond d'ouverture, nombre de ventes, totaux par type de règlement, entrées/sorties d'espèces (montant, motif, date), remboursements. Serveur : session close (ouverture/fermeture, fond, ventes espèces et non-espèces, entrées, sorties, attendu, compté, écart, auteur de la fermeture) + instantané du tiroir ouvert (une ligne par poste, **remplacée/supprimée**).
- POS Awesome : session d'ouverture (statut brouillon | ouverte | fermée | annulée ; profil ; utilisateur ; fond par moyen) — une seule ouverte par (utilisateur, profil), contrôlée en applicatif seulement ; clôture 1–1 avec rapprochement par (moyen, devise) : ouverture, attendu, compté, écart ; taxes par taux ; liste des tickets. Mouvement d'espèces : document soumis, type dépense | dépôt, identifiant de requête client unique, écriture comptable.
- OSPOS (cash_up) : ouverture/fermeture (date, employé), fond, transferts, montants clos par moyen, suppression logique ; **non lié aux ventes**.
- rustpos / PosKernel : absent.

### 2.4 Clôtures et totaux

- openpos : X = totaux courants ; Z = X + compté + écart + date de fermeture ; **par poste**, sans ventilation TVA, sans cumul, sans signature. Synthèse journalière commerce calculée à la demande (ventes, retours, tiroirs, crédits, par poste et par personne) et jamais figée.
- POS Awesome : la clôture de session agrège TTC, HT, quantités et taxes ; **elle peut être annulée** (les tickets redeviennent annulables).
- OSPOS : rapports de synthèse par plage de dates.
- Aucun projet : clôture mensuelle/annuelle, grand total perpétuel, chaînage de clôtures.

### 2.5 Catalogue

| Concept | openpos | OSPOS | PosKernel (restaurant) | rustpos |
|---|---|---|---|---|
| Article | code, libellés bilingues, unité, prix, coût, taux TVA, mode de prix, base TVA, nature, catégorie texte, actif | nom, catégorie texte, fournisseur, prix revient/vente, seuil de réappro, stocké ou non, sérialisé, catégorie de taxe, suppression logique | SKU clé, prix de base mineur, catégorie, temps de préparation, allergènes, nutrition | nom, prix flottant, catégorie, SKU non unique, indicateur cuisine, image |
| Codes-barres | liste par article | champ article | identifiants typés multiples, unicité (type, valeur) | — |
| Variantes / attributs | — | attributs typés liables à article, vente ou achat | spécifications clé/valeur | — |
| Compositions | — | kits (quantité, ordre, option de prix, remise) | formules + modificateurs | — |
| Taxes | taux porté par l'article | taux = (code de taxe × catégorie × juridiction), mode d'arrondi par taux, cascade | « catégorie fiscale » décorative | — |
| Prix | prix unique | prix unique + remise client | règles de prix (période, conditions JSON) non consommées | — |
| Historisation | journal de changements séquencé par commerce (upsert / tombstone) ; **suppression refusée si l'article a un historique** (on désactive) | suppression logique | — | suppression physique |

### 2.6 Stocks

openpos : mouvement signé (source vente | réception | correction ; date appareil + date serveur) ; inventaire faisant **barrière** (les ventes arrivées après coup mais datées avant sont signalées) ; correction avec motif obligatoire ; fournisseurs, réceptions (coût unitaire), paiements fournisseurs ; règle de stock du commerce (ignorer | avertir | refuser sauf superviseur). OSPOS : quantité par (article, emplacement) + journal de mouvements signés (mais dont la date est réécrite lors d'une édition de vente). POS Awesome : délégué à ERPNext. rustpos : quantité optionnelle décrémentée à la clôture sans verrou.

### 2.7 Clients, comptes, fidélité, avoirs, cartes cadeaux

- openpos : client (nom, téléphone, n° fiscal, adresse, plafond de crédit, actif) ; **registre de dettes** à écritures typées (vente à crédit | paiement | passage en perte), unicité par source pour les paiements et pertes ; client sans fiche identifié par nom normalisé. Pas de fidélité ni de carte cadeau.
- OSPOS : client (société, compte, assujetti, remise, palier, solde de points, consentement RGPD ; anonymisation à la suppression) ; paliers avec pourcentage de points en flottant ; points gagnés/utilisés par vente ; carte cadeau à **solde mutable sans historique**.
- POS Awesome : carte cadeau (code unique, devise, solde, statut, expiration) + **mouvements** (émission, recharge, utilisation, ajustement, solde après, référence, caissier) comptabilisés en passif ; échange (ticket d'origine → retour → remplacement) ; fidélité ERPNext.
- rustpos : groupe client servant aux statistiques (sa suppression **réaffecte l'historique**).

### 2.8 Utilisateurs, rôles, permissions

- openpos : opérateur (PIN dérivé avec sel et itérations ≥ 1000) ; droits = plafond de remise (points de base) + capacités (forcer un prix, rembourser, annuler une ligne, autoriser, ouvrir le tiroir, fermer la session) ; préréglages caissier/superviseur ; **autorisation ponctuelle par superviseur** limitée dans le temps ; verrouillage après échecs.
- OSPOS : employés, modules, permissions (éventuellement par emplacement), attributions personne ↔ permission (ex. droit de supprimer une vente).
- rustpos : rôle admin | caissier | cuisinier ; PIN haché **sans sel**.
- POS Awesome : rôles Frappe ; caissier hors-ligne par jeton signé + PIN dérivé.

### 2.9 Établissements, postes

openpos : commerce (n° fiscal, adresse, moyens acceptés, langues, statut fiscal, règle de stock, compteurs de catalogue/paramètres/postes) isolé par **RLS Postgres forcée** ; poste (libellé, **époque** incrémentée si l'appareil est remplacé/restauré, prochain numéro non attribué, n° de comptoir unique servant de préfixe, dernière activité, version logicielle) ; jetons et codes d'enrôlement stockés uniquement hachés, rôle d'appareil (caisse | propriétaire). POS Awesome : profil de poste ERPNext. OSPOS : emplacements de stock uniquement.

### 2.10 Restauration

rustpos : onglets nommés partagés en temps réel, écran cuisine (élément terminé / commande terminée), créé **à l'encaissement**. OSPOS : tables (libre/occupée) occupées par une vente suspendue, échange de tables, pas d'envoi cuisine. PosKernel : drapeau « nécessite préparation » et notes de préparation (spécifiés). openpos : rien.

### 2.11 Paramétrage

openpos : réglages du commerce versionnés par compteur, diffusés aux postes. OSPOS : clé/valeur — **y compris les compteurs de facture/devis** (mélange paramètre/séquence fiscale). rustpos : clé/valeur (langue, devise libellé, secret d'imprimante). PosKernel : fichier de configuration déclaratif jamais lu.

### 2.12 Journal / audit

openpos : piste « actions autorisées » clé (poste, séquence locale, date) avec 14 codes (remise, prix forcé, remboursement, annulation de ligne, tiroir, clôture, PIN refusé/verrouillage, vente au-delà du stock, refus, hors limite, tiroir sans vente, réimpression avec n° de ticket), opérateur et autorisant (nom figé) ; justifications par vente ; historique des décisions de quarantaine. **Non chaîné ; annulation de panier et suppression de ligne avant paiement non tracées.** POS Awesome : historique de modifications générique Frappe. OSPOS, rustpos : rien. PosKernel (backup) : WAL texte à « checksum » additif.

### 2.13 Diagramme conceptuel (synthèse de ce qui est utile, nos termes)

```mermaid
erDiagram
    COMMERCE ||--o{ POSTE : "possede"
    COMMERCE ||--o{ ARTICLE : "catalogue"
    COMMERCE ||--o{ CHANGEMENT_CATALOGUE : "journal sequence"
    POSTE ||--o{ EPOQUE_POSTE : "remplacement / restauration"
    POSTE ||--o{ SESSION_CAISSE : "ouvre (par poste)"
    POSTE ||--o{ TRAME_JOURNAL_LOCAL : "ecrit (sequence, CRC)"
    SESSION_CAISSE ||--o{ MOUVEMENT_ESPECES : "entrees / sorties"
    SESSION_CAISSE ||--|| RAPPORT_Z : "fermeture"
    SESSION_CAISSE ||--o{ TICKET : "contient"
    TICKET ||--|{ LIGNE : "lignes figees"
    TICKET ||--|{ REGLEMENT : "multi-paiement"
    TICKET |o--o{ TICKET : "retour reference l'origine"
    TICKET ||--o{ DECISION_QUARANTAINE : "decisions successives"
    TICKET ||--o{ JUSTIFICATION : "depassement de droit"
    LIGNE |o--o{ LIGNE : "parent / modificateur"
    LIGNE ||--o{ LIGNE_MODIFICATEUR : "prix et fiscalite figes"
    ARTICLE ||--o{ IDENTIFIANT_ARTICLE : "codes-barres uniques"
    ARTICLE ||--o{ DISPONIBILITE_MODIF : "modificateurs"
    MODIFICATEUR ||--o{ DISPONIBILITE_MODIF : "recursif"
    GROUPE_CHOIX ||--o{ MODIFICATEUR : "min / max"
    ARTICLE ||--o{ COMPOSANT_KIT : "kit / formule"
    TAUX_TAXE }o--|| CODE_TAXE : ""
    TAUX_TAXE }o--|| CATEGORIE_TAXE : ""
    TAUX_TAXE }o--|| JURIDICTION : ""
    ARTICLE ||--o{ MOUVEMENT_STOCK : "signe"
    INVENTAIRE ||--o{ MOUVEMENT_STOCK : "barriere"
    CLIENT ||--o{ ECRITURE_COMPTE : "dette / paiement / perte"
    CARTE_CADEAU ||--o{ MOUVEMENT_CARTE : "emission / usage / solde apres"
    OPERATEUR ||--o{ ACTION_AUTORISEE : "agit"
    OPERATEUR ||--o{ ACTION_AUTORISEE : "autorise"
    REQUETE_CLIENT ||--|| TICKET : "idempotence"
```

---

## 3. Mécanismes de conformité / intégrité réellement codés

| Mécanisme | openpos | rustpos | PosKernel | OSPOS | POS Awesome |
|---|---|---|---|---|---|
| Interdiction UPDATE/DELETE sur ventes | Partielle : payload jamais modifié ni supprimé (test dédié), **mais** colonnes de quarantaine/décision et reprise d'une vente illisible mises à jour | Non | Non (mise à zéro) | Non (édition date/client/n° facture/paiements, suppression logique) | Partielle : facture soumise figée ; brouillons et tickets non imprimés supprimés physiquement |
| Correction par contre-passation | Oui : ticket de retour (sens retour, quantités négatives, référence d'origine, solde exact) contrôlé serveur | Non | Esquissée, non branchée | Non (pas de lien d'origine persisté) | Annulation + document amendé (fenêtre horaire configurable) |
| Numérotation sans trou | **Non, par conception** : blocs loués par le serveur, trous possibles, vente sans numéro acceptée, trous seulement détectés a posteriori | UUID | Compteur remis à 1 | Compteur en configuration sans verrou ; tickets = auto-incrément partagé avec les suspendues (trous) | Série Frappe (trous possibles) |
| Hash / chaînage / signature | Aucun (CRC32 de trame) | Aucun | « Checksum » = somme d'octets (version non compilée) | Aucun | Aucun (SHA-256 seulement pour la clé d'idempotence) |
| Clôtures | Z par poste, sans TVA ni cumul | — | — | Cash-up modifiable | Clôture annulable |
| Grand total perpétuel | — | — | — | — | — |
| JET | Piste d'actions autorisées non chaînée | — | — | — | Historique générique |
| Archive | Export JSONL de portabilité, sans hash ni instantané cohérent | — | — | — | — |
| Mode formation | — | — | — | — | — |
| Duplicata | Réimpression tracée + mention de copie | — | — | — | Impression tracée (indicateur) |

**Faiblesses notables à ne pas reproduire**
1. openpos **vide le journal critique local** dès que le serveur a tout acquitté : le poste ne conserve aucune preuve ; une divergence serveur ne peut plus être contredite.
2. openpos accepte les **trous et les ventes non numérotées** (choix documenté « pas de promesse sans trou en v1 ») — incompatible LEG-INALT/numérotation.
3. openpos, POS Awesome : la « quarantaine »/« biffage » et l'annulation de clôture sont des leviers d'**exclusion rétroactive** de ventes des totaux. openpos a le mérite de garder l'écart visible dans le Z déjà émis.
4. OSPOS : compteurs fiscaux stockés comme **paramètres** ; « restaurer » une vente annulée la remet en suspension sans corriger le stock.
5. rustpos : clés étrangères SQLite non activées, aucune transaction SQL lors de la clôture d'un ticket, fonctions de vente exposées **sans authentification**.
6. Dates appareil non fiables partout ; seul openpos stocke date appareil + date serveur et met en quarantaine au-delà d'une tolérance.
7. Hachage des secrets : rustpos (SHA-256 sans sel d'un PIN à 4 chiffres) ; à l'inverse openpos et POS Awesome dérivent les PIN (PBKDF2).

---

## 4. Inventaire des fonctionnalités vérifiées dans le code

| Domaine | Fonction | Projet → repère |
|---|---|---|
| Vente | Scan, recherche en mémoire | openpos → core/src/till/selling.rs, core/src/replica/ |
| Vente | Recherche vocale | openpos → core/src/voice/ |
| Vente | Remise ligne/ticket plafonnée par droit + autorisation superviseur | openpos → core/src/cart.rs, core/src/till/people.rs |
| Vente | Prix forcé, vente au-delà du stock selon règle | openpos → core/src/till/selling.rs |
| Vente | Tickets en attente / reprise | openpos → core/src/till/drawer.rs ; OSPOS → Sales (suspension) ; POS Awesome → ParkedOrdersList.vue |
| Vente | Modes ticket/facture/devis/bon de travail/retour | OSPOS → Sale_lib (modes de caisse) |
| Vente | Kits | OSPOS → Sale_lib (ajout de kit) |
| Vente | Lignes enfants (modificateurs) | PosKernel → pos-kernel-rs/src/lib.rs ; RestaurantModificationService.cs |
| Retour | Retour partiel avec remise au prorata | openpos → core/src/money.rs (part proportionnelle), till |
| Retour | Échange (retour + remplacement liés) | POS Awesome → api/exchange.py |
| Paiement | Multi-paiement, crédit client plafonné | openpos → cart.rs, accounts.rs |
| Paiement | Arrondi espèces | OSPOS → Sale_lib (contrôle d'arrondi espèces) |
| Paiement | Rendu en devise étrangère | POS Awesome → doctype pos_currency_change_return |
| Paiement | Cartes cadeaux avec mouvements | POS Awesome → api/gift_cards.py |
| Paiement | Carte cadeau / points comme moyen de paiement | OSPOS → Models/Sale.php |
| Caisse | Fond, entrées/sorties, tiroir sans vente, X/Z | openpos → core/src/shift.rs, till/drawer.rs |
| Caisse | Ouverture/clôture avec écart multi-devises | POS Awesome → doctype pos_closing_shift (closing_processing) |
| Promotions | Offres, coupons, parrainage | POS Awesome → api/offers.py, doctype pos_coupon |
| Taxes | Taxe selon destination, juridictions, cascade | OSPOS → Tax_lib.php |
| Stock | Multi-emplacements, refus si insuffisant | OSPOS → Item_quantity |
| Stock | Inventaire-barrière, corrections motivées, réceptions, fournisseurs | openpos → server/src/http/back_office/stock.rs, migrations 0008/0009/0011 |
| Clients | Registre de dettes, relevé | openpos → accounts.rs, receipt/ |
| Clients | Anonymisation RGPD à la suppression | OSPOS → Models/Customer.php |
| Restauration | Onglets partagés temps réel, écran cuisine, afficheur client | rustpos → pages/sale.rs, pages/kitchen.rs, pages/display.rs |
| Restauration | Tables, échange de tables | OSPOS → Models/Dinner_table.php |
| Impression | ESC/POS généré par le cœur, mention de copie | openpos → core/src/receipt/ |
| Impression | Client d'impression déporté authentifié, tiroir | rustpos → printclient/, common/src/printer.rs |
| Hors-ligne | Poste autonome (journal local OPFS/fichiers) | openpos → core/src/storage/, bindings/src/opfs.rs |
| Hors-ligne | Outbox à états, reprise, lettres mortes, caissier hors-ligne | POS Awesome → frontend/src/offline/, api/offline_cashier.py |
| Serveur | Revalidation des ventes, quarantaine, trous détectés | openpos → server/src/ingest.rs, back_office/looking.rs |
| Serveur | Multi-commerce par RLS, enrôlement de postes | openpos → migrations 0001–0003, server/src/auth.rs |
| Export | JSON Lines par commerce, import idempotent | openpos → server/src/export.rs |
| Rapports | Séries temporelles, paniers, rendus, CSV | rustpos → pages/reports.rs |
| Rapports | TVA par période, journée par poste et par personne | openpos → back_office/money.rs |

---

## 5. Calculs sensibles

### 5.1 Représentation des montants

| Projet | Montants | Quantités | Taux | Verdict |
|---|---|---|---|---|
| openpos | entier i64 en unités mineures, intermédiaires i128, opérations vérifiées (erreur au dépassement) | entier en millièmes | entier en points de base | Exemplaire |
| PosKernel | entier i64 mineur dans le noyau ; nombre de décimales **fourni par l'appelant** ; .NET : décimal tronqué en entier, facteur 100 codé en dur, double dans le client REST | entier | — | Bon noyau, frontières fautives |
| OSPOS | décimal en base (2 déc. prix, 4 déc. taxes) ; PHP : BCMath mélangé à des conversions flottantes | décimal 3 déc. | décimal | Fragile |
| POS Awesome | décimal ERPNext côté serveur ; flottants JavaScript côté client | décimal | décimal | Fragile côté hors-ligne |
| rustpos | flottant f64, et **f32** dans la tâche d'impression | entier | — | À proscrire |

### 5.2 TVA

- **openpos** : calcul **par ligne puis somme**. Prix TTC : on extrait le net en divisant par (1 + taux) avec arrondi, puis TVA = TTC − net, de sorte que net + TVA restitue exactement le prix affiché. Prix HT : TVA = base × taux arrondie. Base = montant remisé, ou brut si l'article est déclaré « base non remisée ». Exonéré ou taux zéro forcent le taux à 0. La ventilation par (taux, nature) est **recalculée depuis les lignes** et non reprise de ce que déclare le poste — mais par additions saturantes (un dépassement serait silencieusement plafonné : piège).
- **OSPOS** : TVA calculée par ligne à 4 décimales, cumulée par groupe (taux + nom), puis **le cumul est arrondi** (mode d'arrondi propre à chaque taux). En TTC : taxe = total − total / (1 + taux). Pièges vérifiés : pour les modes « toujours supérieur / inférieur », le facteur d'échelle est construit avec **une puissance de dix de moins** que le nombre de décimales demandé (Tax_lib.php, fonction d'arrondi des taxes) ; le mode « demi-impair » est traité comme demi-supérieur ; l'arrondi « au 5 » vise 5 unités et non 0,05 ; l'échelle BCMath globale tronque.
- **POS Awesome** : délégué à ERPNext côté serveur ; le client recalcule en flottants pour l'affichage hors-ligne → risque d'écart affiché/enregistré.
- **rustpos, PosKernel** : aucun calcul de TVA.

### 5.3 Remises

- openpos : remise de ligne plafonnée au brut et du signe de la ligne. Remise de ticket **en taux** : chaque ligne est recalculée avec le taux cumulé (corrige un écart d'une unité mineure en TTC). Remise de ticket **en montant** : ventilée au prorata des nets, reliquat d'arrondi attribué d'abord aux plus grosses lignes en valeur absolue (méthode du plus fort reste). Contrôle du plafond : un montant saisi est converti en taux **arrondi vers le haut** pour empêcher le contournement du plafond.
- OSPOS : remise en pourcentage = quantité × prix × taux ; fixe = quantité × montant ; arrondi demi-supérieur.
- PosKernel : le type « pourcentage » des modificateurs est en réalité additionné comme un montant (bogue de conception).

### 5.4 Rendu monnaie

- openpos : le surplus n'est rendu **que dans la limite des espèces remises** ; un trop-perçu par carte ou portefeuille est refusé ; un retour doit être soldé exactement. Règle à reprendre.
- OSPOS : rendu = opposé du reste dû, en tenant compte de l'arrondi espèces si 100 % espèces ; paiement considéré couvert si le reste < un demi-pas de la dernière décimale.
- rustpos : payé − total en flottants (risque de refuser un paiement exact) ; PosKernel : validation automatique dès que la remise couvre le total (pas de geste de validation explicite).

### 5.5 Totaux de clôture

- openpos : espèces attendues = fond + espèces des ventes nettes de rendu + entrées − sorties ; écart = compté − attendu. Les ventes biffées après coup ne sont pas soustraites du Z déjà émis (l'écart reste visible).
- POS Awesome : attendu par (moyen, devise) = fond + encaissements − rendus ± encaissements de factures − mouvements d'espèces ; **piège : tous les mouvements sont soustraits, dépôts compris** ; cumuls flottants.
- OSPOS : fond + transferts + espèces encaissées − dépenses espèces, en flottants.
- Arrondi : openpos utilise demi-unité **en s'éloignant de zéro**, symétrique pour qu'un retour soit l'opposé exact de la vente (l'arrondi bancaire est volontairement écarté).

### 5.6 Dates

rustpos : « jour » et « mois » = fenêtres glissantes de 24 h / 30 j en UTC, pas des journées calendaires locales. openpos : double date (appareil, serveur), tolérance d'une heure, sinon quarantaine. → Nos clôtures doivent reposer sur un fuseau d'établissement explicite et sur des intervalles de séquences, pas sur des fenêtres d'horloge.

---

## 6. Architecture Rust (openpos, rustpos, PosKernel)

| Aspect | openpos | rustpos | PosKernel |
|---|---|---|---|
| Crates | core (pur, sans horloge ni E/S), server, bindings (WASM), ffi (C) | common, frontend (SSR + WASM), printclient | une crate FFI + .NET |
| Partage serveur/client | **Même cœur** lié par le serveur pour revalider chaque vente reçue ; UI en JSON via wasm-bindgen ou ABI C | Fonctions serveur Leptos = RPC ; modèles partagés par compilation conditionnelle | Aucun |
| Temps et identifiants | Injectés par l'appelant (testabilité, déterminisme) | Horloge serveur | Compteur global |
| Persistance poste | Trait de stockage à 6 opérations ; backends mémoire, OPFS (Web Worker), fichiers ; trames avec en-tête (version, magasin, type, schéma, producteur, poste, séquence, CRC32) ; flush **avant** impression ; instantanés A/B ; zone de récupération des octets abîmés ; journal « empoisonné » si rollback impossible ; refus d'un journal d'un autre poste | Aucune (client en ligne) | Aucune (mémoire) |
| Persistance serveur | Postgres, RLS forcée, UUID, entiers pour l'argent, payload binaire versionné conservé + colonnes dérivées | SQLite fichier unique, pas de migrations versionnées | — |
| Évolution de schéma | Types disque versionnés distincts des types réseau ; convertisseurs pour les anciens schémas ; protocole négocié (v1 → v19) | ALTER ignorant les erreurs | — |
| Synchro hors-ligne | Outbox dérivée du journal ; acquittement ajouté comme repère au journal (suite contiguë) ; au moins une fois + idempotence sur ULID ; relances à attente croissante plafonnée, jamais abandonnées ; catalogue reçu par curseur, persisté avant application | Diffusion WebSocket de rafraîchissement | — |
| Conflits | Sessions par poste ; inventaire-barrière ; unicité de numéro par réclamation ; **quarantaine plutôt que rejet** ; re-décision historisée avec concurrence optimiste | Dernier écrit gagne | Verrou fichier par terminal (backup) |

---

## 7. Enseignements pour notre modèle

### 7.1 À reprendre (concepts, réimplémentés par nous)

1. **Cœur de calcul unique, pur et déterministe** (sans horloge ni E/S, temps et identifiants injectés), compilé natif + WASM et **réutilisé par le serveur pour revalider** chaque ticket synchronisé (openpos). Cohérent avec notre exigence de règles d'arrondi centralisées et figées.
2. **Argent en entiers vérifiés** : nous gardons rust_decimal (règle n° 9 de CLAUDE.md), mais avec la même discipline : opérations vérifiées, échelle fixe par devise, quantités et taux à échelle entière, **lint interdisant l'arithmétique non vérifiée** dans le cœur.
3. **Arrondi symétrique documenté** (demi-unité loin de zéro) pour qu'une contre-passation soit l'opposé exact ; TTC → net par extraction puis TVA = TTC − net ; ventilation par (taux, nature) **recalculée** depuis les lignes.
4. **Ventilation d'une remise ticket par plus fort reste** et contrôle des plafonds de remise en taux arrondi vers le haut.
5. **Rendu limité aux espèces remises** ; retour soldé exactement.
6. **Lignes figées à l'ajout** (libellé, prix, taux, nature, base) et table **ligne-modificateur** figeant prix et traitement fiscal (PosKernel) ; lignes parent/enfant pour modificateurs et formules ; modificateurs récursifs avec groupes de choix min/max.
7. **Payload canonique conservé tel quel** côté serveur, avec numéro de schéma, colonnes dérivées recalculables (openpos) — c'est exactement la base de notre sérialisation canonique hachée/signée.
8. **Journal local à trames** : en-tête versionné, identité poste/producteur, séquence monotone, flush avant impression, récupération jusqu'à la dernière trame valide avec conservation des octets abîmés, refus d'un journal étranger, état « empoisonné ».
9. **Outbox dérivée du journal + idempotence par identifiant généré au poste** ; côté serveur, **registre de soumission** à états et relecture au lieu de réexécution (POS Awesome) ; contrôle de portée (établissement/poste) lors des relectures.
10. **Époque du poste** (incrémentée en cas de remplacement/restauration) : à intégrer dans l'identité de chaîne pour détecter une restauration de sauvegarde.
11. **Quarantaine plutôt que rejet** pour les anomalies de synchro — mais chez nous la quarantaine est **un événement JET ajouté**, jamais une mise à jour du ticket, et elle n'exclut aucun ticket des totaux fiscaux.
12. **Sessions de caisse par poste** ; double horodatage (poste, serveur) avec tolérance ; inventaire-barrière.
13. **Droits plafonnés + autorisation superviseur temporaire** avec double identité (opérateur, autorisant) tracée dans le JET.
14. **Article jamais supprimé s'il a un historique** (désactivation) ; journal de changements catalogue séquencé.
15. **Taxes à trois axes** (code, catégorie, juridiction) d'OSPOS, utiles pour DOM, Corse et ventes à distance — à simplifier.
16. **Cartes cadeaux / avoirs à mouvements** avec solde après opération (POS Awesome), jamais un solde mutable seul.
17. **Mention de copie** sur réimpression + événement de duplicata.
18. Multi-établissement par RLS (protection supplémentaire, non substitut à la preuve cryptographique) ; jetons d'appareil stockés hachés ; enrôlement par code court.
19. Verrou d'instance unique par poste (PosKernel, backup).

### 7.2 À éviter (constaté)

- Flottants (rustpos, clients JS), troncatures et facteurs de devise codés en dur (PosKernel .NET), mélange BCMath/float et échelle globale tronquante (OSPOS).
- Numérotation par blocs loués avec trous et ventes non numérotées (openpos) ; compteurs fiscaux dans la table de paramètres (OSPOS) ; séries serveur attribuées après synchro (POS Awesome). → Chez nous : séquence **attribuée et chaînée au poste**, sans trou, rejet/trace de toute divergence.
- **Vider le journal local** après acquittement (openpos) : le poste doit garder sa chaîne jusqu'à archive vérifiée.
- Exclure rétroactivement une vente des totaux (biffage openpos, annulation de clôture POS Awesome, restauration OSPOS).
- UPDATE sur les colonnes d'état d'une vente (quarantaine) : à remplacer par des événements ajoutés.
- Soldes mutables sans verrou ni historique (cartes cadeaux, coupons).
- Prix relu du catalogue à chaque modification de ligne ; réaffectation de l'historique (rustpos).
- Clôture X/Z sans ventilation de TVA ni cumul (openpos) ; Z de commerce calculé à la volée.
- Validation implicite d'un ticket quand le paiement couvre le total (PosKernel).
- Clés étrangères désactivées, absence de transaction, RPC non authentifiés, PIN sans sel (rustpos).
- Documentation et configuration qui promettent ce que le code ne fait pas (PosKernel : rétention, détection d'altération, fsync).
- Envoi cuisine uniquement après encaissement (rustpos) : en restauration à table il faut un envoi au fil de l'eau, tracé.

### 7.3 Idées complémentaires

- Tester par **propriétés** les invariants de calcul (somme des lignes = total, retour = opposé de la vente, ventilation TVA reconstituée) comme le fait openpos (suite de tests du cœur).
- Fournir dans caisse-verify un **recalcul indépendant** des totaux depuis les payloads (équivalent de la revalidation serveur d'openpos, mais hors logiciel).
- Rapport « trous et anomalies » côté back-office, alimenté par les événements JET de synchronisation.
- Recherche vocale / multilingue : hors MVP, mais le cœur doit porter des libellés multilingues figés sur la ligne.
- Identifiants de produit typés multiples (EAN-13, EAN-8, code interne, code balance à prix intégré) avec unicité par (type, valeur).
