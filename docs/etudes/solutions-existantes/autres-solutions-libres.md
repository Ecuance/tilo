# Étude fonctionnelle — Autres solutions libres de caisse (panorama complémentaire)

> **Date** : 2026-12-18
> **Objet** : panorama des logiciels de caisse open source notables **hors** Dolibarr/TakePOS, Pastèque, TiBillet et Odoo POS (étudiés dans des documents séparés), pour alimenter la conception d'une caisse complète réimplémentée en Rust (serveur de stockage, postes de caisse, back-office, sites web).
> **Démarche « clean room »** : seules les fonctionnalités, les parcours, les modèles de données conceptuels et la conformité ont été étudiés, à partir de sites officiels, documentations, wikis, pages de dépôts et issues publiques. **Aucun code source n'a été recopié ni cité.** Les licences rencontrées (GPL, AGPL, LGPL, MPL/OBPL, MRPL, MIT avec clause de pied de page) imposent cette séparation.
> **Convention** : "[à vérifier]" = information non confirmée par une source primaire ou contradictoire entre sources.
> **Références internes** : exigences légales dans [../../legal/obligations-caisse.md](../../legal/obligations-caisse.md) ; stockage dans [../etude-stockage.md](../etude-stockage.md) ; IHM dans [../etude-stack-ihm.md](../etude-stack-ihm.md).

---

## 0. Synthèse rapide

| Solution | Licence | Techno | Activité (fin 2026) | Cible | Conformité FR |
|---|---|---|---|---|---|
| ERPNext / Frappe POS (+ POS Awesome, POS Next, URY) | GPL-3.0 (ERPNext, POS Awesome) | Python/Frappe, MariaDB, Vue | Très active | Retail, ERP intégré | Journal chaîné via app tierce *erpnext_france* (pas de certificat connu) |
| uniCenta oPOS | GPL-3.0 | Java Swing, Derby/MySQL | Communautaire figée à 5.0 (déc. 2023) ; 5.4 réservée aux clients support | Retail + restauration | Aucune |
| Chromis POS | GPL-3.0 | Java (fork uniCenta/Openbravo POS) | Quasi arrêtée (0.95.3, 2019) | Retail + restauration | Aucune |
| Floreant POS (ORO POS en PRO) | MRPL 1.2 [à vérifier : « domaine public » selon le projet, variante MPL selon SourceForge] | Java Swing, base embarquée | Faible (2.0 build 2001, mai 2026, statut beta) | Restauration | Aucune |
| Openbravo POS (Java) / Etendo | GPL-3.0 (ancien POS Java, abandonné 2012) ; Etendo : licence Etendo + OBPL 1.1 | Java | POS Java mort ; Etendo sans POS natif libre | Retail | Openbravo Retail commercial seulement |
| SambaPOS v3 | GPL-3.0 [à vérifier : absence de fichier LICENSE signalée] | C#/WPF, SQL Server Express | Arrêtée (v4/v5 propriétaires) | Restauration | Aucune |
| NexoPOS | GPL-3.0 (cœur) + marketplace de modules payants | PHP/Laravel, Vue, Tailwind | Active (6.2.x) | Retail | Aucune |
| OpenSourcePOS (OSPOS) | MIT + obligation de conserver le pied de page | PHP/CodeIgniter 4, MySQL | Active (3.4.x) | Retail, petite restauration | Aucune (impression fiscale « ad hoc ») |
| MedusaPOS / Medusa POS (Nari) / Agilo starter | MIT (selon projets) | TS, React/Tauri 2, Expo | Jeunes, beta | Retail connecté e-commerce Medusa | Aucune |
| openpos (omar16100) | AGPL-3.0 | **Rust** core + WASM + Svelte + Postgres | Pré-release, active | Petit commerce | X/Z, documents fiscaux en cours ; pas de certif. |
| rustpos (dividebysandwich) | GPL-2.0 (fichier LICENSE, vérifié le 2026-12-18) | **Rust**, web | Petit projet (≈16 ★) | Bar/tabs | Aucune |
| PosKernel | Apache-2.0 | **Rust** (noyau transactionnel) + .NET | Expérimental | Noyau | Aucune |
| TastyIgniter | MIT | PHP/Laravel | Active | Commande en ligne restaurant | N/A (pas une caisse) |

**Enseignement majeur** : aucun projet libre de ce panorama n'offre une conformité française (art. 286 I-3° bis CGI) native et certifiée. Les seuls mécanismes d'inaltérabilité observés sont des ajouts (app *erpnext_france*, module Odoo *l10n_fr_pos_cert*). Les modèles techniques les plus aboutis sont les régimes **étrangers** (Allemagne, Autriche, Portugal, Italie, Belgique) — utiles comme référentiels d'exigences.

---

## 1. Fiches d'identité

### 1.1 ERPNext / Frappe POS (et surcouches POS Awesome, POS Next, URY)

| Rubrique | Détail |
|---|---|
| Éditeur | Frappe Technologies (Inde) + communauté ; surcouches communautaires |
| Licence | ERPNext GPL-3.0 ; POS Awesome GPL-3.0 ; URY (restaurant) [à vérifier] |
| Technos | Python (framework Frappe), MariaDB, Redis, Vue ; POS Awesome = Vue + Vuetify |
| Architecture | Serveur web monolithique multi-tenant (« sites »), client navigateur ; « DocTypes » (modèle de données déclaratif) |
| Activité | Très active : v15 et v16 maintenues, nombreuses PR POS en 2025-2026 |
| Certification FR | Aucune certification NF525/LNE connue. App *erpnext_france* (dépôt scopen-coop, payante sur Frappe Cloud) : journal chaîné des ventes/paiements, interdiction de suppression, export FEC |
| Autres pays | Allemagne : app *erpnext_tse* (GPL-3.0) qui délègue la signature au TSE cloud fiskaly, DSFinV-K |

**Points clés du modèle POS** : un *POS Profile* (paramétrage du poste : magasin/entrepôt, moyens de paiement, liste de prix, droits) ; une *POS Opening Entry* (ouverture de session, obligatoire et datée du jour) ; des *POS Invoices* pendant la session ; une *POS Closing Entry* qui compare espèces attendues/comptées, consolide les tickets en factures de vente (groupées par client et moyen de paiement) et ne passe les écritures comptables et mouvements de stock **qu'à la clôture**. En v16, mode alternatif « facture de vente directe ». Bug documenté (issue #41514) : un ticket créé pile au moment de la clôture pouvait rester non consolidé — corrigé en 2025.

### 1.2 uniCenta oPOS

| Rubrique | Détail |
|---|---|
| Éditeur | uniCenta (Royaume-Uni), lignée Openbravo POS → uniCenta |
| Licence | GPL-3.0 |
| Technos | Java Swing, Derby embarqué par défaut, MySQL/PostgreSQL/Oracle pour le multi-postes, langage de script pour tickets |
| Activité | Version communautaire 5.0 (27/12/2023) ; 5.4 (intégration WooCommerce) réservée aux clients support. Politique : sources publiées avec deux versions de retard |
| Certification FR | Aucune |

### 1.3 Chromis POS

Fork d'uniCenta/Openbravo POS par John Lewis (GPL-3.0). Java, Derby/MySQL, module « Kitchen Screen ». Dernière version 0.95.3 (février 2019) ; refonte OpenJFX 11 annoncée sans livraison constatée. **Projet à considérer comme abandonné.**

### 1.4 Floreant POS

| Rubrique | Détail |
|---|---|
| Éditeur | OROCUBE LLC (États-Unis) ; édition PRO « ORO POS » |
| Licence | MRPL 1.2 selon le site [à vérifier] |
| Technos | Java Swing, base embarquée (Derby), fonctionne sur Raspberry Pi |
| Activité | Dépôt SVN SourceForge ; 2.0 build 2001 (mai 2026) libellée « beta » |
| Modèle | Open core : plan de salle, inventaire et livraison vendus en plugins [sources contradictoires] |
| Certification FR | Aucune |

### 1.5 Openbravo POS / Etendo

L'ancien Openbravo POS Java (GPL-3.0) a été abandonné en 2012 au profit d'Openbravo Web POS (Openbravo Commerce, commercial ; société devenue Orisha). Etendo (fork d'Openbravo ERP, licence Etendo 1.0 + Openbravo Public License 1.1 dérivée de MPL) n'a pas de POS libre natif constaté : il se connecte au POS Openbravo commercial via Etendo RX. **Hors périmètre « solution indépendante ».**

### 1.6 SambaPOS v3

C#/WPF, SQL Server Express, Windows uniquement. V3 publiée sur GitHub (GPL-3.0 selon opensource.com [à vérifier]) ; v4/v5 propriétaires. Intérêt : moteur de **règles/automatisations** (« automation commands », « rules », « entity types » pour tables/clients) très configurable, référence pour la restauration. Un projet tiers MIT (« Samba_Pos_V3-Web ») illustre une réécriture « clean room » à partir de la seule référence fonctionnelle.

### 1.7 NexoPOS

| Rubrique | Détail |
|---|---|
| Éditeur | Blair Jersyer (Cameroun) + communauté |
| Licence | GPL-3.0 (cœur) ; marketplace de modules et applis payants |
| Technos | Laravel, Vue, Vite, Tailwind ; API REST (OAuth2/JWT) ; architecture modulaire |
| Activité | Active (cœur 6.2.x) |
| Certification FR | Aucune |

### 1.8 OpenSourcePOS (OSPOS)

| Rubrique | Détail |
|---|---|
| Communauté | jekkos, objecttothis, FrancescoUK et contributeurs |
| Licence | MIT **avec obligation** de garder le pied de page « opensourcepos.org » visible sur chaque page |
| Technos | PHP 8, CodeIgniter 4, Bootstrap 3/Bootswatch, MySQL/MariaDB |
| Activité | Active (3.4.x) |
| Limites déclarées | Pas de comptes clients à crédit, pas de mise de côté (layaway), pas de multi-tenant ; tiroir-caisse hors périmètre (web) sauf via imprimante ; impression fiscale uniquement « ad hoc » par pays |

### 1.9 Écosystème Medusa (MedusaPOS, Medusa POS Nari, Agilo starter)

Caisses greffées sur la plateforme e-commerce Medusa v2 (MIT). MedusaPOS : appli navigateur hors-ligne (file d'attente, synchronisation « exactement une fois »), espèces, enregistrement des paiements faits sur TPE séparé, paiement fractionné, ventes en attente, gestion de caisse ; beta. Nari : appli bureau Tauri 2/React (retours, échanges, caisse, tickets). Agilo : starter mobile Expo (scan caméra). **Intérêt** : modèle « une seule base catalogue/commandes pour web + magasin ».

### 1.10 Projets Rust

- **openpos** (omar16100, AGPL-3.0, pré-release) : un **cœur Rust unique** partagé par le serveur, la caisse et le navigateur (compilé en WASM, exécuté dans un web worker sur OPFS), Postgres côté serveur, Svelte 5. Le cœur fait foi pour remises, base de TVA et numérotation de tickets ; mise en page des tickets dans le cœur, sortie ESC/POS ou impression navigateur ; sauvegarde quotidienne vérifiée par une commande de contrôle d'intégrité ; X/Z, comptage de tiroir et documents fiscaux en cours (PR #1). **Architecture la plus proche de notre cible** — mais AGPL : étude fonctionnelle uniquement.
- **rustpos** : POS web simple (catégories, articles, notes ouvertes « tabs », impression tickets) ; motivation affichée : fragilité et lourdeur des POS libres existants.
- **PosKernel** (Apache-2.0) : noyau transactionnel Rust exposé en HTTP et FFI, couches hautes en .NET.

---

## 2. Inventaire des fonctionnalités par domaine

Légende : ✔ présent, ◐ partiel/plugin/payant, ✖ absent, ? non vérifié.

### 2.1 Vente / encaissement

| Fonction | ERPNext (+POS Awesome) | uniCenta | Floreant | SambaPOS v3 | NexoPOS | OSPOS | MedusaPOS | openpos (Rust) |
|---|---|---|---|---|---|---|---|---|
| Écran tactile | ✔ | ✔ (modes Standard, Restaurant, Supermarché) | ✔ | ✔ | ✔ (desktop/tablette/mobile) | ◐ (web responsive) | ✔ | ✔ |
| Panier, quantités, recherche/scan | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ |
| Remises ligne / ticket | ✔ (règles de prix, coupons) | ✔ | ✔ | ✔ | ✔ | ✔ | ? | ✔ |
| Modificateurs / suppléments | ◐ | ✔ (attributs, auxiliaires) | ✔ (prix des modificateurs) | ✔ (tags de commande) | ? | ✖ | ✖ | ? |
| Multi-tarifs | ✔ (listes de prix) | ✔ (prix variable) | ✔ (prix par service/créneau) | ✔ (prix par portion/menu) | ✔ | ◐ | ? | ? |
| Tickets en attente / parqués | ✔ (brouillons) | ✔ | ✔ | ✔ | ✔ | ✔ (ventes suspendues) | ✔ | ? |
| Partage d'addition | ◐ | ✔ | ✔ | ✔ | ✖ | ✖ | ✔ (split paiement) | ? |
| Tables / plan de salle | ◐ (URY, POS Awesome Resto) | ✔ (plan, réservations, transfert) | ◐ (plugin) | ✔ | ◐ (module) | ◐ (tables simples) | ✖ | ✖ |
| Envoi cuisine (imprimante/écran) | ◐ | ✔ (jusqu'à 6 imprimantes + KDS) | ✔ (KDS) | ✔ | ◐ | ✔ | ✖ | ✖ |
| Retours / avoirs | ✔ (retour sur facture) | ✔ | ◐ | ✔ | ✔ (remboursement) | ✔ | ✔ | ? |
| Annulations | ✔ (annulation = document inverse) | ◐ (édition de ventes possible — non conforme FR) | ✔ (void) | ✔ | ✔ | ◐ (suppression possible — non conforme FR) | ? | ? |
| Devis / commandes / acomptes | ✔ | ✔ (layaway) | ✖ | ✖ | ✔ | ✔ (devis) | ✖ | ✖ |

### 2.2 Moyens de paiement

| Fonction | ERPNext | uniCenta | Floreant | SambaPOS | NexoPOS | OSPOS | MedusaPOS |
|---|---|---|---|---|---|---|---|
| Multi-paiement | ✔ | ✔ (mixte, partiel) | ✔ | ✔ | ✔ | ✔ | ✔ |
| Espèces / rendu monnaie | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ |
| CB intégrée TPE | ◐ (apps tierces) | ◐ | ◐ | ✖ | ◐ (modules) | ✖ | ✖ (saisie manuelle) |
| Chèques / titres-restaurant | ◐ (modes paramétrables) | ◐ | ◐ | ◐ | ◐ | ◐ | ? |
| Bons / cartes cadeaux | ◐ (coupons) | ✔ (vouchers) | ✖ | ◐ | ◐ | ✔ | ? |
| Comptes clients / crédit | ✔ | ✔ (plafond, relevé) | ◐ (tabs bar) | ✔ | ✔ | ✖ | ✖ |
| Monnaie locale / cashless NFC | ✖ | ✖ | ✖ | ✖ | ✖ | ✖ | ✖ |
| Multi-devises | ✔ | ? | ✖ | ? | ? | ✔ | ? |

Note : le **cashless NFC / monnaie locale** n'existe que chez TiBillet dans l'ensemble étudié.

### 2.3 Catalogue

| Fonction | ERPNext | uniCenta | Floreant | NexoPOS | OSPOS |
|---|---|---|---|---|---|
| Produits / catégories / images | ✔ | ✔ | ✔ | ✔ | ✔ |
| Variantes / déclinaisons | ✔ (variantes d'article) | ✔ (attributs) | ◐ | ✔ | ◐ (attributs) |
| Codes-barres (lecture + génération) | ✔ | ✔ | ✔ | ✔ | ✔ |
| Compositions / menus / kits | ✔ (bundles) | ✔ | ✔ (combos) | ✔ | ✔ (kits) |
| TVA multiples, changement de taux en ligne | ✔ (modèles de taxe, position fiscale) | ✔ | ✔ | ✔ | ✔ (multi-niveaux) |
| Prix au poids / unités de mesure | ✔ (UoM, balances via config) | ✔ (UoM, balance) | ? | ✔ | ◐ |
| Article libre (prix saisi) | ✔ | ✔ | ✔ | ✔ | ✔ (articles temporaires) |
| Import CSV | ✔ (Data Import) | ✔ | ? | ✔ | ✔ |

### 2.4 Stocks, inventaires, achats

ERPNext est de loin le plus complet (multi-entrepôts, lots/numéros de série, valorisation FIFO/moyenne, réservation « pour POS » pendant la session, achats, réception, fournisseurs). uniCenta : niveaux min/max, stock d'ouverture, transferts, multi-entrepôts, fournisseurs et livraisons. NexoPOS : approvisionnement (procurement), historique de stock, alertes de stock bas. OSPOS : réceptions, bons de commande, inventaire tournant, multi-emplacements. Floreant : inventaire en plugin. openpos/MedusaPOS : minimal ou délégué au back-end.

### 2.5 Clients / fidélité

ERPNext : programmes de fidélité (points, paliers), coupons, groupes de clients. uniCenta : fiche client complète (photo, code-barres, carte magasin, % remise, VIP, compte, relevé, journal). OSPOS : récompenses, cartes cadeaux, **consentement RGPD tracé**, Mailchimp, SMS. NexoPOS : groupes de clients, récompenses [à vérifier], coupons.

### 2.6 Utilisateurs, droits, rôles

ERPNext : rôles et permissions par DocType + restrictions par utilisateur/POS Profile. uniCenta : niveaux d'accès, connexion sécurisée, **pointage employés (arrivée/départ/pauses)**, badges iButton/carte. OSPOS : permissions par module et par employé. Floreant : rôles serveur/caissier/manager, gestion des pourboires.

### 2.7 Sessions de caisse

| Fonction | ERPNext | uniCenta | NexoPOS | OSPOS | openpos |
|---|---|---|---|---|---|
| Fond de caisse à l'ouverture | ✔ (Opening Entry) | ✔ | ✔ (solde d'ouverture) | ✔ (cash up) | ✔ |
| Entrées/sorties d'espèces | ✔ | ✔ (pay ins/outs) | ✔ (cash in/out, historisés) | ◐ (dépenses) | ? |
| Clôture avec comptage et écart | ✔ (attendu vs compté) | ✔ (rapport de clôture) | ✔ (solde de clôture) | ✔ | ✔ (comptage tiroir, X/Z) |
| Ticket X / Z | ◐ (rapport de clôture) | ✔ | ◐ | ◐ | ✔ |

### 2.8 Clôtures fiscales, JET, archives

**Aucun** projet de ce panorama ne propose nativement : grand total perpétuel, clôtures journalière/mensuelle/annuelle chaînées, journal des événements techniques (JET), archives signées à date certaine. Seule l'app *erpnext_france* ajoute un journal chaîné et l'interdiction de suppression.

### 2.9 Rapports / statistiques

uniCenta : 50+ rapports (bureau + web). OSPOS : ventes, commandes, dépenses, stock, export tableur. ERPNext : tout le reporting ERP (requêtes, tableaux de bord, rapports personnalisés). NexoPOS : tableaux de bord, rapports de ventes et de stock. Floreant : rapports de ventes, de service, de pourboires.

### 2.10 Exports comptables

ERPNext : comptabilité générale intégrée ; FEC via *erpnext_france* (retiré du cœur depuis v15). Autres : exports CSV/tableur génériques ; pas de FEC.

### 2.11 Multi-magasins / multi-postes

ERPNext : multi-sociétés, multi-magasins (un POS Profile par poste). uniCenta : multi-magasins/entrepôts/postes avec base centrale MySQL. OSPOS : multi-emplacements de stock, pas de multi-tenant. Floreant : mono-établissement (édition libre).

### 2.12 Hors-ligne / synchronisation

| Solution | Mécanisme |
|---|---|
| ERPNext cœur | En ligne (le mode hors-ligne historique a été retiré) [à vérifier] |
| POS Awesome / POS Next | Stockage local navigateur, file d'attente de factures/clients/mouvements d'espèces, synchro auto, échecs conservés en brouillon, option « stock négatif » |
| uniCenta / Floreant / Chromis | Base locale embarquée : fonctionne sans Internet, mais multi-postes = base réseau partagée (pas de vraie synchro) |
| MedusaPOS | File locale, idempotence « exactement une fois » côté serveur |
| openpos (Rust) | **Même cœur métier** côté client (WASM sur OPFS) et serveur : calculs identiques hors-ligne |

### 2.13 Périphériques

uniCenta : scanner, balance, tiroir, afficheur client, multi-imprimantes, badges. Floreant : imprimantes cuisine/ticket, tiroir. OSPOS : imprimante via navigateur, pas de tiroir direct. openpos : ESC/POS généré par le cœur. ERPNext : impression navigateur / QZ Tray [à vérifier]. **TPE intégré : quasi inexistant dans le libre**.

### 2.14 E-commerce, click & collect, billetterie

uniCenta 5.4 : WooCommerce (version support). Medusa POS : catalogue et commandes partagés avec la boutique Medusa. ERPNext : module e-commerce/portail. TastyIgniter (Laravel, MIT) : commande en ligne restaurant (retrait/livraison, réservations) — complément possible, pas une caisse. Billetterie : absente (sauf TiBillet).

### 2.15 Intégrations / API

ERPNext : API REST/RPC complète générée depuis le modèle. NexoPOS : API REST documentée (OAuth2/JWT), modules. OSPOS : API limitée [à vérifier]. Medusa : API du back-end e-commerce. PosKernel : HTTP + FFI.

### 2.16 Paramétrage, mode école, i18n

- Paramétrage : uniCenta et OSPOS permettent de modifier les modèles de tickets (scripts / thèmes) ; SambaPOS est le plus « paramétrable par règles ».
- **Mode école / formation** : absent ou non documenté dans tous les projets [à vérifier], alors que la doctrine FR et l'Italie (mode démo bloqué une fois l'appareil en service) l'encadrent.
- i18n : OSPOS, uniCenta, ERPNext, NexoPOS multilingues ; français disponible chez ERPNext, OSPOS, uniCenta [à vérifier pour les autres].

---

## 3. Conformité fiscale

### 3.1 Situation française de ces solutions

| Critère CGI 286 I-3° bis | État constaté dans le panorama |
|---|---|
| Inaltérabilité | Généralement **non respectée** : édition de ventes possible (uniCenta « Edit Sales »), suppression possible (OSPOS, NexoPOS selon droits). ERPNext approche par documents « soumis » non modifiables + annulation par document inverse ; *erpnext_france* interdit la suppression même aux administrateurs |
| Sécurisation | Pas de chaînage/signature natif, sauf *erpnext_france* (journal chaîné) |
| Conservation | Pas de clôtures périodiques fiscales ni de grand total perpétuel |
| Archivage | Pas d'archive figée signée à date certaine |
| Mode école | Non séparé |
| Justificatif | Aucun certificat LNE/Infocert ni attestation éditeur identifiés |

**Rappel réglementaire (cf. obligations-caisse.md)** : depuis la loi n° 2026-103 (LF 2026, février 2026), l'attestation individuelle de l'éditeur est de nouveau admise à côté de la certification par organisme accrédité ; amende de 7 500 € par logiciel non conforme (CGI art. 1770 duodecies). Une entité qui modifie un logiciel libre devient responsable de la justification.

### 3.2 Points faibles récurrents (à éviter)

1. Conformité ajoutée **après coup** par module : le hachage ne couvre que les opérations postérieures à l'installation (constat sur Odoo *l10n_fr_pos_cert*).
2. Hachage calculé sur des **champs dérivés/non stockés** : empreinte corrompue lorsque le calcul évolue (issue Odoo #32665 sur les positions fiscales). → Hacher une **représentation canonique figée** des données stockées.
3. Écritures comptables/stock générées seulement à la clôture (ERPNext) : risque de tickets orphelins (issue #41514). → Clôture déterministe par intervalle de numéros de séquence.
4. Droits d'administration permettant suppression/modification directe.
5. Tickets éditables après émission.

### 3.3 Modèles étrangers utiles comme référentiel d'exigences

| Pays | Régime | Mécanisme de sécurisation | Ce que nous en retenons |
|---|---|---|---|
| Allemagne | KassenSichV, AO §146a ; TSE certifiée BSI ; export **DSFinV-K** (2.3 obligatoire depuis 07/2022, 2.4 publiée) | Chaque transaction démarrée/terminée dans un module de sécurité (TSE, matériel ou cloud) qui signe et compte ; export standardisé (transactions, données de base, clôtures) ; obligation de ticket ; déclaration des caisses | Séparer **journal de transactions** / **données de référence** / **clôtures** dans l'export ; signer aussi les opérations interrompues ; compteur de signatures monotone |
| Autriche | RKSV (BGBl. II 210/2016), en vigueur depuis 04/2017 ; « paquet caisse 2026 » | Signature électronique qualifiée (ECDSA P-256, JWS) de chaque ticket, **chaînée au précédent** ; **compteur de chiffre d'affaires chiffré** (AES-256) ; QR code sur le ticket contenant identifiant caisse, n°, horodatage, montants par taux, compteur chiffré, signature ; tickets de démarrage/arrêt/contrôle | QR code vérifiable sur ticket ; ticket de démarrage signé ; gestion de la panne du dispositif de signature avec ticket « défaillance » puis rattrapage |
| Portugal | Logiciel certifié AT (Portaria 363/2010), SAF-T (PT) mensuel, ATCUD, QR | Signature **RSA** de chaque document chaînée par série (empreinte du précédent), numérotation strictement séquentielle, pas de facturation rétroactive, mention du n° de certificat sur chaque document ; fonctionnement hors-ligne autorisé | **Chaînage par série** (par poste) ; interdiction d'antidater ; export audit normalisé |
| Italie | Registratore Telematico (spéc. techniques RT v11.1, 01/2026) ; lien logique POS↔RT obligatoire depuis 01/2026 | Transmission quotidienne des encaissements ; correction seulement avant émission, ensuite documents d'annulation/retour ; **mode démo bloqué une fois en service** ; document numérique signé (PAdES/CAdES optionnel) | Verrouillage du mode école après mise en production ; rattacher paiements électroniques et tickets |
| Belgique | GKS/SCE (HORECA), FDM « boîte noire » ; GKS 2.0 en 2026 avec transmission temps réel | Module de données fiscales externe qui signe et stocke ; tampon local en cas de coupure | Abstraction « module de sécurisation » enfichable (local/externe/cloud) |

**Conclusion conformité** : concevoir un **port « SecurityModule »** dans le cœur Rust (signature + compteurs + chaînage) avec une implémentation française logicielle par défaut, mais extensible (TSE, FDM, RT) — c'est ce que font les fournisseurs « unified API » (ex. fiskaly SIGN FR : intention puis transaction, signature, journalisation, archivage 7 ans, rejeu hors-ligne, clés d'idempotence).

---

## 4. Modèle de données conceptuel consolidé (décrit en mots)

Synthèse des entités récurrentes observées (ERPNext, uniCenta, NexoPOS, OSPOS, openpos), reformulée pour notre conception.

| Entité | Rôle | Relations principales |
|---|---|---|
| Société / Établissement | Entité juridique (SIREN/SIRET, TVA) et magasins | 1 société → n établissements |
| Poste de caisse (terminal) | Identifiant unique, profil de paramétrage (moyens de paiement, liste de prix, entrepôt, imprimantes) | 1 établissement → n postes ; 1 poste → 1 profil |
| Utilisateur / Rôle | Caissier, serveur, manager ; droits par fonction | n–n utilisateurs/rôles ; utilisateur ↔ sessions |
| Session de caisse | Ouverture (fond), mouvements d'espèces, clôture (compté, attendu, écart) | 1 poste → n sessions ; 1 session → n tickets, n mouvements |
| Ticket / Vente | Document émis, numéroté par séquence du poste, immuable après validation | 1 session → n tickets ; 1 ticket → n lignes, n paiements, 0..1 client, 0..1 table |
| Ligne de ticket | Article, quantité, prix unitaire, remise, taux de TVA figé, modificateurs | n lignes → 1 article (copie des valeurs au moment de la vente) |
| Paiement | Moyen, montant, rendu, référence TPE/bon | n → 1 ticket ; 0..1 bon/avoir/compte client |
| Document correctif | Avoir, annulation, retour : **nouveau document** référencant l'original | 1 original → n correctifs |
| Commande en attente / note ouverte | Panier parqué, addition de table, onglet bar | → 0..1 ticket final ; partage → n tickets |
| Table / Salle | Plan de salle, statut, transfert | 1 salle → n tables ; 1 table → n commandes ouvertes |
| Article / Catégorie | Produit, variantes (attributs), code-barres, unité, prix au poids, TVA, image, imprimante cuisine | catégorie arborescente ; article → n variantes, n codes-barres |
| Liste de prix / Règle de prix | Multi-tarifs, promotions, coupons | n–n articles |
| Composition / Menu / Kit | Articles composés, choix obligatoires/optionnels | article parent → n composants |
| Stock / Entrepôt / Mouvement | Quantités par emplacement, mouvements typés (vente, retour, transfert, inventaire, réception) | mouvement → 1 article, 1 entrepôt, 0..1 document source |
| Fournisseur / Achat / Réception | Approvisionnement | fournisseur → n commandes → n réceptions |
| Client / Compte / Fidélité | Fiche, consentement RGPD, compte à crédit, points, cartes cadeaux | client → n tickets, n mouvements de compte |
| Bon / Carte cadeau / Avoir | Instrument de paiement avec solde | → n paiements |
| Clôture fiscale | Journalière/mensuelle/annuelle, totaux par taux, grand total perpétuel, empreinte chaînée | 1 poste → n clôtures ; clôture → intervalle de séquences de tickets |
| Journal des événements (JET) | Ouvertures, clôtures, erreurs, changements de paramétrage, mode école, purges | événement → poste, utilisateur |
| Archive | Lot figé signé (période/exercice) | archive → n clôtures, n tickets |
| Export | FEC, export audit type DSFinV-K | export → période |

---

## 5. Points forts, points faibles, retours utilisateurs

| Solution | Forces | Faiblesses / retours |
|---|---|---|
| ERPNext + POS Awesome | Intégration ERP complète (stock, compta, achats, fidélité) ; API générée ; sessions ouverture/clôture avec écart ; communauté forte ; extensions pays (TSE allemand) | Lourdeur ; POS du cœur peu ergonomique, d'où la prolifération de forks (POS Awesome V15, POS Next, URY) ; hors-ligne seulement via surcouches ; bugs de consolidation à la clôture ; conformité FR par app tierce payante non certifiée |
| uniCenta | Fonctionnellement très riche (retail + restauration, 50+ rapports, périphériques, pointage) | Java Swing daté ; version libre en retard volontaire ; « Edit Sales » incompatible avec l'inaltérabilité ; auteurs reconnaissent ne pas égaler les solutions restauration haut de gamme |
| Chromis | Écran cuisine, ergonomie améliorée vs uniCenta | Abandonné |
| Floreant | Restauration solide (KDS, bar tabs avec pré-autorisation, split, pourboires, prix par service), tourne sur Raspberry Pi, hors-ligne | Open core (fonctions clés payantes), licence ambiguë, mono-site, UI Swing |
| SambaPOS v3 | Moteur de règles/automatisations, entités génériques (tables, clients, chambres) | Windows/SQL Server, arrêté |
| NexoPOS | Moderne (Laravel/Vue), modulaire, API REST, registres de caisse historisés | Fonctions avancées en modules payants ; pas de conformité fiscale |
| OSPOS | Simple, web, RGPD, multi-emplacements, communauté stable | Pas de tiroir/TPE direct, pas de comptes clients, impression fiscale ad hoc, clause de pied de page |
| MedusaPOS & co | Unification web + magasin, idempotence de synchro | Beta, pas de restauration, pas de conformité |
| openpos (Rust) | Cœur partagé client/serveur (WASM), hors-ligne natif, vérification des sauvegardes, X/Z | Pré-release, AGPL, retail uniquement |

Constat transversal (rustpos, comparatifs 2026) : les POS libres sont jugés **fragiles, lourds à installer, à l'ergonomie datée**, et la conformité fiscale y est l'exception.

---

## 6. Enseignements pour notre conception Rust

### 6.1 Fonctionnalités à reprendre — priorisation

**MVP (vendable en France, un commerce, plusieurs postes)**
- Cœur métier Rust unique (calcul des totaux, TVA par taux, arrondis, remises, numérotation) utilisé à l'identique par le serveur et les postes (natif, et WASM pour le web) — idée openpos.
- Vente tactile : panier, recherche/scan, article libre, remises ligne/ticket, tickets en attente.
- Multi-paiement, espèces avec rendu, CB saisie (TPE autonome), chèque, titres-restaurant, avoir.
- Retours/annulations **uniquement par document correctif** référencé.
- Sessions : fond de caisse, entrées/sorties d'espèces, clôture avec comptage par coupure et écart (ERPNext, NexoPOS).
- Conformité FR native : séquences par poste, chaînage par empreinte sur représentation canonique stockée, signature, grand total perpétuel, clôtures J/M/A, JET, archives figées signées, mode école séparé et marqué, export de contrôle.
- Catalogue : catégories, articles, codes-barres, TVA multiples, prix au poids, variantes simples ; import CSV.
- Utilisateurs/rôles/droits par fonction ; aucune suppression possible même pour l'admin.
- Hors-ligne natif du poste avec file d'attente idempotente (clé d'idempotence, synchro « exactement une fois » — MedusaPOS, fiskaly).
- Imprimante ESC/POS (générée par le cœur), tiroir via imprimante, scanner.
- Ticket X/Z ; rapports de base ; export FEC.

**V1**
- Restauration : tables/plan de salle, transfert, envoi cuisine (imprimantes par article + écran cuisine), modificateurs, menus/compositions, partage d'addition (par article, par part, par montant), notes ouvertes/bar tabs.
- Clients : fiche, consentement RGPD, compte client à crédit avec plafond et relevé, fidélité (points, paliers), bons/cartes cadeaux à solde.
- Stocks : multi-entrepôts, mouvements typés, inventaire, réceptions, fournisseurs, alertes de seuil, réservation pendant la session.
- Multi-magasins, multi-tarifs/règles de prix, coupons.
- Balance, afficheur client, intégration TPE (protocole Caisse-AP / Concert [à vérifier]).
- QR code de vérification sur le ticket (modèle RKSV/Portugal).
- API REST documentée (OpenAPI), webhooks.

**V2**
- E-commerce / click & collect sur la même base catalogue/commandes (modèle Medusa), commande en ligne restaurant (modèle TastyIgniter), billetterie.
- Cashless NFC / monnaie locale (modèle TiBillet).
- Moteur de règles/automatisations paramétrables (modèle SambaPOS).
- Pointage employés, pourboires, réservations.
- Port « SecurityModule » enfichable pour TSE (DE), FDM (BE), RT (IT), exports DSFinV-K / SAF-T — ouverture internationale.

### 6.2 Erreurs à éviter

- Conformité en module optionnel ou activée après coup → la rendre **intrinsèque et non désactivable** hors mode école.
- Empreintes sur données calculées → hacher un encodage canonique versionné des données stockées.
- Édition/suppression de ventes par droits admin → modèle append-only à tous les niveaux (API, base, outils).
- Écritures comptables et stock différées à la clôture sans garde-fous → clôture par intervalle de séquences, invariant « aucun ticket hors clôture ».
- Multi-postes par base partagée sur le réseau (uniCenta/Floreant) → poste autonome + synchronisation.
- Open core qui verrouille les fonctions de base ; politiques de licence ambiguës.
- Dépendance à une seule plateforme (Windows/SQL Server pour SambaPOS) ou à des UI vieillissantes (Swing).
- Mode démo non verrouillé une fois en production (exigence italienne, bonne pratique FR).

### 6.3 Idées d'UX

- Modes d'écran par métier (retail, supermarché, restauration) sur un même produit (uniCenta).
- Boutons personnalisables et grilles de favoris ; recherche instantanée ; scan caméra sur mobile (Agilo).
- Bar tabs nommés avec pré-autorisation (Floreant).
- Indicateur hors-ligne permanent et compteur de transactions en attente de synchro (POS Awesome).
- Assistant de clôture guidé : comptage par coupure, écart mis en évidence, justification obligatoire au-delà d'un seuil.
- Bandeau visuel permanent et filigrane ticket en mode école.
- Fiche de vérification du ticket par QR code.

---

## 7. Sources

**ERPNext / Frappe**
- https://github.com/defendicon/POS-Awesome-V15
- https://github.com/ucraft-com/POS-Awesome
- https://github.com/BrainWise-DEV/POSNext
- https://github.com/ury-erp/ury
- https://github.com/frappe/erpnext/issues/41514
- https://github.com/frappe/erpnext/pull/46485
- https://github.com/frappe/erpnext/pull/62494
- https://www.cratorlabs.ai/blog/erpnext-v16-pos
- https://github.com/scopen-coop/erpnext_france
- https://cloud.frappe.io/marketplace/apps/erpnext_france
- https://github.com/Rocket-Quack/erpnext_tse

**uniCenta / Chromis / Openbravo / Etendo**
- https://unicenta.com/features/
- https://sourceforge.net/projects/unicentaopos/
- https://sites.google.com/site/unicentaopos/opos_faq
- https://chromis.co.uk/ et https://chromis.co.uk/licence-details/
- https://www.majorgeeks.com/files/details/chromis_pos.html
- https://sourceforge.net/projects/openbravopos/
- https://en.wikipedia.org/wiki/Openbravo
- https://docs.etendo.software/developer-guide/etendo-rx/connectors/openbravo-connector/installation-guide/

**Floreant / SambaPOS**
- https://floreantpos.org/features/
- https://floreant.org/
- https://sourceforge.net/projects/floreantpos/files/
- https://sambapos.org/en/content/source-code-license
- https://github.com/emreeren/SambaPOS-3
- https://opensource.com/tools/point-of-sale
- https://github.com/Lean031110/Samba_Pos_V3-Web

**NexoPOS / OSPOS / Medusa / TastyIgniter**
- https://github.com/Blair2004/NexoPOS
- https://my.nexopos.com/en/documentation/components/cash-registers
- https://docs.api.nexopos.com/
- https://github.com/opensourcepos/opensourcepos
- https://github.com/opensourcepos/opensourcepos/wiki/Complete-feature-datasheet
- https://github.com/opensourcepos/opensourcepos/blob/master/LICENSE
- https://github-wiki-see.page/m/opensourcepos/opensourcepos/wiki/Printing-support
- https://github.com/medusapos/app — https://medusapos.com/
- https://github.com/narisolutions/medusa-pos
- https://github.com/Agilo/medusa-pos-starter
- https://loman.ai/blog/best-open-source-restaurant-pos
- https://www.posnic.com/best-open-source-pos-comparison

**Projets Rust**
- https://github.com/omar16100/openpos
- https://github.com/dividebysandwich/rustpos
- https://github.com/paulmooreparks/PosKernel

**Odoo (points faibles de conformité cités)**
- https://github.com/odoo/odoo/pull/26314
- https://github.com/odoo/odoo/issues/32665
- https://www.odoo.com/documentation/19.0/applications/finance/fiscal_localizations/france.html

**Régimes fiscaux**
- France : https://bofip.impots.gouv.fr/bofip/10691-PGP.html/identifiant%3DBOI-TVA-DECLA-30-10-30-20251001 ; https://www.fiskaly.com/blog/french-pos-self-attestation-compliance-checklist ; https://www.fiskaly.com/signfr ; https://retailforce.cloud/en/france-self-certification-for-pos-systems-reintroduced/
- Allemagne : https://kassensichv.net/en/dsfinv-k ; https://www.fiskaly.com/img/11.2024-eng-cash-register-security-ordinance-and-tss.pdf
- Autriche : https://primesign.cryptas.com/en/blog/rksv-austrian-cash-register-compliance ; https://www.efsta.eu/en/solutions/rksv-overview
- Portugal : https://docs.invopop.com/compliance/portugal ; https://invoicedataextraction.com/blog/portugal-saf-t-requirements
- Italie : https://www.agenziaentrate.gov.it/portale/documents/20143/5852274/Specifiche_Tecniche_RT_V11.1_24-01-26.pdf/c6f58b22-7c9b-97f5-5324-7d89b56faa53
- Belgique : https://www.fiskaly.com/blog/gks-2-0-fdm-requirements-belgium ; https://www.gks-2.be/en
- Europe : https://www.fiskaly.com/blog/fiscalization-and-tax-compliance-in-europe

---

## Annexe — Matrice fonctionnelle consolidée (toutes solutions)

Légende : ✔ natif, ◐ partiel / module / payant, ✖ absent, ? non vérifié. Les colonnes Dolibarr, Pastèque, TiBillet et Odoo résument les études dédiées (voir dossier) et sont à confronter à celles-ci [à vérifier].

| Domaine | Dolibarr TakePOS | Pastèque | TiBillet | Odoo POS CE | ERPNext (+POS Awesome) | uniCenta | Floreant | SambaPOS v3 | NexoPOS | OSPOS | MedusaPOS | openpos (Rust) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Licence | GPL-3 | AGPL-3/GPL-3 | AGPL-3 | LGPL-3 | GPL-3 | GPL-3 | MRPL? | GPL-3? | GPL-3 | MIT+clause | MIT | AGPL-3 |
| Activité | ✔ | ◐ | ✔ | ✔ | ✔ | ◐ | ◐ | ✖ | ✔ | ✔ | ◐ (beta) | ◐ (pré-release) |
| Vente tactile / panier | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ◐ | ✔ | ✔ |
| Remises / multi-tarifs | ✔ | ✔ | ◐ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ◐ | ? | ◐ |
| Tickets en attente | ✔ | ✔ | ? | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ? |
| Restauration (tables, cuisine) | ✔ | ✔ | ◐ | ✔ | ◐ | ✔ | ✔ | ✔ | ◐ | ◐ | ✖ | ✖ |
| Partage d'addition | ✔ | ? | ? | ✔ | ◐ | ✔ | ✔ | ✔ | ✖ | ✖ | ◐ | ? |
| Retours / avoirs | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ◐ | ✔ | ✔ | ✔ | ✔ | ? |
| Multi-paiement | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ? |
| TPE intégré | ◐ | ◐ | ◐ | ◐ | ◐ | ◐ | ◐ | ✖ | ◐ | ✖ | ✖ | ✖ |
| Bons / cartes cadeaux | ◐ | ? | ✔ | ◐ | ◐ | ✔ | ✖ | ◐ | ◐ | ✔ | ? | ? |
| Comptes clients | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ◐ | ✔ | ✔ | ✖ | ✖ | ? |
| Cashless NFC / monnaie locale | ✖ | ✖ | ✔ | ✖ | ✖ | ✖ | ✖ | ✖ | ✖ | ✖ | ✖ | ✖ |
| Catalogue variantes / menus | ✔ | ✔ | ◐ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ◐ | ◐ | ? |
| Prix au poids / balance | ◐ | ✔ | ? | ✔ | ✔ | ✔ | ? | ? | ✔ | ◐ | ? | ? |
| Stocks / achats | ✔ | ◐ | ◐ | ✔ | ✔ | ✔ | ◐ | ◐ | ✔ | ✔ | ◐ | ✖ |
| Fidélité | ◐ | ◐ | ✔ | ✔ | ✔ | ◐ | ✖ | ◐ | ◐ | ✔ | ✖ | ✖ |
| Rôles / droits | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ? | ? |
| Session caisse (fond, écart) | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ |
| Clôtures fiscales / GT perpétuel | ◐ | ✔ | ✔ | ◐ | ✖ (◐ app FR) | ✖ | ✖ | ✖ | ✖ | ✖ | ✖ | ◐ |
| Chaînage / signature | ✔ | ✔ | ? | ◐ (module, cert. Enterprise) | ◐ (app FR) | ✖ | ✖ | ✖ | ✖ | ✖ | ✖ | ? |
| Archives signées | ◐ | ✔ | ? | ◐ | ✖ | ✖ | ✖ | ✖ | ✖ | ✖ | ✖ | ✖ |
| Mode école | ? | ? | ? | ? | ✖ | ✖ | ✖ | ✖ | ✖ | ✖ | ✖ | ✖ |
| Certification / attestation FR | ◐ | ◐ | ? | ◐ (Enterprise) | ✖ | ✖ | ✖ | ✖ | ✖ | ✖ | ✖ | ✖ |
| Export FEC / compta | ✔ | ◐ | ✔ | ✔ | ◐ (app FR) | ✖ | ✖ | ✖ | ◐ | ✖ | ✖ | ✖ |
| Multi-magasins | ✔ | ✔ | ◐ | ✔ | ✔ | ✔ | ✖ | ◐ | ◐ | ◐ | ◐ | ✖ |
| Hors-ligne | ◐ | ✔ | ? | ✔ | ◐ (POS Awesome) | ✔ (local) | ✔ (local) | ✔ (local) | ✖ | ✖ | ✔ | ✔ |
| Périphériques (impr., tiroir, balance) | ✔ | ✔ | ◐ | ✔ | ◐ | ✔ | ✔ | ✔ | ◐ | ◐ | ◐ | ◐ |
| E-commerce / click & collect | ◐ | ✖ | ✔ (billetterie) | ✔ | ✔ | ◐ (Woo, payant) | ◐ (plugin livraison) | ✖ | ◐ | ✖ | ✔ | ✖ |
| API | ✔ | ✔ | ✔ | ✔ | ✔ | ✖ | ✖ | ✖ | ✔ | ◐ | ✔ | ◐ |
| i18n / français | ✔ | ✔ | ✔ | ✔ | ✔ | ✔ | ? | ✔ | ? | ✔ | ? | ? |
