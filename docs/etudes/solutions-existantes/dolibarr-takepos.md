# Étude fonctionnelle : Dolibarr TakePOS (et BlockedLog)

> Étude de solution existante, en vue de concevoir une caisse complète réécrite en Rust (serveur de stockage, postes de caisse, back-office, sites web).
> Date de l'étude : 2026-12-18. Version de référence : Dolibarr 24.0.4 (25/11/2026), v25 en bêta (gel en novembre 2026).
> **Démarche clean room** : seuls la documentation, le wiki, les sites, les forums et les issues publiques ont été consultés. Aucun extrait de code source n'est repris ici. Les noms de constantes ou de tables cités sont des identifiants publics, mentionnés uniquement pour la traçabilité. Dolibarr est sous GPL-3.0+ : aucun élément de code ne doit être réutilisé dans notre solution.
> La mention **[à vérifier]** signale une information qui n'est pas confirmée par une source primaire.

---

## 1. Fiche d'identité

| Rubrique | Contenu |
|---|---|
| Produit | Dolibarr ERP & CRM, avec son module **TakePOS** (« Point de vente »), module n° 50150 |
| Historique | TakePOS a été créé par Andreu Bisquerra Gaya (module externe « TakePOS 8 » pour Dolibarr v6 à v8, 2018), puis intégré au cœur. Il remplace l'ancien module **CashDesk / SimplePOS**, désormais déprécié. |
| Éditeur / communauté | Association Dolibarr (chef de projet : Laurent Destailleur, « eldy ») et une communauté internationale : environ 1 300 contributeurs, 48 contributeurs pour la seule v24.0.0. Réseau d'intégrateurs et d'hébergeurs (partners.dolibarr.org). Place de marché DoliStore : plus de 1 000 extensions, souvent payantes. |
| Licence | GPL-3.0 ou ultérieure |
| Technologies | PHP (minimum 7.2 selon le badge ; la version requise varie avec la version de Dolibarr [à vérifier]), JavaScript et jQuery côté caisse, MariaDB, MySQL ou PostgreSQL. Architecture à triggers et hooks, sans framework lourd. API REST (et SOAP historique). |
| Architecture | Application web monolithique côté serveur. La caisse est une page web tactile servie par le même serveur que l'ERP, et chaque clic interroge le serveur. Il n'y a **pas de client lourd ni de mode hors ligne natif**. Les périphériques sont pilotés soit par le navigateur, soit depuis le serveur (ESC/POS en TCP 9100), soit par un pont local (Webapp-Hardware-Bridge + module TakePOSConnector, port 12212, depuis la v24.0.1). |
| Activité / maturité | Très active : environ 8 000 étoiles et 3 600 forks sur GitHub (décembre 2026, source secondaire), 202 versions publiées, deux versions majeures par an (v23 en mars 2026, v24 en août 2026). Le module de caisse reste en revanche jugé fragile : nombreuses issues sur la clôture, l'impression et les migrations. |
| Certification | **Ni NF525 ni certificat LNE à ce jour.** L'association a engagé une certification LNE (« système de caisse ») en avril 2025 : audit à blanc fin février 2026, audit réel commencé fin juin 2026 et non abouti au 27/07/2026. La page officielle n'espérait pas de certificat au 1er septembre 2026. Statut au 18/12/2026 : **[à vérifier]**. Un justificatif d'engagement était téléchargeable (valable jusqu'au 31/08/2026). |
| Preuve de conformité possible aujourd'hui | Une **attestation individuelle** délivrée par un intégrateur ou un hébergeur, pour une version, une empreinte de fichiers et un paramétrage donnés. Ce mode de preuve est de nouveau admis depuis la LF 2026 (février 2026). Coût indiqué par Dolibarr : environ 2 000 à 3 000 € par attestation, contre environ 80 000 € pour une certification. |
| Périmètre couvert | Modules standards (factures clients, paiements, TakePOS et BlockedLog), à condition que le pays de la société soit la France et que BlockedLog soit actif. **Tout module tiers touchant aux encaissements invalide l'attestation** s'il n'est pas couvert par elle. |

---

## 2. Inventaire des fonctionnalités

Légende : **N** = natif dans le cœur, **T** = module tiers (DoliStore, souvent payant), **—** = absent.

### 2.1 Vente et encaissement

| Fonctionnalité | Statut | Remarques |
|---|---|---|
| Interface tactile responsive (PC, tablette) | N | Grille de catégories puis de produits, avec un panier à droite. Catégorie racine paramétrable. |
| Recherche produit et lecture de codes-barres | N | Le scanner agit comme un clavier (douchette HID). |
| Ventes parallèles / tickets en attente | N | Plusieurs ventes brouillons simultanées par terminal ; chaque vente est une **facture brouillon**. |
| Regroupement des lignes identiques | N | Option ajoutée en v12. |
| Remises en ligne et globales | N | En % ou en montant. Le prix de vente minimum peut être imposé (v12). |
| Produit libre / prix à saisir | N | Un produit à prix 0 demande le prix au caissier. |
| Modificateurs / options (cuisson, supplément) | — / T [à vérifier] | Pas de vrai système de modificateurs natif : on passe par des notes de ligne ou des produits « supplément ». |
| Multi-tarifs | N [à vérifier] | Dolibarr gère des niveaux de prix par segment client et des prix par client. Leur prise en compte par TakePOS reste à confirmer. |
| Notes de ligne et de commande | N | Utilisées pour les envois en cuisine. |
| Mode Bar/Restaurant : étages, salles, tables (glisser-déposer) | N | Une commande ou une facture est rattachée à une table. |
| Envoi en cuisine / bar (imprimantes de commande) | N (partiel) | Une page dédiée aux imprimantes de commande existe. Le routage automatique par poste est vendu en module tiers (« TakePOS Restaurant », environ 2 500 €). |
| Partage d'addition | N (basique) / T | Une fenêtre permet de scinder une vente. Le partage multi-comptes avancé et la saisie du nombre de couverts relèvent de modules tiers (Multiple Split Sales, DoliTable). |
| Transfert et fusion de tables | T | DoliTable |
| Commande en libre-service par QR code (Auto Order) et menu QR | N | Une URL publique par table, activée dans le paramétrage Bar/Restaurant. |
| Retours / avoirs | N (limité) / T | En natif, l'avoir porte sur le ticket entier et est validé directement. L'avoir partiel par ligne avec remboursement (PR #34651) a été fermé sans fusion. Les retours partiels passent par des modules tiers. Doctrine du projet : un retour se traite par un avoir distinct, puis un « crédit disponible » réutilisable. |
| Annulation / suppression | N | Un brouillon peut être supprimé. Une facture validée ne peut pas l'être (test automatisé), on passe par un avoir. La suppression d'un paiement est tracée dans BlockedLog. |
| Ticket cadeau (sans prix) | — [à vérifier] | |
| Reçu électronique (e-mail, QR) | N (e-mail) / proposé (QR, issue #21225) | |

### 2.2 Moyens de paiement

| Fonctionnalité | Statut | Remarques |
|---|---|---|
| Multi-paiement sur une vente | N | « Sessions multi-paiements » |
| Espèces avec rendu monnaie | N | Pavé numérique de règlement |
| CB via TPE | Partiel | Pas d'intégration native avec les TPE bancaires (le protocole Ingenico CONCERT est payant). Une option cachée lance l'application SumUp sur tablette, sans retour automatique fiable. Des connecteurs TPE sont vendus en tiers (TPE Connect, MBI TPE, Mytpe, CAP-REL SumUp). Stripe Terminal [à vérifier]. En pratique, beaucoup saisissent le montant sur le TPE puis enregistrent le paiement à la main. |
| Chèques | N | |
| Modes de paiement personnalisés (titres-restaurant, monnaie locale…) | N (dictionnaire) | Les modes ajoutés sont **ignorés par le contrôle de caisse**, qui ne connaît que espèces, CB et chèque (issue #41149). |
| Avoirs / crédit disponible | N (back-office) / T (en caisse) | |
| Bons et cartes cadeaux | T | |
| Compte client / paiement différé | N (implicite) | Une facture peut rester impayée, avec le client choisi. Paiement en ligne par Stripe ou PayPal côté ERP. |
| Cashless NFC | — | |

### 2.3 Catalogue

| Fonctionnalité | Statut | Remarques |
|---|---|---|
| Produits et services, catégories arborescentes | N | Catégories produits (mais aussi clients) utilisées par TakePOS |
| Variantes / déclinaisons (attributs) | N (ERP) | Prise en charge ergonomique en caisse [à vérifier] |
| Codes-barres (EAN…) | N | |
| Lots et numéros de série | N (ERP) | Saisie en caisse [à vérifier] |
| Kits / nomenclatures (BOM), menus | N (kits virtuels, BOM) / — (menus restaurant à choix) | |
| TVA multiples, taux spécifiques (NPR DOM) | N | Dictionnaire de TVA par pays. Code VATEX ajouté en v24 (facturation électronique). |
| Prix au poids (balance) | N (v24.0.1+, via le pont) | Unité KG sur le produit, balances à émission continue et protocole Dialog 02/04 (Bizerba). Dialog 06 non géré. |
| Masquer les prix sur l'écran caisse | N | Option disponible |

### 2.4 Stocks, inventaire, achats

| Fonctionnalité | Statut | Remarques |
|---|---|---|
| Décrément du stock à la vente, entrepôt par terminal | N | Ou désactivable [à vérifier : options exactes] |
| Multi-entrepôts, transferts, inventaires | N (ERP) | |
| Achats : demandes de prix, commandes fournisseurs, réceptions, factures fournisseurs | N (ERP) | |
| Réapprovisionnement, stock minimum | N (ERP) | |
| Fabrication (MRP) | N (ERP) | |

### 2.5 Clients et fidélité

| Fonctionnalité | Statut | Remarques |
|---|---|---|
| Client par défaut par terminal (client anonyme « comptoir ») | N | Obligatoire, même si la vente au client par défaut est interdite. Une option force le choix d'un client. |
| Recherche et création de client depuis la caisse | N | Possibilité de choisir un contact plutôt qu'un tiers |
| Fidélité / points | T (DoliRetail, etc.) | |
| CRM complet (propositions, contrats, e-mailing) | N (ERP) | |

### 2.6 Utilisateurs, droits, rôles

| Fonctionnalité | Statut | Remarques |
|---|---|---|
| Utilisateurs, groupes, droits fins par module | N | Droit spécifique « lire les événements archivés et empreintes » pour BlockedLog |
| Connexion caissier sur le terminal | N | Login Dolibarr. Code PIN rapide [à vérifier] |
| Traçabilité de l'activation des modules (nom, IP) | N | Depuis la v6 |
| LDAP, double authentification | N (ERP) | |

### 2.7 Sessions de caisse (fond de caisse, ouverture et clôture)

| Fonctionnalité | Statut | Remarques |
|---|---|---|
| Ouverture avec fond de caisse | N | Contrôle à l'ouverture activable |
| Clôture avec comptage déclaré (espèces, CB, chèque) et écart | N | Champs « déclaré » et « perpétuel » ajoutés en v23. La migration v23 a cassé l'affichage des anciennes clôtures (issue #37790). |
| Clôtures journalière, mensuelle et annuelle | N (depuis v9) | Les totaux et l'export sont tracés dans le log inaltérable |
| Par terminal | N | |
| **Par poste de caissier (shift)** | **—** | Défaut majeur (issue #41149) : le contrôle est calé sur le jour calendaire, un second poste dans la même journée n'est pas géré, et la réouverture recompte les ventes du premier poste. |
| Clôture verrouillée | **—** | Une clôture peut être rouverte puis reclôturée **sans trace** (forum, décembre 2024) |
| Ticket Z conforme (CA par taux de TVA et par moyen de paiement) | Partiel / T | Le document natif est jugé « léger » : il mélange ventes et fond de caisse et ne ventile pas par TVA. On achète un module tiers ou on passe par Metabase/SQL. |
| Entrées et sorties de caisse (dépôts, retraits) | Partiel | Passent par des écritures bancaires. Elles sont ignorées par le contrôle de caisse (issue #15664). |

### 2.8 Clôtures fiscales, journal (JET) et archives

- **BlockedLog (« Archives / Logs inaltérables »)** : un journal chaîné qui n'accepte que la lecture et l'export (détails en section 3).
- Export des archives en CSV, avec signature, chaînage et totaux perpétuels (v24). L'export lui-même est consigné dans le journal.
- Il n'existe **pas de JET distinct au sens NF525** (journal des événements techniques). BlockedLog trace un nombre limité d'événements métier et techniques : activation et désactivation du module, impressions et envois de factures [à vérifier pour la v24].

### 2.9 Rapports et statistiques

- Rapports de l'ERP : chiffre d'affaires, marges, ventes par produit et par client.
- Rapport de caisse limité. Les utilisateurs complètent avec des outils externes (Metabase).

### 2.10 Exports comptables

- Module de comptabilité en partie double natif : journaux, grand livre, **export FEC** et autres formats (Sage, Quadratus, etc.) [à vérifier : liste exacte].
- En v24, on peut choisir entre comptabilité d'engagement et comptabilité de caisse, dissocier les ventes au comptant, et obtenir un bilan comparatif avec des instantanés de clôture.
- Le transfert de la caisse vers la comptabilité demande encore des étapes manuelles (forum, 2025).

### 2.11 Multi-magasins et multi-postes

- **Multi-terminaux natif** : nombre de terminaux configurable, et pour chacun un nom, une imprimante, un modèle de ticket, un client par défaut, des comptes par mode de paiement et un entrepôt.
- **Multi-société / multi-magasin** : uniquement via le module externe MultiCompany, ou des suites tierces (DoliRetail).

### 2.12 Hors ligne et synchronisation

- **Aucun mode hors ligne natif.** Chaque action interroge le serveur. Le contournement consiste à héberger le serveur sur le réseau local.
- Solutions tierces : FluxPos, CapFullPOS (PWA avec numérotation par caisse), TakePOS Hub (« offline-first »). Le besoin est donc réel.

### 2.13 Périphériques

| Périphérique | Prise en charge |
|---|---|
| Imprimante ticket | A) dialogue d'impression du navigateur (par défaut) ; B) ESC/POS envoyé par le serveur (TCP 9100, LPT, CUPS : impossible depuis le cloud sans passerelle) ; C et D) connecteurs Java obsolètes ; E) Webapp-Hardware-Bridge et TakePOSConnector (v24.0.1+, fonctionne avec un serveur dans le cloud). Largeur et longueur des libellés réglables par terminal. Modèles ESC/POS jugés buggés (ticket blanc, modèle tronqué, prix HT avec cinq décimales, remise absente). |
| Tiroir-caisse | Branché sur l'imprimante (RJ-11), ouvert par une balise de modèle ou un bouton optionnel. **Il s'ouvre à chaque impression**, y compris pour un paiement CB, sauf personnalisation. |
| Afficheur client | Afficheur série deux lignes (méthode E). Écran secondaire graphique en module tiers (Codlines). |
| Balance | Méthode E : protocoles continu et Dialog 02/04 |
| Scanner | Mode clavier HID |
| TPE | Voir 2.2 : pas d'intégration native fiable |
| Indicateurs d'état | Des icônes signalent la connexion de chaque appareil (méthode E) |

### 2.14 E-commerce, click & collect, billetterie

- Module Site web (CMS) natif, connecteurs e-commerce tiers (WooCommerce, PrestaShop).
- Paiement en ligne Stripe et PayPal sur les factures et commandes.
- Commande à table par QR (Auto Order). Pas de click & collect intégré à la caisse [à vérifier]. Billetterie : modules d'événements tiers.

### 2.15 Intégrations et API

- API REST couvrant les objets de l'ERP. API distante de vérification d'intégrité des fichiers (« checkintegrity »).
- Triggers et hooks pour les modules. Il manque des points d'extension dans le contrôle de caisse (issue #41149).
- En v24, les API de connexion sont désactivées par défaut (durcissement de la sécurité).

### 2.16 Paramétrage

- Paramètres généraux, puis par terminal. De nombreux réglages passent par des **constantes cachées** dans « Autres réglages » (méthode d'impression, bouton du tiroir, SumUp…), ce qui pose un vrai problème d'ergonomie et d'auditabilité.
- Numérotation des tickets : modèles « simple » et « universel » (v12). L'ancienne numérotation par terminal est désactivée.
- À l'activation, un client, une catégorie et un produit par défaut sont créés. L'erreur « paramétrage incomplet » apparaît tant que les comptes bancaires ne sont pas configurés.

### 2.17 Mode école / formation

- **Absent du cœur.** On utilise une instance de démonstration séparée (demo.dolibarr.org, jeux de données de dev/initdata) ou un émulateur d'imprimante ESC/POS. Seul un module TPE tiers propose un mode simulation.

### 2.18 Internationalisation

- Plus de 80 langues [à vérifier], multi-devises, fiscalités nationales (France NPR, Espagne RE et IRPF, Canada, Tunisie, Grèce MyData, Arabie saoudite ZATCA…).

---

## 3. Conformité fiscale française (art. 286 I 3° bis CGI, BOI-TVA-DECLA-30-10-30)

| Exigence | Réponse de Dolibarr | Évaluation |
|---|---|---|
| **Inaltérabilité** | Une facture validée ne peut plus être supprimée ni modifiée (protection contre le changement du total d'une facture validée en v24). Les corrections passent par un avoir. Les brouillons restent modifiables. | Correcte pour les factures et paiements. **Les clôtures de caisse sont modifiables** (réouverture sans trace) : point critique. |
| **Sécurisation** | BlockedLog (v7+), journal chaîné. Chaque ligne porte une empreinte calculée sur la date, l'action, les montants, la référence et la date de l'objet, le nom de l'utilisateur et un instantané des données, plus l'empreinte précédente. Algorithme : SHA-256 chaîné (v1), puis **HMAC-SHA256 avec clé secrète** (v2, généralisé en v24). La nouvelle chaîne repart de la dernière empreinte v1. Une vérification de la chaîne est disponible dans l'interface. Une empreinte d'instance est conservée. La désactivation du module laisse une empreinte spéciale de « chaîne rompue ». Le module ne peut plus être désactivé après les premières saisies et son activation est imposée pour la France. Contrôle d'intégrité des fichiers : manifeste signé de la version et vérification par menu ou API. | Bonne base. Faiblesses : **périmètre d'événements étroit** (validation de facture, création et suppression de paiement, quelques événements techniques). **Les opérations provisoires (tables, tickets provisoires, lignes annulées) ne sont pas tracées**, contrairement aux caisses certifiées. Gestion de la clé HMAC fragile : clé indéchiffrable après migration et **arrêt silencieux de l'écriture** des logs (issue #39999), clé en clair et réécrite à chaque événement sans clé de chiffrement (issue #41250). L'algorithme v1 n'utilise pas de secret, donc un attaquant avec un accès en base peut recalculer toute la chaîne. Pas d'horodatage externe ni de signature asymétrique. |
| **Conservation** | Les données restent en base sans limite de durée. Clôtures journalière, mensuelle et annuelle (v9+) avec totaux dans le log. Totaux perpétuels (« lifetime ») ajoutés en v23 et v24. | Le mécanisme existe, mais la clôture calée sur le jour calendaire est fragile et le ticket Z incomplet. Pas de purge maîtrisée garantissant le maintien des grands totaux. |
| **Archivage** | Export annuel (ou par période) en CSV signé, avec chaînage et totaux perpétuels. L'export est lui-même journalisé. Format lisible hors logiciel. | Acceptable. Pas de figeage automatique, pas de date certaine (horodatage qualifié), pas d'outil de vérification autonome hors Dolibarr [à vérifier]. |
| **Mode école** | Absent | On doit recourir à une instance séparée, ce qui crée un risque de mélange avec les données réelles. |
| **Justification** | Attestation d'un intégrateur ou d'un hébergeur, liée à la version, à l'empreinte et au paramétrage (pays France, BlockedLog actif). Certification LNE en cours. | Le rythme de deux versions majeures par an est incompatible avec une certification par version, d'où les débats sur une version LTS certifiée. |

**Points faibles de conformité, en synthèse :**
1. Clôture non verrouillée et non chaînée, sans notion de poste de caissier.
2. Journal limité aux événements « finaux ».
3. Robustesse insuffisante de la chaîne cryptographique lors des migrations (pertes silencieuses).
4. Pas de mode école.
5. Ticket Z sans ventilation par TVA.
6. Les modules tiers et les constantes cachées peuvent altérer le périmètre sécurisé.
7. Monolithe web : la sécurisation dépend de la base partagée avec tout l'ERP.

---

## 4. Modèle de données conceptuel (reconstitué en mots)

| Entité | Rôle | Relations principales |
|---|---|---|
| Société / entité | Contexte fiscal (pays, n° TVA). L'entité sert de clé multi-société. | Possède terminaux, entrepôts, comptes |
| Terminal (poste de caisse) | Configuration : nom, imprimante, modèle de ticket, client par défaut, comptes par mode de paiement, entrepôt | Lié à un entrepôt, des comptes bancaires et un tiers par défaut |
| Utilisateur / groupe / droit | Caissiers, gestionnaires | Auteur des factures, paiements et clôtures |
| Tiers (client) et contact | Client de la vente (anonyme par défaut). Segment de prix. | 1 tiers pour N factures |
| Catégorie | Arborescence de produits (navigation en caisse) et de clients | N–N avec les produits |
| Produit / service | Prix HT/TTC, taux de TVA, code-barres, unité (kg), prix minimum, variantes, lots | N–N avec les catégories, stock par entrepôt |
| Facture (brouillon, puis validée) | **La vente en caisse est une facture.** Elle porte une référence de ticket, un statut, un terminal, une table éventuelle et un client. | 1–N lignes, 1–N paiements, avoirs liés |
| Ligne de facture | Produit, quantité, prix, remise, TVA, note | Appartient à une facture |
| Avoir | Facture négative liée à une facture d'origine, ou crédit disponible | Facture source, consommation sur une facture ultérieure |
| Paiement / mode de paiement | Montant, mode (dictionnaire), date | Ventilé sur une ou plusieurs factures, écrit sur un compte bancaire (caisse, CB, chèque) |
| Compte bancaire / caisse | Mouvements de trésorerie, y compris entrées et sorties de caisse | Reçoit les paiements |
| Clôture de caisse (« cash fence ») | Terminal, période, statut, fond d'ouverture, montants théoriques, déclarés et perpétuels par mode (espèces, CB, chèque) | Liée à un terminal. Ses totaux sont copiés dans le journal inaltérable. |
| Étage / table | Plan de salle (restaurant) | 1 table pour 0–1 facture brouillon en cours |
| Mouvement de stock | Décrément à la validation | Produit, entrepôt, facture |
| Entrée du journal inaltérable | Date, action (code d'événement), montants, référence et date de l'objet, utilisateur, instantané sérialisé de l'objet, empreinte, empreinte précédente (implicite), version d'algorithme | Chaîne ordonnée, sans modification ni suppression, lecture et export seulement |
| Archive exportée | Fichier CSV signé pour une période, avec totaux perpétuels | L'export est lui-même consigné dans le journal |
| Écriture comptable | Journaux, grand livre, FEC | Générée depuis les factures et paiements |

Caractéristique structurante : TakePOS **n'a pas d'entité « ticket » propre**. Il réutilise la facture client de l'ERP. C'est simple, mais tout brouillon de caisse devient une facture brouillon, et le cycle de vie fiscal du ticket est confondu avec celui de la facture B2B.

---

## 5. Points forts, points faibles, retours utilisateurs

**Points forts**
- Intégration ERP complète et gratuite : stocks, achats, CRM, comptabilité avec FEC, site web, API.
- Multi-terminaux, mode restaurant avec plan de salle et commande par QR, multi-paiement.
- Démarrage simple avec du matériel standard (tablette, douchette, imprimante).
- Journal chaîné inaltérable intégré, contrôle d'intégrité des fichiers, archives signées.
- Communauté et écosystème importants, i18n étendue.

**Points faibles**
- Pas de mode hors ligne : une coupure réseau arrête la caisse.
- Impression et périphériques laborieux (5 méthodes successives dont 3 obsolètes, constantes cachées, erreurs d'impression masquées), tiroir qui s'ouvre à chaque ticket.
- Pas d'intégration TPE native.
- Contrôle de caisse défaillant : jour calendaire au lieu du poste, réouverture sans trace, modes de paiement personnalisés ignorés, sorties de caisse non prises en compte, Z incomplet.
- Retours et avoirs partiels absents du cœur.
- Régressions à chaque migration (clôtures v23, clé HMAC v24).
- Fonctions clés renvoyées vers des modules payants qui fragilisent la conformité.
- Pas de certification au moment de l'étude.

**Retours utilisateurs (forums dolibarr.fr et dolibarr.org, GitHub)**
- « Shops with more than one cashier per day cannot trust the cash control » (issue #41149).
- Des clôtures peuvent être rouvertes puis reclôturées sans trace, et le document de clôture est jugé « un peu léger ».
- Une caisse certifiée journalise les actions provisoires, ce que ne fait pas Dolibarr.
- Le prix des certifications (devis autour de 6 000 €) a découragé certaines démarches.
- Une version certifiée paraît inconciliable avec deux versions majeures par an.

---

## 6. Enseignements pour notre conception Rust

### 6.1 Fonctionnalités à reprendre (priorisation)

**MVP**
- Entité **Ticket** distincte de la facture. La facture est un document dérivé (B2B) lié au ticket.
- Écran tactile : catégories, produits, panier, recherche, code-barres, remises en ligne et globales, prix libre, plusieurs tickets en attente par poste.
- Multi-paiement (espèces avec rendu, CB saisie manuelle, chèque, modes personnalisés) **tous pris en compte dans les clôtures**.
- **Journal inaltérable dès le premier jour** : chaînage HMAC ou signature Ed25519, avec une version d'algorithme par ligne et une couverture de **tous** les événements (lignes ajoutées et annulées, tickets suspendus, réimpressions, ouvertures de tiroir, connexions, changements de paramètres). JET séparé du journal des ventes.
- **Sessions de caisse par poste de caissier** : fond d'ouverture repris du dernier comptage, comptage déclaré par mode, écarts. **Clôtures Z immuables et chaînées.** Totaux perpétuels et grands totaux. Clôtures mensuelle et annuelle.
- Ticket Z complet : CA HT, TVA et TTC par taux, ventilation par mode de paiement, nombre de tickets, annulations, remises, fond de caisse séparé.
- Corrections uniquement par ticket d'annulation ou avoir (écriture inverse).
- **Mode école** natif, cloisonné (séquence, chaîne et mention « école » séparées).
- Impression ESC/POS gérée par le poste client (crate Rust local, pas de pont Java), tiroir ouvert seulement pour les espèces, erreurs remontées au caissier.
- Paramétrage typé et visible, sans « constantes cachées ». Les paramètres sensibles sont eux-mêmes journalisés.

**V1**
- **Hors ligne d'abord** : base locale sur chaque poste, numérotation et chaîne par poste, synchronisation idempotente vers le serveur, chaîne serveur consolidée.
- Archivage périodique : figeage, export signé dans un format ouvert (JSON ou CSV avec manifeste), **outil de vérification autonome** fourni, horodatage RFC 3161 (date certaine).
- Retours et avoirs partiels par ligne, crédit client réutilisable, échange en deux documents.
- Stocks par entrepôt et par poste, inventaire, catalogue avec variantes, kits, prix au poids, multi-tarifs.
- Clients, comptes clients, fidélité simple. Rôles et droits fins, PIN caissier.
- Export FEC et écritures comptables. Rapports.
- Afficheur client, balance, intégration TPE (protocole ouvert, par exemple Nepting ou C3 selon disponibilité [à vérifier]).

**V2**
- Mode restaurant : plan de salle, tables, transfert et fusion, partage d'addition par article ou par parts, couverts, routage cuisine et bar, écran cuisine.
- Commande QR, click & collect et e-commerce, cartes cadeaux, cashless NFC, monnaie locale, billetterie.
- Multi-magasins et multi-sociétés natif, API publique, webhooks.

### 6.2 Erreurs à éviter
1. **Assimiler le ticket à une facture brouillon.** Cela mélange les cycles de vie et laisse des brouillons non tracés.
2. **Une clôture modifiable ou rouvrable.** Il faut un état final immuable et toute correction en écriture complémentaire.
3. **Une clôture calée sur le calendrier** au lieu de la session réelle.
4. **Un journal limité aux événements finaux.** Il faut tracer les opérations provisoires et les annulations.
5. **Une gestion de clé fragile.** Ne jamais **cesser silencieusement** d'écrire le journal : un échec d'écriture doit **bloquer l'encaissement**. La rotation de clé doit être documentée et testée, et la clé stockée hors base (HSM, TPM ou trousseau OS).
6. **Une chaîne sans secret** (simple SHA-256), qu'un accès à la base suffit à recalculer.
7. **Des migrations non testées sur les données historiques.** Il faut des tests de migration sur des jeux réels et une vérification de chaîne avant et après.
8. **Des paramètres cachés et un périmètre fiscal modifiable par plugin.** Il faut isoler un « noyau fiscal » (crate dédiée, versionnée et signée) que les extensions ne peuvent pas contourner.
9. **Une impression dépendant du serveur** ou de passerelles successives.
10. **Un rythme de versions incompatible avec la justification fiscale.** Il faut une branche LTS du noyau fiscal, une empreinte publiée pour chaque version et un changelog du périmètre sécurisé.
11. **Renvoyer les fonctions essentielles** (Z, retours, TPE, hors ligne) vers des extensions tierces.

### 6.3 Idées d'UX
- Barre d'état des périphériques sur l'écran de caisse (idée reprise de la méthode E) : imprimante, tiroir, TPE, balance, réseau et synchronisation.
- Assistant d'activation guidé (créer client, catégorie, produit et modes de paiement par défaut) plutôt qu'une erreur « paramétrage incomplet ».
- Bouton « vérifier les périphériques » et émulateur d'imprimante intégré en mode école.
- Grille de catégories configurable, regroupement des lignes identiques, options d'affichage par poste (largeur ticket, libellés sur deux lignes).
- Clôture guidée : comptage des espèces par coupure, écart affiché, ticket Z imprimé et chaîné automatiquement.
- QR code du ticket électronique sur l'afficheur client.

---

## 7. Sources

- Wiki : Module Point de vente (TakePOS), FR — https://wiki.dolibarr.org/index.php/Module_Point_de_vente_(TakePOS)
- Wiki : Module Point of sale (TakePOS), EN — https://wiki.dolibarr.org/index.php/Module_Point_of_sale_(TakePOS)
- Wiki : Loi finances 2016 et 2025 / NF525 / LNE — https://wiki.dolibarr.org/index.php?title=Loi_finances_2016_et_2025_sur_les_logiciels_de_caisse_et_Certification_NF525_ou_LNE
- Wiki : Historique des modifications pour la loi finance — https://wiki.dolibarr.org/index.php?title=Historique_des_modifications_Dolibarr_pour_la_compatibilit%C3%A9_avec_la_loi_finance
- Wiki : Table llx_blockedlog — https://wiki.dolibarr.org/index.php/Table_llx_blockedlog
- Wiki : Module Unalterable Archives - Logs — https://wiki.dolibarr.org/index.php?title=Module_Unalterable_Archives_-_Logs
- Communiqué Dolibarr loi de finance 2025 — https://www.dolibarr.org/fr/dolibarr-et-la-loi-de-finance-2025.php
- Présentation POS — https://www.dolibarr.org/presentation-point-of-sale-pos.php
- Site officiel — https://www.dolibarr.org/ ; dépôt — https://github.com/Dolibarr/dolibarr
- Wikipedia (versions) — https://en.wikipedia.org/wiki/Dolibarr
- Releases 24.0.0 / 24.0.1 / 24.0.3 — https://github.com/Dolibarr/dolibarr/releases
- Issue #41149 (clôture par poste) — https://github.com/Dolibarr/dolibarr/issues/41149
- Issue #37790 (migration des clôtures v23) — https://github.com/dolibarr/dolibarr/issues/37790
- Issue #15664 (mouvements de caisse ignorés) — https://github.com/Dolibarr/dolibarr/issues/15664
- Issue #39999 (clé HMAC BlockedLog v24) — https://github.com/Dolibarr/dolibarr/issues/39999
- Issue #41250 (clé HMAC en clair) — https://github.com/Dolibarr/dolibarr/issues/41250
- Issue #31674 (mode hors ligne) — https://github.com/Dolibarr/dolibarr/issues/31674
- Issue #21225 (QR e-ticket sur l'afficheur) — https://github.com/Dolibarr/dolibarr/issues/21225
- PR #34651 (avoirs partiels) — https://github.com/Dolibarr/dolibarr/pull/34651
- PR #13180 (doctrine retours) — https://github.com/Dolibarr/dolibarr/pull/13180
- PR #11941 (SumUp) — https://github.com/Dolibarr/dolibarr/pull/11941
- PR #42712 (client par défaut) — https://github.com/Dolibarr/dolibarr/pull/42712
- PR #21588 (noms des terminaux) — https://github.com/Dolibarr/dolibarr/pull/21588
- Notes de version 12.0 — https://wiki.dolibarr.org/index.php?title=Roadmap_and_Release_12.0.0
- Forum : Ticket Z TakePOS — https://www.dolibarr.fr/forum/t/ticket-z-takepos/46601
- Forum : Fin des logiciels auto-attestés — https://www.dolibarr.fr/forum/t/fin-des-logiciels-de-caisse-auto-attestes-verifiez-votre-conformite/48695?page=3
- Forum : Retour d'expérience matériel — https://www.dolibarr.fr/forum/t/retour-dexperience-utilisateur-materiel-point-de-vente-en-magasin/31609
- Forum : Retours et avoirs partiels — https://www.dolibarr.org/forum/t/takepos-refunds-credits-partial-refund/23833
- Dolix.fr, impression TakePOS (24.0.2) — https://dolix.fr/en/notes/takepos-imprimer-tickets-de-caisse/
- Dolimaster, nouveautés v24 — https://dolimaster.cloud/nouveautes-dolibarr-24/
- EasySoft, erreur de clé HMAC BlockedLog — https://easysoft.es/en/blog/error-blockedlog-hmac-key-dolibarr/
- Lia Concept (statut de la certification) — http://lia-concept.fr/
- Modules tiers : DoliTable https://www.dolistore.com/product.php?id=2890 ; Multiple Split Sales https://www.dolistore.com/product.php?id=365 ; CapFullPOS https://www.dolistore.com/product.php?id=3675 ; FluxPos https://github.com/Zimcoding/PosPosPos ; TakePOS Hub https://toutatis.eu/en/blog/module-takepos-hub/ ; Codlines Customer Display https://www.codlines.com/2022/06/customer-display-takepos.html
