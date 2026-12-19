# Étude fonctionnelle : Pastèque (logiciel de caisse libre)

> Date de l'étude : 2026-12-18
> Objet : comprendre l'étendue fonctionnelle de Pastèque, son modèle conceptuel et son traitement de la conformité fiscale française, pour concevoir une caisse complète réimplémentée en Rust (serveur de stockage, postes de caisse, back-office, sites web).
> **Démarche « clean room »** : cette étude repose sur la documentation publique (site pasteque.org, Wikilivres, Wikipédia, CHANGELOG public, dépêches LinuxFr, demande F-Droid). **Aucun code source n'a été lu ni recopié.** Les licences de Pastèque (AGPL-3.0, GPL-3.0) ne sont pas compatibles avec une solution indépendante : on ne reprend que des idées fonctionnelles, décrites avec nos mots.
> Convention : **[à vérifier]** = point non confirmé par une source primaire ou source ancienne.
> Référentiel légal du projet : [../../legal/obligations-caisse.md](../../legal/obligations-caisse.md)

---

## 1. Fiche d'identité

| Rubrique | Constat |
|---|---|
| Nom | Pastèque (anciennement POS-Tech, renommé en mars 2013) |
| Origine | Fork d'Openbravo POS (abandonné en 2010), début 2012, par la coopérative Scil (Lille). Scil cesse son activité en 2016 ; reprise par l'**association Pastèque** (Lille) et la société **Héricode** (contributeur principal, version PC). **MasterIT** maintient la version tablette/Android. |
| Personnes clés citées | Cédric Houbart, Philippe Pary (créateurs selon Framalibre), Guillaume Wauquier |
| Licences | Serveur/API : AGPL-3.0+ ; Desktop : GPL-3.0+ ; Android : GPL-3.0+ ; back-office JSAdmin : MIT (selon la page du dépôt Framagit) |
| Technologies | API en PHP (framework HTTP léger, base MySQL ou PostgreSQL, SQLite mentionné depuis 8.1) ; caisse Desktop en Java (multi-OS, tourne aussi sur Raspberry Pi) ; caisse Android native ; back-office JSAdmin en JavaScript exécuté entièrement dans le navigateur ; ancien back-office « Pasteque Admin » en PHP côté serveur |
| Architecture | Client/serveur : **une API centrale** (« elle ne fait presque rien seule, tous les clients s'y connectent ») + clients de caisse (Desktop, Android) + client d'administration. Échanges HTTP/JSON, authentification par jeton JWT renouvelé à chaque réponse. Possibilité de **serveur miroir fiscal** qui importe les enregistrements fiscaux. |
| Hébergement du code | framagit.org/pasteque (le miroir GitHub ScilCoop est figé depuis juin 2016). Le client Android récent est sur gitlab.com/masterit-pasteque/pasteque-client (créé en août 2025, 18 releases). |
| Activité vérifiée | API : dernière version publiée **8.9 (15 sept. 2022)**, branche 9 en alpha depuis 2021-2022 (9.0-alpha3, mars 2022). Desktop : **8.25 (13 août 2026)**, annoncée comme « probablement l'une des dernières de la branche 8 » avant une v9 orientée facturation électronique. JSAdmin : 8.25 (sept. 2024). Android (MasterIT) : actif, demande d'inclusion F-Droid ouverte le 31 oct. 2026. |
| Maturité | Produit ancien (2012), en production chez de petits commerces, restaurants, épiceries associatives. Petite équipe (« cœur de trois personnes » en 2017), pas de communauté structurée, documentation reconnue incomplète par le projet lui-même. |
| Modèle économique | Logiciel gratuit ; revenus via prestataires (hébergement + attestation, support à l'heure). Historique : Héricode proposait en 2016 un hébergement avec attestation à 150 € HT/an ; l'association donnait hébergement + attestation aux adhérents (cotisation 150 € TTC/an) [tarifs actuels à vérifier]. Partenariat avec CoopCircuits (boutique en ligne en circuit court) pour une synchronisation boutique/caisse payante. |
| Certification NF525 / LNE | **Aucune certification.** Le projet a explicitement renoncé à la certification en mai 2025 (coût estimé ≥ 12 000 € TTC + ~5 000 €/an, incompatibilité perçue avec le développement collaboratif). |
| Attestation | Fonctionnait par **attestations individuelles** émises par un prestataire/l'association depuis 2016-2017 (v8 « attestable »). Le site indique que **depuis le 1er septembre 2025, Pastèque n'est plus conforme** pour les assujettis à la TVA (sauf mode « calculette » qui n'enregistre rien). Le 13 février 2026, l'association annonce que la **LF 2026 rétablit les attestations individuelles** et que Pastèque peut de nouveau être utilisé par les assujettis. La page « Respect LF2016 » n'était pas encore mise à jour lors de notre consultation [à vérifier : cohérence entre pages du site]. |
| Couvert / non couvert par l'attestation | Couvert : le logiciel d'encaissement (caisses + API qui enregistre). Hors champ selon le projet : les interfaces de gestion qui n'enregistrent pas de paiement. En 2017, l'attestation n'était jugée tenable que si l'API était **hébergée chez un tiers** sans accès direct de l'utilisateur à la base. |

---

## 2. Inventaire des fonctionnalités

Légende : **D** = Desktop, **A** = Android, **B** = back-office (JSAdmin), **S** = serveur/API.

### 2.1 Vente / encaissement

| Fonction | Description | Où |
|---|---|---|
| Écran de vente tactile | Quatre zones : actions ticket/client en haut ; catégories à gauche + produits/sous-catégories à droite ; aperçu du ticket (lignes, quantités, total) ; pavé numérique. Utilisable à la souris/clavier ou au tactile ; zoom réglable ; instance unique ; largeur des catégories réglable | D, A |
| Ajout d'articles | Clic sur l'icône, douchette code-barres, saisie manuelle du code-barres au pavé, recherche par nom ou référence | D, A |
| Quantités | Pré-saisie d'une quantité avant ajout/scan, +/−, édition de ligne, saisie au clavier physique | D, A |
| Produits au poids / volume | Prix au kg ou au litre, quantité demandée à la vente ; précision de prix jusqu'à 5 décimales. Type de mise à l'échelle « temps » ajouté en 8.5 | D, A, S |
| Produit libre / prix libre | Bouton « produit libre » pour une ligne hors catalogue (nom et prix éditables, 8.12) ; saisie d'un prix libre au pavé. Prix libre par produit prévu en v9 | D, A |
| Édition de ligne | Modification du prix (HT ou TTC), de la quantité, de la remise ; changement du **taux de TVA à la volée** (ex. bouteille servie au verre vs vendue à emporter, 8.12) | D |
| Remises | Remise en % par article (manuelle ou automatique depuis la fiche produit) et/ou sur la commande entière ; **profils de remise** liés aux clients et appliqués automatiquement | D, A, B |
| Multi-tarifs | **Zones tarifaires** : plusieurs prix pour un produit (prix négociés, groupes, magasin) ; zone associée à un client ; zone par défaut configurable par caisse (8.25) ; une zone peut appliquer un autre taux de TVA | D, A, B, S |
| Commandes en attente | Mettre un ticket en suspens, en reprendre un autre, plusieurs commandes simultanées ; nom personnalisé de commande (non imprimé, non conservé après paiement, 8.22) | D, A |
| Partage d'addition | Découper une commande en plusieurs tickets (fractionnement d'articles vers un nouveau ticket) ; division du montant en parts égales « jusqu'à un certain point » ; panachage des paiements | D, A |
| Restauration | Plan de tables sur une ou plusieurs salles (étages/emplacements), ticket rattaché à une table et déplaçable, nombre de couverts et rapports associés, nom du client affiché sur la table ; mode « file d'attente » alternatif ; jusqu'à 3 imprimantes (cuisine/bar) avec boutons d'envoi | D, (A en vue table), B, S |
| Compositions / menus | Produit composé d'un choix de produits parmi des groupes, pour un prix unique (formule entrée-plat-dessert) | D, A, B |
| Ticket provisoire | Impression d'une note non numérotée qui ne vaut pas ticket final | D |
| Retours / avoirs | Saisie de **quantités négatives** ; mode de paiement « avoir » ; retours depuis l'historique des tickets (Android) | D, A |
| Annulations / corrections | **Un ticket encaissé n'est jamais modifiable.** Correction = ticket d'annulation (quantités négatives) + ticket de recréation correct. Correction différée possible depuis le back-office dans une **session dédiée** ne contenant que les tickets de correction | D, B |
| Historique des tickets | Recherche des tickets précédents, tri par date, mode de paiement ou montant (8.25), réimpression, envoi par e-mail ou QR code (Android) | D, A |
| Raccourcis clavier | Échap/Entrée dans toutes les fenêtres, « = » ou Espace pour aller au paiement | D |

### 2.2 Moyens de paiement

| Fonction | Description |
|---|---|
| Modes par défaut | Espèces, chèque, carte bancaire, pré-paiement, coupon, avoir, internet, offert, dette (paiement différé) ; modes personnalisables, activables/désactivables |
| Quatre familles | **Simples** (espèces, CB, chèque) ; **assignés à un client** (exigent un client sur le ticket) ; **pré-payés** (débitent le solde, refus si insuffisant) ; **en dette** (solde négatif autorisé jusqu'à un plafond par client, 0 par défaut) |
| Multi-paiement | Saisie d'un montant + « + » pour chaque paiement partiel, solde restant affiché, « − » annule le dernier partiel ; validation impossible tant que le total n'est pas atteint |
| Espèces / rendu | Boutons de valeurs faciales (billets/pièces, Desktop) ; rendu calculé ; règles de rendu par mode (excédent minimal + mode de retour, un seul mode de rendu à la fois) |
| Droits | Chaque rôle a sa liste de modes autorisés ; un mode non autorisé peut quand même servir au rendu |
| CB / TPE | Historiquement **non couplé** : montant ressaisi sur le terminal. Depuis Desktop 8.25 : envoi du montant au TPE **Yavin** et retour « payé / abandonné » (contribution d'un utilisateur) ; code prévu pour d'autres API. Ancienne intégration Payleven sur Android (2014) |
| Chèques | Mode simple, pas de gestion spécifique (remise en banque, etc.) documentée [à vérifier] |
| Titres-restaurant | Pas de mode dédié documenté ; le « coupon » (anonyme) peut servir [à vérifier] |
| Avoirs | Mode « avoir » désactivé par défaut |
| Cartes cadeaux / prépayées | Compte pré-payé nominatif ou anonyme (comptes nommés kdo001, kdo002…) ; recharge via un produit marqué « recharge pré-payé » (montant fixe, produit à 1 € vendu « au poids », ou prix modifié) ; recharges à **TVA 0 %** pour ne pas payer deux fois la TVA ; vocabulaire « earn » (crédit) / « burn » (débit) ; solde imprimé en bas du ticket |
| Comptes clients / dette | Même solde pour pré-paiement (positif) et dette (négatif) ; relevés de compte en fin de mois ; remboursement saisi comme une recharge ; produits interdits à crédit (ex. alcool) ; distinction dettes / pré-payé dans le suivi (JSAdmin 8.25) |
| Offert | Article donné, TVA tout de même due |
| Multi-devises | Paiement total ou partiel en devise étrangère avec taux de conversion (crypto-monnaies possibles) ; nom de la devise et contre-valeur imprimés sur le ticket |
| Monnaie locale | Pas de module dédié : se gère comme un mode de paiement personnalisé ou une devise [à vérifier] |
| Cashless NFC | **Absent** |

### 2.3 Catalogue

- Catégories hiérarchiques illimitées (référence unique, libellé, image, parent) ; désactivation des catégories prévue en v9.
- Produits : une seule catégorie, libellé et référence uniques, image, ordre d'affichage, taux de TVA, prix de vente TTC, prix d'achat (pour la marge), visible/invisible en caisse, **un seul code-barres par produit**.
- Champs poids/volume et contenance pour calculer le prix au kilo/litre et éditer des **étiquettes de rayon** (planches par format).
- Indicateurs sur la fiche produit : « composition », « recharge pré-payée », vente au poids.
- **Pas de variantes / déclinaisons** (taille, couleur) documentées ; les « attributs » ont été **supprimés en v8**.
- TVA multiples (5,5 %, 10 %, 20 %…), taux variables dans le temps (cité pour les anciennes versions) [à vérifier en v8].
- Import/export du catalogue par tableur (CSV), messages d'erreur d'import explicites (JSAdmin 8.25).
- v9 (en alpha) : **tags** groupe/valeur sur presque tous les objets (fournisseur, entrepôt…), **champs personnalisés** (allergènes, valeurs nutritionnelles) pour l'affichage, **identifiants externes** et **date de modification** pour la synchronisation différentielle.

### 2.4 Stocks, inventaire, achats

- Anciennes versions : gestion de stock et d'entrepôts, import de stock par tableur (1.3), script de dédoublonnage des stocks.
- **v8 : inventaires, fournisseurs, emplacements de stock et mouvements de caisse supprimés.** Le projet a choisi de **sortir le stock, la production et les immobilisations** du logiciel de caisse (à confier à un logiciel annexe, ex. Dolibarr). L'auteur jugeait lui-même la gestion de stock « peu aboutie » en 2016.
- Achats / bons de commande fournisseurs : **absents**.

### 2.5 Clients / fidélité

- Fiche client : nom, numéro de carte (carte à code-barres générée dans le back-office), notes, date d'expiration, zone tarifaire, profil de remise, plafond de dette, solde ; éditable depuis la caisse (8.20) ; champs personnalisables (8.21).
- Sélection rapide : les 10 clients les plus réguliers par défaut, recherche par un champ unique (nom partiel ou numéro de carte).
- Historique d'achats, consolidation par période, historique par ticket, relevés de compte.
- Fidélité : remises automatiques par client ; **pas de programme à points** documenté.

### 2.6 Utilisateurs, droits, rôles

- Utilisateurs de caisse (choix du caissier à l'ouverture de l'application), rôles par défaut : Administrateur, Responsable/Manager, Employé, Invité.
- Permissions par rôle : ouverture/clôture de caisse, modes de paiement autorisés, chaque bouton de l'écran de vente activable/désactivable.
- Côté API : authentification par utilisateur système unique configuré dans le fichier de configuration (depuis 8.0-alpha10), générateur d'empreinte de mot de passe (8.9).

### 2.7 Sessions de caisse

- Une session = de l'ouverture à la clôture d'**une caisse** (poste), partagée entre les utilisateurs de ce poste ; chaque caisse ouvre et clôture sa propre session.
- Ouverture réservée aux rôles autorisés ; saisie du **fond de caisse** par billets et pièces ou montant global ; rappel du fond de la dernière clôture (8.24).
- Tickets rattachés à la session ouverte.
- Clôture : affichage des encaissements et taxes collectées ; **rapport provisoire** imprimable (équivalent d'un « X ») ; clôture définitive suivie du comptage du fond de fin de session ; **écart de caisse affiché** (8.12). Astuce documentée : lancer puis annuler la clôture pour contrôler les espèces en cours de journée.
- Ticket **Z** par caisse : identifiants de session, contrôle du fond (espèces uniquement), CA HT, encaissements par mode, TVA par taux, CA par catégorie et par catégorie × taux, variations des soldes clients (affichées depuis 8.25). Compteur de session « perpétuel » (8.2).
- Impression des tickets d'ouverture/clôture sur imprimante choisie, y compris redirection vers PDF (8.24).

### 2.8 Clôtures fiscales, journal, archives

Voir section 3. En résumé : enregistrements fiscaux immuables et chaînés (tickets + sessions/Z), signature (sha3-512 depuis 8.7), archives périodiques signées GPG (8.2), export ZIP, import sur un serveur miroir, script de vérification d'intégrité avec rapport (8.7), enregistrement fiscal « d'échec » quand un ticket ne peut pas être enregistré.

### 2.9 Rapports / statistiques (back-office)

- Menus : Tickets Z, Tickets, Ventes par produit, Détail des ventes, Clients, Profils de remise.
- Tableaux filtrés par période, colonnes affichables/masquables, pieds de colonnes calculés automatiquement, export CSV / tableur.
- Ventes par produit : quantité, HT, **marge HT** (attention : calculée avec le prix d'achat *actuel*, pas historique).
- Liste des tickets enrichie : TVA, montants par mode, remises, variations de solde client (JSAdmin 8.25).
- Ventes par catégorie, couverts (restaurant).

### 2.10 Exports comptables

- **Export des tickets Z en écritures comptables** (JSAdmin 8.17) après association de numéros de compte aux produits/catégories et modes de paiement. Le projet précise que cet export « ne suffit pas seul à produire un journal de caisse ».
- **Pas d'export FEC** natif documenté [à vérifier].
- Passerelle vers Dolibarr (intégration des Z dans la compta Dolibarr, 2021-2022), signes d'abandon [à vérifier].
- Stratégie 2025 envisagée : faire de la caisse un « logiciel de saisie d'écritures comptables » (une écriture par vente à l'encaissement), au cas par cas selon le logiciel comptable.

### 2.11 Multi-magasins / multi-postes

- Plusieurs points de vente et plusieurs caisses par compte ; Z par caisse et consolidé.
- **Commandes non partageables entre caisses** (conséquence du mode hors ligne) ; le mode « gros restaurant » (plusieurs points de commande, un point d'encaissement) n'est pas géré nativement. Un afficheur de commandes (cuisine) était en projet en v7 [à vérifier].
- Multi-tenant côté hébergeur : un serveur pour plusieurs comptes commerçants (base par utilisateur évoquée dans les scripts de migration).

### 2.12 Hors ligne / synchronisation

- Desktop : connexion requise au **démarrage et à la clôture** ; coupures ponctuelles absorbées ; tickets en attente d'envoi visibles ; démarrage sans connexion depuis 8.10 ; option de rechargement sans images pour connexions lentes.
- Android : conçu pour le **hors ligne prolongé** (food-trucks, salons) : chargement des données le matin, ventes stockées sur l'appareil, envoi des sessions et tickets à la synchronisation suivante, plusieurs jours possibles ; journal fiscal local en écriture unique (un fichier JSON par ouverture, ticket et clôture).
- Rechargement complet des données à la demande (bouton) ; synchronisation différentielle prévue en v9 grâce aux dates de modification.

### 2.13 Périphériques

- Imprimantes tickets ESC/POS (connexion directe ou via le système), jusqu'à 3 imprimantes avec filtres d'usage, largeur en caractères configurable, imprimantes réseau ; Android : Sewoo LK-P, dock Star mPOP.
- Tiroir-caisse : ouverture automatique sur paiement espèces et bouton d'ouverture manuelle.
- Afficheur client (certains modèles).
- Balances (certaines) ; douchettes code-barres USB.
- TPE : en parallèle (saisie manuelle) ; Yavin couplé depuis 8.25.
- Configuration minimale Desktop : 1024×768, 1 Go RAM, bi-cœur 1,5 GHz.

### 2.14 E-commerce / click & collect / billetterie

- **Commandes externes** (v9 alpha) : commandes préparées à l'avance (e-mail, téléphone, site web) apparaissant dans un espace dédié de la caisse, reprises puis ajustées et encaissées ; suivi de la commande non géré par Pastèque.
- Intégration **CoopCircuits** (boutique en ligne en circuit court) : catalogue et commandes poussés vers Pastèque, option payante.
- Réservations (table, espace, rendez-vous) évoquées, non livrées [à vérifier].
- **Pas de billetterie**, pas de boutique en ligne intégrée.

### 2.15 Intégrations / API

- API REST/JSON documentée par ressources : catégories, produits, images, taxes, devises, remises, profils de remise, zones tarifaires, clients, modes de paiement, utilisateurs, rôles, caisses, sessions, tickets, tickets fiscaux, étages/emplacements, ressources (logo, en-tête, pied de ticket), options, synchronisation.
- Écritures qui renvoient l'objet complet ; recherche paginée des tickets ; import compressé (ZIP) par en-tête HTTP.
- Outils en ligne de commande : tâches planifiées (export de tickets, envoi vers miroir), sommes de contrôle, détection de doublons, vérification des enregistrements fiscaux.
- CORS : liste d'origines autorisées pour les back-offices hébergés ailleurs.

### 2.16 Paramétrage

- Fichier de configuration unique côté serveur (base, signature GPG, URL du back-office recommandé transmise aux caisses).
- Côté caisse : hôte, identifiant, mot de passe, nom de la caisse ; fichier de propriétés local (zoom, imprimantes, options avancées) ; option « forcer le choix du mode de paiement ».
- Personnalisation du ticket : logo, en-tête, pied (texte à chasse fixe), versions distinctes Desktop/Android.

### 2.17 Mode école / formation

- **Aucun mode école/formation documenté** dans la v8 [à vérifier]. Le seul mode dégradé est le mode « **calculette** » (2025) : aide à la tenue d'une caisse papier, rien n'est enregistré, pas d'encaissement ni d'impression de ticket.

### 2.18 Internationalisation

- Français et anglais ; multi-devises ; certification belge envisagée en 2013 (non aboutie) ; taux de TVA en cours d'internationalisation à l'époque. Peu d'éléments récents.

---

## 3. Conformité fiscale française

Référentiel : art. 286, I-3° bis du CGI, BOI-TVA-DECLA-30-10-30 (voir [../../legal/obligations-caisse.md](../../legal/obligations-caisse.md)).

### 3.1 Historique de la position du projet

| Date | Événement |
|---|---|
| 2016 | Travail avec l'April, le Synpell et Dolibarr sur la LF 2016 ; obtention d'un cadre jugé compatible avec le libre (attestation éditeur). |
| 25 déc. 2017 | v8 réécrite « attestable » ; l'attestation n'est jugée possible qu'avec une API hébergée chez un tiers qui atteste, l'utilisateur n'ayant pas accès à la base (le projet qualifie lui-même ce montage de « malsain »). L'équipe reconnaît alors que quelqu'un ayant accès à la base peut effacer des ventes. |
| 2020-2022 | Durcissement : archives signées GPG (8.2), signature sha3-512 et script de vérification (8.7), correction d'écriture concurrente des tickets fiscaux (8.8), page de consultation et import miroir (8.9). |
| Avril 2025 | Le BOFiP fixe le calendrier de retrait des attestations (1er sept. 2025 / 1er mars 2026). |
| Mai 2025 | **Renoncement à la certification** (coût, risque, incompatibilité avec le modèle collaboratif). Solutions de repli : caisse comme extension d'un logiciel comptable, ou mode calculette. |
| Sept. 2025 | Le site déclare Pastèque **non conforme** pour les assujettis à la TVA. |
| 13 févr. 2026 | Annonce du **retour des attestations individuelles** (LF 2026) : Pastèque est de nouveau utilisable avec attestation. |

### 3.2 Traitement des quatre conditions

| Condition | Mécanisme Pastèque (d'après la documentation) | Appréciation |
|---|---|---|
| **Inaltérabilité** | Tickets non modifiables après encaissement ; corrections par tickets inverses ; **double stockage** : base « métier » purgeable pour les statistiques, et **enregistrements fiscaux** autonomes (JSON auto-suffisant, indépendant du schéma de base), immuables, non purgeables. Enregistrement fiscal « d'échec » conservé si un ticket ne peut pas être stocké. | Bon principe. Mais en 2017 l'équipe admettait qu'un accès à la base permettait d'effacer ; la garantie dépend de l'hébergeur tiers. |
| **Sécurisation** | Chaînage de chaque enregistrement fiscal avec le précédent ; signature (bcrypt puis **sha3-512** en 8.7) ; numérotation séquentielle par caisse ; compteur de sessions perpétuel ; date d'enregistrement fiscal = date serveur ; vérification à trois niveaux (ligne, bande, ensemble) prévue ; script de vérification avec rapport. Conception d'une « bande de caisse » par session, chaînée, avec opérations typées (ouverture, ajout, modification, remise, impression, paiement, entrées/sorties, clôture) [statut d'implémentation à vérifier]. | L'empreinte est un **hachage** et non une **signature asymétrique** par ligne : quiconque contrôle le serveur peut recalculer la chaîne. La signature GPG ne couvre que les archives. Pas d'ancrage externe (horodatage tiers) hormis le miroir. |
| **Conservation** | Z quotidien par caisse, agrégats mensuels et annuels envisagés, cumuls à recouper (mensuel = somme des quotidiens) ; conservation 6 ans ; purge de la base métier possible seulement après archivage, avec document listant les identifiants purgés. | Conception conforme dans l'esprit ; les clôtures mensuelles/annuelles et grands totaux perpétuels ne sont pas clairement documentés comme livrés [à vérifier]. Le wiki laisse plusieurs questions ouvertes (sessions à cheval sur deux mois, cumuls par caisse ou globaux). |
| **Archivage** | Export ZIP des enregistrements fiscaux par période, archives signées GPG avec empreinte de clé configurée, import sur un serveur miroir avec rejet des données incorrectes, lisibilité indépendante du logiciel (JSON). | Correct. Pas de format d'archive normalisé ni d'outil de vérification autonome distribué au contrôleur [à vérifier]. |
| **Mode école** | Aucun. | Manque : un mode formation séparé du journal fiscal est attendu par la doctrine. |
| **Justification** | Attestation individuelle de l'éditeur/prestataire ; pas de certificat. | Dépend du prestataire ; montage fragile. |

### 3.3 Points faibles fiscaux

1. Sécurisation reposant sur la **confiance envers l'hébergeur** : pas de signature asymétrique par enregistrement ni de clé détenue hors du serveur.
2. Côté Android, les ventes restent sur l'appareil jusqu'à la synchro : le journal local est en écriture unique mais sa protection contre la suppression de l'application n'est pas documentée.
3. Hors ligne Desktop : enregistrement local temporaire qualifié d'« extra-comptable » par le projet lui-même.
4. Pas de mode école, pas de clôture mensuelle/annuelle clairement livrée, pas de FEC.
5. Fragilité organisationnelle : un projet bénévole ne peut ni financer une certification, ni garantir la continuité réglementaire (épisode sept. 2025 - févr. 2026).

---

## 4. Modèle de données conceptuel (reconstitué)

Reconstitué à partir des ressources de l'API citées dans le CHANGELOG public et des écrans documentés. Description en mots, pas une copie de schéma.

| Entité | Rôle | Relations principales |
|---|---|---|
| Compte / instance | Base d'un commerçant chez l'hébergeur | contient tout le reste |
| Utilisateur | Caissier ou gestionnaire | a un Rôle ; ouvre des Sessions ; vend des Tickets |
| Rôle | Ensemble de permissions (boutons, modes de paiement, ouverture/clôture) | n Utilisateurs |
| Caisse (poste) | Point d'encaissement nommé | n Sessions ; options locales ; zone tarifaire par défaut |
| Session de caisse | Période ouverture-clôture d'une caisse, numéro perpétuel | 1 Caisse ; n Tickets ; fond d'ouverture et de clôture ; cumuls ; donne 1 Z |
| Ticket Z | Récapitulatif de clôture | 1 Session ; totaux par mode de paiement, par taux de TVA, par catégorie, par catégorie × taux ; variations de soldes clients |
| Catégorie | Arborescence du catalogue | parent optionnel ; n Produits |
| Produit | Article vendable | 1 Catégorie ; 1 Taxe ; prix TTC ; prix d'achat ; code-barres unique ; indicateurs (composition, recharge, poids/volume) ; image |
| Composition | Formule à prix unique | 1 Produit « parent » ; n groupes de choix ; n Produits proposés |
| Taxe | Taux de TVA | n Produits ; peut être substituée par une Zone tarifaire |
| Zone tarifaire | Grille de prix alternative | n prix par produit ; n Clients ; caisse par défaut |
| Remise / Profil de remise | Remise automatique ou rapide | Profil lié à n Clients |
| Client | Compte client | Zone tarifaire ; Profil de remise ; solde unique (pré-payé positif / dette négative) ; plafond de dette ; carte |
| Mode de paiement | Espèces, CB, dette… | type (simple, client, pré-payé, dette) ; valeurs faciales ; règles de rendu ; autorisé par Rôle |
| Devise | Monnaie de paiement | taux vers la devise principale |
| Ticket (vente) | Vente encaissée, immuable | 1 Session ; 1 Utilisateur ; 0..1 Client ; n Lignes ; n Paiements ; n Taxes (totaux par taux stockés) ; variation de solde client ; totaux HT/TTC stockés |
| Ligne de ticket | Article vendu | Produit (copie du libellé, prix, taux : données auto-suffisantes) ; quantité (positive ou négative) ; remise |
| Paiement | Règlement d'un ticket | Mode ; Devise ; montant ; rendu |
| Enregistrement fiscal | Copie immuable, chaînée et signée d'un Ticket ou d'une Session/Z | séquence par caisse et par type ; empreinte du précédent ; date d'enregistrement ; contenu JSON ; type « échec » possible |
| Archive | Lot figé d'enregistrements fiscaux par période | signature GPG ; export ZIP |
| Étage / Emplacement (table) | Plan de salle | coordonnées x/y ; commande en cours liée |
| Commande (partagée) | Ticket non encaissé (en attente, table) | non fiscal, modifiable ; supprimée de la v8 sous sa forme partagée entre caisses |
| Commande externe (v9) | Commande venant du web/téléphone | reprise dans un Ticket |
| Ressource | Logo, en-tête, pied de ticket | par type de caisse |
| Option | Paramètre transmis aux caisses | |
| Tag, champ personnalisé, identifiant externe (v9) | Extensibilité, synchronisation | quasi toutes entités sauf Tickets |

Règles de calcul notables (wiki « Calcul TVA ») : en B2C, chaque ligne calcule seulement le TTC arrondi à 2 décimales ; les totaux sont regroupés par taux ; HT et TVA sont déduits **sur les totaux par taux** ; la remise de ticket s'applique au TTC puis est répartie par taux ; écart d'arrondi maximal = (nombre de taux − 1) centimes, seulement en présence de remise. Mode B2B (calcul à partir du HT) décrit mais non implémenté.

---

## 5. Points forts, points faibles, retours utilisateurs

### Points forts
- Architecture claire : **une API centrale**, des clients multiples (PC, tablette, web), back-office qui tourne dans le navigateur.
- Séparation nette **données métier purgeables / journal fiscal immuable et auto-suffisant**.
- Doctrine « on ne modifie jamais un ticket » appliquée de bout en bout (tickets inverses, session de correction).
- Mode **hors ligne réel** sur tablette, utile pour les marchés et food-trucks.
- Comptes clients unifiés (pré-payé, cartes cadeaux, dette) avec traitement TVA correct des recharges.
- Fonctions restauration (tables, compositions, couverts, multi-imprimantes).
- Règles d'arrondi TVA documentées et réfléchies.
- Outillage fiscal : miroir, vérification, archives signées.

### Points faibles / limites
- Interface Desktop jugée « très old school » (Framalibre) ; Java 1.6 historique.
- Documentation incomplète, pas de communauté structurée, dépendance à deux prestataires.
- API figée en 8.9 depuis 2022 ; v9 en alpha depuis 2021, jamais stabilisée publiquement.
- Fonctions retirées en v8 : stock, fournisseurs, inventaires, attributs/variantes, mouvements de caisse (entrées/sorties d'espèces) [à vérifier pour les mouvements].
- Pas de variantes, un seul code-barres par produit, pas de fidélité à points, pas de FEC, pas de mode école, pas de cashless, TPE peu intégré.
- Commandes non partagées entre caisses ; pas de multi-points de commande.
- Marge calculée avec le prix d'achat actuel.
- Conformité dépendante de l'hébergeur et des attestations ; épisode de non-conformité déclarée sept. 2025 - févr. 2026.
- Bugs historiques sur les zones tarifaires et les devises (corrigés en 8.11) ; soldes clients erronés sur les Z en 8.3 (script de recalcul fourni).

### Retours utilisateurs (sources publiques, souvent anciennes)
- Épicerie associative (La Bascule) : installation du serveur difficile (erreurs, modifications manuelles), classement des produits par producteur peu ergonomique en caisse [source secondaire].
- Restaurant pilote de la v7 (Bobble Café) : encaissements successifs plus rapides, messages d'erreur de configuration incohérents.
- LinuxFr : le projet n'a pas souhaité accueillir d'utilisateurs finaux sans prestataire (2017) ; débats récurrents sur la compatibilité libre / certification.

---

## 6. Enseignements pour notre conception Rust

### 6.1 Fonctionnalités à reprendre (priorisées)

**MVP (conformité + vente de base)**
1. Journal fiscal **append-only**, séparé de la base métier, avec enregistrements **auto-suffisants** (libellés, prix, taux recopiés), chaînage par empreinte, numérotation sans trou par caisse et par type, horodatage serveur — et **en plus** de Pastèque : signature asymétrique (Ed25519) par enregistrement ou par lot, clé protégée hors de la base.
2. Tickets immuables ; annulation et retour = ticket inverse lié à l'original ; enregistrement des échecs.
3. Sessions de caisse : fond de caisse par dénomination, rapport X provisoire, clôture Z avec écart de caisse, totaux par mode, par taux, par catégorie ; grands totaux perpétuels.
4. Clôtures journalière, **mensuelle et annuelle** chaînées (ce que Pastèque n'a pas clairement livré).
5. **Mode école** séparé physiquement du journal réel (absent chez Pastèque).
6. Catalogue : catégories hiérarchiques, produits, TVA multiples, prix au poids/volume, code-barres, produit libre.
7. Paiements : multi-paiement, espèces avec valeurs faciales et rendu, CB manuelle, chèque.
8. Calcul TVA sur totaux par taux, montants en **centimes entiers** (décimal fixe) et quantités/prix unitaires à précision plus fine, règle d'arrondi documentée et testée.
9. Rôles et permissions fines (boutons, modes de paiement, ouverture/clôture).
10. Impression ESC/POS et tiroir-caisse.
11. Archivage périodique signé + export lisible (JSON/CSV) + **outil de vérification autonome** remis au contrôleur.

**V1**
- Comptes clients unifiés (pré-payé, carte cadeau, dette avec plafond, relevés), recharges à TVA 0 % hors CA.
- Remises ligne/ticket et profils de remise par client ; zones tarifaires (multi-tarifs) avec zone par défaut par poste.
- Commandes en attente, découpage d'addition, parts égales, restauration (plans de salle, tables, couverts, envoi cuisine multi-imprimantes).
- Compositions / menus.
- Hors ligne robuste avec journal local signé sur le poste et réconciliation serveur (Pastèque : journal JSON en écriture unique sur Android).
- Exports comptables : écritures par Z avec plan de comptes configurable **et FEC**.
- Back-office web : tableaux filtrables, export CSV, recherche de tickets triable, statistiques par produit (marge avec **prix d'achat historisé**).
- Couplage TPE via une abstraction de « terminal de paiement » (Pastèque ne l'a amorcé qu'en 2026).
- Multi-postes et multi-magasins, Z par caisse et consolidé.

**V2**
- Variantes/déclinaisons, multi-codes-barres, stock/inventaire/achats (Pastèque les a retirés faute de maîtrise : les concevoir comme module séparé mais intégré).
- Commandes externes / click & collect / e-commerce, synchronisation différentielle par date de modification et identifiants externes.
- Tags et champs personnalisés (allergènes…).
- Multi-devises, monnaie locale, cashless NFC, fidélité à points, billetterie.
- Commandes partagées entre postes (prise de commande mobile + encaissement central), écran cuisine.
- Facturation électronique (réforme 2026-2027), comme la v9 de Pastèque l'anticipe.

### 6.2 Erreurs à éviter
- Faire reposer l'inaltérabilité sur « l'utilisateur n'a pas accès à la base » : prévoir une preuve cryptographique vérifiable même par un tiers.
- Hachage seul sans secret : utiliser des signatures et/ou un ancrage externe (horodatage, miroir distant).
- Laisser des questions de conception ouvertes (sessions à cheval sur deux périodes, cumuls par caisse ou globaux, reprise de session sur une autre machine) : les trancher dès le MVP.
- Retirer des fonctions à la réécriture (stock, attributs, mouvements de caisse) sans chemin de migration.
- Migrations qui imposent des scripts manuels par base ou ne reprennent pas les ventes.
- Bugs d'arrondi et de zones tarifaires : couvrir par des tests de propriétés.
- Marge calculée avec des données actuelles au lieu de données historisées.
- Dépendre d'une branche majeure jamais stabilisée : livrer de petites versions compatibles (versionnement d'API explicite).
- Laisser la conformité dépendre d'un financement incertain : prévoir dès le départ le dossier d'attestation éditeur et la traçabilité requise pour une éventuelle certification.
- Pour un projet indépendant : ne pas réutiliser le code, les formats ou les schémas des projets GPL/AGPL.

### 6.3 Idées d'UX
- Écran de vente en quatre zones (actions, catalogue, ticket, pavé) ; pavé numérique qui pré-saisit une quantité avant le scan.
- Liste des 10 clients les plus fréquents par défaut ; recherche client en un seul champ (nom ou carte).
- Rappel du fond de caisse de la dernière clôture à l'ouverture ; « clôture à blanc » (X) pour vérifier les espèces en cours de journée.
- Recherche de tickets triable par mode de paiement et montant pour retrouver une erreur d'encaissement CB.
- Boutons masqués selon les droits plutôt que grisés ; option « forcer le choix du mode de paiement » pour éviter les erreurs espèces/CB.
- Solde du compte client imprimé sur le ticket ; variations de soldes visibles sur le Z.
- Zoom d'interface réglable (densité tactile) ; bouton « produit libre ».
- Nom personnalisé de commande en mode file d'attente ou restaurant.

---

## 7. Sources

Site officiel et actualités (pasteque.org) :
- https://www.pasteque.org/
- https://www.pasteque.org/Presentation-de-la-suite-Pasteque?lang=fr
- https://www.pasteque.org/Respect-LF2016-en-France?lang=fr
- https://www.pasteque.org/Point-sur-l-avenir-de-Pasteque?lang=fr
- https://www.pasteque.org/Retour-des-attestations-individuelles-de-conformite?lang=fr
- https://www.pasteque.org/Un-flou-sur-le-point-pour-2026?lang=fr
- https://www.pasteque.org/Dates-d-application-du-retrait-des-attestations-individuelles?lang=fr
- https://www.pasteque.org/Workshop-loi-finances-2016-alias-NF525?lang=fr
- https://www.pasteque.org/Pasteque-back-dans-les-bacs?lang=fr
- https://www.pasteque.org/Interfaces-de-gestion?lang=fr
- https://www.pasteque.org/La-prochaine-grande-version-de-Pasteque?lang=fr
- https://pasteque.org/Actualite?lang=fr
- https://www.pasteque.org/Pasteque-Desktop-8-25?lang=fr
- https://www.pasteque.org/Pasteque-Desktop-8-24?lang=fr
- https://www.pasteque.org/Pasteque-Desktop-8-22?lang=fr
- https://www.pasteque.org/Pasteque-Desktop-8-12?lang=fr
- https://pasteque.org/Pasteque-Desktop-8-20?lang=fr
- https://www.pasteque.org/Pasteque-7-desktop?lang=fr
- https://www.pasteque.org/Pasteque-API-8-9?lang=fr
- https://www.pasteque.org/JSadmin-8-17?lang=fr
- https://www.pasteque.org/Pasteque-JSAdmin-8-25?lang=fr
- https://downloads.pasteque.org/

Documentation communautaire (Wikilivres) :
- https://fr.wikibooks.org/wiki/Logiciel_Past%C3%A8que
- https://fr.wikibooks.org/wiki/Logiciel_Past%C3%A8que/Misc/Loi_anti-fraude_%C3%A0_la_TVA
- https://fr.wikibooks.org/wiki/Logiciel_Past%C3%A8que/Misc/Calcul_TVA
- https://fr.wikibooks.org/wiki/Logiciel_Past%C3%A8que/Les_moyens_de_paiements
- https://fr.wikibooks.org/wiki/Logiciel_Past%C3%A8que/Les_moyens_de_paiements/Pr%C3%A9-paiement
- https://fr.wikibooks.org/wiki/Logiciel_Past%C3%A8que/Les_moyens_de_paiements/Paiement_diff%C3%A9r%C3%A9
- https://fr.wikibooks.org/wiki/Logiciel_Past%C3%A8que/L%27interface_de_gestion,_web
- https://fr.wikibooks.org/wiki/Logiciel_Past%C3%A8que/Desktop
- https://fr.wikibooks.org/wiki/Logiciel_Past%C3%A8que/Android
- https://fr.wikibooks.org/wiki/Logiciel_Past%C3%A8que/Session_de_caisse
- https://fr.wikibooks.org/wiki/Logiciel_Past%C3%A8que/%C3%89cran_de_vente
- https://fr.wikibooks.org/wiki/Logiciel_Past%C3%A8que/%C3%89cran_de_paiement
- https://fr.wikibooks.org/wiki/Logiciel_Past%C3%A8que/Desktop/Controle_et_correction_de_ticket

Dépôts (métadonnées et CHANGELOG public uniquement, aucun code lu) :
- https://framagit.org/pasteque
- https://framagit.org/pasteque/pasteque-server (CHANGELOG.md)
- https://framagit.org/pasteque/pasteque-jsadmin
- https://framagit.org/pasteque/pasteque-android
- https://gitlab.com/masterit-pasteque/pasteque-client
- https://gitlab.com/fdroid/fdroiddata/-/merge_requests/55148

Articles tiers :
- https://fr.wikipedia.org/wiki/Past%C3%A8que_(logiciel)
- https://framalibre.org/notices/past%C3%A8que.html
- https://linuxfr.org/news/logiciel-de-caisse-pasteque-version-datte
- https://linuxfr.org/news/deux-ans-de-pasteque-logiciel-de-caisse
- https://linuxfr.org/news/pasteque-v8-et-nouvelles-de-la-loi-de-finances-2016
- https://apropos.coopcircuits.fr/offres-coopcircuits
- https://www.renouee.millevaches.net/agenda/du-changement-du-cote-de-lepicerie-de-la-bascule/
- BOFiP ACTU-2025-00075 : https://bofip.impots.gouv.fr/bofip/14667-PGP.html/ACTU-2025-00075
