# Étude fonctionnelle — TiBillet (Lespass / LaBoutik / Fedow)

> **Date de l'étude** : 2026-12-18
> **Objet** : analyser les fonctions de TiBillet pour concevoir une solution de caisse complète, réécrite entièrement en Rust (serveur de stockage, postes de caisse, back-office, sites web).
> **Méthode (« clean room »)** : sources publiques uniquement (site, documentation utilisateur, README, journaux de modifications, notes de conception publiées en Markdown dans le dépôt, tickets). **Aucun code source n'a été recopié ni cité.** Les mécanismes sont décrits en mots. TiBillet est sous licence AGPL-3.0, qui n'est pas compatible avec une solution indépendante.
> **Légende** : **[à vérifier]** = point non confirmé par une source primaire.

---

## 1. Fiche d'identité

| Rubrique | Constat |
|---|---|
| **Éditeur / communauté** | Coopérative **Code Commun**, une SCIC de La Réunion avec trois collèges égaux (animateurs, contributeurs, utilisateurs). Mainteneur principal : Jonas Turbeaux. Les tâches sont réparties par « budget contributif ». Le projet est soutenu par France 2030 (appel « Solutions de billetteries innovantes », opéré par la Caisse des Dépôts). |
| **Licence** | AGPL-3.0 sur tous les dépôts. Toute instance accessible en réseau doit fournir son code source. |
| **Public visé** | Lieux culturels, tiers-lieux, cafés associatifs, fablabs, festivals (jusqu'à environ 15 000 personnes), réseaux de lieux et monnaies locales. |
| **Composants historiques (V1)** | **Lespass** : billetterie, adhésions, site du lieu. **LaBoutik** : caisse, cashless NFC, commandes. **Fedow** : portefeuille fédéré et moteur de transactions multi-actifs (monnaies, temps, adhésions), présenté comme une « blockchain » à preuve d'autorité. |
| **Architecture actuelle (V2, 2026)** | Un **mono-dépôt** en cours de finalisation. Il réunit les trois services en **un seul projet Django multi-tenant**, d'environ 30 applications : un schéma PostgreSQL par lieu. La caisse est intégrée au serveur web. On l'utilise dans un navigateur, ou dans des clients légers pour Android (terminaux Sunmi, smartphones NFC) et pour Raspberry Pi / ordinateur. Le moteur Fedow est réintégré dans le même projet. Une migration lieu par lieu, de V1 vers V2, est documentée. |
| **Technologies** | Python 3.11, Django 4.2, PostgreSQL (multi-tenant par schéma), Redis, Celery (tâches et planification), WebSocket (Django Channels), rendu côté serveur avec HTMX + Bootstrap (choix assumé : « pas de SPA »), administration Unfold, Docker / Traefik. Tests pytest + Playwright (environ 1 000 tests annoncés dans les journaux). Intégrations : Stripe, Sunmi Cloud, Brevo, Ghost, Mobilizon, Mastodon. |
| **Activité vérifiée** | Dépôt Lespass créé en juin 2021, **dernière mise à jour le 16/12/2026**, 35 étoiles, 22 forks, 121 tickets ouverts, environ 1 260 fichiers Markdown de conception ou de journal. Le dépôt LaBoutik V1 compte 909 commits et 16 étoiles ; il a été mis à jour en novembre 2026. Les journaux sont quasi quotidiens en 2026 (caisse, comptabilité, tables, addition partagée, mode école). Le projet est en production depuis 2018 (Manapany Festival), dans « plusieurs dizaines de lieux ». Le README de LaBoutik V1 parle encore de « bêta ». |
| **Maturité** | Fonctionnellement riche, mais **la couche fiscale de la caisse est en refonte permanente en 2026** : montants entiers, nouveau modèle Vente / Règlement, rapport unique, plan comptable, chaînage. De nombreux défauts silencieux ont été trouvés et corrigés (voir §3 et §5). |
| **Certification NF525 / LNE** | **Pas de certificat LNE ni NF525 trouvé** [à vérifier sur les listes LNE et Infocert]. Les notes de conception visent le **référentiel LNE (v1.7, puis 1.8)** : le chapitre IV, technique, est traité ; le chapitre III, système de management de la conformité, ainsi que les dossiers réglementaires, sont « reportés ». Le README annonce que la coopérative peut fournir **sur demande une « attestation de conformité »**, mais seulement pour les instances qu'elle héberge. Une instance auto-hébergée n'est pas couverte. Les notes de conception disent elles-mêmes que l'auto-attestation est supprimée et qu'un certificat accrédité sera exigé : la valeur juridique de cette attestation est donc douteuse [à vérifier selon la doctrine en vigueur, cf. BOI-TVA-DECLA-30-10-30 et la LF 2026]. |
| **Ce qui est couvert / non couvert** | La caisse de comptoir (encaissements au lieu, tireuses connectées) est dans le périmètre des clôtures et de l'archive. Les **ventes en ligne** (billetterie, adhésions Stripe) suivent des clôtures comptables distinctes. Le mode école est **désactivé depuis juillet 2026** (non conforme). Il n'y a **pas de mode hors ligne**. |

---

## 2. Inventaire des fonctionnalités

> Ce qui suit concerne la V2 (mono-dépôt 2026), sauf mention « V1 ».

### 2.1 Vente / encaissement

| Fonction | État | Description |
|---|---|---|
| Caisse tactile | ✅ | Grille de tuiles d'articles par catégorie, panier, bouton de validation. Un même écran sert à tous les points de vente. Mode responsive grand ou petit écran. |
| Points de vente (PV) | ✅ | Plusieurs PV par lieu : bar, restaurant, cashless, billetterie, etc. Chaque PV a son « type de caisse » : service direct ou salle avec tables. Les catégories et les articles sont affectés aux PV. |
| Mode édition de la caisse | ✅ | En mode gérant, un bouton « Modifier » permet de réordonner tuiles et catégories par glisser-déposer. Il permet aussi de modifier stock, tarifs, apparence et PV depuis la caisse, sans passer par l'admin. |
| Multi-tarifs | ✅ | Un article peut avoir plusieurs tarifs, choisis dans une fenêtre au moment de la vente. On peut créer un nouveau tarif depuis la caisse. Prix libre possible. Un tarif est archivé, jamais supprimé, une fois qu'il a servi. |
| Remises | ⚠️ partiel | **« OFFRIR »** (article offert, en mode gérant) : la ligne passe à TVA 0, avec un règlement « offert » hors chiffre d'affaires. Codes promo pour la billetterie en ligne. **Pas de remise en % ou en montant au comptoir trouvée** [à vérifier]. |
| Modificateurs / options | ❌ | Non trouvé [à vérifier]. |
| Tickets en attente | ✅ | Les **ventes en pause** mettent le panier de côté au comptoir. Elles sont listées dans « N ventes en attente » avec Reprendre / Supprimer. Le stock est réservé. Pas de pause possible pour les recharges, adhésions, billets, articles au poids ou prix libre. |
| Tables / restauration | ✅ (déc. 2026) | Plan de salle avec catégories de tables, tables définitives (admin) ou temporaires (caisse), statut Libre / Occupée / Servie. « Ajouter et envoyer » écrit les lignes dans une vente en attente propre à la table : prix figé, stock réservé, bons de préparation imprimés par imprimante de catégorie. Réimpression possible. Une table qui doit de l'argent ne peut pas être archivée. |
| Partage d'addition | ✅ (déc. 2026) | Tuile « PARTAGER » : chaque personne paie sa part, au choix des articles, un montant ou le reste. Chaque part est un règlement sur la vente en attente ; la dernière part solde la vente. Moyens : espèces, CB, chèque (pas de cashless). Une part ne s'annule pas. Cette fonction remplace l'ancien paiement mixte. |
| Envoi en cuisine | ✅ | Bons de préparation selon l'imprimante liée à la catégorie et au PV. |
| Retours / avoirs | ✅ | **Avoir total** ou **avoir sur un article / une quantité**, émis depuis l'admin. L'avoir est une vente de nature « avoir », en négatif, inscrite dans la période en cours. Pas d'avoir partiel sur une ligne payée en jetons. Remboursement de billets un par un (Stripe ou hors Stripe). |
| Annulations / corrections | ✅ | **Correction de moyen de paiement** (espèces, CB, chèque) à la caisse, le jour même, **avant clôture**. Sont tracés : l'ancien moyen, le nouveau, la raison, la personne et l'heure. Après clôture, il faut passer par un avoir. « Interdit de supprimer une vente comptabilisée ». |
| Consigne | ✅ | Article consigne (+) et article « retour consigne » (−). Le retour est une ligne négative en espèces, ou une recharge du portefeuille en cashless. |
| Ventes en points / temps | ✅ | Articles payés en unités non monétaires (points, monnaie temps), hors chiffre d'affaires euro mais comptés dans les « articles servis ». |
| Vente de billets et d'adhésions en caisse | ✅ | Billetterie au PV (billets imprimés), adhésions vendues en caisse et rattachées à la carte ou au compte. |
| Identification client | ✅ | « Check carte » : lecture NFC qui affiche le solde par monnaie et les adhésions. Identification par e-mail au clavier, avec option newsletter. |
| Historique des ventes | ✅ | Écran « Ventes » : historique, réimpression, correction, ventes en attente. Demandé par les utilisateurs : « envoyer le ticket par mail » (ticket #499). |

### 2.2 Moyens de paiement

| Moyen | État | Remarques |
|---|---|---|
| Espèces avec rendu monnaie | ✅ | Pris en compte dans le solde théorique du tiroir. |
| CB via TPE | ⚠️ | Saisie du **montant CB, sans intégration directe d'un TPE au comptoir** [à vérifier]. Le TPE Stripe (Terminal) sert pour la **borne kiosque** de recharge. Le rapport présente un « rapprochement avec le terminal de paiement ». |
| Chèques | ✅ | Le chèque manquait dans l'archive fiscale jusqu'en septembre 2026 (montant forcé à zéro). Corrigé depuis. |
| Titres-restaurant | ❌ | Non trouvé [à vérifier]. |
| Avoirs comme moyen de paiement | ⚠️ | L'avoir rembourse vers un moyen (espèces, Stripe, etc.). Il n'existe pas de « bon d'avoir » réutilisable au comptoir [à vérifier]. |
| Bons / cartes cadeaux | ✅ | La **monnaie cadeau** (jetons cadeau) se crédite sur la carte NFC. Un article payé en jetons cadeau est compté comme vente ordinaire à TVA 0, dans un compte dédié. Recharge cadeau possible par API. |
| Comptes clients | ✅ | Portefeuille lié au compte usager et à sa ou ses cartes NFC (fusion lors de la liaison). |
| Monnaie locale / MLCC | ✅ | Point fort. Plusieurs monnaies sur une même carte : euro cashless, monnaie locale, cadeau, temps, SSA. Fédération entre lieux : chaque lieu choisit les monnaies qu'il accepte. |
| Cashless NFC | ✅ | Cartes Mifare Classic 1K avec un QR code imprimé unique. Recharge au comptoir, en ligne (Stripe) ou à la borne. Pas de frais d'activation ni d'expiration. Remboursement à tout moment (« vider la carte », « clôturer la carte »). Le solde inutilisé revient à la coopérative selon les CGU. |
| Multi-paiement | ✅ | « Cascade » : la carte NFC est débitée d'abord, puis le complément est payé en espèces, CB ou chèque, ou avec une deuxième carte. L'écran de succès affiche la répartition. Une addition qui contient des points ne se paie pas en cashless. |
| Paiement QR code | ✅ | Paiement depuis le portefeuille par QR code (anti-rejeu ajouté en septembre 2026 après un risque de **double débit**). |
| Paiement en ligne | ✅ | Stripe (CB, SEPA, abonnements, remboursements, webhooks). |

### 2.3 Catalogue

| Fonction | État | Remarques |
|---|---|---|
| Produits / catégories | ✅ | Catégories avec ordre d'affichage, couleur et icône, compte comptable et TVA de catégorie (synchronisation TVA catégorie → produits). |
| Variantes / déclinaisons | ⚠️ | Gérées par **plusieurs tarifs** sur un même produit. Pas d'axes de déclinaison (taille, couleur) [à vérifier]. |
| Codes-barres | ❌ | Les terminaux Sunmi ont un scanner, mais aucune vente par code-barres n'est documentée [à vérifier]. |
| Compositions / menus | ❌ | Non trouvé [à vérifier]. |
| TVA multiples | ✅ | Taux par article ou catégorie. Ventilation par taux sur le ticket et le Z. Recharges à TVA 0. |
| Prix au poids / volume | ✅ | Vente au kilo ou au litre : quantité de poids sur la ligne, stock saisi en kg ou en litre, tireuses au volume. **Pas d'intégration de balance** [à vérifier]. |
| Méthode de vente figée | ✅ | La méthode de vente d'un article est figée une fois qu'il a été vendu (cohérence historique). |
| Archivage des produits | ✅ | Archiver plutôt que supprimer. Un produit archivé libère son nom. |

### 2.4 Stocks / inventaire / achats

- ✅ Stock par article, avec seuil d'alerte, **journal des mouvements** et mise à jour en temps réel en caisse (affichage « Épuisé », sélectionnable ou non).
- ✅ Réservation du stock pour les ventes en pause et les commandes de table ; sortie du stock à l'encaissement.
- ✅ Désactivation ou reprise du suivi, unité (pièce / kg / litre), filtre par produit, onglet stock dans la fiche produit.
- ✅ Tireuses connectées : fûts, volumes comptés, accès par badge, écran.
- ✅ **Coût d'achat unitaire** et **marge HT** dans le détail des ventes du rapport.
- ❌ Fournisseurs, bons de commande, réceptions, inventaire tournant : non trouvés [à vérifier].

### 2.5 Clients / fidélité

- ✅ Comptes usagers (connexion par e-mail sans mot de passe / SSO), carte TiBillet « Pass » valable dans tout le réseau.
- ✅ Adhésions, abonnements, pass (dont pass multi-événements), avec tarifs préférentiels et vérification au scan.
- ✅ Monnaie cadeau, récompenses (par exemple pour les bénévoles, demande #545), badges / reconnaissance (Open Badges).
- ⚠️ Programme de fidélité à points (au sens retail) : partiel, via des monnaies ou des points.
- Retours d'utilisateurs : la « tirelire » est difficile à trouver ; demandes de carte dématérialisée et de gestion par un tiers (tutelle) (#442).

### 2.6 Utilisateurs / droits / rôles

- ✅ **Responsable de caisse** (remplace la « carte primaire » de la V1) : compte utilisateur, liste de PV autorisés, **mode gérant** (produits, prix, offrir, clôturer, mode édition) et **mode recharge**.
- ✅ Ouverture de caisse par badge NFC, ou par choix du nom sans PIN (option « ouverture sans carte » ; NFC obligatoire au choix pour chaque responsable). La note juridique interne dit qu'identifier l'opérateur n'est pas obligatoire hors mode école, mais qu'il faut l'enregistrer.
- ✅ Administrateurs du lieu (admin web), administrateur du réseau (fédérations, monnaies).
- ⚠️ Pas de matrice de permissions fine (rôles personnalisables) trouvée [à vérifier].

### 2.7 Sessions de caisse

- ✅ **Fond de caisse** unique pour le lieu, modifiable dans l'écran Ventes, avec un **historique en lecture seule** (ancien et nouveau montant, opérateur, raison).
- ✅ **Sorties de caisse** (retraits d'espèces) détaillées par billets et pièces, avec alerte si la sortie dépasse les espèces encaissées.
- ✅ **Solde théorique** = fond + espèces encaissées + recharges en espèces − espèces rendues − sorties. On le compare au comptage à la clôture.
- ⚠️ La période d'ouverture est déduite automatiquement de la première vente qui suit la dernière clôture. **Pas de session par caissier ou par tiroir**, et **pas de saisie de comptage avec écart enregistré** [à vérifier] : le contrôle reste manuel.
- ✅ **Ticket X** (situation sans clôturer) et **ticket Z** (clôture journalière figée).

### 2.8 Clôtures fiscales / journal / archives

- ✅ Clôture **J (journalière) globale au lieu**, pour tous les PV : c'est un choix lié aux festivals (« 40 PV, impossible de clôturer un par un »). Le détail par PV figure dans le rapport.
  - Manuelle : seul un responsable en **mode gérant** peut la faire.
  - **Automatique** deux heures après l'heure de fermeture du lieu, si personne ne l'a faite.
  - Refusée s'il n'y a aucune vente, ou si une addition est en cours de partage. Les ventes en pause sont listées, et « tout clôturer quand même » les efface.
- ✅ Clôtures **H (hebdomadaire), M (mensuelle), A (annuelle)** automatiques, par tâche planifiée. Rattrapage limité à 12 clôtures par passage.
- ✅ **Numérotation séquentielle sans trou**, **plage de numéros de ventes** couverte, **total perpétuel** (jamais remis à zéro) copié dans chaque clôture.
- ✅ Rapport de clôture **scellé** : il n'est jamais recalculé, et l'empreinte porte sur le JSON stocké. Clôture « de reprise » pour l'historique avant la mise en service.
- ✅ **Archive fiscale** (format ouvert, voir §3.4), **commande de vérification** indépendante, **export pour l'administration fiscale** avec notice en français.
- ✅ **Journal des opérations** techniques chaîné (archivage, vérification, export fiscal).
- ✅ **Journal des impressions** (qui a imprimé quoi et quand), mention « DUPLICATA » sur les réimpressions.
- ⚠️ Il n'existe pas de « JET » générique au sens NF525, avec événements de connexion, changement de paramètres, etc. [à vérifier].

### 2.9 Rapports / statistiques

- ✅ Rapport unique pour la clôture, le X, le PDF, l'Excel, le CSV et l'e-mail. Contenu : chiffre d'affaires TTC / HT / TVA, par moyen, par taux, par catégorie, par origine et par journal ; règlements par moyen et par monnaie ; indicateurs (nombre de paniers, panier moyen et médian, cartes NFC utilisées) ; caisse espèces ; détail des ventes par catégorie (prix moyen, coût, marge HT) ; annexes (réconciliation, avoirs, points, contrôle, perpétuel, ventes gratuites).
- ✅ Tableaux de ventes en temps réel, récapitulatif quotidien par e-mail, envoi des rapports à des destinataires configurés, alertes aux administrateurs.
- ✅ Bilans billetterie, exports des réservations et adhésions.

### 2.10 Exports comptables

- ✅ **FEC** (seul export comptable conservé, encodé en UTF-8). Une écriture est numérotée « n° de clôture + journal » : stable, mais pas continue. FEC refusé pour les périodes antérieures à la mise en service.
- ✅ **Plan comptable unique** pour le lieu, créé automatiquement : un compte par taux de TVA, un compte de trésorerie **par moyen et par monnaie**, **un journal par point de vente** (BAR, TIREUSE, WEB…).
- ✅ API comptable, catalogue comptable, ventes comptables (fin 2026).
- (V1) Intégration Odoo [à vérifier].

### 2.11 Multi-magasins / multi-postes

- ✅ **Multi-tenant** : un schéma par lieu, sur un serveur mutualisé (hébergement par la coopérative) ou auto-hébergé.
- ✅ **Fédération** de lieux : agenda commun, monnaies partagées, carte valable dans tout le réseau, carte publique des lieux.
- ✅ Multi-postes : terminaux appairés par **code PIN** (un seul mécanisme d'appairage pour tous les terminaux), imprimante portée par le terminal, verrous et **clés d'idempotence** contre les doubles envois.

### 2.12 Hors-ligne / synchronisation

- ❌ **Aucun mode hors ligne, ni en V1 ni en V2** (confirmé par les notes de migration). La caisse est une application web servie par le serveur. Le cashless dépend du serveur de portefeuille. Les cas de « réponse perdue » sont gérés par idempotence, pas par une file locale.

### 2.13 Périphériques

| Périphérique | État |
|---|---|
| Imprimante thermique | ✅ ESC/POS en réseau local, Sunmi Cloud, imprimante intégrée Sunmi (commandes propres), imprimante fictive en démo ; Epson (V1). Tickets, reçus, Z, bons de cuisine. |
| Lecteur NFC | ✅ Intégré (Android, Sunmi) ou relié au Raspberry Pi ; simulateur NFC pour les tests. |
| Terminaux | ✅ Sunmi V2S, D3 Mini, V3 Mix, smartphones Android NFC, Raspberry Pi / PC. **Pas d'application iOS.** Application Android distribuée hors Play Store. |
| Tiroir-caisse | ❓ Non documenté [à vérifier]. |
| Afficheur client | ❓ Non documenté [à vérifier]. |
| Balance | ❌ Non trouvée. |
| Scanner | ⚠️ Scan de billets et d'adhésions (application Scan) ; vente par code-barres non documentée. |
| TPE | ⚠️ Stripe Terminal pour la borne kiosque ; au comptoir, saisie manuelle [à vérifier]. |
| Tireuses connectées | ✅ Module dédié (badge, débit, fûts). |
| Borne kiosque | ✅ Recharge en libre-service par CB. |

### 2.14 E-commerce / click & collect / billetterie

- ✅ Billetterie complète : événements, jauges, tarifs, codes promo, QR codes, scan, formulaires personnalisés, pass multi-événements, remboursements billet par billet.
- ✅ Site du lieu par blocs (CMS), blog, agenda participatif, SEO / JSON-LD, newsletter.
- ✅ Réservation de ressources par créneaux, planning bénévole, financement participatif.
- ❌ Click & collect / commande en ligne de produits du bar : non trouvé [à vérifier]. Une vente en espèces depuis le site est demandée (#467).

### 2.15 Intégrations / API

- ✅ API REST v2 sémantique (schema.org / JSON-LD), avec clés API ; API v1 en cours d'abandon.
- ✅ Recharge de portefeuille et recharge cadeau par API ; webhooks (adhésions, Stripe).
- ✅ Stripe, Brevo, Ghost, Mobilizon, Mastodon, Instagram, Sunmi Cloud.

### 2.16 Paramétrage, mode école, i18n

- ✅ Configuration du lieu : heure de fermeture, ouverture sans carte, destinataires des rapports, modules activables, apparence (« skins »).
- ⚠️ **Mode école** : il a été conçu (bandeau, ventes marquées, tickets « SIMULATION »), mais il est **désactivé depuis le 22/07/2026**. Il plantait l'archivage et risquait de faire entrer des ventes fictives dans la comptabilité. Il est remplacé en pratique par une **commande de « remise à zéro des ventes »** lancée par l'équipe technique avant l'ouverture d'un lieu.
- ✅ i18n : français et anglais (chaînes traduisibles, journaux bilingues).

---

## 3. Conformité fiscale française (art. 286, I-3° bis CGI)

### 3.1 Inaltérabilité

- Une vente comptabilisée ne se supprime pas. Une correction après clôture passe par un **avoir** (écriture négative datée dans la période en cours).
- **Exception problématique** : la correction de moyen de paiement avant clôture **modifie la ligne d'origine et casse volontairement l'empreinte**. La vérification doit alors distinguer « correction tracée » et « falsification » grâce à une table de corrections séparée. Une écriture complémentaire serait plus propre.
- Le rapport de clôture est stocké scellé, jamais recalculé.
- **Point faible majeur** : la commande de remise à zéro supprime des ventes **en production**, sous réserve de confirmations, et remet les chaînes au n° 1. C'est contraire à l'esprit de l'inaltérabilité, même si elle est réservée à la phase d'avant ouverture.

### 3.2 Sécurisation (chaînage, signature)

- **Chaînage HMAC-SHA256** : historiquement sur chaque ligne de vente ; depuis le chantier « montants entiers » (fin 2026), sur la **Vente** encaissée et sur les **clôtures**. L'empreinte de chaque élément est calculée sur ses champs essentiels (identifiant, horodatage, montants TTC / HT, quantité, TVA, moyen, statut, origine, poids) **et sur l'empreinte précédente**.
- **Clé secrète par lieu**, chiffrée dans la configuration du lieu (chiffrement symétrique) et inaccessible à l'utilisateur.
- Une chaîne existe par lieu **et par origine** (caisse, tireuse, paiement QR, paiement NFC) : il y a plusieurs chaînes parallèles.
- Défauts relevés dans les notes publiques :
  - ordre de la chaîne fondé sur un **horodatage + un identifiant aléatoire**, donc ordre imprévisible à la même microseconde ;
  - la vérification **ignorait silencieusement** les lignes sans empreinte (« trous ») ;
  - plusieurs flux (tireuse, QR, vider carte) **n'étaient pas chaînés** jusqu'en septembre 2026 ;
  - le **HMAC symétrique** ne permet pas à un tiers de vérifier sans connaître la clé. L'éditeur, ou quiconque détient la clé, peut recalculer une chaîne entière. Aucune **signature asymétrique** ni horodatage externe.

### 3.3 Conservation

- Clôtures J / H / M / A avec **total perpétuel** et plage de numéros. Les données restent en base PostgreSQL. Conservation de 6 ans annoncée dans la conception [à vérifier : aucune politique de purge ou de rétention documentée].
- Sauvegardes : dumps PostgreSQL et archives Borg mentionnés pour la migration V1 → V2.

### 3.4 Archivage

- Archive en **format ouvert** : un ZIP contenant des CSV (séparateur « ; », UTF-8 avec BOM) et du JSON. On y trouve les lignes de vente, les clôtures, les corrections, les impressions, les sorties de caisse, l'historique du fond de caisse, une métadonnée (raison sociale, SIRET, n° TVA, période, version du logiciel, date de génération) et un **fichier d'empreintes HMAC** (une par fichier, plus une globale).
- **Période maximale d'un an** par archive, horodatage dans le nom, commande de vérification autonome (le ZIP et la clé suffisent), journal chaîné des opérations d'archivage.
- Export « accès administration fiscale » : données brutes, outil de vérification et notice pour un contrôleur non informaticien, depuis l'admin en lecture seule.
- **Point faible** : l'archive a été **inopérante** pendant une période (plantage lié au mode école, corrigé en juillet 2026). Le chèque y était à zéro (corrigé en septembre 2026) et elle n'exportait pas les ventes des tireuses. La vérification d'intégrité dépend de la clé secrète : un contrôleur ne peut donc pas vérifier seul.

### 3.5 Mode école

- Prévu dans la conception : origine de vente « test », bandeau visible, tickets « SIMULATION », exclusion des rapports.
- **Désactivé** depuis juillet 2026, en attente d'un chantier de remise en conformité évalué à 1,5 à 3 jours. Les manques listés par l'équipe elle-même : exclusion de la comptabilité, mention sur tous les formats de ticket, visibilité dans les listes, tireuses et QR en mode école, journalisation du basculement.

### 3.6 Mentions légales des tickets

- Mentions légales et ventilation TVA sur les tickets. Elles manquaient sur l'imprimante interne Sunmi V3 Mix jusqu'en octobre 2026. Mentions « DUPLICATA » et, prévue, « SIMULATION ». Les tickets de vente portent un numéro.

### 3.7 Synthèse des faiblesses de conformité

1. Pas de certificat accrédité ; attestation « sur demande » limitée aux instances hébergées par la coopérative.
2. HMAC symétrique, clé détenue par le serveur, sans signature vérifiable par un tiers ni horodatage qualifié.
3. Mode école absent ; remise à zéro destructive en production.
4. Correction pré-clôture qui modifie la donnée d'origine.
5. Bugs de périmètre répétés : remboursements invisibles du Z, tireuse hors Z, chèque à zéro dans l'archive, moyen de paiement « inconnu » hors total général. Cela montre l'absence d'**invariants de bout en bout** dans la conception initiale.
6. Arithmétique d'abord en flottants (arrondis faux sur le HT), puis migration lourde vers des montants entiers en centimes.
7. Pas de JET générique (événements système, paramétrage, connexions) [à vérifier].

---

## 4. Modèle de données conceptuel (reconstruit, en mots)

| Entité | Rôle | Relations principales |
|---|---|---|
| **Lieu (tenant)** | Organisation cliente, avec son propre espace de données, sa configuration, sa clé d'intégrité, son total perpétuel, son heure de fermeture | 1 lieu → N PV, produits, ventes, clôtures, monnaies locales ; appartient à 0..N fédérations |
| **Fédération** | Groupe de lieux qui partagent des monnaies et un agenda | N lieux ↔ N monnaies acceptées |
| **Utilisateur / compte** | Personne (usager, bénévole, admin) | 1 → 1 portefeuille ; 0..N cartes NFC ; 0..N adhésions ; peut être responsable de caisse |
| **Responsable de caisse** | Droit d'ouvrir la caisse, avec des modes gérant / recharge | 1 utilisateur → N PV autorisés |
| **Terminal** | Appareil appairé (Android, Pi, navigateur) qui porte l'imprimante et le lecteur CB | Appairé par jeton PIN ; rattaché à un lieu |
| **Point de vente** | Bar, restaurant, cashless… avec un type (direct ou salle) et un code journal comptable | N catégories / produits ; N tables |
| **Table / catégorie de table** | Restauration | 1 table → 0..1 vente en attente |
| **Catégorie de produits** | Classement, TVA par défaut, compte comptable, imprimante de préparation | N produits |
| **Produit / article** | Article vendable : unité (euro, points, temps), méthode de vente figée, drapeau « hors chiffre d'affaires » (recharges), consigne | N tarifs ; 0..1 stock |
| **Tarif** | Prix (fixe, libre), adhésion liée, archivable | Appartient à un produit |
| **Stock / mouvement de stock** | Quantité, unité, seuil, journal des mouvements | 1 produit → 1 stock → N mouvements |
| **Vente** | Pièce commerciale : nature (vente, avoir, correction, vidage de carte), statut (en attente, réglée), numéro séquentiel, date d'encaissement, empreinte chaînée, PV, table, opérateur | 1 vente → N lignes, N règlements ; un avoir référence sa vente d'origine |
| **Ligne d'article** | Article vendu : quantité, poids, prix figé, TTC / HT / TVA en centimes, part offerte, part payée en jetons, coût d'achat, origine | Appartient à une vente ; référence produit et tarif |
| **Règlement** | Encaissement réel : moyen, montant en centimes, monnaie, carte, portefeuille, transaction de portefeuille ou référence externe (Stripe) | Appartient à une vente ; la somme des règlements égale le total de la vente (invariant) |
| **Part d'addition** | Articles couverts par une part, en cas de partage | Lie des lignes à un règlement |
| **Correction de paiement** | Ancien et nouveau moyen, raison, opérateur, horodatage | Référence une vente / un règlement |
| **Clôture** | Niveau (J / H / M / A), numéro, période, plage de ventes, totaux par moyen, total perpétuel, rapport figé (JSON), empreinte chaînée | Chaîne de clôtures par lieu ; couvre N ventes |
| **Fond de caisse / historique** | Montant du fond et ses changements | Par lieu |
| **Sortie de caisse** | Retrait d'espèces détaillé par coupures | Par lieu / PV |
| **Journal des impressions** | Document imprimé, type (ticket, Z, duplicata…), terminal, opérateur | Référence vente ou clôture |
| **Journal des opérations** | Archivage, vérification, export fiscal, chaîné | Par lieu |
| **Archive fiscale** | Fichier ZIP + empreintes | Couvre une période d'un an au plus |
| **Compte comptable / correspondance** | Plan comptable : comptes de produits par TVA, comptes de trésorerie par moyen et par monnaie | Catégories → compte ; moyens / monnaies → compte de trésorerie ; PV → journal |
| **Portefeuille** | Soldes multi-actifs d'un usager ou d'un lieu | N jetons (un par monnaie) |
| **Monnaie / actif** | Euro cashless, monnaie locale, cadeau, temps, adhésion ; locale au lieu ou fédérée | Créée par un lieu ou par l'admin réseau |
| **Jeton (solde)** | Solde d'un portefeuille pour une monnaie | Portefeuille × monnaie |
| **Transaction de portefeuille** | Recharge, paiement, remboursement, remise en banque, migration ; signée et chaînée (« preuve d'autorité ») | Portefeuille source → portefeuille cible, une monnaie |
| **Carte NFC** | Identifiant de puce + QR imprimé, anonyme ou liée à un utilisateur | 1 carte → 1 portefeuille |
| **Événement / réservation / billet** | Billetterie | Réservation → N billets → lignes de vente (en ligne) |
| **Adhésion** | Abonnement / pass avec dates de validité | Utilisateur × produit d'adhésion |

Invariants mis en avant par l'équipe après coup : la somme des règlements égale le total de la vente ; la somme des montants par moyen égale le chiffre d'affaires TTC ; HT + TVA = TTC au centime ; le Z fige exactement le X qui le précède ; deux clôtures successives ne se recouvrent pas ; la numérotation est continue.

---

## 5. Points forts, points faibles, retours utilisateurs, limites

### Points forts
- **Couverture « lieu culturel » unique** : billetterie, adhésions, caisse, cashless, monnaies locales et temps, tireuses, kiosque, bénévolat, site web, dans un même outil.
- **Cashless fédéré et multi-monnaies** : une carte pour tout un réseau, pas de frais, remboursable. C'est un vrai différenciateur face à Weezevent et aux solutions propriétaires.
- **UX terrain** pensée pour des bénévoles : gros boutons, rapports lisibles avec aide intégrée, clôture automatique, mode édition au doigt, terminaux Sunmi peu coûteux (environ 250 à 290 €).
- **Ambition fiscale réelle** : mise en correspondance avec les exigences LNE, archive au format ouvert, journal d'impressions, total perpétuel, plan comptable avec FEC.
- **Transparence** : notes de conception, tests et défauts publiés ; journaux bilingues très détaillés.
- **Robustesse multi-terminal** récente : verrous, clés d'idempotence, refus « l'addition a changé ».

### Points faibles
- **Pas de hors ligne** : en festival, une panne réseau arrête la caisse et le cashless.
- **Pas de certification** ; conformité en chantier permanent ; mode école désactivé.
- **Dette technique** : trois services fusionnés, migration V1 → V2 délicate (double dépense possible si une caisse V1 reste allumée, jetons à migrer).
- **Fonctions retail absentes** : codes-barres, menus et compositions, modificateurs, remises au comptoir, titres-restaurant, intégration TPE et balance, achats et fournisseurs.
- **Défauts silencieux** répétés dans les montants et les périmètres (voir §3.7).
- Application Android hors store, pas d'iOS.
- Sans garantie ni SAV (conditions de la coopérative).

### Retours utilisateurs (tickets)
- Demandes : envoyer le ticket par mail depuis l'historique ; filtre par PV sur les ventes ; page « gestion de caisse » à la place de « sortie de caisse » ; colonnes supplémentaires dans l'export des ventes ; vente en espèces depuis le site ; jauge par produit de billetterie.
- Ergonomie : fenêtres de message peu explicites qui disparaissent trop vite, données saisies puis perdues (#490), problèmes d'affichage sur écran 10 pouces, tirelire difficile à trouver, besoins d'accessibilité (tutelle).

### Limites de l'étude
- Les fichiers de conception sont des documents de travail, pas une documentation contractuelle. L'état réel en production peut différer (« à committer », « reporté »).
- Pas d'essai de la démo ; pas de vérification sur les listes officielles de certification.

---

## 6. Enseignements pour notre conception Rust

### 6.1 Fonctions à reprendre, par priorité

**MVP (caisse conforme, un lieu, plusieurs postes)**
1. Modèle **Vente / Ligne / Règlement** en **centimes entiers** (aucun flottant), avec les invariants vérifiés en base et dans les tests : somme des règlements = total, HT + TVA = TTC, somme par moyen = chiffre d'affaires.
2. Caisse tactile : catégories, tuiles, multi-tarifs, panier, espèces avec rendu, CB (saisie), chèque, multi-paiement, **ventes en pause**.
3. **Corrections uniquement par écritures complémentaires** (avoir, correction), même avant clôture. Ne jamais modifier une ligne scellée.
4. **Chaînage par numéro de séquence monotone** (pas par horodatage), une seule chaîne par lieu ou par caisse, sans trou possible, avec **signature asymétrique Ed25519** des maillons et des clôtures. Vérification hors ligne par un tiers avec la clé publique.
5. Clôtures **J / M / A** (+ H en option), **total perpétuel**, plage de numéros, rapport figé et signé, clôture automatique de secours, numérotation continue.
6. **Journal d'événements (JET)** générique et chaîné : connexion, ouverture / clôture, paramétrage, impression, duplicata, archivage, changement de mode.
7. **Mode école dès le départ**, isolé par construction : base ou espace séparé, numérotation propre, impression « SIMULATION », exclu de toute agrégation fiscale, basculement journalisé. **Ne jamais livrer de commande de « remise à zéro » en production.**
8. Archive annuelle au format ouvert (CSV + JSON + manifeste signé), outil de vérification autonome (binaire Rust en ligne de commande), export « administration fiscale ».
9. Fond de caisse, sorties de caisse, solde théorique, **saisie du comptage et écart enregistré**.
10. Rôles : caissier / gérant, au minimum ; ouverture par badge ou PIN ; identité de l'opérateur sur chaque vente.
11. Impression ESC/POS (réseau / USB), tiroir, ticket conforme (mentions, TVA, numéro, duplicata).
12. **Fonctionnement hors ligne du poste** : stockage local (SQLite ou journal append-only), numérotation locale par poste, synchronisation idempotente vers le serveur. C'est la principale lacune de TiBillet.

**V1**
- Tables / plan de salle, envoi en préparation par imprimante de catégorie, partage d'addition (par articles, montant ou reste), consigne.
- Stock avec réservation (pause / table) et sortie à l'encaissement, seuils, journal des mouvements, vente au poids ou au volume.
- Rapports X / Z lisibles (indicateurs, ventilation TVA, par moyen, par PV, marge HT), envoi par mail, temps réel.
- **FEC** et plan comptable configurable (compte par taux, par moyen, par monnaie ; journal par PV).
- Multi-PV, multi-terminaux avec appairage par code, idempotence des envois, verrous optimistes (« l'addition a changé »).
- Avoirs totaux ou partiels, remboursements.
- Mode édition de la caisse depuis la caisse (en mode gérant).
- Remises au comptoir, modificateurs, codes-barres, menus (absents de TiBillet).

**V2**
- Cashless NFC multi-monnaies (portefeuilles, monnaie cadeau, monnaie locale) et fédération de lieux. À séparer clairement de la caisse fiscale : un règlement cashless est un moyen de paiement ; la recharge est hors chiffre d'affaires et à TVA 0.
- Billetterie, adhésions, site web par blocs, API JSON-LD, borne kiosque, intégration TPE, balance, afficheur client.
- Multi-tenant (un espace de données par lieu) pour l'hébergement mutualisé.

### 6.2 Erreurs à éviter (vécues par TiBillet)
- **Flottants pour l'argent**, puis migration douloureuse : utiliser des entiers en centimes partout, et des arrondis « demi supérieur » explicites et testés.
- **Périmètre défini par des « origines » de vente** que chaque rapport filtre à sa façon. Résultat : remboursements, tireuse et chèque oubliés. Il faut un **seul moteur de rapport** qui lit des ventes réglées et des règlements, et des tests de bout en bout « de la vente au Z ».
- **Ordre de chaîne ambigu** (horodatage + UUID aléatoire) et vérification qui ignore les trous : utiliser une séquence stricte et refuser tout trou.
- **HMAC symétrique** : préférer une signature asymétrique pour qu'un contrôleur vérifie sans secret.
- **Mode école ajouté après coup**, partageant les mêmes tables : le séparer physiquement.
- **Clé d'idempotence** absente sur les débits de portefeuille (double débit QR) : l'imposer sur toute opération d'argent.
- **Tout-en-ligne** : prévoir le hors ligne dès l'architecture.
- **Fusion tardive de services** et migrations d'historique : figer très tôt le modèle fiscal (vente, règlement, clôture, journal) et le versionner.
- Tests qui fabriquent leurs données directement en base, au lieu de passer par les vrais parcours, et qui ne détectent donc pas les erreurs d'attribution : ajouter des tests de mutation sur les invariants.

### 6.3 Idées d'UX à retenir
- Clôture **globale du lieu** en un geste pour les grands événements, avec le détail par PV dans le rapport.
- Écran du Z réduit à deux actions : « Imprimer un duplicata », « Fermer la caisse ».
- Bouton désactivé avec explication plutôt qu'une erreur silencieuse ; message clair « l'addition a changé ».
- « Check carte » (solde, adhésions) sans paiement ; vider ou clôturer une carte avec confirmation du montant.
- Rapports conçus pour des bénévoles : essentiel en tête, annexes, aide « Comment lire ce rapport ».
- Mode édition de la caisse au doigt (réordonner, modifier un article), réservé au gérant.
- Bandeau de table (déjà payé / reste) ; « Ajouter et envoyer » comme bouton principal unique.
- Clôture automatique de secours (par exemple deux heures après l'heure de fermeture).

---

## 7. Sources

- Dépôt principal (mono-dépôt V2) : https://github.com/TiBillet/Lespass (README FR / EN, dossiers CHANGELOG/ et TECH_DOC/ consultés le 2026-12-18)
- README anglais : https://github.com/TiBillet/Lespass/blob/main/README.en.md
- LaBoutik V1 : https://github.com/TiBillet/LaBoutik
- Fedow : https://github.com/TiBillet/Fedow
- Organisation GitHub : https://github.com/tibillet
- Site de la coopérative : https://tibillet.coop/
- Documentation utilisateur : https://doc.tibillet.coop/
  - Clôtures : https://doc.tibillet.coop/docs/cloture-automatique-et-manuelle
  - Matériel compatible : https://doc.tibillet.coop/docs/choisir-un-appareil-compatible-avec-laboutik
  - Corriger un moyen de paiement : https://doc.tibillet.coop/docs/ventilation-des-moyens-de-paiement
  - Fond de caisse : https://doc.tibillet.coop/docs/preparer-un-fond-de-caisse
  - Check carte : https://doc.tibillet.coop/docs/le-check-carte
  - Tarifs et licences : https://doc.tibillet.coop/docs/tarifs-conditions-et-licences
  - Créer un point de vente : https://doc.tibillet.coop/docs/creer-un-point-de-vente
- Anciennes documentations : https://tibillet.github.io/documentation_v2/ ; pages documentation_v3 (fédération, carte primaire)
- Retour d'un lieu utilisateur : https://documentation.laraffinerie.re/index.php/TiBillet
- Tickets : https://github.com/TiBillet/Lespass/issues (notamment #442, #490, #499, #510, #512, #513, #545)
- Journaux de modifications cités (dans le dépôt Lespass, dossier CHANGELOG) : mode école désactivé (2026-07-22), ventes vers ticket Z (2026-07-22), périmètre des rapports (2026-07-22), consigne et chèque (2026-09-07), remboursements et avoirs (2026-09-21), reprise des clôtures (2026-10-08), clôture en mode gérant (2026-10-21), mentions légales Sunmi (2026-10-27), responsable de caisse (2026-12-09), mode édition (2026-12-12), rapport de clôture lisible (2026-12-13), mode table, addition partagée, ventes en pause, remise à zéro (2026-12-16)
- Notes de conception (dossier TECH_DOC du dépôt) : conformité LNE de la caisse (2026-03-30, référentiel LNE v1.7), archivage fiscal et accès administration (2026-04-02), chaînage HMAC (chantier 04-F), rapport unique / FEC (05-F), plan comptable (05-E), caisse Vente / Règlement (05-B), migration V2 (BASCULE_V2)
- Contexte réglementaire : BOI-TVA-DECLA-30-10-30 — https://bofip.impots.gouv.fr/bofip/10691-PGP.html/identifiant%3DBOI-TVA-DECLA-30-10-30-20251001
