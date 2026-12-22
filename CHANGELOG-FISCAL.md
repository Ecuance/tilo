# Journal des versions du noyau fiscal Tilo

Ce journal est **indexé sur la version du noyau fiscal** (TECH-VERS-01, LEG-VERS-01 à 03, exigences
LNE 20 et 21), distincte de la version des applications. Le périmètre fiscal et la méthode de calcul de
son empreinte sont décrits dans [docs/certification/perimetre-fiscal.md](docs/certification/perimetre-fiscal.md).

Règles :

- **toute modification du périmètre fiscal incrémente la version majeure** ; chaque entrée porte
  l'empreinte SHA-512 du périmètre de la version (`cargo run -p tilo-version --bin tilo-perimetre`) ;
- la **première entrée** fait foi : `crates/tilo-version/build.rs` y lit `NOYAU_FISCAL_VERSION` et
  l'empreinte de référence ; un binaire dont le périmètre diffère se présente en `<version>+non-publie` ;
- chaque entrée indique les exigences touchées, l'impact sur les 4 critères (inaltérabilité,
  sécurisation, conservation, archivage) et l'évaluation de la nécessité d'une nouvelle justification
  (CLAUDE.md règle 10) ;
- contrôle avant livraison : `cargo test -p tilo-version -- --ignored`.

## [4.0.0] — 2026-12-22

Empreinte du périmètre (SHA-512) : `64c4b034cc5d20cf5a96275d12a701a32d990ae2f0b807a87fcc13bd1eeeede56f15a8799275d0cf4c06b11073fecdf51e03f07fa8901eaa9dc603b49e5776a2`

Justification : `A_ETABLIR` (aucune version n'est encore certifiée). Les quatre critères sont touchés, par
des contrôles renforcés et sans affaiblissement : à couvrir par la justification initiale.

Corrections du second audit. Canon, chaînage, signatures, calculs de TVA et catalogue des codes du JET
inchangés : les enregistrements déjà scellés restent vérifiables. Un export ou une archive déjà remis peut
en revanche recevoir de `tilo-verify` un avertissement nouveau, ou une erreur si ses tentatives de paiement
sont incohérentes.

- Vérification (`tilo-fiscal`) : tentatives de paiement recoupées avec leur initiale, leurs issues et les
  règlements (`PAIEMENT_INCOHERENT` ; TECH-PAI-01, LEG-CHAMP-04) ; source citée mais absente
  (`SOURCE_CITEE_ABSENTE`, INV-INALT-10) ; type d'enregistrement inconnu (`TYPE_INCONNU`) ; contenu non
  contrôlé des factures signalé (D-FAC-01).
- Archives : avertissement si les clôtures d'une source s'arrêtent avant la fin de l'exercice, si une source
  disparaît ou si un exercice est sauté ; usage et validité du certificat d'horodatage contrôlés ; verrou
  WORM des ancrages relu (LEG-ARCH-03, F-FIS-15).
- Registre serveur (`tilo-store-pg`) : seules les deux clés liées par la genèse d'une source sont admises, à
  l'écriture et à chaque lecture ; base contrôlée au démarrage (durabilité, rôle, droits, triggers, registre
  monotone, schéma), anomalies inscrites au JET (`ANOMALIE_INTEGRITE`) ; facturation d'un ticket sérialisée
  entre chaînes serveur ; attente d'un verrou bornée ; export écrit en flux (TECH-STO-03, I-INA-02,
  I-INA-04). Migrations 0017 à 0021, 0025 et 0026.
- Vente en ligne : aucun paiement ouvert ni vente scellée hors des exercices réglés, un paiement accepté
  entre-temps étant scellé puis sa vente l'étant après le réglage (LEG-CLOT-01) ; paiement accepté relu
  jusqu'à sa vente, une commande débitée n'expire plus ; `total_affiche` facultatif, comparé et jamais
  facturé (TECH-RES-03).
- Poste (`tilo-poste-noyau`) : une source restaurée sans preuve de sa dernière tête est figée et remplacée
  par une source successeur (ADR 0002, D-INA-10, TECH-NUM-01) ; une base disparue n'est plus recréée vide ;
  Z différé (`CLOTURE_DIFFEREE`) tant qu'un paiement par carte est sans issue connue ; `SYNC_OK` cumule tous
  les lots acquittés avant le Z ; ticket marqué hors ligne dès le premier envoi échoué.
- Caisse synchronisée remplacée (MS § 7.5) : successeur enrôlé avec `SOURCE_REMPLACEE` et, si une perte est
  constatée, `PERTE_DONNEES`, dans une seule transaction ; il engage la tête connue du serveur ; une source
  remplacée n'accepte plus d'enregistrement nouveau ; la source figée transmet d'abord ce que le serveur
  n'a pas reçu.
- Prix : prix barré affiché et inscrit au ticket seulement s'il dépasse le prix demandé ; publication refusée
  si une réduction annoncée repose sur un prix de référence dépassé (LEG-CAT-11, TECH-CAT-11) ; une
  proposition fiscale n'est décidée qu'une fois.
- Enrôlement et TLS : autorité refusée si sa clé, son usage ou sa validité ne conviennent pas ; limites de
  connexion communes (LEG-SECU-01, F-SEC-08).
- Le `Cargo.toml` racine entre dans l'empreinte du périmètre (TECH-VERS-01).
- Restes connus : perpétuel de l'ancienne caisse non reporté dans le premier Z (D-EXP-11), pas de Z final d'une
  source figée (D-EXP-13), dérogations d'archive hors du manifeste (D-A15).

## [3.0.0] — 2026-12-22

Empreinte du périmètre (SHA-512) : `ef187c0b75589b60f9e37ae9061359530e30475ae0eb58ce67e751004aa1b3a8c516282b31df8a98bda2440c6eb9984d70c58974cf7707426df3cfd640ed28d6`

Justification : `A_ETABLIR` (aucune version n'est encore certifiée). Les critères **inaltérabilité** et
**sécurisation** sont touchés (nouvelle source scellée par le serveur) : à couvrir par la justification
initiale.

Vente en ligne (LEG-CHAMP-04, MS § 7.6). Canon et catalogue du JET inchangés : les enregistrements déjà
scellés restent vérifiables.

- Nouvelle crate `tilo-poste-virtuel` : chaque site vend dans sa chaîne `WEB-<site>`, avec ses propres
  clés. Tentative de paiement scellée avant l'envoi du client chez le prestataire ; ticket et état
  `PAYEE` dans la même transaction ; une commande n'a qu'un ticket ; montant payé différent : rien n'est
  scellé ; annulation par inverse exact après remboursement accepté (LEG-INALT-05).
- Clôtures du site (LEG-CLOT-01) : Z à minuit au fuseau du site, M et A en cascade, clôtures dues
  rattrapées avant toute écriture datée ; un paiement sans issue diffère le Z (`CLOTURE_DIFFEREE`).
- `tilo-store-pg` : écriture d'une source tenue par le serveur sous verrou de tête, avec les mêmes
  contrôles que le lot d'un poste (INV-INALT-02) ; enrôlement inscrit au JET de la chaîne serveur ;
  migration 0012 (sites, créneaux, commandes en ajout seul ; coordonnées des clients seules effaçables).
- Nouvelle crate `tilo-carte`, extraite de la borne : même calcul de la carte, du panier et du ticket
  pour la borne et le site. Alcool refusé en ligne.
- Ticket en ligne : original puis un duplicata, inscrits (`IMPRESSION`, `ENVOI_ELECTRONIQUE`) ; au-delà,
  refus (D-INA-06). Un paiement sans réponse du prestataire est scellé `INCONNUE` passé le délai du site,
  ce qui libère le Z ; une acceptation apprise plus tard est scellée ensuite (D-FON-16, proposée).
- Commande payée au retrait (D-FON-03 b) : le poste l'encaisse par un ticket de **sa** chaîne, sur
  réservation accordée par le serveur ; le ticket cite `COMMANDE_WEB:<id>` et rien n'est scellé sur la
  chaîne du site. Migration 0014 (non fiscale, ajout seul) : mentions, suivi, alertes, réservations.
- Annulation d'une vente en ligne demandée au back-office (LEG-INALT-02, LEG-INALT-05) : demande en ajout
  seul (migration 0016), exécutée par le serveur : remboursement idempotent, puis inverse exact au nom de
  l'auteur. Commande à payer au retrait jamais retirée : close sans écriture fiscale (D-FON-20, proposée).
- Affichage seul, calcul et canon du ticket inchangés : prix de la carte égal au prix facturé pour une
  unité, prix par quantité exposés (`prix_par_quantite`) ; ticket en ligne rendu pour l'écran (libellé du
  moyen, données de vérification en clair) ; mention selon le mode de paiement.
- Une source `WEB-<site>` n'est jamais alimentée par lot : les routes des postes la refusent.
- Planning de préparation (non fiscal, F-RES-07) : crate `tilo-preparation`, migrations 0013 et 0015, dans le
  périmètre parce que `tilo-store-pg` en dépend ; paramètres inscrits au JET serveur (`PARAM_MODIFIE`),
  sans donnée nominative.
- `tilo-referentiel` : une liste de prix `CANAL` de code `WEB` ou `WEB-…` vise la vente en ligne.
- `tilo-scellement` : reconstruction vérifiée d'une vente partagée avec le poste ; la journée d'une
  tentative de paiement sans ticket reste à clore (elle bloquait la clôture mensuelle).

## [2.0.0] — 2026-12-22

Empreinte du périmètre (SHA-512) : `c8a376acee157c16f036ba86a43faaf38bacf89b0590ae58ac595a8b3ab50b0ac104c34cc1f1c034ae330cfee94024e0dfdfdbdc662a949bc2b08ea246f365cb`

Justification : `A_ETABLIR` (aucune version n'est encore certifiée). Les critères **inaltérabilité**,
**sécurisation** et **archivage** sont touchés : à couvrir par la justification initiale.

Corrections de l'audit du 2026-12-22. Canon inchangé : les enregistrements déjà scellés restent
vérifiables, sauf anomalie réelle que les contrôles précédents ne voyaient pas.

- Contrôles (`tilo-fiscal`, `tilo-verify`) : couverture contiguë d'un Z à l'autre, M et A complètes
  (INV-CLO-02, INV-CLO-08) ; tickets recalculés depuis leur canon, formules figées par `moteur_v`
  (INV-04) ; annulation inverse exacte et retours au prorata de l'original (INV-INALT-05) ; têtes,
  reprises et manifestes déclarés par l'export lui-même sans autorité (INV-INALT-10) ; ancre
  `TILO-VERIFY-ANCRE/2` liant chaque clé à sa source ; origine de l'horodatage d'un ancrage contrôlée ;
  rétention minimale contrôlée au jour près (LEG-CONS-01).
- Ingestion : contenu de chaque enregistrement décodé strictement et clôtures J/M/A recalculées avant
  acceptation (CL § 9) ; accusé jamais signé sur un hash seulement déclaré (INV-INALT-01) ; refus répétés
  inscrits une seule fois au JET (TECH-JET-01).
- Bases : `TRUNCATE` interdit sur chaque partition, aucun ajout tardif à un enregistrement scellé
  (LEG-INALT-01, migration 0009) ; poste : `recursive_triggers` et authorizer SQLite.
- Clés privées en 0600, contrôlées à la lecture ; certificats de poste de 13 mois, renouvelables et
  révocables (LEG-SECU-01).
- Poste : table `encaissement` (migration locale 2, hors canon) ; plancher de restauration conservé hors
  de la base (TECH-NUM-01) ; tentatives carte sans issue bloquantes et crédit relié à la correction
  (F-PAI-04) ; publication de référentiel antérieure refusée ; PIN comptés et temporisés (F-SEC-02).
- Factures : mention légale d'exonération reprise du ticket (champ optionnel `mention` ; canon inchangé
  sans mention ; LEG-EINV-05) ; date d'émission au fuseau de l'établissement ; projection
  `fiscal.ticket_correction` (migration 0011).
- Retours partiels : réductions plafonnées quand leurs arrondis dépassent le brut ou le net restant
  (F-COR-02, INV-INALT-06) ; autres résultats inchangés.
- Référentiel : portée future d'une liste ou d'une promotion appliquée à sa date ; prix de référence sur
  30 jours indépendant du territoire (LEG-CAT-11).
- Archivage : complétude des sources et origine de la TSA exigées, dérogations motivées au JET ;
  publication après inscription ; dépôts WORM reprenables ; échec de ré-horodatage isolé par archive.
- Accès au back-office inscrits au JET de la chaîne serveur (TECH-JET-01) ; commandes de borne
  idempotentes (migration 0010, non fiscale).

## [1.0.0] — 2026-12-21

Empreinte du périmètre (SHA-512) : `58a005acd481549e3ad5976c1bf808eb14c492b7492ad3e511d662308586ddd470dc0947e08f8d0de50d3a13caed13b88f2c3448ad40c4e0fbb268a2fba9cb0f`

Justification : `A_ETABLIR` (certificat visé : LNE, ADR 0003, D-CERT-01 et D-CERT-02 ; aucune version
n'est encore certifiée).

Première version identifiée du noyau fiscal (`canon_v = 1` non figé, `CANON_V_FIGE = false`).

- Périmètre fiscal isolé et listé (TECH-VERS-01, LNE 20) : crates `tilo-fiscal`, `tilo-domain`,
  `tilo-scellement`, `tilo-referentiel`, `tilo-store-pg` (migrations incluses), `tilo-store-local`,
  `tilo-sync`, `tilo-api-types`, `tilo-tls`, `tilo-enrolement`, `tilo-archivage`, `tilo-facturation`, `tilo-poste-noyau`, `tilo-peripheriques`,
  `tilo-version`, `tools/tilo-verify`, `rust-toolchain.toml` et entrées de `Cargo.lock`.
- Frontières des crates assainies : transport TLS extrait dans `tilo-tls`, enrôlement des postes dans
  `tilo-enrolement` (PKI de démonstration `pki-dev` hors des binaires livrés), `aws-lc-rs` optionnel dans
  `tilo-fiscal` (`tilo-verify` vérifie avec RustCrypto seul, implémentation indépendante de la production),
  `Cargo.lock` propre au sous-workspace `tilo-fiscal` + `tilo-verify` embarqué dans l'archive (D-A09),
  en-têtes SPDX sur chaque fichier source.
- Paniers toujours calculables : toute opération qui rendrait la remise de ticket incalculable est
  refusée et annulée (rejeu fidèle des paniers en attente, F-ENC-09, TECH-STO-05) ; calcul des
  totaux inchangé.
- Empreinte SHA-512 reproductible du périmètre calculée à la compilation (`tilo-version`, LNE 21).
- JET `VERSION_LOGICIEL` (INV-INALT-14) : `empreinte_version_majeure` = empreinte du périmètre,
  `perimetre_fiscal_modifie` calculé par comparaison avec la dernière `VERSION_LOGICIEL` de la chaîne,
  nouveau détail facultatif `version_noyau_fiscal`, `justification_ref` lu de la compilation
  (`TILO_JUSTIFICATION_REF`) ou de la configuration du poste ; code autorisé dans la chaîne `SRV-A`.
- Version logicielle des chaînes serveur : version de livraison commune à tous les binaires serveur
  (D-STO-18), qui supprime l'alternance de `VERSION_LOGICIEL` entre serveur, back-office et MCP.
- Paiement par carte intégré (D-INT-01, TECH-PAI-01) : type scellé `PAIEMENT_TENTATIVE` (tentative
  scellée avant l'envoi au TPE, issue ensuite), reprise sans double débit, contrôle
  `PAIEMENT_INCOHERENT` de `tilo-verify`, crate `tilo-tpe` au périmètre ; aucune donnée de carte
  sensible conservée. Critères touchés : **inaltérabilité** et **sécurisation**.
- Restauration (F-RES-01 à 07) : plan de salle, bons de préparation différentiels, partage
  d'addition au centime, migration `0007_restauration` en ajout seul ; aucun critère touché.
- Exploitation du poste : sauvegardes vérifiées et restauration bornée par le dernier accusé
  serveur (JET `RESTAURATION`), `HEURE_CORRIGEE`, vérification d'intégrité périodique,
  ancrage externe des têtes de chaîne (RFC 3161, WORM) et `tilo-verify export --ancrage`,
  heure d'été UE pour la coupure journalière. Critères touchés : **inaltérabilité** et **archivage**.
- Détection de changement du périmètre (`tilo-version/build.rs`) : `rerun-if-changed` limité aux
  chemins existants ; calcul de l'empreinte inchangé. Aucun critère touché.
- Chronologie des chaînes (TECH-HORO-01, INV-INALT-09) : toute écriture antidatée au-delà de la
  tolérance de la politique est refusée au poste (`HORLOGE_RECULEE`, JET `HORLOGE_ANOMALIE`,
  blocage jusqu'au retour de l'horloge, aucune date corrigée), rejetée et mise en quarantaine à
  l'ingestion serveur, signalée par `tilo-verify` sur tous les types d'enregistrement. Critères
  touchés : **inaltérabilité** et **sécurisation**.
- Portée d'établissements des articles (D-CAT-31) : champ `etablissements` de la version d'article
  dans le canon `REF_VERSION` (omis quand il est vide : canons existants inchangés), règle normative
  unique `tilo_referentiel::modele::portee_vise`, jeu publié d'un établissement sans les articles
  réservés ailleurs, migration `0006_portee_articles.sql` (table dérivée en ajout seul). Critère
  touché : **sécurisation** (contenu du référentiel signé par `REFERENTIEL_PUBLIE`) ; aucun changement
  de chaînage, de signature, de canon des tickets ni de format d'archive.

- Factures sur demande et e-reporting B2C (F-DOC-01 à F-DOC-03, F-INT-03 ; LEG-EINV-05 à 10,
  TECH-EINV-02 à 04) : nouvelle crate `tilo-facturation` (canon `FACTURE` v1 : facture liée à des
  tickets par leur empreinte, montants recopiés sans recalcul, cadre « TVA déjà collectée » B7 / S7 ;
  avoir total qui référence l'originale ; XML CII EN 16931 et PDF ; lot pivot d'e-reporting rapproché
  exactement des Z journaliers), scellée dans la chaîne serveur `SRV-<etab>` (série `FACTURE`
  continue, miroir JET `CONTRE_PASSATION` de l'avoir), migration `0007_facturation.sql`
  (projections en ajout seul, un ticket sur une seule facture non annulée, fiche client versionnée),
  date d'émission projetée en date métier. Critères touchés : **inaltérabilité** et **sécurisation**
  (nouvel enregistrement fiscal chaîné et doublement signé) et **archivage** (les factures figurent
  dans les exports et archives, vérifiés par `tilo-verify`) ; canon des tickets, chaînage,
  signatures et format d'archive inchangés ; `tilo-fiscal` inchangé.

Critères touchés : **sécurisation** (contenu de l'événement JET `VERSION_LOGICIEL`, version inscrite
dans chaque enregistrement des chaînes serveur) et **archivage** (ces enregistrements figurent dans les
archives et les exports). Aucun changement de chaînage, de signature ni de format d'archive.
