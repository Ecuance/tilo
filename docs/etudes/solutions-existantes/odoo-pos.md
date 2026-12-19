# Étude fonctionnelle : Odoo Point of Sale (Community) et l10n_fr_pos_cert

> Date de l'étude : 2026-12-18. Démarche « clean room » : cette étude décrit des fonctionnalités, des parcours et des concepts à partir de la documentation publique, des forums, des articles de partenaires et des discussions publiques (PR/issues). **Aucun code source n'est reproduit ni paraphrasé ligne à ligne.** Les licences copyleft (LGPL-3.0 pour Odoo Community) ne doivent pas contaminer la solution Rust indépendante : on reprend des idées fonctionnelles, pas une implémentation.
>
> Convention : **[à vérifier]** = information non confirmée par une source primaire ou en contradiction entre sources. **[CE]** = disponible en Community, **[EE]** = Enterprise uniquement (payant).

---

## 1. Fiche d'identité

| Rubrique | Contenu |
|---|---|
| Éditeur | Odoo SA (Belgique), plus une communauté de partenaires et l'OCA (Odoo Community Association), qui maintient des modules complémentaires (dépôt « pos ») |
| Licence | Community : LGPL-3.0. Enterprise : licence propriétaire « Odoo Enterprise Edition License » (abonnement) |
| Technologies | Serveur Python (ORM Odoo) et PostgreSQL ; client de caisse = application monopage JavaScript (framework OWL) dans le navigateur ; stockage local hors ligne en IndexedDB (LocalStorage dans les anciennes versions) ; impression ESC/POS via imprimantes Epson ePOS réseau ou via un boîtier IoT [EE] |
| Architecture | Le serveur central (ERP complet : stock, compta, CRM, e-commerce) est la source de vérité. Au démarrage d'une session, le poste télécharge le catalogue, les tarifs, les taxes et les clients ; il saisit les commandes localement puis les envoie au serveur (file de synchronisation). Les périphériques passent par le réseau (ePOS), par un « IoT Box » (Raspberry Pi ou IoT virtuel Windows) [EE] ou par le cloud des fournisseurs de TPE |
| Activité / maturité | Dépôt GitHub odoo/odoo : environ 56,6 k étoiles, 34,6 k forks, plus de 214 000 commits ; branche par défaut 20.0 (vu en décembre 2026). Une version majeure par an, plus des versions « saas-x.y » intermédiaires. Très actif |
| Versions de référence | 17.0, 18.0, 19.0 documentées ; 20.0 en cours de diffusion [à vérifier pour le contenu exact de la 20.0] |
| Module de conformité FR | l10n_fr_pos_cert, « France - Certification anti-fraude TVA pour point de vente (CGI 286 I-3 bis) », LGPL, dépend de la localisation comptable française et du POS. Depuis la 19.0, il est installé automatiquement avec la localisation française. Il s'appuie sur la logique de clôtures de ventes de la localisation (ancien module l10n_fr_sale_closing, intégré ensuite à l10n_fr) |
| Autres modules FR liés | l10n_fr_pdp_pos (e-reporting « flux 10 » PDP pour le POS, facturation électronique 2026-2027) ; export FEC par la localisation comptable |
| Certification NF525 / LNE | **Aucune certification NF525 (Infocert) ni LNE** connue pour Odoo POS. La conformité repose sur une **attestation individuelle de l'éditeur** délivrée par Odoo SA |
| Attestation | Odoo SA délivre un certificat de conformité téléchargeable depuis le portail client, lié à un numéro d'abonnement **Enterprise**, nominatif. Valable de nouveau depuis le 21/02/2026 (LF 2026, art. 125, rétablissement de l'attestation éditeur ; BOFiP mis à jour le 25/03/2026) sous réserve d'en respecter le formalisme |
| Ce qui n'est pas couvert | **La Community n'est pas couverte** : l'utilisateur d'une Community est considéré comme son propre éditeur et ne peut en général pas s'auto-attester ; il lui faut une certification par un organisme accrédité (coût et délai) ou passer en Enterprise. Toute modification (module tiers, personnalisation) touchant l'intégrité, la sécurisation, la conservation ou l'archivage invalide l'attestation. Chaque version majeure (ex. 18 vers 19) exige une nouvelle attestation |
| Sanction rappelée | 7 500 euros par système de caisse non justifié (CGI art. 1770 duodecies) |

---

## 2. Inventaire des fonctionnalités

### 2.1 Vente et encaissement
- Interface tactile en navigateur (PC, tablette, mobile), grille de produits par catégories POS, recherche, lecture de code-barres.
- Panier : quantités, prix unitaire modifiable (soumis à droits), remise par ligne en pourcentage, remise globale (produit « remise »), notes client par ligne (imprimées sur ticket et en cuisine), note générale de commande.
- Attributs et variantes choisis à la volée (configurateur de produit, attributs « à la commande »), modificateurs avec supplément de prix.
- **Combos / menus** (product combos) : produit composé de choix par groupe (entrée, plat, boisson) avec suppléments.
- Multi-tarifs : listes de prix (pricelists) par client, par période, par quantité ; changement de liste de prix dans le panier.
- Positions fiscales (« flexible taxes ») : substitution de taxes, par ex. sur place / à emporter.
- Arrondi des espèces (cash rounding) configurable.
- **Commandes multiples en parallèle** (onglets de commandes en cours / tickets en attente), reprise d'une commande.
- Multi-employés dans une même session (connexion par badge ou code PIN, module pos_hr) [CE].
- Retours et remboursements : retrouver un ticket d'origine et rembourser tout ou partie, ou saisie de quantités négatives ; génération d'un avoir (credit note) référençant le document d'origine.
- Annulation : en France, **l'annulation d'une commande validée et sa suppression sont bloquées** ; on passe par un remboursement (écriture inverse). Ticket d'annulation imprimé en cuisine pour une commande non encore payée annulée.
- Facturation depuis la caisse (facture client à la demande, client obligatoire).
- Lien avec les ventes (Sales) : charger un devis/bon de commande dans la caisse, l'encaisser, prendre un acompte.
- « Ship later » : livraison ultérieure, gestion des numéros de lot / de série.
- Impression du ticket, réimpression, envoi du ticket par e-mail ; QR code sur ticket pour facturation en ligne par le client [à vérifier selon version].
- Ticket avec mention de l'empreinte (hash) en France si la commande a pu être enregistrée sur le serveur ; sinon un message d'avertissement indiquant que le ticket n'a pas pu être certifié (problème réseau).

### 2.2 Restauration (mode « bar/restaurant »)
- Plan de salle multi-étages : tables (numéro, places, forme, taille, couleur, image de fond), édition depuis la caisse ou le back-office, statut temps réel (occupée, réservée, commandes en cuisine).
- Transfert de commande vers une autre table, fusion de tables, libération de table.
- Envoi en cuisine/bar : imprimantes de préparation par catégorie de produits, ticket d'annulation automatique.
- **Écran de préparation** (KDS, preparation display) avec étapes [EE].
- TVA différenciée sur place / à emporter par position fiscale alternative.
- **Partage d'addition** : par article (sélection de lignes, paiement de la sous-commande, répétition par convive). Partage égal, par place ou par montant libre uniquement via modules tiers.
- Pré-addition (impression anticipée de l'addition).
- Pourboires (produit « pourboire », moyen de paiement choisi) ; pourboire après paiement sur TPE limité aux USA (Adyen/Stripe).
- Réservation de tables via l'application Rendez-vous [EE selon sources, à vérifier].
- Auto-commande (self-ordering) : menu QR consultatif, QR + commande à table, borne kiosque [CE probable, à vérifier].
- Livraison de repas en ligne (agrégateur UrbanPiper) [EE].

### 2.3 Moyens de paiement
- Multi-paiement sur une même commande (plusieurs lignes de paiement, solde restant affiché).
- Espèces avec calcul du rendu monnaie, arrondi espèces.
- Cartes bancaires : intégration de TPE (Adyen, Stripe, Viva.com, Mercado Pago, Pine Labs, Razorpay, Tyro, SIX, Worldline, Ingenico ; certains nécessitent l'IoT Box [EE]). Sinon saisie manuelle d'un paiement « carte » sur TPE autonome. Module OCA pos_payment_terminal pour des TPE via protocole local.
- Paiements par QR code (virement instantané / wallets selon pays).
- Chèques, titres-restaurant : modélisés comme moyens de paiement génériques (journal banque/caisse) ; **pas de gestion spécifique des titres-restaurant dématérialisés ni du plafond légal** [à vérifier].
- Compte client (« customer account » / paiement différé sur compte client, à régler plus tard).
- Avoirs, **cartes cadeaux** et **porte-monnaie électronique (eWallet)** via le module loyalty : génération de cartes, rechargement par produit de recharge, utilisation comme moyen de paiement en caisse et en ligne.
- Monnaie locale, cashless NFC : **pas en standard** (possible en paramétrant un moyen de paiement ou un eWallet) [à vérifier].
- Contrôle : un paiement carte hors ligne n'est pas possible avec les TPE intégrés (dépendance réseau).

### 2.4 Catalogue
- Produits (modèle produit partagé avec tout l'ERP) : catégories internes et catégories POS, disponibilité en caisse, image.
- Variantes / déclinaisons par attributs (taille, couleur), extra de prix par valeur d'attribut.
- Codes-barres (EAN, nomenclatures de codes-barres configurables : prix ou poids intégré au code, codes de remise, cartes de fidélité, employés).
- Combos / menus.
- TVA multiples par produit, taxes incluses ou non, positions fiscales.
- Prix au poids : produits « à peser » avec balance connectée (via IoT [EE]) ou étiquettes à poids/prix embarqué.
- Unités de mesure et conversions.
- Étiquettes électroniques de gondole (ESL) [à vérifier EE].

### 2.5 Stocks, inventaire, achats
- Mouvements de stock automatiques à la validation de la commande ou en fin de session (bons de livraison POS), entrepôt par point de vente.
- Lots et numéros de série saisis en caisse.
- Inventaire, réapprovisionnement, achats, fournisseurs : gérés par les applications Inventaire et Achats de l'ERP (pas dans la caisse).

### 2.6 Clients et fidélité
- Fiche client (contact partagé ERP), création/recherche en caisse, adresse, TVA intracommunautaire pour facture.
- Programmes : fidélité à points, promotions automatiques, « achetez X obtenez Y », codes promo, coupons, cartes cadeaux, eWallet ; récompenses (remise, produit offert).
- Étiquettes de remise scannables.
- Historique des achats client [à vérifier en caisse].

### 2.7 Utilisateurs, droits, rôles
- Droits ERP : groupes « Utilisateur POS » et « Administrateur POS ».
- Employés de caisse (pos_hr) : connexion par PIN/badge, restriction de certaines actions (modification de prix, remises, remboursements) selon niveau (minimal / basique / avancé) [à vérifier selon version].
- Traçabilité de l'employé sur chaque commande.

### 2.8 Sessions de caisse
- Une session = période d'exploitation d'un point de vente (une « config POS »), ouverte puis fermée.
- Ouverture avec comptage du fond de caisse (contrôle d'espèces), note d'ouverture.
- Entrées/sorties d'espèces avec motif en cours de session.
- Clôture : comptage des espèces (par pièces/billets), montants attendus vs comptés par moyen de paiement, écarts enregistrés (compte de profits/pertes de caisse), écritures comptables générées en fin de session.
- Rapport de session (équivalent d'un « Z » de session), rapport « ventes par session ». Shifts / commissions en 20.0 [à vérifier].
- Impossible d'ouvrir une nouvelle session sans connexion serveur.

### 2.9 Clôtures fiscales, JET, archives
- Clôtures automatiques journalière, mensuelle, annuelle (modèle de « clôture de ventes ») avec total de période et **grand total cumulatif perpétuel** depuis la première écriture ; référence de la dernière écriture incluse ; une clôture par société.
- Les montants pris en compte proviennent des écritures des journaux de ventes (et non plus des comptes clients comme dans les anciennes versions).
- Rapport de **vérification d'inaltérabilité** des commandes POS (recalcul de la chaîne et indication de la première rupture).
- **Journal des événements techniques (JET)** : pas d'équivalent explicite documenté (pas de journal dédié des ouvertures/fermetures, réimpressions, changements de paramétrage au sens NF525) [à vérifier].
- **Archives fiscales signées** (figées, datées, exportables) : non documentées ; la conservation repose sur la base PostgreSQL et ses sauvegardes [à vérifier].

### 2.10 Rapports et statistiques
- Analyse des commandes (tableau croisé, graphiques) par produit, catégorie, employé, point de vente, session, période.
- Rapport des ventes (« sales details ») imprimable par période/caisse.
- Tableaux de bord ERP.

### 2.11 Exports comptables
- Écritures comptables automatiques à la clôture de session (ventes, taxes, paiements par journal), rapprochement des paiements.
- Export FEC par la localisation française (application Comptabilité) ; import FEC via un module dédié.
- E-reporting PDP « flux 10 » pour le POS (réforme facturation électronique) [à vérifier calendrier].

### 2.12 Multi-magasins, multi-postes
- Plusieurs configurations POS (une par poste/magasin), multi-sociétés, entrepôts par magasin, listes de prix par magasin.
- Commandes restaurant partagées entre plusieurs terminaux en temps réel (synchronisation serveur) [à vérifier la robustesse].

### 2.13 Hors ligne et synchronisation
- Données de session chargées dans IndexedDB ; vente, calculs, impression possibles sans réseau ; commandes en file « non synchronisées », renvoyées automatiquement au retour du réseau ; écran de commandes en erreur.
- Limites : pas d'ouverture de session hors ligne ; pas de paiement carte intégré hors ligne ; **la chaîne de hash est calculée côté serveur à la réception**, donc un ticket émis hors ligne n'est pas certifié au moment de l'impression ; risque d'éviction des données IndexedDB par le navigateur (corrigé en octobre 2026 par une demande de stockage persistant, PR 292092, branche saas-19.2 et suivantes) ; témoignages de ventes hors ligne perdues.

### 2.14 Périphériques
- Imprimantes tickets ESC/POS : Epson ePOS réseau (directement) ; USB/série via IoT Box [EE] ; pas de Bluetooth.
- Tiroir-caisse (via imprimante), afficheur client (écran secondaire web), balance (IoT), lecteur code-barres (clavier HID), TPE (cloud ou IoT), imprimantes de préparation.
- Alternative communautaire : pywebdriver (OCA) à la place de l'IoT Box.

### 2.15 E-commerce, click and collect, billetterie
- E-commerce Odoo (application Site Web) partageant catalogue, clients, cartes cadeaux, fidélité.
- Click and collect via e-commerce et retrait en magasin [à vérifier en standard].
- Billetterie via l'application Événements (tickets), pas spécifiquement intégrée à la caisse [à vérifier].

### 2.16 Intégrations, API
- API externe XML-RPC / JSON-RPC sur tous les modèles ; modules de l'App Store et de l'OCA ; webhooks/automatisations.

### 2.17 Paramétrage
- Très riche : configuration par point de vente (moyens de paiement, catégories visibles, imprimantes, mode restaurant, remises, pourboires, arrondis, ticket personnalisé en-tête/pied, contrôle de caisse, factures, etc.).

### 2.18 Mode école / formation
- **Pas de mode école explicite documenté** dans le POS standard ; l'usage courant est une base de test séparée ou des données de démonstration [à vérifier]. Risque : mélange de ventes de formation dans la chaîne fiscale.

### 2.19 Internationalisation
- Interface traduite dans de nombreuses langues, multi-devises, localisations fiscales par pays (France, Belgique avec boîte noire fiscale, etc.).

---

## 3. Conformité fiscale française

| Exigence (BOI-TVA-DECLA-30-10-30) | Traitement Odoo | Appréciation |
|---|---|---|
| Inaltérabilité | Pour les sociétés françaises (pays de la société = France ou DOM-TOM), blocage de la suppression des commandes POS et de la modification de leurs données clés une fois validées ; corrections par remboursement/avoir | Correct au niveau applicatif ; **aucune protection contre un accès direct à la base** (un administrateur PostgreSQL peut modifier), seule la détection par la chaîne le révèle |
| Sécurisation | Empreinte (hash) chaînée calculée à la validation de chaque commande à partir de ses données clés et de l'empreinte précédente, avec numéro de séquence sécurisé ; rapport de vérification ; empreinte imprimée sur ticket | Chaînage simple **sans signature asymétrique ni clé secrète** [à vérifier] : un attaquant qui comprend l'algorithme peut recalculer toute la chaîne. Hash appliqué uniquement aux commandes créées après installation du module. Calcul côté serveur : les commandes hors ligne ne sont chaînées qu'à la synchronisation |
| Conservation | Clôtures journalières, mensuelles, annuelles automatiques avec grand total perpétuel jamais purgé | Bon point. Reposant sur les écritures comptables des journaux de ventes plutôt que sur les tickets eux-mêmes |
| Archivage | Pas d'archive périodique figée et signée documentée ; conservation en base et sauvegardes | **Point faible** [à vérifier] : pas de « date certaine » ni d'archive exportable indépendante de l'outil |
| Journalisation (JET) | Traçabilité ERP générique (chatter, auteurs, dates) | Pas de JET dédié documenté [à vérifier] |
| Mode école | Non prévu | **Point faible** |
| Justification | Attestation éditeur Odoo SA pour Enterprise uniquement | Community non couverte ; toute personnalisation peut invalider |

Points faibles synthétiques : dépendance réseau pour la certification du ticket ; chaînage non signé ; pas d'archives fiscales signées ; pas de mode école ; pas de JET ; conformité liée à l'édition payante ; périmètre fragilisé par les modules tiers (l'ERP est très extensible).

---

## 4. Modèle de données conceptuel

| Entité | Rôle | Relations principales |
|---|---|---|
| Société | Entité juridique, pays (active l'inaltérabilité FR), devise | 1-N Points de vente, Journaux, Clôtures |
| Point de vente (configuration) | Paramétrage d'une caisse/poste : moyens de paiement, liste de prix, entrepôt, imprimantes, mode restaurant | 1-N Sessions ; N-N Moyens de paiement ; N-1 Société |
| Session | Période d'exploitation ouverte/fermée, fond de caisse, état, écarts | N-1 Point de vente ; 1-N Commandes ; 1-N Mouvements d'espèces ; 1-N Écritures comptables de clôture |
| Commande (ticket) | Vente validée : numéro, référence, date, employé, client, totaux, état (brouillon, payée, facturée, comptabilisée, annulée), **empreinte et numéro de séquence sécurisé** | N-1 Session ; 1-N Lignes ; 1-N Paiements ; 0-1 Facture ; 0-N Commandes de remboursement liées à l'origine ; 0-1 Table |
| Ligne de commande | Produit, quantité, prix unitaire, remise, taxes, note, lien combo parent | N-1 Commande ; N-1 Produit ; N-N Taxes ; 0-N Valeurs d'attributs |
| Paiement | Montant, moyen de paiement, date, référence transaction TPE | N-1 Commande ; N-1 Moyen de paiement |
| Moyen de paiement | Espèces, banque, compte client ; intégration TPE ; journal comptable | N-N Points de vente ; N-1 Journal |
| Mouvement d'espèces | Entrée/sortie avec motif | N-1 Session |
| Produit / Variante | Article vendable, catégorie POS, code-barres, taxes, à peser, combo | N-1 Catégorie ; N-N Taxes ; 1-N Variantes |
| Liste de prix / règle | Prix par client, période, quantité | N-N Clients ; N-1 Point de vente (défaut) |
| Taxe / Position fiscale | Taux de TVA, mapping sur place/à emporter | N-N Produits |
| Client (contact) | Personne/entreprise, liste de prix, points fidélité | 1-N Commandes ; 1-N Cartes fidélité |
| Programme fidélité / Carte (coupon, carte cadeau, eWallet) | Règles et récompenses ; solde | N-1 Programme ; 0-1 Client |
| Employé | Opérateur de caisse, PIN, niveau de droits | 1-N Commandes |
| Étage / Table | Plan de salle restaurant | 1-N Tables ; Table 0-N Commandes ouvertes |
| Clôture de ventes | Type (jour/mois/an), période, total de période, grand total cumulatif, dernière écriture incluse | N-1 Société |
| Écriture comptable | Générée à la clôture de session, export FEC | N-1 Journal ; liée à Session |
| Mouvement de stock | Sortie de marchandise par commande/session | N-1 Session/Commande |

---

## 5. Points forts, points faibles, retours utilisateurs, limites

**Points forts**
- Intégration native complète avec ERP (stock, compta, e-commerce, CRM, fidélité) : un seul référentiel.
- Fonctionnel très riche (restaurant, combos, fidélité, eWallet, multi-employés, self-ordering, TPE multiples).
- UX tactile moderne, multi-plateforme navigateur, mode hors ligne de base.
- Clôtures avec grand total perpétuel, chaînage, rapport d'inaltérabilité.
- Communauté énorme, documentation abondante.

**Points faibles**
- Conformité FR attestée seulement en Enterprise ; Community à certifier soi-même.
- Chaînage calculé côté serveur : tickets hors ligne non certifiés à l'impression.
- Pas de mode école, de JET dédié, ni d'archive fiscale signée documentés.
- Fonctions clés en Enterprise (IoT, écran de préparation, certains TPE, réservations, livraison).
- Lourdeur : chargement lent des sessions avec de gros catalogues (nombreux fils de forum), performances qui dépendent du serveur.
- Hors ligne fragile : stockage navigateur (éviction possible jusqu'au correctif d'octobre 2026), paiement CB intégré impossible hors ligne, témoignages de ventes perdues.
- Partage d'addition limité (par article seulement).
- Migrations annuelles coûteuses ; attestation à renouveler à chaque version majeure ; modules tiers incompatibles entre versions.

**Retours utilisateurs (forum Odoo, partenaires FR)** : lenteurs au chargement (catalogues volumineux) ; commandes restées en local/erreurs de synchronisation ; perte de paiement CB en salon (réseau saturé) ; confusion fréquente sur la conformité Community vs Enterprise.

---

## 6. Enseignements pour la conception Rust

### 6.1 Fonctionnalités à reprendre (priorisées)

**MVP**
- Vente tactile : catalogue par catégories, recherche, code-barres, panier, quantités, remises ligne/global, notes, multi-taux de TVA, prix TTC/HT.
- Paiements : multi-paiement, espèces avec rendu et arrondi, CB sur TPE autonome (saisie), chèques, titres-restaurant (génériques avec plafond paramétrable).
- Retours/avoirs par écriture inverse liée au ticket d'origine ; interdiction absolue de suppression/modification.
- Sessions : fond de caisse, entrées/sorties motivées, clôture avec comptage et écarts, Z de session.
- Conformité : chaînage **signé** (empreinte calculée sur le poste au moment de la validation, signature par clé de l'installation/du poste), numérotation sans trou, clôtures J/M/A avec grand total perpétuel, JET, **mode école séparé** (chaîne distincte, ticket marqué), archives périodiques figées et signées, outil de vérification.
- Hors ligne natif : stockage local transactionnel (SQLite côté poste) ; ticket certifié même sans serveur ; synchronisation idempotente.
- Impression ESC/POS directe (réseau/USB) et tiroir-caisse, sans boîtier propriétaire.
- Employés avec PIN et rôles (droits sur remises, prix, remboursements).

**V1**
- Variantes/attributs, combos/menus, prix au poids (balance, codes-barres à poids/prix embarqué), listes de prix.
- Clients, fidélité à points, cartes cadeaux, avoirs, compte client.
- Mode restaurant : plan de salle, transfert/fusion, envoi cuisine par catégorie, partage d'addition (par article, égal, par montant), pourboires, sur place/à emporter.
- Stocks simples, multi-postes, multi-magasins, rapports, export FEC et écritures.
- Intégration TPE (protocole Concert/Nepting ou API cloud).

**V2**
- Écran de préparation (KDS) — fonctionnalité payante chez Odoo, différenciante si libre.
- Self-ordering QR/borne, click and collect, e-commerce, billetterie, cashless NFC, monnaie locale.
- E-reporting PDP (facturation électronique) et API publique documentée.

### 6.2 Erreurs à éviter
- Ne pas faire dépendre la certification du ticket d'une connexion serveur : le poste doit signer localement.
- Ne pas se limiter à un hash non signé recalculable ; prévoir signature et ancrage externe des clôtures.
- Ne pas confier les données critiques à un stockage navigateur évinçable (si client web : stockage persistant obligatoire ; préférer client natif Rust).
- Ne pas lier la conformité à une édition ou un module optionnel : elle doit être dans le noyau, non désactivable.
- Ne pas mélanger formation et production.
- Ne pas faire reposer les clôtures fiscales sur la comptabilité : les calculer sur les tickets eux-mêmes (puis dériver la comptabilité).
- Éviter le chargement complet du catalogue à l'ouverture (synchronisation incrémentale).
- Prévoir dès le départ la séparation noyau fiscal / extensions, avec versionnement et périmètre d'attestation clair.

### 6.3 Idées d'UX
- Écran unique « plan de salle » ou « caisse » selon le mode, onglets de commandes parallèles.
- Indicateur visible de l'état de synchronisation et de certification sur chaque ticket.
- Connexion rapide des employés par PIN/badge, actions sensibles soumises à validation d'un responsable.
- Pavé numérique de paiement avec solde restant, rendu monnaie en grand.
- Comptage de caisse par coupures à la clôture, écarts affichés avant validation.
- Partage d'addition visuel par glisser-déposer de lignes.

---

## 7. Sources
- Documentation Odoo 18.0, Point of Sale : https://www.odoo.com/documentation/18.0/applications/sales/point_of_sale.html
- Documentation Odoo 18.0, Restaurant : https://www.odoo.com/documentation/18.0/applications/sales/point_of_sale/restaurant.html
- Documentation Odoo 18.0, Pricing : https://www.odoo.com/documentation/18.0/applications/sales/point_of_sale/pricing.html
- Documentation Odoo 18.0, IoT et POS : https://www.odoo.com/documentation/18.0/applications/sales/point_of_sale/configuration/pos_iot.html
- Documentation Odoo 18.0, TPE SIX : https://www.odoo.com/documentation/18.0/applications/sales/point_of_sale/payment_methods/terminals/six.html
- Documentation Odoo 18.0, eWallets et cartes cadeaux : https://www.odoo.com/documentation/18.0/applications/sales/sales/products_prices/ewallets_giftcards.html
- Documentation Odoo, localisation France (master, 18.0, 17.0 fr) : https://www.odoo.com/documentation/master/applications/finance/fiscal_localizations/france.html ; https://www.odoo.com/documentation/18.0/applications/finance/fiscal_localizations/france.html ; https://www.odoo.com/documentation/17.0/fr/applications/finance/fiscal_localizations/france.html
- Dépôt GitHub odoo/odoo : https://github.com/odoo/odoo
- PR 26314 (hash sur ticket, message hors ligne) : https://github.com/odoo/odoo/pull/26314
- PR 292092 (stockage persistant IndexedDB, octobre 2026) : https://github.com/odoo/odoo/pull/292092
- OCA pos_payment_terminal : https://apps.odoo-community.org/modules/pos_payment_terminal
- Nexelans, attestation éditeur et Odoo : https://www.nexelans.fr/blog/t-a-odoo-3/logiciel-caisse-attestation-odoo-pos-109
- ANOR, feuilleton attestation : https://www.anor-group.fr/blog/actualite-10/attestation-logiciel-de-caisse-le-feuilleton-en-5-episodes-1087
- Nexuro, NF525 et Odoo : https://www.nexuro-digital.com/blog/le-blog-nexuro-1/nf525-odoo-logiciel-caisse-certifie-244
- Hors du Commun, Odoo POS et NF525 : https://www.hors-du-commun.fr/en/blog/blog-2/is-the-odoo-point-of-sale-software-nf525-certified-65
- Cybrosys, Community vs Enterprise POS 18 : https://www.cybrosys.com/blog/what-are-the-differences-between-community-enterprise-in-odoo-18-pos
- Ecosire, guide POS : https://ecosire.com/guides/odoo/pos
- Forum Odoo, hors ligne : https://www.odoo.com/forum/help-1/how-is-the-point-of-sale-offline-mode-working-218314 ; https://www.odoo.com/forum/help-1/using-pos-offline-276417 ; https://www.odoo.com/forum/help-1/what-s-the-mechanism-of-pos-offline-283217
- Forum Odoo, lenteurs : https://www.odoo.com/forum/help-1/slow-product-loading-times-pos-18-odoo-272526 ; https://www.odoo.com/forum/help-1/really-slow-or-stuck-pos-loading-with-large-number-of-product-123869
- BOFiP BOI-TVA-DECLA-30-10-30 : https://bofip.impots.gouv.fr/bofip/10691-PGP.html
