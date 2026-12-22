# Registre unique des décisions ouvertes

- **Date** : 2026-12-18 (révision du 2026-12-18 : intégration du modèle de données métier et du catalogue des fonctionnalités, arbitrages, recalcul des lots, dossier du lot 1 ; révision du 2026-12-19 : intégration des décisions D-CAT et D-REF ; voir § 8). **Statut du registre** : vivant, mis à jour à chaque décision.
- **Rôle** : rassembler en un seul endroit **toutes** les décisions encore à trancher par l'utilisateur, aujourd'hui dispersées dans les documents de conception, les études et le document légal. Ce registre ne remplace pas ces documents : il les indexe, fusionne les doublons et propose un ordre de traitement.
- **Sources lues** : [CLAUDE.md](../CLAUDE.md) ; [ADR 0001](adr/0001-cryptographie-post-quantique.md) ; [modele-stockage.md](conception/modele-stockage.md) (MS § 14.3, décisions D-01 à D-17) ; [clotures-grands-totaux.md](conception/clotures-grands-totaux.md) (CL § 18.3, D-CLO-*) ; [archivage.md](conception/archivage.md) (AR § 21.3, D-A*) ; [inalterabilite-jet.md](conception/inalterabilite-jet.md) (IN § 12.3, D-INA-*) ; [etude-stack-ihm.md](etudes/etude-stack-ihm.md) ; [etude-stockage.md](etudes/etude-stockage.md) ; [obligations-caisse.md](legal/obligations-caisse.md) (OC § 8.2, § 11) ; [ADR 0002](adr/0002-allocation-sequences-et-verrous.md) ; [modele-donnees-metier.md](conception/modele-donnees-metier.md) (MET § 8.1 D-MET-01 à 23, § 8.2 MV-01 à 14, § 8.3) ; [fonctionnalites.md](specifications/fonctionnalites.md) (FON § 7.1 D-FON-01 à 15, § 7.2 VF-01 à 11) ; [schema-catalogue-prix.md](conception/schema-catalogue-prix.md) (CAT § 12, D-CAT-01 à 30) ; [schema-referentiel.md](conception/schema-referentiel.md) (REF § 12, D-REF-01 à 17) ; [contraintes-catalogue-prix.md](etudes/contraintes-catalogue-prix.md) (§ 11.1).
- **Abréviations** : MS = modele-stockage, CL = clotures-grands-totaux, AR = archivage, IN = inalterabilite-jet, OC = obligations-caisse, IHM = etude-stack-ihm, MET = modele-donnees-metier, FON = fonctionnalites, ADR 0002 = allocation-sequences-et-verrous, CAT = schema-catalogue-prix, REF = schema-referentiel. Impact : **C** conformité, **S** sécurité, **€** coût, **P** planning.

> Les documents de conception sont édités en parallèle par d'autres travaux : les numéros de section cités sont ceux du 2026-12-18. En cas d'écart, le document source fait foi.

---

## 1. Mode d'emploi

### 1.1 Statuts

| Statut | Signification | Qui le pose |
|---|---|---|
| **ouverte** | la question est posée ; une option par défaut est recommandée, mais rien n'est acté | rédacteur du document source |
| **proposée** | une option est formellement soumise à l'utilisateur, avec ses conséquences (souvent : rédaction de l'ADR ou de la PR en brouillon) | équipe projet |
| **tranchée** | l'utilisateur a choisi ; le choix est reporté (voir § 1.2) et la ligne du registre garde la trace (date, option, référence) | utilisateur |

Une ligne du § 2 est **ouverte** tant que sa colonne « Défaut recommandé » ne porte pas « **Tranché le … : option …** » ; les compteurs à jour sont en tête du § 2. Une décision ouverte peut être **utilisée provisoirement avec son option par défaut** pour avancer le code, à condition que ce choix reste réversible (paramètre, canon non figé). Ce n'est pas le cas des décisions qui figent un format (`canon_v = 1`, `code_v = 1`, `FR-TILO-ARCHIVE/1`) : elles doivent être **tranchées avant le gel**.

### 1.2 Comment trancher

1. L'utilisateur choisit une option (ou valide l'option par défaut) ; la date et l'option sont inscrites dans la colonne « Défaut recommandé » remplacée par « **Tranché le … : option …** ».
2. Le choix est reporté **à un seul endroit faisant foi** :
   - **décision d'architecture** (structure, cryptographie, licences, plateforme, allocation des compteurs, certification) → **nouvel ADR** dans `docs/adr/` (ou amendement d'un ADR existant), puis renvoi depuis le document source ;
   - **paramètre ou détail de conception** (seuils, valeurs par défaut, format d'affichage) → **report dans le document source** (la ligne de sa table « Décisions ouvertes » passe en « tranchée », le texte `[décision …]` est remplacé par la règle).
3. Si la décision touche le périmètre fiscal (inaltérabilité, sécurisation, conservation, archivage) : évaluer la nécessité d'une nouvelle justification (CLAUDE.md règle 10) et, pour la cryptographie, l'événement JET `CRYPTO_POLITIQUE` (ADR 0001 règle 5).
4. Les décisions dépendantes (colonne « Dépendances ») sont réexaminées.

### 1.3 Identifiants

Les identifiants d'origine sont conservés (D-CLO-xx, D-Axx, D-INA-xx). Les décisions de MS § 14.3, numérotées D-01 à D-17, reçoivent l'identifiant **D-STO-xx** (même numéro : D-04 → D-STO-04). Nouveaux identifiants créés par ce registre : **D-IHM-xx** (étude IHM), **D-CERT-xx** (justification fiscale), **D-TPE-xx** (terminal de paiement), **D-ARB-xx** (arbitrage d'une incohérence entre documents, révision du 2026-12-18). Les identifiants **D-MET-xx** (MET § 8.1) et **D-FON-xx** (FON § 7.1) sont conservés tels quels ; les points à vérifier MV-xx et VF-xx reçoivent un numéro **V-xx** (ancien identifiant entre parenthèses, § 5). Les identifiants **D-CAT-xx** (CAT § 12) et **D-REF-xx** (REF § 12) sont conservés tels quels (révision du 2026-12-19). Dans les autres documents, l'ancien identifiant reste valable.

---

## 2. Tableau de synthèse

Compteurs **générés** à partir des tables ci-dessous par `bun scripts/compter-decisions.mjs --ecrire` (contrôle : `--verifier`) ; l'historique des révisions est au § 8. Colonne « Bloquant noyau » : bloquant pour initialiser le workspace et coder `tilo-domain` / `tilo-fiscal` (y compris les canons qu'ils sérialisent). Le lot 1, tranché le 2026-12-18 (§ 6), a été **rouvert** le 2026-12-19 par des décisions D-CAT / D-REF qui touchent le canon `TICKET`, le catalogue JET ou les calculs de `tilo-domain`. Le décideur d'une décision tranchée est l'**utilisateur**, ou l'assistant sur **délégation** explicite de l'utilisateur (mention « *(délégation)* » dans la ligne).

<!-- compteurs:debut (généré par bun scripts/compter-decisions.mjs --ecrire, ne pas éditer) -->

| Compteur | Total | Lot 1 | Lot 2 | Lot 3 |
|---|---|---|---|---|
| Décisions du registre (§ 2.1 et § 2.4, après fusion des doublons) | **193** | 42 | 99 | 52 |
| dont tranchées | **49** | 28 | 20 | 1 |
| dont **ouvertes** | **144** | 14 | 79 | 51 |
| Décisions de MS déjà tranchées (§ 2.2, hors lot) | 2 | — | — | — |

| Décideur des décisions tranchées | Nombre | Décisions |
|---|---|---|
| utilisateur | 22 | D-CERT-04, D-STO-06, D-STO-09, D-STO-13, D-INA-01, D-INA-10, D-CLO-05, D-CLO-06, D-CLO-10, D-IHM-01, D-IHM-02, D-IHM-03, D-IHM-04, D-MET-02, D-MET-04, D-MET-09, D-MET-14, D-MET-21, D-ARB-01, D-ARB-02, D-REF-06, D-MCP-02 |
| délégation IA (assistant, sur délégation explicite de l'utilisateur) | 27 | D-CERT-01, D-CERT-02, D-CERT-03, D-STO-18, D-INA-02, D-INA-04, D-INA-12, D-CLO-04, D-CLO-08, D-MET-03, D-MET-05, D-MET-06, D-MET-10, D-CAT-31, D-INT-01, D-BOR-01, D-BOR-02, D-BOR-04, D-BOR-07, D-RES-01, D-RES-02, D-RES-03, D-RES-04, D-RES-05, D-FAC-02, D-FAC-07, D-FAC-08 |

<!-- compteurs:fin -->

### 2.1 Décisions ouvertes

| ID | Domaine | Intitulé | Options | Défaut recommandé | Impact | Bloquant noyau | Lot | Dépendances | Source |
|---|---|---|---|---|---|---|---|---|---|
| D-CERT-01 *(= D-STO-14)* | Certification | Voie de justification fiscale | a) certificat d'un organisme accrédité ; b) attestation individuelle éditeur (BOI-LETTRE-000242) | **Tranché le 2026-12-18 : a) certificat d'un organisme accrédité (l'attestation, rétablie par la loi n° 2026-103 art. 125, reste juridiquement instable : L. 80 O et 1770 duodecies ne visent que le certificat)** *(délégation)* | C, €, P | oui (gel `canon_v = 1`) | 1 | D-CERT-04 | [OC § 8.2](legal/obligations-caisse.md), [MS § 14.3](conception/modele-stockage.md) |
| D-CERT-02 | Certification | Organisme certificateur | a) LNE / BYCYB (référentiel v1.8 public) ; b) NF525 (Infocert / AFNOR, référentiel remis après inscription) | **Tranché le 2026-12-18 : a) LNE / BYCYB, à confirmer sur devis ; NF525 seulement si un client l'exige** *(délégation)* | C, €, P | oui (gel `canon_v = 1`, `code_v = 1`, `FR-TILO-ARCHIVE/1`) | 1 | D-CERT-01 | [OC § 6](legal/obligations-caisse.md), MS R1, CL RC-4, IN RI-4, AR R-A13 |
| D-CERT-03 | Certification | Calendrier d'engagement avec l'organisme | a) inscription immédiate pour obtenir le référentiel et un pré-audit ; b) après le MVP | **Tranché le 2026-12-18 : a) inscription immédiate pour obtenir le référentiel avant le gel des canons** *(délégation)* | P, € | oui | 1 | D-CERT-02 | MS § 14.1 R1, CL § 18.1 RC-4 |
| D-CERT-04 | Certification | Modèle de diffusion du logiciel | a) édité et vendu à des tiers (SaaS / licence) ; b) usage interne d'un assujetti | **Tranché le 2026-12-18 : a) logiciel édité et vendu à des tiers (licence ou SaaS multi-client)** | C, € | oui (cadre) | 1 | — | [OC § 8.1](legal/obligations-caisse.md) |
| D-CERT-05 | Certification | Code hors du périmètre fiscal qui décide de paramètres ou d'écritures (perimetre-fiscal.md § 2.2) | a) l'inclure dans l'empreinte ; b) déplacer la logique dans `tilo-poste-noyau` et `tilo-poste-virtuel` ; c) garder l'exclusion documentée | **c)** en attendant l'avis du certificateur, **b)** avant la certification | C | non | 3 | D-CERT-02 | [perimetre-fiscal.md](certification/perimetre-fiscal.md) |
| D-STO-01 *(D-01)* | Stockage | Isolation multi-assujetti | a) une base PostgreSQL par assujetti ; b) base partagée + schémas ; c) base partagée + RLS | **a) une base par assujetti** (purge, cumuls séparés LNE exig. 7) | C, S, € | non | 2 | D-CERT-04 ; ← D-A14 | MS § 2, [MS § 14.3](conception/modele-stockage.md) |
| D-STO-02 *(D-02)* | Clés / PKI | Opérateur des AC | a) éditeur (SaaS) ; b) assujetti, AC dans HSM local, racines éditeur (sur site) | **a) en SaaS, b) sur site** | S, C | non | 2 | D-CERT-04, D-STO-04 | MS § 5, [MS § 14.3](conception/modele-stockage.md) |
| D-STO-03 *(D-03)* | Clés / PKI | Arc OID privé (EKU « scellement fiscal ») | a) arc d'entreprise IANA PEN ; b) arc d'un tiers | **a) IANA PEN** (gratuit, délai de quelques semaines) | P | non | 2 | — | MS § 5, [MS § 14.3](conception/modele-stockage.md) |
| D-STO-04 *(D-04)* | Clés / PKI | HSM serveur et repli | a) HSM PKCS#11 3.2 avec `CKM_ML_DSA` ; b) repli : graine ML-DSA chiffrée sous KEK du HSM, processus isolé | **a**, avec **b** documenté tant que le micrologiciel ML-DSA manque | S, € | non (SoftHSM en dev) | 3 | D-STO-06 | MS R4, [MS § 14.3](conception/modele-stockage.md) |
| D-STO-05 *(D-05)* | Synchronisation | Seuils hors ligne | alerte 15 min / 24 h ; blocage du Z local > 72 h sans Z imprimé ; variantes par métier (marchés, foires) | **valeurs proposées**, paramètres fiscaux versionnés | C, exploitation | non | 2 | lié D-CLO-07, D-INA-06 | MS § 7, [MS § 14.3](conception/modele-stockage.md) |
| D-STO-06 *(D-06)* | Cryptographie | Bibliothèque crypto de production | a) `aws-lc-rs` en signature + vérification différentielle RustCrypto ; b) 100 % Rust (`ml-dsa` / `fips204`, non audités) | **Tranché le 2026-12-18 : a) `aws-lc-rs` en signature + vérification différentielle RustCrypto (déjà en place dans `tilo-fiscal`)** | S, C, build | **oui** (dépendances de `tilo-fiscal`, `deny.toml`) | 1 | ← D-A06, D-STO-04 | MS § 12.5, [MS § 14.3](conception/modele-stockage.md) |
| D-STO-07 *(D-07)* *(+ D-A07)* | Horodatage | Prestataire(s) TSA et indisponibilité | a) deux TSA qualifiées eIDAS acceptant SHA-512 ; b) une TSA ; indisponibilité : attendre / archiver sans jeton | **deux TSA** ; **aucune archive sans jeton** (attendre + TSA de repli) | C, S, € | non | 3 | ← D-CLO-13 | MS § 10, [MS § 14.3](conception/modele-stockage.md), [AR § 21.3](conception/archivage.md) |
| D-STO-08 *(D-08)* | Archivage | Installation sans cloud : support WORM | a) supports WORM hors ligne + copie chez un tiers ; b) NAS WORM ; c) interdit (cloud obligatoire) | **a)** | C, € | non | 3 | D-A12 | MS § 10.3, AR § 12.5, [MS § 14.3](conception/modele-stockage.md) |
| D-STO-09 *(D-09)* | Données / RGPD | Nom de l'opérateur sur les tickets et dans le canon | a) nom d'affichage court (prénom ou code) ; b) nom complet ; c) code seul | **Tranché le 2026-12-18 : a) nom d'affichage court + identifiant technique de l'opérateur** | C (RGPD) | **oui** (champ du canon `TICKET`) | 1 | — | MS § 3.4, [MS § 14.3](conception/modele-stockage.md) |
| D-STO-10 *(D-10)* | Gouvernance | Double validation (paramètres fiscaux, purge) | a) deux personnes habilitées distinctes ; b) une personne + JET | **a)** | C, S | non | 2 | — | MS § 4, § 10.4, [MS § 14.3](conception/modele-stockage.md) |
| D-STO-11 *(D-11)* | Poste | Rétention locale du poste et réserve disque | 13 mois ; réserve 500 Mo + lest 256 Mo | **valeurs proposées** | exploitation | non | 2 | — | MS § 6, [MS § 14.3](conception/modele-stockage.md) |
| D-STO-12 *(D-12)* | Mode formation | Mode école : tiroir, synchronisation *(conservation : remplacée par D-CLO-09)* | tiroir désactivé ; sync facultative | **tiroir désactivé, sync facultative** | C | non | 2 | D-CLO-09, D-CLO-10 | MS § 9, [MS § 14.3](conception/modele-stockage.md) |
| D-STO-13 *(D-13)* | Licences | Licence de `tilo-verify` et du projet | a) Apache-2.0 OR MIT ; b) Apache-2.0 seul ; c) projet propriétaire + `tilo-verify` libre | **Tranché le 2026-12-18 : `tilo-verify` (ex-`caisse-verify`) sous Apache-2.0 OR MIT ; reste du projet : c) propriétaire (suite de D-CERT-04 a)** | €, C | **oui** (`Cargo.toml`, `deny.toml`, en-têtes) | 1 | ← D-A09 | MS § 10.6, [MS § 14.3](conception/modele-stockage.md) |
| D-STO-16 *(D-16)* | Plateforme | Système d'exploitation des postes | a) Linux (accès TPM via `tss-esapi`) ; b) Windows (CNG / Platform Crypto Provider, à qualifier) ; c) les deux | **Linux privilégié**, Windows à qualifier | S, €, P | non | 2 | ↔ D-IHM-01, D-IHM-02, D-INA-15 | MS § 5.4, [MS § 14.3](conception/modele-stockage.md) |
| D-STO-18 | Stockage / versions | Écrivains multiples d'une chaîne serveur et alternance de `VERSION_LOGICIEL` (INV-INALT-14) | a) une source par binaire (`SRV-<etab>-BO`, `SRV-<etab>-MCP`…) ; b) écriture par l'API du serveur de synchronisation ; c) version de livraison commune `<semver>+<empreinte du périmètre fiscal>` pour tous les binaires serveur | **Tranché le 2026-12-21 : c)** *(délégation)* : a) exige une paire de clés par source (`fiscal.cle_source.key_id` clé primaire), l'élargissement de la confiance des postes au-delà de `SRV-<etab>` (accusés, `verifier_publication`) et casserait la chaîne unique des archives de `SRV-A` (`archive_precedente`) ; b) est reportée (V1, quand le back-office passera par l'API) ; le SHA-512 propre du binaire reste dans `build_hash_sha512` | S, C | non | 2 | TECH-VERS-01, D-INA-02 | [MS § 3.2](conception/modele-stockage.md), [perimetre-fiscal.md](certification/perimetre-fiscal.md) |
| D-INA-01 | Inaltérabilité | Allocation des compteurs serveur | a) registre monotone `tete_chaine` + `SELECT … FOR UPDATE` ; b) verrou consultatif + `SERIALIZABLE` (MS initial) | **Tranché le 2026-12-18 : a) registre monotone + `SELECT … FOR UPDATE` ; ADR 0002 accepté** | C, S | **oui** (trait `FiscalTx`, transaction d'allocation) | 1 | — | IN § 5.5, [IN § 12.3](conception/inalterabilite-jet.md) |
| D-INA-02 | JET | JET « miroirs » des actions sensibles déjà représentées par un enregistrement métier | a) oui (liste IN § 6.3) ; b) non | **Tranché le 2026-12-18 : a) JET miroirs obligatoires** *(délégation)* | C | **oui** (catalogue `code_v = 1`) | 1 | D-CERT-02 | IN § 6.3, [IN § 12.3](conception/inalterabilite-jet.md) |
| D-INA-03 | Poste | `PRAGMA locking_mode = EXCLUSIVE` sur SQLite | a) oui, sauvegarde par l'API SQLite dans le processus ; b) non | **a)** | S, exploitation | non | 2 | — | IN § 3.10, [IN § 12.3](conception/inalterabilite-jet.md) |
| D-INA-04 | Contre-passation | Retour sans ticket d'origine | a) interdit au MVP ; b) autorisé avec nature distincte et responsable | **Tranché le 2026-12-18 : a) retour sans ticket d'origine interdit au MVP** *(délégation)* | C | **oui** (typestate, natures du canon) | 1 | — | IN § 4.2, [IN § 12.3](conception/inalterabilite-jet.md) |
| D-INA-05 | Contre-passation | Délai commercial de retour | 30 jours (paramètre non fiscal), au-delà responsable | **30 jours** | métier | non | 2 | — | [IN § 12.3](conception/inalterabilite-jet.md) |
| D-INA-06 | Paramètres | Seuils fiscaux versionnés | remise > 20 % ; correction > 150 € TTC ou hors journée ; > 5 tiroirs sans vente / session ; 5 échecs de connexion ; écart de caisse > 10 € ; responsable dès le 2ᵉ duplicata | **valeurs proposées** ; les seuils de remise et de mouvement d'espèces ne sont **pas encore appliqués** par le poste (F-ENC-08, F-SES-02) | C, exploitation | non | 2 | lié D-STO-05 | IN § 6.3, [IN § 12.3](conception/inalterabilite-jet.md) |
| D-INA-07 | Justificatifs | Duplicata émis par une autre source ; nouvelle tentative après échec physique | autorisé, rang par source émettrice ; nouvelle tentative = nouveau rang | **proposition** | C | non | 2 | — | IN § 10.7, [IN § 12.3](conception/inalterabilite-jet.md) |
| D-INA-08 | Cryptographie | Dérivation des secrets d'authentification | a) Argon2id (RFC 9106) ; b) PBKDF2-HMAC-SHA-512 | **a)** par **addendum à l'ADR 0001** | S | non | 2 | ADR 0001 | IN § 2.4, [IN § 12.3](conception/inalterabilite-jet.md) |
| D-INA-09 | JET | Agrégation de `SYNC_OK` et des échecs de connexion du back-office | `SYNC_OK` : 1 par heure et par source + 1 à chaque Z ; `ECHEC_CONNEXION` : échecs 1 à 5, puis 10, 20, 40… (une seule série pour les identifiants inconnus) | **proposition** | volume | non | 2 | — | [IN § 12.3](conception/inalterabilite-jet.md) |
| D-INA-10 | Numérotation | Format des numéros ; préfixe d'une source successeur | 8 chiffres minimum ; suffixe de génération (`P03` → `P03B`) | **Tranché le 2026-12-18 : 8 chiffres minimum + suffixe de génération (`P03` → `P03B`)** | C | **oui** (newtypes `NumDoc`, `Seq` de `tilo-domain`) | 1 | D-CLO-10 | IN § 5.3, [IN § 12.3](conception/inalterabilite-jet.md) |
| D-INA-11 | Contre-passation | Retour excédentaire inter-sources | a) alerte serveur ; b) quarantaine | **a)** | métier | non | 2 | — | [IN § 12.3](conception/inalterabilite-jet.md) |
| D-INA-12 | JET | Suppressions de lignes d'un panier jamais présenté | agrégées dans la transaction du ticket ou de l'abandon ; immédiates après justificatif provisoire | **Tranché le 2026-12-18 : agrégation dans le ticket ou l'abandon (réversible)** *(délégation)* | C | **oui** (canon `TICKET`, `VENTE_ABANDONNEE`) | 1 | D-CERT-02 | IN § 4.1, [IN § 12.3](conception/inalterabilite-jet.md) |
| D-INA-13 | Sécurité BDD | RLS pour la confidentialité par établissement | optionnelle, désactivée au MVP | **désactivée au MVP** | S | non | 3 | D-STO-01 | IN § 3.5, [IN § 12.3](conception/inalterabilite-jet.md) |
| D-INA-14 | JET | Vue ou alias `audit_events` | a) non ; b) vue de compatibilité | **a) non** | — | non | 2 | — | IN § 0.2, [IN § 12.3](conception/inalterabilite-jet.md) |
| D-INA-15 | Clés | Fréquence d'incrément du compteur TPM NV anti-retour | à chaque Z, à chaque ACK serveur, au plus tous les 100 enregistrements | **proposition** (sous réserve de l'endurance NV) | S | non | 2 | D-STO-16 | IN § 10.6, MS § 5.4.3, [IN § 12.3](conception/inalterabilite-jet.md) |
| D-CLO-01 | Clôtures | Heure du Z automatique par défaut | = heure de coupure ; Z auto activé par défaut | **proposition** | C | non | 2 | — | CL § 5, [CL § 18.3](conception/clotures-grands-totaux.md) |
| D-CLO-02 | Clôtures | Échéance de la clôture journalière d'établissement | J+1 12:00 locale | **proposition** | C | non | 2 | D-STO-05 | CL § 4.3, [CL § 18.3](conception/clotures-grands-totaux.md) |
| D-CLO-03 | Clôtures | Z de secours au démarrage | automatique si aucune session ouverte ; sinon confirmation par un opérateur habilité | **proposition** | C | non | 2 | — | CL § 5.3, [CL § 18.3](conception/clotures-grands-totaux.md) |
| D-CLO-04 | Totaux | Lignes « hors chiffre d'affaires » (`regime`) | champ présent dès `canon_v = 1`, seule valeur `CA` autorisée tant que non validé par l'expert-comptable | **Tranché le 2026-12-18 : a) champ `regime` dès v1, seule valeur `CA` autorisée** *(délégation)* | C | **oui** (canon) | 1 | expert-comptable | CL § 3.5, [CL § 18.3](conception/clotures-grands-totaux.md) |
| D-CLO-05 | Contre-passation | Nature de ticket dédiée (CA nul) à la correction de moyen de paiement *(libellé initial « type `CORRECTION_REGLEMENT` » : voir D-ARB-01)* | a) non au MVP (annulation + ré-émission, avec `type_correction = CORRECTION_REGLEMENT`) ; b) oui | **Tranché le 2026-12-18 : a) pas de nature dédiée au MVP (annulation + ré-émission)** | C | **oui** (énumération des natures) | 1 | D-INA-04, D-ARB-01 | CL § 3.2, [CL § 18.3](conception/clotures-grands-totaux.md) |
| D-CLO-06 | Totaux | Arrondi de caisse | a) non (France) ; b) oui | **Tranché le 2026-12-18 : a) pas d'arrondi de caisse** | C | **oui** (`tilo-domain`) | 1 | — | CL § 3.3, [CL § 18.3](conception/clotures-grands-totaux.md) |
| D-CLO-07 | Horloge | Seuil de blocage pour dérive d'horloge hors ligne | blocage de l'ouverture de session au-delà de 10 min d'écart avec la dernière heure serveur connue corrigée | **10 min** | C, exploitation | non | 2 | lié D-STO-05 | CL § 5.3, IN, [CL § 18.3](conception/clotures-grands-totaux.md) |
| D-CLO-08 | Clôtures | Exercices à fin en milieu de mois ou > 12 mois | refus des fins en milieu de mois ; archive d'exercice jusqu'à 24 mois | **Tranché le 2026-12-18 : proposition CL § 4.5 : fin de mois obligatoire, exercice ≤ 24 mois (C. com. L123-12 : premier exercice au plus 24 mois)** *(délégation)* | C | **oui** (calendrier fiscal de `tilo-fiscal`) | 1 | — | CL § 4.5, [CL § 18.3](conception/clotures-grands-totaux.md) |
| D-CLO-09 *(remplace D-STO-12 conservation)* | Mode formation | Conservation des données formation | a) 10 ans, archives séparées ; b) 1 an (D-12 initial) | **a) 10 ans** | C | non | 2 | D-STO-12 | CL § 12.4, [CL § 18.3](conception/clotures-grands-totaux.md) |
| D-CLO-10 | Mode formation | Préfixe des sources formation | a) `F-` ; b) `E-` (MS initial) | **Tranché le 2026-12-18 : a) préfixe `F-`** | C | **oui** (identifiants de source) | 1 | D-INA-10 | CL § 12, [CL § 18.3](conception/clotures-grands-totaux.md) |
| D-CLO-11 | Clôtures | Impression du Z | imprimé par défaut, désactivable au profit de l'affichage et de l'envoi électronique tracés | **proposition** | C | non | 2 | — | CL § 10, [CL § 18.3](conception/clotures-grands-totaux.md) |
| D-CLO-12 *(= D-A05)* | Archivage | Fichier compagnon `.sha256` pour un contrôleur | a) non par défaut ; à la demande, hors archive scellée, « informatif, non probant », dérogation écrite ; b) jamais | **a)**, après amendement de l'ADR 0001 | C, crypto | non | 3 | ADR 0001 | CL § 1, AR § 9.6, [CL § 18.3](conception/clotures-grands-totaux.md), [AR § 21.3](conception/archivage.md) |
| D-CLO-13 | Horodatage | Jeton RFC 3161 dédié pour les clôtures d'exercice | a) oui ; b) non | **a)** | C | non | 3 | D-STO-07 | CL § 9, [CL § 18.3](conception/clotures-grands-totaux.md) |
| D-CLO-14 | Clôtures | Clôture hebdomadaire | a) non (X hebdomadaire) ; b) oui | **a)** | — | non | 2 | — | [CL § 18.3](conception/clotures-grands-totaux.md) |
| D-A01 | Archivage | Écrivain ZIP | a) écrivain interne STORED + ZIP64 ; b) crate `zip` en écriture | **a)** (`zip` en lecture et test) | C (déterminisme) | non | 3 | D-A02 | AR § 7, [AR § 21.3](conception/archivage.md) |
| D-A02 | Archivage | Compression | a) aucune (STORED) ; b) DEFLATE vendorisé et figé (profils C / D) | **a)** | € | non | 3 | D-A12 | AR § 7.2, [AR § 21.3](conception/archivage.md) |
| D-A03 | Archivage | BOM UTF-8 dans les CSV | oui / non | **oui** | lisibilité | non | 3 | — | AR § 5.3, [AR § 21.3](conception/archivage.md) |
| D-A04 | Archivage | Neutralisation des formules CSV | oui (apostrophe, documentée) / non | **oui** | S | non | 3 | — | AR § 5.3, [AR § 21.3](conception/archivage.md) |
| D-A06 | Archivage | Compagnons CMS `.p7s` | oui si OpenSSL / crate `cms` gèrent ML-DSA en CMS ; non | **oui sous réserve** | C (vérification indépendante) | non | 3 | D-STO-06 | AR § 9.3, [AR § 21.3](conception/archivage.md) |
| D-A08 | Archivage | Copie WORM des exports de contrôle remis | oui / non | **oui** (`CONTROLE`, `RESTITUTION`) | C | non | 3 | — | AR § 3, [AR § 21.3](conception/archivage.md) |
| D-A09 | Archivage | Source vendorisé de `tilo-verify` dans l'archive d'exercice | oui / non | **oui** | C | non | 3 | D-STO-13 | AR § 14.6, [AR § 21.3](conception/archivage.md) |
| D-A10 | Archivage | Chiffrement de l'archive | désactivé par défaut ; si activé : séquestre éditeur + clé assujetti + copie en clair | **désactivé** | S, C | non | 3 | — | AR § 17.2, [AR § 21.3](conception/archivage.md) |
| D-A11 | Données / RGPD | Destinataire d'un envoi électronique | empreinte salée / adresse en clair | **empreinte salée** | C (RGPD) | non | 2 | — | [AR § 21.3](conception/archivage.md) |
| D-A12 | Archivage | Archive d'exercice complète vs « par volumes » | complète (profils A / B) ; par volumes (C / D) | **complète**, « par volumes » étudiée | € | non | 3 | D-A02 | AR § 4, [AR § 21.3](conception/archivage.md) |
| D-A13 | Archivage | Archives mensuelles par défaut | oui / non | **oui** | C, S | non | 3 | — | AR § 4.1, [AR § 21.3](conception/archivage.md) |
| D-A14 | Archivage | Périmètre des arbres ERS (RFC 4998) | par assujetti ; regroupement SaaS (feuilles = empreintes) | **par assujetti** | S | non | 3 | D-STO-01 | AR § 10, [AR § 21.3](conception/archivage.md) |
| D-A15 | Archivage | Archive produite par dérogation (source en retard ou perdue) : où l'écrire | a) dans le JET `ARCHIVE_DEMANDEE`, avec un avertissement de `tilo-verify` quand les clôtures d'une source s'arrêtent avant la fin de l'exercice (comportement actuel) ; b) en plus, dans le manifeste doublement signé | **b)** avant la certification ; change le format `FR-TILO-ARCHIVE/1` | C | non | 3 | lié D-CERT-02 | crates/tilo-archivage/src/production.rs |
| D-IHM-01 | IHM | Toolkit du poste de caisse | a) Tauri 2 + Leptos 0.8 (CSR) ; b) egui / eframe 0.38 (100 % Rust, sans webview) ; c) Tauri 2 + React 19 + Astryx, backend Rust local (ADR 0004) | **Tranché le 2026-12-19 : c) Tauri 2 + React 19 + Astryx (au lieu de Leptos / egui) ; validation de l'[ADR 0004](adr/0004-stack-ihm-et-acces-donnees.md)** ; egui reste le repli | €, P, indépendance | non (cœur fiscal indépendant) | 2 | D-IHM-02, D-STO-16 | [IHM § 2.4, § 13](etudes/etude-stack-ihm.md) |
| D-IHM-02 | IHM / licences | Acceptation du runtime WebView2 propriétaire (Windows) et de WebKitGTK LGPL (Linux) | a) accepter (composant OS gratuit, consigné comme exception) ; b) refuser → egui | **Tranché le 2026-12-19 : a) WebView2 et WebKitGTK acceptés comme composants du système, exception consignée ; validation de l'[ADR 0004](adr/0004-stack-ihm-et-acces-donnees.md)** | indépendance, C (licences) | non | 2 | D-IHM-01, D-STO-16 | IHM § 0, § 2.4, R2 |
| D-IHM-03 | Web | Back-office | a) Leptos 0.8 SSR + axum ; b) Loco.rs 1.4 ; c) Laravel Rust + Inertia + React 19 + Astryx (ADR 0004) | **Tranché le 2026-12-19 : c) Laravel Rust + React + Astryx ; validation de l'[ADR 0004](adr/0004-stack-ihm-et-acces-donnees.md)** | P | non | 2 | D-IHM-01 | IHM § 6 |
| D-IHM-04 | Web | Sites web (vitrine, click & collect) | a) axum + askama + htmx ; b) Leptos SSR islands ; c) Laravel Rust (ADR 0004) | **Tranché le 2026-12-19 : c) Laravel Rust, vues Jinja / htmx ou Inertia React selon les pages ; validation de l'[ADR 0004](adr/0004-stack-ihm-et-acces-donnees.md)** | P | non | 3 | — | IHM § 6 |
| D-IHM-05 | API | API caisse ↔ serveur | a) REST/JSON + OpenAPI (`utoipa`) + WebSocket ; b) gRPC (`tonic` / `prost`) | **a)** | P | non | 2 | — | IHM § 6, MS § 7 |
| D-IHM-06 | Mises à jour | Signature des mises à jour du poste | a) `tauri-plugin-updater` (minisign / Ed25519) **complété** par une vérification ML-DSA-87 maison ; b) updater maison ML-DSA-87 (+ LMS en option) ; l'étude IHM cite `ed25519-dalek`, interdit seul par l'ADR 0001 | **b)** ou a) avec ML-DSA-87 obligatoire ; **reste ouverte** après l'ADR 0004 : l'updater Tauri signe en minisign / Ed25519, interdit seul par l'ADR 0001 | S, C | non | 3 | ADR 0001, D-IHM-01 | IHM § 2.4, § 7, § 8 ; ADR 0001 |
| D-DEP-01 | Déploiement | Signature des images de conteneur publiées sur ghcr.io (`.github/workflows/docker.yml`) | a) cosign « keyless » (Sigstore, Fulcio / Rekor) : ECDSA P-256, **interdit** par l'ADR 0001 ; b) signature maison ML-DSA-87 + ECDSA P-384 du digest de l'image (attestation OCI attachée, clés distinctes, vérification par un outil fourni) ; c) pas de signature, provenance SLSA et SBOM BuildKit seulement (état actuel) | **b)**, avec la même chaîne de signature que les mises à jour du poste (D-IHM-06) ; c) acceptable tant que les images ne servent qu'à la démonstration | S, C | non | 3 | ADR 0001, D-IHM-06 | [docker.md](deploiement/docker.md) |
| D-TPE-01 | TPE | Intégration TPE en phase 1 | a) TPE autonome (montant saisi sur le TPE, règlement « CB » enregistré) ; b) intégration immédiate | **a)** | €, P | non | 2 | — | [IHM § 3](etudes/etude-stack-ihm.md) |
| D-TPE-02 | TPE | Protocole caisse-TPE en phase 2 | a) Caisse-AP v3.20 (spécification vendue 950 € par l'Association du Paiement, constaté le 2026-12-21 ; licence nominative avec identifiant IPC et auto-évaluation) ; b) nexo Retailer (spécifications gratuites sous EULA après inscription ; prise en charge par les TPE français non confirmée) ; c) rester autonome | **a)** après vérification de b) ; implémentation maison (adaptateur `CaisseAp` de `crates/tilo-tpe`, D-INT-01), aucun SDK ; l'abstraction, le simulateur et la traçabilité sont faits (D-INT-01), seul l'adaptateur attend l'achat | €, P | non | 3 | D-TPE-01 | IHM § 3, R4 |
| D-MET-01 | Données métier | Schéma `metier` pour les données de gestion (clients, stocks, documents commerciaux) | a) nouveau schéma `metier` (catégorie C, journaux de mouvements en ajout seul par trigger, rôle `caisse_metier`) ; b) tout dans `technique` ; c) base séparée | **a)** (ADR si retenu) | S, exploitation | non | 2 | IN § 2.1 ; V-31 | MET § 1.1, § 2.0, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-MET-02 | Référentiel | Extension des tables versionnées du référentiel et crate `tilo-referentiel` | a) liste MET § 2.0.3, `tilo-referentiel` **dans** le périmètre fiscal (il émet des JET) ; b) idem hors périmètre | **Tranché le 2026-12-18 : a) crate du référentiel dans le périmètre fiscal** | C (TECH-VERS-01) | **oui** (structure du workspace, périmètre fiscal) | 1 | MS § 3.5, MS § 12.1 | MET § 2.0, § 6.1, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-MET-03 | Canon | Lignes parent / enfant (menus, compositions) dans le canon `TICKET` | a) `role`, `parent_num`, `pu_ttc_affiche`, en-tête `COMPOSITION` à montants nuls hors `tva[]` ; b) composants seuls avec `groupe_libelle` | **Tranché le 2026-12-18 : a) `role`, `parent_num`, `pu_ttc_affiche`, en-tête `COMPOSITION`** *(délégation)* | C (canon) | **oui** (format du ticket scellé) | 1 | D-CERT-02 ; ← D-MET-04, D-MET-06 | MET § 4.5, § 5.3, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-MET-04 | Canon | Options gratuites (précisions : cuisson…) dans le canon | a) non (préparation seulement) ; b) `lignes[].precisions[]` | **Tranché le 2026-12-18 : a) précisions non scellées (préparation seulement)** | volume, lisibilité | **oui** (format du ticket scellé) | 1 | D-MET-03 | MET § 5.3, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-MET-05 | Canon | Champs de traçabilité additionnels du canon (code article, classe fiscale, régime de consommation, liste / règle de prix, `base_calcul`, `instrument_id`, table, couverts) | a) tous ; b) `base_calcul` et `instrument_id` seuls ; c) aucun | **Tranché le 2026-12-18 : b) `base_calcul` et `instrument_id` seuls ; le reste en `details` de JET** *(délégation)* | C (canon), volume | **oui** (format du ticket scellé) | 1 | D-CERT-02 ; V-38 | MET § 5.3, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-MET-06 | Calculs / TVA | Base de ventilation du prix des menus entre taux | a) prorata des prix à la carte ; b) poids fixés par composition ; c) les deux (choix par composition) | **Tranché le 2026-12-18 : c) deux modes par composition, a) prorata des prix à la carte par défaut (BOI-TVA-LIQ-30-20-10-20 § 70 à 80)** *(délégation)* | C (TVA) | **oui** (calcul de `tilo-domain`) | 1 | D-MET-03 ; V-06, V-22 | MET § 4.5, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-MET-07 | Tarification | Heure d'évaluation des règles horaires (happy hour) | a) heure d'ajout de la ligne ; b) heure de validation | **a)** | métier, litiges | non | 2 | — | MET § 2.5, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-MET-08 | Pesée | Code-barres à prix intégré | a) quantité 1 000 et PU = prix étiqueté ; b) quantité recalculée depuis le prix au kilo | **a)** | métier, mentions | non | 2 | lié D-FON-02 ; V-23 | MET § 4.7, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-MET-09 | Canon | Part de remise de ticket par ligne | a) recopiée (`lignes[].part_remise_ticket`) ; b) recalculée de façon déterministe (`moteur_v`) | **Tranché le 2026-12-18 : a) part de remise de ticket portée par ligne** | C (canon), retours | **oui** (format du ticket scellé) | 1 | D-CERT-02 | MET § 4.4, § 5.3, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-MET-10 | Paiement | Surplus apporté par un moyen sans rendu (titre-restaurant, chèque, carte) | a) refus ; b) surplus abandonné, ligne « écart » hors CA (exige D-CLO-04) ; c) surplus crédité sur un bon | **Tranché le 2026-12-18 : a) refus du surplus (le titre-restaurant ne donne jamais lieu à rendu)** *(délégation)* | C, métier | **oui** (format du ticket scellé : ligne hors CA si b) | 1 | D-CLO-04 ; lié D-FON-08 | MET § 2.7, § 4.6, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-MET-11 | Paiement | Paiement en compte (créance) et encaissement ultérieur | a) désactivé en caisse au MVP (factures au back-office) ; b) nouveau type d'enregistrement « encaissement de créance » ; c) ticket de nature dédiée | **a)** | C | non | 2 | MS § 3.4, D-CLO-04 | MET § 2.7, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-MET-12 *(+ D-FON-12)* | Paiement / hors ligne | Utilisation hors ligne de cartes cadeaux, bons et comptes (y compris émis par une autre source) | a) refus hors ligne ; b) autorisée sous plafond par carte et par période, rapprochement à l'ingestion, alerte si solde négatif | **a)** pour les cartes, comptes et bons d'une autre source ; **b)** pour les bons d'avoir émis par le même poste | métier, fraude, S | non | 2 | D-STO-05 | MET § 2.11, [MET § 8.1](conception/modele-donnees-metier.md) ; FON § 2.2, [FON § 7.1](specifications/fonctionnalites.md) |
| D-MET-13 | Fidélité / avoirs | Expiration des bons, avoirs, cartes et points | a) aucune expiration automatique ; b) expiration paramétrable avec traitement fiscal défini | **a)** jusqu'à avis de l'expert-comptable | C | non | 3 | V-06 | MET § 2.11, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-MET-14 | Canon | Gabarit cité dans l'enregistrement `IMPRESSION` | a) ajouter `gabarit {id, version, hash}` au canon ; b) non | **Tranché le 2026-12-18 : a) `gabarit {id, version, hash}` scellé dans le canon** | C (canon) | **oui** (format des enregistrements scellés `IMPRESSION`) | 1 | D-CERT-02 | MET § 2.17, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-MET-15 | Données / RGPD | Effacement RGPD (utilisateurs, clients) face à la conservation fiscale | a) pseudonymisation de la fiche et des versions futures, conservation des données minimales recopiées dans les canons ; b) effacement complet hors canons, y compris les anciennes versions du référentiel | **a)** | C (RGPD) | non | 2 | D-STO-09, D-A11 ; V-30 | MET § 2.2, § 2.11, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-MET-16 | Sécurité | Authentification hors ligne sur le poste | a) cache local des vérificateurs Argon2id chiffré AES-256-GCM, badge + PIN pour un droit fiscal ; b) PIN seul en ligne, liste blanche hors ligne | **a)** | S | non | 2 | D-INA-08, D-STO-16 ; V-18 | MET § 2.2, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-MET-17 | Restauration | Partage d'addition à parts égales avec justificatif par convive | a) un ticket, N règlements ; b) N tickets par fractionnement des quantités (plus fort reste) | **a)**, b) en option | métier | non | 2 | — | MET § 2.12, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-MET-18 | Restauration | Commandes ouvertes partagées entre postes | a) propriétaire unique, copie serveur en lecture, transfert explicite ; b) édition concurrente avec verrou serveur (impossible hors ligne) | **a)** | métier, cohérence | non | 2 | D-MET-19 | MET § 2.12, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-MET-19 | JET | Codes JET pour `code_v = 2` : `COMMANDE_TRANSFEREE`, `SOLDE_AJUSTE`, `DONNEES_CLIENT_EFFACEES` | a) valider ; b) refuser ou modifier (catalogue fermé, IN § 6.4) | **à valider** | C | non (`code_v = 2`) | 2 | D-INA-02, D-CERT-02 | MET § 2.12, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-MET-20 *(+ D-FON-04)* | Documents | Acomptes et arrhes (commandes, devis, click & collect) | a) non gérés en caisse au MVP (facture d'acompte au back-office), puis V2 avec ticket d'acompte et ticket de solde liés ; b) acompte en caisse dès le MVP ; c) hors périmètre | **a)**, V2 après avis sur l'exigibilité de la TVA (V-25) | C | non | 3 | V-06, V-25 | MET § 2.14, [MET § 8.1](conception/modele-donnees-metier.md) ; FON § 2.10, [FON § 7.1](specifications/fonctionnalites.md) |
| D-MET-21 | Calculs | Sens de « demi supérieur » (MS § 3.2) pour les montants négatifs | a) demi-unité en s'éloignant de zéro (symétrique) ; b) demi vers +∞ | **Tranché le 2026-12-18 : a) demi-unité en s'éloignant de zéro (symétrique)** | C | **oui** (arrondi unique de `tilo-domain`) | 1 | — | MET § 4.1, § 4.9, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-MET-22 | Comptabilité | Granularité et gel des exports comptables (FEC) | a) écritures générées par clôture J, figées et citées par un `EXPORT` ; b) génération à la demande | **a)** | C (comptable) | non | 3 | V-04 | MET § 2.18, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-MET-23 | Paiement | Pourboires encaissés en CB et reversés | a) non gérés au MVP ; b) ligne hors CA `regime = POURBOIRE` (exige D-CLO-04) ; c) règlement excédentaire distinct | **a)** | C, social | non | 3 | D-CLO-04, V-06 | MET § 2.7, [MET § 8.1](conception/modele-donnees-metier.md) |
| D-FON-01 | Justificatifs | Note de prestation (forme `NOTE`) au MVP | a) V1 ; b) MVP | **a) V1** (le champ `forme` existe déjà dans le canon) | C, P | non | 2 | V-26 ; lié D-FON-15 | FON § 2.1, § 2.8, [FON § 7.1](specifications/fonctionnalites.md) |
| D-FON-02 | Pesée | Architecture de la vente au poids | a) balance étiqueteuse homologuée (codes à prix intégré) ; b) balance connectée « poids seul », prix calculé par la caisse (métrologie légale) ; c) les deux | **a)** en V1, b) après avis métrologique | C, €, P | non | 2 | V-23 ; lié D-MET-08 | FON § 2.1, § 2.13, [FON § 7.1](specifications/fonctionnalites.md) |
| D-FON-03 | E-commerce | Moment et source de l'enregistrement fiscal d'une vente en ligne | a) à la confirmation du paiement, par le poste virtuel ; b) au retrait, par le poste du magasin | **a)** si payé en ligne, **b)** si payé au retrait | C | non | 3 | lié D-FON-09 | FON § 2.12, [FON § 7.1](specifications/fonctionnalites.md) |
| D-FON-05 | Périmètre | Billetterie et adhésions | a) hors périmètre ; b) adhésions en V2, billetterie hors périmètre ; c) les deux en V2 | **b)** | C, P | non | 3 | — | FON § 2.7, § 2.12, [FON § 7.1](specifications/fonctionnalites.md) |
| D-FON-06 | Paiement | Cashless / monnaie locale | a) hors périmètre ; b) V2 avec mouvements chaînés | **a)** tant que V-06 n'est pas levé | C, P | non | 3 | V-06 | FON § 2.2, [FON § 7.1](specifications/fonctionnalites.md) |
| D-FON-07 | Stocks | Stock intégré ou délégué | a) stock simple intégré (V1), complet en V2 ; b) export vers un outil tiers | **a)** | P | non | 2 | lié D-MET-01 | FON § 2.9, [FON § 7.1](specifications/fonctionnalites.md) |
| D-FON-08 | Paiement | Règles des titres-restaurant | a) moyen paramétrable avec plafond et éligibilité ; b) moyen simple | **a)** après vérification des règles 2027 | C | non | 2 | V-24 ; lié D-MET-10 | FON § 2.2, [FON § 7.1](specifications/fonctionnalites.md) |
| D-FON-09 | E-commerce | Prestataire de paiement en ligne | a) API HTTP publique d'un PSP, intégration maison ; b) plusieurs PSP par trait | **a)** derrière un trait, sans SDK | €, P | non | 3 | lié D-FON-03 | FON § 2.12, [FON § 7.1](specifications/fonctionnalites.md) |
| D-FON-10 | Accessibilité | Niveau cible et périmètre EAA | a) RGAA AA back-office et sites, EAA pour bornes et e-commerce ; b) best effort | **a)** (sous réserve V-27) | C, P | non | 2 | V-27 | FON § 2.19, [FON § 7.1](specifications/fonctionnalites.md) |
| D-FON-11 | Paiement | Multi-devise | a) hors périmètre ; b) V2 | **a)** | P | non | 3 | — | FON § 2.2, [FON § 7.1](specifications/fonctionnalites.md) |
| D-FON-13 | Sessions | Session par poste ou par caissier | a) par poste (MVP) ; b) par caissier en V2 | **a)** | P | non | 2 | — | FON § 2.4, [FON § 7.1](specifications/fonctionnalites.md) |
| D-FON-14 | Restauration | Écran cuisine | a) V2 ; b) hors périmètre | **a)** | P | non | 3 | — | FON § 2.8, [FON § 7.1](specifications/fonctionnalites.md) |
| D-FON-15 | MVP | Factures au MVP (activité mixte B2B / B2C) | a) V1 ; b) MVP | **a)** sauf exigence d'un pilote | C, P | non | 2 | V-37 ; lié D-FON-01 | FON § 2.10, § 4.1, [FON § 7.1](specifications/fonctionnalites.md) |
| D-FON-16 | E-commerce | Paiement en ligne sans issue à la coupure de minuit | a) Z différé, puis issue `INCONNUE` scellée passé un délai réglable, une acceptation tardive étant scellée ensuite et la vente honorée ; b) Z différé sans limite ; c) Z sans attendre | **Proposée : a)**, délai de 15 min par défaut (`delai_issue_min` du site) : une panne du prestataire ne bloque pas les autres clients au-delà | C, métier | non | 3 | lié D-FON-09 | apps/tilo-serveur/src/web/taches.rs, [FON § 2.12](specifications/fonctionnalites.md) |
| D-FON-17 | E-commerce | Montant payé en ligne différent du total de la commande | a) rien n'est scellé, alerte durable non fiscale et remboursement idempotent demandé au prestataire ; b) en plus, événement au JET de la chaîne du site (`RECONCILIATION_PAIEMENT` existe déjà au catalogue) ; c) commande honorée au montant payé | **Proposée : a)** ; **b)** à examiner avec le certificateur ; le motif scellé est exact, la phase reste `INCONNUE` | C, S | non | 3 | lié D-FON-09, D-FON-16 | crates/tilo-store-pg/src/suivi_web.rs, [FON § 2.12](specifications/fonctionnalites.md) |
| D-FON-18 | E-commerce | Code du moyen de paiement d'une vente en ligne | a) `PAIEMENT_EN_LIGNE` ; b) `CB_EN_LIGNE` | **Proposée : a)** (le prestataire peut proposer autre chose qu'une carte) | C | non | 3 | lié D-FON-09 | MS § 7.6, [FON § 2.12](specifications/fonctionnalites.md) |
| D-FON-19 | E-commerce | Journée d'une issue de paiement apprise après minuit | a) journée de la tentative, tant que son Z n'est pas scellé ; b) journée de réception de l'issue | **Proposée : a)** ; après le Z, l'issue tardive va à la journée en cours | C | non | 3 | lié D-FON-16 | crates/tilo-poste-virtuel, [FON § 2.12](specifications/fonctionnalites.md) |
| D-FON-20 | E-commerce | Commande à payer au retrait que personne ne vient chercher | a) close automatiquement à la fin de la journée du créneau, délai réglable (`cloture_retrait_min`), sauf si un poste la tient réservée ; b) même règle, réservation comprise ; c) clôture manuelle | **Proposée : a)** : un poste hors ligne a pu l'encaisser ; un responsable lève d'abord la réservation | métier | non | 3 | lié D-FON-03 | crates/tilo-store-pg/src/administration_web.rs, [ADR 0006](adr/0006-site-poste-virtuel.md) |
| D-FON-21 | E-commerce | Remboursement accepté par le prestataire pour un montant différent de la vente | a) demande laissée en attente, erreur au journal technique, traitement manuel ; b) alerte durable à traiter au back-office ; c) annulation scellée au montant réel | **Proposée : a)** au départ, **b)** avec le premier prestataire réel ; c) contredit l'inverse exact | C, métier | non | 3 | lié D-FON-09, D-FON-17 | apps/tilo-serveur/src/web/paiement.rs, [ADR 0006](adr/0006-site-poste-virtuel.md) |
| D-FON-22 | E-commerce | Prix d'une commande du site payée au retrait | a) prix confirmé au client à la commande ; b) prix de la caisse au moment du retrait, écart affiché au caissier (comportement actuel) ; c) paiement au retrait interdit si le site a sa propre liste de prix | **a)** pour le prix ; taux de TVA à la date d'encaissement, à valider | C, métier | non | 2 | lié D-FON-03 | crates/tilo-poste-noyau/src/noyau/retrait.rs, [FON § 2.12](specifications/fonctionnalites.md) |
| D-FON-23 | E-commerce | Fausses commandes à payer au retrait, sans preuve d'identité | a) plafonds par origine, par téléphone et par site (comportement actuel) ; b) en plus, paiement en ligne obligatoire au-dessus d'un montant ; c) confirmation par SMS ou courriel | **b)** dès qu'un prestataire réel est intégré | métier | non | 3 | lié D-FON-09 | crates/tilo-store-pg/src/vente_en_ligne.rs, [FON § 2.12](specifications/fonctionnalites.md) |
| D-FON-24 | E-commerce | Commande payée en ligne jamais retirée | a) vente conservée, sort décidé au cas par cas par un responsable ; b) remboursement automatique passé un délai ; c) commande tenue pour remise passé un délai | **a)** en attendant les conditions de vente du commerçant (V-39 à V-41) | C, métier | non | 3 | lié D-FON-20 | crates/tilo-store-pg/src/suivi_web.rs, [FON § 2.12](specifications/fonctionnalites.md) |
| D-FON-25 | E-commerce | Durée de relecture d'un paiement scellé `INCONNUE` | a) 7 jours, puis alerte au back-office (comportement actuel) ; b) durée réglable par site | **a)**, à revoir selon les délais du prestataire retenu | métier | non | 3 | lié D-FON-09, D-FON-16 | apps/tilo-serveur/src/web/taches.rs, [FON § 2.12](specifications/fonctionnalites.md) |
| D-ARB-01 | Arbitrage / contre-passation | Portée de D-CLO-05 : valeur `type_correction = CORRECTION_REGLEMENT` ou nature dédiée à CA nul | A) (CL § 18.3, registre initial) « type `CORRECTION_REGLEMENT` : non au MVP » ; B) (IN § 4.2, CL § 3.2 point 6, MS § 3.4.1, MET § 2.8) `CORRECTION_REGLEMENT` est une valeur de `type_correction` présente dès `canon_v = 1` et qualifie l'`ANNULATION` de la voie « annulation + ré-émission » ; D-CLO-05 ne porte que sur une **nature** dédiée à CA nul | **Tranché le 2026-12-18 : B) valeur `CORRECTION_REGLEMENT` conservée dès `canon_v = 1` ; D-CLO-05 ne porte que sur une nature dédiée** | C | **oui** (énumération `type_correction` du canon) | 1 | D-CLO-05, D-INA-04 | [CL § 3.2, § 18.3](conception/clotures-grands-totaux.md), [IN § 4.2](conception/inalterabilite-jet.md) |
| D-ARB-02 | Arbitrage / numérotation | Contrainte d'unicité « (`source_id`, `chaine_index`) » supposée par l'ADR 0002 (§ Décision, règle 3) | a) confirmer : citer la contrainte réelle — `PRIMARY KEY (source_id, seq)` + `UNIQUE (source_id, type_enr, num_doc)` + `UNIQUE (hash)` sur `fiscal.chaine_index` (MS § 3.6) et sur `enregistrement` SQLite (MS § 3.7) — et la rappeler dans IN § 3.3 / § 3.9 ; b) s'en remettre au seul trigger `t_contiguite` | **Tranché le 2026-12-18 : a) aligner l'ADR 0002 et IN sur la contrainte d'unicité de MS** | C, S | **oui** (DDL et trait `FiscalTx`) | 1 | D-INA-01 | [ADR 0002](adr/0002-allocation-sequences-et-verrous.md), [MS § 3.6](conception/modele-stockage.md), [IN § 3.9](conception/inalterabilite-jet.md) |

Notation des dépendances : « X » = dépend de X ; « ← X » = X dépend de cette décision ; « ↔ » = à trancher ensemble ; « lié » = cohérence à garder sans dépendance stricte.

### 2.2 Décisions déjà tranchées (à constater dans MS § 14.3)

| ID | Décision | Constat au 2026-12-18 | Action |
|---|---|---|---|
| D-STO-15 *(D-15)* | Amender l'ADR 0001 : TLS `SECP384R1MLKEM1024` puis `MLKEM1024`, suppression de l'écart X25519MLKEM768 | l'ADR 0001 porte « amendé le 2026-12-18 (TLS : ML-KEM-1024 disponible dans rustls) » | marquer « tranchée » dans MS § 14.3 |
| D-STO-17 *(D-17)* | Mettre à jour `TECH-STO-03` dans OC pour renvoyer à l'ADR 0001 | OC § 7 `TECH-STO-03` renvoie déjà à l'ADR 0001 (SHA-512 + ML-DSA-87 + ECDSA P-384) | marquer « tranchée » dans MS § 14.3 |

### 2.3 Incohérences relevées (pas des décisions, à corriger dans les sources)

| Où | Incohérence | Correction attendue |
|---|---|---|
| IHM § 7 (et § 2.4 pour les mises à jour) | `tilo-fiscal` y signe avec `ed25519-dalek` ; vérification de mise à jour par Ed25519 | Ed25519 est interdit (ADR 0001) : signature ML-DSA-87 + ECDSA P-384 ; voir D-IHM-06 |
| etude-stockage § 6 risque 2 | « ECDSA P-256 retenu par défaut » | remplacé par l'ADR 0001 (ECDSA P-384) ; MS fait foi |
| OC § 11 / CL / AR | durée de conservation 6 ans (BOFiP, LNE) vs 10 ans (loi n° 2026-534) | déjà arbitré à 10 ans + 1 an de marge (CLAUDE.md règle 6) ; reste un point [à vérifier] (§ 5) |
| MS § 9 | sources formation `E-*` | `F-*` si D-CLO-10 est tranchée |
| MS § 3.6, § 7 | verrou consultatif `pg_advisory_xact_lock` | remplacé si D-INA-01 est tranchée (ADR 0002) |
| CL § 18.3 / IN § 4.2 | portée de D-CLO-05 (« type `CORRECTION_REGLEMENT` » vs nature dédiée) | arbitrage **D-ARB-01** |
| ADR 0002 / IN § 3.3, § 3.9 | contrainte « (`source_id`, `chaine_index`) » : `chaine_index` est une table, la position est `seq` ; contrainte non rappelée dans IN | arbitrage **D-ARB-02** |
| MS § 3.2 / CL § 3.3 | « demi supérieur » sans sens pour les montants négatifs | D-MET-21 |
| MS § 3.4.1 | pas de lien parent / enfant entre lignes ; pas de base de calcul | D-MET-03, D-MET-05 |
| IN § 10.3 | `Panier::valider` renvoie directement un `TicketBrouillon` | répartition `tilo-domain` (`TicketCalcule`) / `tilo-fiscal` (MET § 6.2), sémantique inchangée |
| MS § 3.5 règle 8 | tables de versions limitées au catalogue de base | D-MET-02 |
| IN § 2.4 | aucun emplacement pour les données de gestion | D-MET-01 |

### 2.4 Décisions du catalogue et du référentiel (D-CAT, D-REF)

*Ajouté le 2026-12-19.* Décisions issues de [schema-catalogue-prix.md](conception/schema-catalogue-prix.md) § 12 (CAT, **D-CAT-01 à 30** ; D-CAT-01 à 07 reprennent l'étude [contraintes-catalogue-prix.md](etudes/contraintes-catalogue-prix.md) § 11.1, la recommandation de CAT prévalant) et de [schema-referentiel.md](conception/schema-referentiel.md) § 12 (REF, **D-REF-01 à 17**). Toutes étaient **ouvertes** à leur ajout ; le statut à jour est dans chaque ligne (« Tranché le … ») et dans les compteurs du § 2. Elles ont la même structure que le § 2.1, avec une colonne « Qui tranche » ; la colonne « Bloquant noyau » indique l'**impact sur un canon** (`TICKET`, catalogue JET `code_v`) ou sur une règle de calcul de `tilo-domain`. D-CAT-19 est fusionnée dans D-REF-14 (même question, § 3). Les points à vérifier de CAT (§ 13.1), de REF (§ 14.1) et de l'étude (VC-01 à VC-14) ne sont pas encore numérotés en V-xx.

| ID | Domaine | Intitulé | Options | Défaut recommandé | Impact | Bloquant noyau (impact canon) | Lot | Qui tranche | Dépendances | Source |
|---|---|---|---|---|---|---|---|---|---|---|
| D-CAT-01 | Canon / e-reporting | `nature_operation` (bien / service) dans le canon `TICKET` | a) obligatoire ; b) dérivée de la classe fiscale à l'export | **a)** : agrégats TLB1 / TPS1 sans catalogue (TECH-CAT-21) | C | **oui** (canon `TICKET`) | 1 | utilisateur, certificateur (séance « canon v1 ») | lié D-CAT-22, D-MET-05 | [CAT § 12](conception/schema-catalogue-prix.md), étude B § 11.1 |
| D-CAT-02 | Fiscalité | Consommation immédiate / différée | a) portée par la classe fiscale (deux articles si besoin) ; b) attribut de ligne | **a)** (colonne `classe_fiscale_version.consommation`) ; b) en option ultérieure | C | non | 1 | utilisateur | lié D-CAT-22 | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-03 | Fiscalité | Instant de résolution d'une commande ouverte qui chevauche un changement de taux | a) ajout de chaque ligne ; b) validation | **a)**, cohérent avec D-MET-07 a **[à valider]** | C | non | 2 | expert-comptable | lié D-MET-07, D-CAT-17 | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-04 | Fiscalité | Territoires de TVA | a) 7 valeurs (une par DOM) ; b) 4 valeurs groupées (REF) | **b)** pour le MVP (CAT ; l'étude B proposait a), passage à a) par migration si un taux local diverge | C, P | non | 1 | utilisateur | MV-05 | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-05 | Pesée | Rôle métrologique du poste en pesée | a) balance calculatrice homologuée, le poste recopie ; b) poste évalué comme dispositif de point de vente | **a)** ; recopie de `pesee{…}` dans tous les cas | C, € | oui (recopie `pesee` dans le canon) | 2 | utilisateur (après avis métrologie légale) | D-FON-02, D-MET-08, V-23 | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-06 | Canon | Recopie de l'éco-contribution et du prix barré dans le canon | a) oui ; b) impression seule | **a)** | C | **oui** (canon `TICKET`) | 1 | utilisateur, certificateur | lié D-CAT-22 | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-07 | Prix | Historique des prix pour C. conso. L. 112-1-1 | a) calcul à la demande ; b) table matérialisée | **b)** `metier.prix_public_jour` (dérivée, reconstructible) + a) en contrôle | C | non | 2 | utilisateur | — | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-08 | Prix | Granularité de version des listes de prix | a) liste entière ; b) en-tête + série par (liste × article) | **b)** (appliquée) | P | non | 2 | utilisateur | — | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-09 | Fiscalité | Prix et taux programmés | a) périodes datées, diffusion anticipée ; b) publication le jour J | **a)** (appliquée) ; dates d'effet dans le JET | C | non | 1 | utilisateur | lié D-CAT-16 | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-10 | Prix | Prix propre à un établissement | a) listes à portée ; b) surcharge sur l'article | **a)** (appliquée) | P | non | 2 | utilisateur | — | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-11 | Catalogue | Préréglage de vente versionné | a) entité `preset_vente_version` ; b) simple énumération | **a)** (appliquée) | P | non | 2 | utilisateur | — | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-12 | Prix | Base du prix de base | a) TTC imposé pour `BASE`, HT dans les listes professionnelles ; b) libre | **a)** (appliquée, CHECK) | C | non | 1 | utilisateur | — | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-13 | Pesée | Décodage des codes de balance | a) entité versionnée `regle_balance_version` ; b) paramètre | **a)** (retrait du paramètre REF fait en REF révision 2) | P | non | 2 | utilisateur | lié D-MET-08 ; écart E-10 | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-14 | Catalogue | Unités | a) liste fermée ; b) dictionnaire extensible | **a)** `unite_constante` (migration) | P | non | 2 | utilisateur | ↔ D-REF-15 | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-15 | Catalogue | Retrait de `prix_ttc` / `taux_tva_bp` de `article_version` ; colonnes typées + `extensions` | a) retrait (E-01, E-02) ; b) conserver comme valeurs indicatives | **a)** : une seule source de vérité par valeur | C, P | non (DDL de MS § 3.6 à aligner) | 1 | utilisateur | lié D-REF-05 | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-16 | Fiscalité | Modèle des séries datées | a) chronologie complète par version + exclusion (E-03) ; b) une ligne par période (MET) | **a)** : corrections futures sans `UPDATE` | C | non | 1 | utilisateur | — | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-17 | Fiscalité | Date de lecture des périodes fiscales | a) date civile locale de l'ajout de ligne ; b) date métier | **a)** (fait générateur) **[à valider]** ; précision de F-CAT-03 | C | **oui** (règle de résolution de `tilo-domain`) | 1 | expert-comptable, certificateur | lié D-CAT-03, D-MET-07 | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-18 | JET | Chaîne des JET du catalogue | a) règle REF § 1.6 (portée) ; b) tout en `SRV-A` | **a)** | C | non | 2 | utilisateur | — | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-20 | JET / sécurisation | Authentification du jeu de référentiel par un JET `REFERENTIEL_PUBLIE` + colonne `ref_jeu.publication` | a) oui ; b) manifeste signé hors chaîne ; c) confiance dans le canal TLS seul | **a)** : aucun nouveau format de signature | C, S | **oui** (nouveau code JET, `code_v = 1`) | 1 | utilisateur, certificateur | lié D-CAT-21, D-INA-02 | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-21 | JET | Codes JET `REFERENTIEL_OBSOLETE` et `REFERENTIEL_ECART` | a) ajouter ; b) alertes techniques seules | **a)** | C | oui si avant le gel de `code_v = 1` | 2 | utilisateur | D-MET-19 | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-22 | Canon | Compléments de ligne du canon : `classe_fiscale`, `regime_conso`, `categorie_tva`, `vatex`, `liste_prix`, `remises[]` | a) tous ; b) `categorie_tva` et `remises[]` seuls ; c) aucun (D-MET-05 b) | **a)** : justification du taux réduit (V-38), e-reporting sans catalogue ; **rouvre partiellement D-MET-05** (tranchée b) | C | **oui** (canon `TICKET`) | 1 | utilisateur, expert-comptable, certificateur | D-MET-05, V-38, D-REF-08 | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-23 | Prix | Prix des options payantes | a) via l'article `OPTION` et les listes (E-05) ; b) prix dans le groupe d'options (MET) | **a)** | P | non | 2 | utilisateur | — | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-24 | Catalogue | Coût d'achat | a) `metier.article_fournisseur` (E-06) ; b) référentiel | **a)** ; à revoir si D-CAT-29 change | P | non | 2 | utilisateur | lié D-CAT-29 | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-25 | Fiscalité | Poids de ventilation `PRORATA_PRIX_CARTE` des menus | a) prix carte résolu à la vente ; b) figé à la publication de la composition | **a)** ; `PRORATA_COUT_REVIENT` seulement après avis (V-22) | C | **oui** (calcul de `tilo-domain`) | 1 | utilisateur (expert-comptable pour le coût de revient) | D-MET-06, V-22 | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-26 | Fiscalité | Porteur de la catégorie UNTDID 5305 / VATEX | a) période de taux, surcharge par l'entrée (E-07) ; b) classe fiscale | **a)** | C | non | 2 | utilisateur | — | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-27 | Catalogue | Objet code-barres = valeur du code | a) oui (E-09) ; b) objet libre + unicité « parmi les actifs » | **a)** | P | non | 2 | utilisateur | — | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-28 | Catalogue | Rupture temporaire | a) donnée C sans JET ; b) version d'article (`actif`) | **a)** | P | non | 2 | utilisateur | — | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-29 | Fiscalité | Régime de la marge (biens d'occasion) | a) hors MVP, classe non activable ; b) dès le MVP | **a)** jusqu'à avis | C | non | 3 | expert-comptable | lié D-CAT-24 | [CAT § 12](conception/schema-catalogue-prix.md), étude B § 2.6 |
| D-CAT-30 | Prix | Paliers de quantité | a) quantité de la ligne + règle `PALIER_QUANTITE` ; b) cumul du panier dans la liste | **a)** | P | non | 2 | utilisateur | — | [CAT § 12](conception/schema-catalogue-prix.md) |
| D-CAT-31 | Catalogue | Articles réservés à certains établissements (épicerie `EP_*` absente de la pizzeria) | a) portée d'établissements **sur la version d'article**, dans le canon signé (vide = tous), règle normative unique `tilo_referentiel::modele::portee_vise` ; b) déduite des listes de prix (un article n'est vendable que là où une liste le tarife) ; c) filtre propre à chaque IHM (borne, grille) | **Tranché le 2026-12-21 (délégation) : a)** : la portée est datée et versionnée comme le reste de l'article (ajout seul, une réservation = une nouvelle version, effet programmable), publiée dans le jeu signé (`REFERENTIEL_PUBLIE`) ; le jeu d'un établissement ne contient pas les articles réservés ailleurs ni leurs prix ; le poste (grille et saisie), la borne et le serveur appliquent la même règle à la version en vigueur (refus `HorsPortee`, et `NonDiffuse` de `tilo-domain`) ; b) écartée : la liste `BASE` vise tous les établissements, c) écartée : contournement par IHM (supprimé dans la borne). Diffusion par **canal** (`article_diffusion.canal`) non couverte au MVP. Touche la sécurisation (contenu du référentiel signé, CLAUDE.md règle 10) | S, C | non | 2 | utilisateur | D-CAT-10, D-CAT-20 | [CAT § 2.6 et § 5.3 bis](conception/schema-catalogue-prix.md) |
| D-CAT-32 | Catalogue | Repérage des boissons alcoolisées (refusées en ligne) | a) mot « ALCOOL » dans le code de la classe (comportement actuel) ; b) attribut `alcool` sur la classe ou l'article, publié dans le jeu signé | **b)** avant d'ouvrir le site d'un commerce qui vend de l'alcool ; change le format du référentiel | C | non | 2 | utilisateur | TECH-CAT-05 | crates/tilo-carte/src/calcul.rs |
| D-REF-01 | RGPD | Identité civile des utilisateurs | a) hors référentiel (`metier.utilisateur_identite`), seul `nom_affiche` versionné ; b) dans `utilisateur_version` | **a)** | RGPD, C | non | 2 | utilisateur, DPO | D-MET-15, D-STO-09, D-MET-19 | [REF § 12](conception/schema-referentiel.md) |
| D-REF-02 | Poste | Lecture du référentiel sur le poste | a) cache typé `referentiel.db` vérifié contre `ref_version` ; b) tables typées dans le fichier fiscal ; c) lecture du JSON | **a)** | S, P | non | 2 | utilisateur | MS § 3.7 | [REF § 12](conception/schema-referentiel.md) |
| D-REF-03 | JET | Valeur de domaine JET `SECURISATION` | a) ajouter au champ `domaine` ; b) réutiliser `PARAMETRE` | **a)** | C | **oui** (catalogue JET `code_v = 1`) | 1 | utilisateur, certificateur | D-INA-02, D-CERT-02 | [REF § 12](conception/schema-referentiel.md) |
| D-REF-04 | Référentiel | Registre `referentiel.objet` | a) registre unique + FK ; b) aucune FK | **a)** | S | non | 2 | utilisateur | — | [REF § 12](conception/schema-referentiel.md) |
| D-REF-05 | Référentiel | Forme des tables de versions | a) colonnes typées + `extensions` ; b) colonnes minimales + `contenu` JSONB | **a)** ; le catalogue suit (D-CAT-15) | S, P | non | 2 | utilisateur | lié D-CAT-15 | [REF § 12](conception/schema-referentiel.md) |
| D-REF-06 | Sécurité | Second facteur du back-office. **Tranchée le 2026-12-19 par l'utilisateur : option b)** — WebAuthn, **ES384 accepté et préféré** (proposé en premier), **ES256 toléré pour la seule ouverture de session du back-office** (authentificateurs intégrés Windows Hello, Touch ID, Android) ; **EdDSA et RS256 toujours refusés** ; attestation `none`, codes de secours Argon2id à usage unique, politique `TILO_SECOND_FACTEUR=DROITS_FISCAUX`. Motif : parc des authentificateurs de plateforme (qui annoncent ES256 et rarement ES384) ; le second facteur n'a **aucune valeur probante**, la preuve fiscale reposant sur les signatures du registre (ML-DSA-87 + ECDSA P-384), inchangées | a) ES384 seul ; **b) ES256 toléré pour la seule authentification de session (retenue)** ; c) TOTP HMAC-SHA-512 en repli | **Tranché le 2026-12-19 : option b)** ; report : [addendum 1 à l'ADR 0001](adr/0001-addendum-1-second-facteur-webauthn.md) (accepté), `apps/tilo-backoffice/src/services/webauthn.rs` | S | non | 2 | utilisateur | ADR 0001, D-INA-08 | [REF § 12](conception/schema-referentiel.md) |
| D-REF-07 | Sécurité | Stockage de l'identifiant de badge | a) index HMAC-SHA-512 ; b) Argon2id ; c) en clair | **a)** ; badge + PIN pour tout droit fiscal | S, RGPD | non | 2 | utilisateur | D-MET-16 | [REF § 12](conception/schema-referentiel.md) |
| D-REF-08 | Canon | Recopie dans le canon `TICKET` : `raison_sociale`, `tva_intracom`, mention de régime, libellé du moyen de paiement | a) recopier ; b) codes seuls | **a)** : autoportance à 10 ans | C | **oui** (canon `TICKET`) | 1 | utilisateur, certificateur | D-MET-05, D-CAT-22, D-CERT-02 | [REF § 12](conception/schema-referentiel.md) |
| D-REF-09 | Droits | Rôles livrés | a) modèles copiables, `SYS_CONTROLEUR` figé ; b) libres ; c) figés | **a)** | S, C | non | 2 | utilisateur | F-SEC-01, F-SEC-05 | [REF § 12](conception/schema-referentiel.md) |
| D-REF-10 | RGPD | Durées de conservation RGPD par défaut et rôle de purge | valeurs de REF § 7.6 ; rôle dédié | valeurs proposées, à valider | RGPD | non | 3 | DPO | MV-09, D-MET-15 | [REF § 12](conception/schema-referentiel.md) |
| D-REF-11 | Impression | Personnalisation des gabarits | a) blocs libres seulement ; b) gabarit libre | **a)** | C | non | 2 | utilisateur | D-MET-14 | [REF § 12](conception/schema-referentiel.md) |
| D-REF-12 | Périphériques | Ajustement local des périphériques sur le poste | a) ajustement local tracé puis version maître ; b) back-office seul | **a)** | exploitation | non | 2 | utilisateur | — | [REF § 12](conception/schema-referentiel.md) |
| D-REF-13 | Référentiel | Statut des motifs | a) fiscaux (J+1, double validation) ; b) non fiscaux | **a)** pour les familles fiscales, b) pour `AJUSTEMENT_STOCK` | C | non | 2 | utilisateur | MET § 2.0.3 | [REF § 12](conception/schema-referentiel.md) |
| D-REF-14 *(= D-CAT-19)* | JET | JET des imports en lot | a) JET de lot (`membres[]` + racine Merkle) ; b) un JET par version | **a)** au-delà de 20 versions (lots ≤ 500), b) sinon | C | non | 2 | utilisateur | MV-07 | [REF § 12](conception/schema-referentiel.md), [CAT § 12](conception/schema-catalogue-prix.md) |
| D-REF-15 | Référentiel | Propriétaire de la table des unités | a) CAT ; b) constante de REF | **a)** (CAT § 5.1 définit `unite_constante`) | — | non | 2 | utilisateur | ↔ D-CAT-14 | [REF § 12](conception/schema-referentiel.md) |
| D-REF-16 | Gouvernance | Double validation lors de la première installation | a) deux administrateurs ; b) représentant de l'éditeur en `INTERVENTION_TECHNIQUE` ; c) validation différée | **a)**, b) en repli ; jamais c) | C | non | 2 | utilisateur | D-STO-10, D-CERT-04 | [REF § 12](conception/schema-referentiel.md) |
| D-REF-17 | Clôtures | Clé de `exercice_version` | a) conserver `(siren, exercice_id)` ; b) UUID + registre | **a)** | — | non | 2 | utilisateur | CL § 14.1 | [REF § 12](conception/schema-referentiel.md) |
| D-MCP-01 | Sécurité | Compte de service du serveur MCP d'administration (`apps/tilo-mcp`) face au second facteur de D-REF-06 : l'agent ne peut pas présenter de clé WebAuthn | a) jeton de service Argon2id (facteur de possession non interactif) avec rôle plafond et échéance ; paramètres fiscaux seulement proposés (validation humaine au back-office) ; publication du catalogue et gestion des comptes interdites par défaut, activables par `TILO_MCP_PUBLICATION` / `TILO_MCP_GESTION_COMPTES` ; b) aucune écriture par MCP ; c) écritures fiscales permises sans second facteur | **a)** ; fait le 2026-12-19 : auteur (compte, rôle, origine `BACKOFFICE` / `MCP:<compte>`, second facteur) dans le JET `REFERENTIEL_PUBLIE`, enregistrement `EXPORT` et miroir JET des exports ; à compléter : versionnement des comptes du back-office | S, C | non | 2 | utilisateur | D-REF-06, D-REF-09, D-MCP-02 | [tilo-mcp](../apps/tilo-mcp/README.md) |
| D-MCP-02 | Gouvernance | Validation des paramètres fiscaux (classes fiscales, taux, matrice de TVA) proposés par l'agent MCP. **Tranchée le 2026-12-21 par l'utilisateur** (propriétaire du produit), motif : « l'objectif du projet est un site simple par pilotage IA ; les opérations manuelles et répétitives ne doivent pas avoir lieu ». Vérification préalable : la double validation humaine n'est **pas une obligation légale** (aucun texte dans [obligations-caisse.md](legal/obligations-caisse.md) ; BOI-TVA-DECLA-30-10-30 § 130 : la sécurisation « ne vise pas la restriction des droits d'accès ») mais un choix de conception (D-STO-10, TECH-CAT-04 candidate) | a) double validation humaine seule (D-MCP-01) ; **b) politique versionnée et configurable `TILO_MCP_VALIDATION_FISCALE` : `HUMAIN` (défaut) ou `AGENT_MANDATE` (l'agent valide ses propres propositions par mandat) (retenue)** ; c) écriture fiscale directe par l'agent | **Tranché le 2026-12-21 : option b)**. Chemin d'écriture inchangé (versions en ajout seul, JET `PARAM_FISCAL_MODIFIE`) ; seul le contrôle « validateur ≠ proposeur / second facteur » est levé en `AGENT_MANDATE` ; JET avec auteur `MCP:<compte>`, champ `validation` (mention « validation par mandat (politique AGENT_MANDATE) », empreinte de la proposition) ; changement de politique inscrit au JET (`PARAM_MODIFIE`, table `mcp.politique_validation_fiscale`, version logicielle) ; décision **par lot** (une seule décision par opération), au back-office comme par `propositions_valider`. À évaluer pour la justification fiscale (CLAUDE.md règle 10, BOI § 315) | S, C | non | 2 | utilisateur | D-MCP-01, D-STO-10, D-REF-16 | [REF § 1.5](conception/schema-referentiel.md), [tilo-mcp](../apps/tilo-mcp/README.md), [tilo-backoffice](../apps/tilo-backoffice/README.md) |
| D-INT-01 | TPE / intégration | Intégration du paiement par carte au TPE (F-PAI-04) sans spécification Caisse-AP publique : abstraction, simulateur et traçabilité | a) attendre l'achat de Caisse-AP ; **b) abstraction `TerminalPaiement` (`crates/tilo-tpe`), simulateur complet et protocole de démonstration interne `TILO-TPE-SIM/1` maintenant ; adaptateur Caisse-AP après achat (D-TPE-02)** ; c) SDK de constructeur ou de PSP (écarté : indépendance) | **Tranché le 2026-12-21 : b)** *(délégation)*. Le canon `PAIEMENT_TENTATIVE` ajoute la phase `ACCEPTEE` à celles de MS § 3.4.4 (INITIEE, REFUSEE, ANNULEE, INCONNUE), ainsi que `ABANDONNEE` (rien n'a été présenté au TPE). Le règlement CB porte `ref_externe = "AUT:<autorisation> TENT:<numéro de tentative>"`. Le ticket carte est non sensible (TECH-PAI-01). La reprise se fait par interrogation, sans jamais relancer un débit d'issue inconnue. En formation, le TPE est toujours simulé | C (canon), S | **oui** (nouveau type `PAIEMENT_TENTATIVE` dans `tilo-fiscal`) | 2 | utilisateur (achat Caisse-AP), certificateur (canon) | D-TPE-01, D-TPE-02, V-16 | [etude-protocoles-tpe.md](etudes/etude-protocoles-tpe.md), MS § 3.4.4, § 6.4 |
| D-BOR-01 | Restauration | Nature de la commande à table (F-RES-12) | a) donnée technique de catégorie C, en ajout seul, reliée au ticket ; b) justificatif provisoire dès l'envoi | **Tranché le 2026-12-21 (délégation) : a)** ; aucun justificatif émis par la borne, mention « NOTE NON VALANT TICKET » (TECH-RES-01) | C | non | 2 | — | [ADR 0005](adr/0005-borne-commande-table.md) |
| D-BOR-02 | Restauration | Identification de la table | a) une borne (jeton) par table, jeton dans le fragment d'URL ; b) un jeton par salle et choix de la table par le client | **Tranché le 2026-12-21 (délégation) : a)** | S | non | 2 | — | [ADR 0005](adr/0005-borne-commande-table.md) |
| D-BOR-03 | Sécurité | TLS de la PWA face aux navigateurs des clients | a) ML-KEM-1024 seul (ADR 0001) ; b) mandataire TLS conforme ADR 0001 en frontal ; c) groupes hybrides classiques tolérés pour ce seul flux non fiscal | **a)** par défaut, **b)** si des téléphones échouent ; c) exigerait un addendum à l'ADR 0001 — **reste ouverte** (qualification sur téléphones) | S, P | non | 2 | ADR 0001 | [ADR 0005](adr/0005-borne-commande-table.md) |
| D-BOR-04 | Restauration | Canal et régime de calcul de la borne | a) `CAISSE` / `SUR_PLACE`, identiques au poste qui encaisse ; b) canal dédié `BORNE` | **Tranché le 2026-12-21 (délégation) : a)** (égalité des totaux borne = poste, TECH-RES-03) | C | non | 2 | — | [ADR 0005](adr/0005-borne-commande-table.md) |
| D-BOR-05 | Restauration | Journée commerciale de la borne | a) date locale : heure de Paris, heure d'été comprise ; `TILO_BORNE_DECALAGE_MIN` impose un décalage fixe ; b) heure de coupure de l'établissement | **a)** au MVP ; b) à reprendre avec les paramètres d'établissement — **reste ouverte** | métier | non | 3 | — | [tilo-borne](../apps/tilo-borne/README.md) |
| D-BOR-06 | Catalogue | Allergènes sur la borne | a) « information disponible sur demande » tant que le référentiel ne porte pas les allergènes (TECH-CAT-18) ; b) attendre TECH-CAT-18 | **a)** — **reste ouverte** jusqu'à TECH-CAT-18 | C (INCO) | non | 2 | TECH-CAT-18 | [tilo-borne](../apps/tilo-borne/README.md) |
| D-BOR-07 | Gouvernance | Droit exigé pour enregistrer ou révoquer une borne | a) `CATALOGUE_GERER` ; b) droit dédié | **Tranché le 2026-12-21 (délégation) : a)** ; JET `PARAM_MODIFIE` avec l'auteur | S | non | 2 | D-MCP-01 | [tilo-mcp](../apps/tilo-mcp/README.md) |
| D-RES-01 | Restauration | Scellement du partage d'addition (F-RES-04) | a) par article ou par couvert (lignes) : N tickets par scission de la commande ; à parts égales, par montant, par couvert en montants : 1 ticket et N règlements ; b) toujours N tickets par fractionnement des quantités (D-MET-17 b) | **Tranché le 2026-12-22 (délégation) : a)**, conforme à MET § 2.12.5 et D-MET-17 a : la preuve reste le ticket scellé par le chemin de vente existant (aucun nouveau canon ni code JET). Scission partielle d'une quantité admise hors promotion et remise en montant ; remise de ticket appliquée après la scission | C, métier | non | 2 | D-MET-17 | [MET § 2.12.5](conception/modele-donnees-metier.md), `tilo_domain::restauration` |
| D-RES-02 | Restauration | Arrondi des parts d'un partage | a) plus fort reste (MET § 4.4), centimes restants aux premières parts ; b) dernière part = reste | **Tranché le 2026-12-22 (délégation) : a)** : déterministe, Σ parts = total exact (I-RES-01), écart d'au plus 1 centime entre parts égales | métier | non | 2 | — | `tilo_domain::restauration::parts_egales` |
| D-RES-03 | Restauration | Traçabilité du transfert et de la fusion de tables sur un même poste (F-RES-05) | a) journal de service non fiscal du poste (et `tracing`) tant qu'aucun justificatif provisoire n'est émis ; b) code JET dédié | **Tranché le 2026-12-22 (délégation) : a)** : opération sur un état de travail de catégorie C (MET § 2.12.6) ; le JET `COMMANDE_TRANSFEREE` (D-MET-19) reste à décider pour le transfert **entre postes** et après provisoire (F-RES-03, non livré) | C | non | 2 | D-MET-19 | [MET § 2.12.6](conception/modele-donnees-metier.md) |
| D-RES-04 | Restauration | Forme du plan de salle au référentiel | a) document versionné unique par établissement (`restauration.plan_salle` : zones, tables, postes de préparation), JET `PARAM_MODIFIE`, droit `CATALOGUE_GERER`, diffusé aux postes avec la file des commandes à table ; b) tables `salle_version`, `table_version`, `poste_preparation_version` séparées (MET § 2.0.3) | **Tranché le 2026-12-22 (délégation) : a)** pour la V1 (édition par l'IA en un appel, une version = un état cohérent contrôlé par `PlanSalle::valider`) ; b) reste possible si le plan devient fiscal (table recopiée dans le canon, D-MET-05) | C | non | 2 | D-MET-05 | migration 0007 |
| D-RES-05 | Restauration | Écran de cuisine (F-RES-07) | a) page web simple servie par `tilo-borne` (`/cuisine`), jeton d'écran révocable ; b) binaire dédié ; c) écran dans l'application du poste | **Tranché le 2026-12-22 (délégation) : a)** : le backend de la borne lit déjà le registre et le référentiel publié ; les commandes de borne partent en cuisine dès réception et ne sont pas renvoyées par le poste qui les reprend | S, métier | non | 2 | ADR 0005 | `apps/tilo-borne/src/cuisine.rs` |
| D-RES-06 | Restauration | Commandes ouvertes des tables | a) sur le poste propriétaire seulement (fichier JSON non fiscal par source, comme les paniers en attente), D-MET-18 a sans copie serveur en V1 ; b) copie de partage serveur | **a)** en V1 — **reste ouverte** pour b) (affichage des tables ouvertes sur tous les postes, critère de F-RES-01) | C | non | 2 | D-MET-18 | `tilo-poste-noyau` |
| D-FAC-01 | Facturation | Emplacement du canon `FACTURE` (`FactureCanonV1`) | a) crate propriétaire `tilo-facturation` : `tilo-verify` contrôle le chaînage et les doubles signatures des factures, pas leur contenu ; b) module de `tilo-fiscal` (Apache-2.0 OR MIT) pour que `tilo-verify` contrôle aussi le contenu (Σ tickets, avoir = opposé de l'original, miroir `CONTRE_PASSATION`) | **a)** provisoirement (aucune modification du noyau ni de son empreinte) ; **b)** avant la certification | C | non | 3 | utilisateur | D-CERT-02 | [tilo-facturation](../crates/tilo-facturation/src/lib.rs), [OC TECH-EINV-02](legal/obligations-caisse.md) |
| D-FAC-02 | Facturation | Chaîne émettrice des factures | a) chaîne serveur `SRV-<etab>` (back-office, MCP), n° `SRV-<etab>-<num_doc>` ; b) chaîne du poste (facture en caisse, n° `<etab>-<poste>-FAC-…`, IN § 5) | **Tranché le 2026-12-21 (délégation) : a)** en V1 (facture sur demande, après la vente) ; b) à reprendre avec la facture au comptoir (contrat IPC du poste) | C | non | 2 | utilisateur | D-INA-10 | [OC TECH-EINV-02](legal/obligations-caisse.md) |
| D-FAC-03 | Facturation | PDF de la facture : PDF/A-3 du format mixte Factur-X | a) PDF lisible (polices standard non embarquées) avec le XML CII en pièce jointe, sans déclaration PDF/A ; b) PDF/A-3b complet : police embarquée sous licence permissive (OFL), profil ICC sRGB, XMP `pdfaid` et extension Factur-X | **a)** livré le 2026-12-21 ; **b)** avant l'émission par une PA (le socle accepte aussi le CII seul) — **reste ouverte** | C | non | 3 | utilisateur | D-FAC-05 | [OC TECH-EINV-03](legal/obligations-caisse.md) |
| D-FAC-04 | Facturation | Validation formelle du XML CII | a) contrôles des règles EN 16931 en Rust (tests) + validation XSD / Schematron officielle hors CI ; b) XSD et Schematron officiels (Factur-X, CEN) dans la CI (outil Java ou Saxon) | **a)** ; b) à arbitrer (outil non Rust, licence des fichiers) — **reste ouverte** | C | non | 3 | utilisateur | — | [tilo-facturation](../crates/tilo-facturation/src/cii.rs) |
| D-FAC-05 | Facturation | Plateforme agréée et connecteur (factures, e-reporting) | a) connecteur interne sur l'API publique d'une PA immatriculée (aucun SDK propriétaire), transmissions et accusés en `EINV_TRANSMISSION` / `EREPORTING_LOT` ; b) dépôt manuel du lot préparé sur le portail de la PA | **a)** ; choix de la PA et format exact du flux 10 (annexe 6 des spécifications externes v3.3) à valider avec elle — **reste ouverte** | C, €, P | non | 3 | utilisateur | V-19 | [OC LEG-EINV-04, 07 à 09](legal/obligations-caisse.md) |
| D-FAC-06 | Facturation | Avoir partiel | a) avoir total seulement, puis nouvelle facture (V1) ; b) avoir partiel par lignes | **a)** — **reste ouverte** pour b) | C | non | 3 | utilisateur | — | [FON F-DOC-02](specifications/fonctionnalites.md) |
| D-FAC-07 | Facturation | Cadre de facturation (BT-23) d'une facture issue de tickets | a) toujours « TVA déjà collectée » (`B7` biens, `S7` services) : la vente est toujours dans l'e-reporting B2C préparé depuis les Z ; b) `B2` / `S2` (facture déjà payée) quand la vente n'a pas encore été transmise, en la retirant de l'e-reporting | **Tranché le 2026-12-21 (délégation) : a)** (LEG-EINV-10 ; pas de retrait a posteriori d'une donnée de Z chaîné) ; opération mixte : `B7` en attendant la lecture de XP Z12-014 | C | non | 2 | utilisateur | D-FAC-05 | [OC LEG-EINV-10](legal/obligations-caisse.md) |
| D-FAC-08 | Gouvernance | Droits d'émission des factures et des avoirs au back-office et par MCP | a) `FACTURE_EMETTRE` et `FACTURE_AVOIR` aux rôles gérant et comptable (REF § 9.2), sans validation ligne à ligne ; b) validation humaine de chaque facture créée par l'agent | **Tranché le 2026-12-21 (délégation) : a)** ; l'agent agit par la trace (auteur `MCP:<compte>` dans le canon de la facture et dans le miroir JET de l'avoir) | S, C | non | 2 | utilisateur | D-MCP-01, D-MCP-02 | [REF § 9.2](conception/schema-referentiel.md) |
| D-FAC-09 | Facturation | Arrondi de la TVA d'une facture couvrant plusieurs tickets face à la règle EN 16931 BR-CO-17 (TVA d'un taux = base × taux, arrondie) | a) la facture reprend la TVA collectée sur les tickets (somme des valeurs scellées) et signale un avertissement `BR-CO-17` dès qu'un écart existe pour un taux ; b) recalcul de la TVA sur la base totale (diverge des tickets déjà déclarés) | **a)** — **reste ouverte** (à valider avec l'expert-comptable et la PA) | C | non | 3 | utilisateur | D-FAC-04 | [tilo-facturation](../crates/tilo-facturation/src/cii.rs) |
| D-FAC-10 | Facturation | Ticket facturé puis corrigé en caisse : facture à régulariser (MET § 2.14, F-DOC-02) | a) signaler au back-office les factures dont un ticket a été corrigé, avoir émis à la main ; b) avoir proposé automatiquement, citant le ticket de correction, puis refacturation du reliquat | **a)** d'abord — **reste ouverte** (la refacturation du reliquat est refusée aujourd'hui, le ticket étant corrigé) | C | non | 3 | utilisateur | D-FAC-06 | [FON F-DOC-02](specifications/fonctionnalites.md) |

---

### 2.5 Décisions d'exploitation du poste et du serveur (D-EXP, lot L)

| ID | Domaine | Intitulé | Options | Défaut recommandé | Impact | Bloquant noyau | Lot | Dépendances | Source |
|---|---|---|---|---|---|---|---|---|---|
| D-EXP-01 | Exploitation | Chiffrement des sauvegardes du poste (F-ADM-04) | a) copie SQLite vérifiée dans le répertoire du poste, protégée par le système ; b) chiffrement AES-256-GCM, clé dérivée par HKDF-SHA-512 d'un secret de l'établissement ; c) b) et copie hors du poste | **a)** au MVP (l'intégrité reste prouvée par le chaînage et les signatures, la sauvegarde n'est jamais une archive) ; **b)** avant la mise en production — **reste ouverte** | S, P | non | 3 | ADR 0001 | [couverture MVP](specifications/couverture-mvp.md) |
| D-EXP-02 | Exploitation | Fréquence et rétention des sauvegardes du poste | a) après chaque Z et à la demande, 7 conservées ; b) en plus, toutes les N heures | **Tranché le 2026-12-22 (délégation) : a)** ; la purge ne touche que des copies, jamais la base | P | non | 2 | D-EXP-01 | crates/tilo-poste-noyau/src/noyau/exploitation.rs |
| D-EXP-03 | Exploitation | Période de la vérification d'intégrité (F-FIS-06) | a) poste toutes les 4 h, serveur par l'outil `integrite_controler` planifié chaque jour ; b) tâche serveur intégrée | **a)** au MVP ; b) avec la supervision (F-ADM-05) — **reste ouverte** pour le serveur | S | non | 2 | F-ADM-05 | apps/tilo-poste/src-tauri/src/service.rs |
| D-EXP-04 | Sécurité | Délai de verrouillage automatique du poste (F-SEC-03) | a) 3 min fixes ; b) paramètre d'établissement | **a)** au MVP ; b) avec les paramètres d'établissement — **reste ouverte** | métier | non | 2 | — | apps/tilo-poste/ui/src/App.tsx |
| D-EXP-05 | Exploitation | Plancher de restauration du poste (F-ADM-04, TECH-HORO-01) | a) restauration refusée sous le dernier accusé du serveur et sous une base courante lisible plus longue ; b) restauration libre tracée | **Tranché le 2026-12-22 (délégation) : a)** ; les enregistrements postérieurs à la sauvegarde et jamais accusés sont perdus et le JET `RESTAURATION` le consigne ; responsable exigé | C, S | non | 2 | — | crates/tilo-store-local/src/sauvegarde.rs |
| D-EXP-06 | Inaltérabilité | Forme de l'ancrage externe (F-FIS-15) | a) document `TILO-ANCRAGE/1` horodaté RFC 3161 et déposé en WORM, contrôlé par `tilo-verify export --ancrage` ; b) en plus, enregistrement `ANCRAGE` de `SRV-A` avec racine Merkle des têtes et des clôtures du jour (MS § 3.4.6) | **a)** livré ; **b)** reste à faire (changement de canon `SRV-A`, nouvelle justification à évaluer) — **reste ouverte** | C, S | non | 3 | D-A07 | crates/tilo-archivage/src/ancrage.rs |
| D-EXP-07 | Formats | Heure d'été du poste (F-ACC-06) | a) règle de l'Union européenne codée pour les fuseaux de l'Union, décalage fixe ailleurs (outre-mer) ; b) base IANA embarquée | **a)** (règle stable depuis la directive 2000/84/CE) ; b) si la suppression du changement d'heure est adoptée — **reste ouverte** | métier | non | 3 | — | crates/tilo-poste-noyau/src/services.rs |
| D-EXP-08 | Exploitation | Base de formation altérée qui empêche le poste de démarrer | a) intervention manuelle (comportement actuel) ; b) recréation de la seule base de formation, ancienne base conservée et recréation tracée | **b)** — **reste ouverte** | S, exploitation | non | 2 | TECH-ECOLE-01 | apps/tilo-poste/src-tauri/src/service.rs |
| D-EXP-09 | Sécurité | Rôle PostgreSQL de la borne de commande | a) `caisse_app`, commun aux services (comportement actuel) ; b) rôle dédié, limité aux commandes non fiscales et à la lecture de la carte | **b)** avant la mise en production — **reste ouverte** | S | non | 3 | ADR 0005 | crates/tilo-store-pg/src/borne.rs |
| D-EXP-10 | Exploitation | Ancienne instance du serveur relancée après une mise à jour | a) interdiction documentée ([docker.md](deploiement/docker.md), comportement actuel) ; b) démarrage refusé si une version plus récente a déjà écrit au JET, retour arrière volontaire à prévoir | **b)** — **reste ouverte** | C, exploitation | non | 3 | LEG-VERS-01 | crates/tilo-poste-virtuel/src/lib.rs |
| D-EXP-11 | Clôtures | Grand total perpétuel de l'ancienne caisse dans le premier Z de son successeur (CL § 4.6) | a) report inscrit au seul JET `COMPTEURS_REPORT` du successeur (comportement actuel) ; b) champ facultatif `report_source_precedente` dans le canon du Z, contrôlé par `tilo-verify` | **b)** avant la certification ; change le canon de clôture : serveur et `tilo-verify` à mettre à jour avant les postes — **reste ouverte** | C | non | 3 | D-INA-10 | crates/tilo-poste-noyau/src/noyau/succession.rs |
| D-EXP-12 | Sécurité | Certificat mTLS d'une caisse remplacée | a) laissé valide, ses lots nouveaux étant refusés (comportement actuel) ; b) révoqué au remplacement | **b)** — **reste ouverte** | S | non | 3 | D-STO-02 | crates/tilo-store-pg/src/organisation.rs |
| D-EXP-13 | Clôtures | Dernières ventes d'une caisse figée, sans Z final | a) signalées à l'archivage (comportement actuel) ; b) clôture de rattrapage scellée par le serveur ; c) Z final autorisé sur la source figée, avant transmission | à étudier avec le certificateur — **reste ouverte** | C | non | 3 | lié D-EXP-11 | crates/tilo-poste-noyau/src/sync.rs |
| D-EXP-14 | Exploitation | Caisse saine remplacée par erreur : le serveur refuse ensuite ses ventes | a) confirmation et motif exigés (comportement actuel) ; b) en plus, la caisse peut ouvrir le successeur même si sa base est intacte | **b)** — **reste ouverte** | exploitation | non | 2 | D-INA-10 | apps/tilo-mcp/src/organisation.rs |

## 3. Doublons et décisions liées fusionnés

| Décision retenue | Identifiants fusionnés | Nature | Remarque |
|---|---|---|---|
| **D-CERT-01** | D-14 (= D-STO-14), recommandation OC § 8.2, risque 5 d'etude-stockage, « rappel » d'AR § 21.3 | doublon | une seule question : certificat ou attestation ; l'organisme est traité à part (D-CERT-02) |
| **D-CLO-12** | D-A05 | doublon | même question (`.sha256` informatif) ; mêmes conclusions : non par défaut, à la demande, hors archive scellée, après amendement de l'ADR 0001 |
| **D-STO-07** | D-07 (= D-STO-07), D-A07 | fusion | D-A07 (TSA indisponible : attendre + TSA de repli) est le corollaire opérationnel du choix de deux TSA |
| **D-CLO-09** | D-12 (partie « conservation ») | remplacement | D-CLO-09 (10 ans, archives séparées) remplace la proposition « 1 an » de D-12 ; D-STO-12 ne garde que tiroir et synchronisation |
| **D-IHM-01 / D-IHM-02** | « Tauri + Leptos vs egui » et « WebView2 propriétaire » | liées (à trancher ensemble) | refuser WebView2 / WebKitGTK impose egui ; **tranchées ensemble le 2026-12-19** (ADR 0004 : Tauri 2 + React + Astryx, WebView2 / WebKitGTK acceptés) |
| **D-STO-16 / D-IHM-01 / D-IHM-02 / D-INA-15** | OS des postes, toolkit, runtime web, compteur TPM | liées | l'OS conditionne l'accès TPM (`tss-esapi` sous Linux, CNG sous Windows) et le moteur web |
| **D-STO-05 / D-CLO-07 / D-INA-06 / D-CLO-02** | seuils hors ligne, horloge, seuils JET, échéance J-etab | liées (paramètres fiscaux versionnés) | à valider en une seule séance « paramètres par défaut » |
| **D-CERT-02 / D-INA-02 / D-INA-12 / D-CLO-04** | contenu du JET et du canon | liées | dépendent du référentiel de l'organisme (MS R1, CL RC-4, IN RI-4) |
| **D-STO-13 / D-A09** | licence de `tilo-verify` et source vendorisé dans l'archive | liées | une licence permissive est un prérequis de D-A09 |
| **D-STO-01 / D-A14 / D-INA-13** | isolation par assujetti, arbres ERS, RLS | liées | la base par assujetti rend la RLS optionnelle et fixe le périmètre ERS |
| **D-INA-08** | addendum ADR 0001 | liée à D-STO-15 | prochain amendement de l'ADR 0001 ; à grouper avec D-CLO-12 (dérogation `.sha256`) |
| **D-MET-12** | D-FON-12 | doublon | même question (bons, cartes, comptes hors ligne) ; D-FON-12 (émis par une autre source : refus) est inclus dans le défaut de D-MET-12 |
| **D-MET-20** | D-FON-04 | doublon | acomptes et arrhes : non au MVP (D-MET-20), V2 avec tickets d'acompte et de solde liés (D-FON-04), après V-25 |
| **D-ARB-01 / D-CLO-05 / D-INA-04** | portée de `CORRECTION_REGLEMENT` | liées | D-ARB-01 fixe le libellé de D-CLO-05 |
| **D-ARB-02 / D-INA-01** | ADR 0002 | liées | à acter ensemble dans l'ADR 0002 |
| **D-MET-03 / D-MET-04 / D-MET-05 / D-MET-09 / D-MET-10 / D-MET-14 / D-CLO-04 / D-STO-09** | format des enregistrements scellés (`TICKET`, `IMPRESSION`) | liées | une séance « canon v1 », à soumettre au certificateur avant le gel |
| **D-MET-06 / D-MET-21 / D-CLO-06** | calculs de `tilo-domain` | liées | règles de calcul et d'arrondi uniques |
| **D-MET-08 / D-FON-02** | pesée | liées | architecture de pesée (D-FON-02) avant le traitement des codes à prix intégré (D-MET-08) ; V-23 |
| **D-MET-10 / D-FON-08 / D-MET-23 / D-FON-06 / D-CLO-04** | moyens de paiement particuliers et lignes hors CA | liées | dépendent de V-06 et V-24 |
| **D-MET-16 / D-INA-08** | authentification hors ligne, Argon2id | liées | paramètres Argon2id sur le matériel (V-18) |
| **D-MET-19 / D-INA-02** | catalogue JET | liées | `code_v = 2` après validation du `code_v = 1` |
| **D-MET-15 / D-STO-09 / D-A11** | RGPD | liées | minimisation dans le canon, pseudonymisation hors canon (V-30) |
| **D-FON-01 / D-FON-15** | périmètre MVP (note, facture) | liées | à confirmer avec les pilotes (V-37) |
| **D-FON-03 / D-FON-09** | vente en ligne | liées | source fiscale et PSP |
| **D-FON-07 / D-MET-01** | stocks dans le schéma `metier` | liées | — |
| **D-REF-14** | D-CAT-19 | doublon | même question (seuil du JET de lot) ; CAT applique D-REF-14 au catalogue |
| **D-CAT-22 / D-REF-08 / D-CAT-01 / D-CAT-06 / D-MET-05** | compléments du canon `TICKET` | liées | une seule séance « canon v1 » avec le certificateur ; D-CAT-22 rouvre partiellement D-MET-05 (tranchée b) |
| **D-CAT-17 / D-CAT-03 / D-MET-07** | instant de résolution du taux | liées | à valider ensemble par l'expert-comptable |
| **D-CAT-14 / D-REF-15** | unités | liées | CAT est propriétaire de `unite_constante` |
| **D-CAT-15 / D-REF-05** | forme des tables de versions | liées | même gabarit de colonnes et même `hash_contenu` |
| **D-CAT-20 / D-CAT-21 / D-REF-03 / D-INA-02** | catalogue JET `code_v = 1` | liées | nouveaux codes et domaine à intégrer avant le gel |
| **D-CAT-05 / D-CAT-13 / D-MET-08 / D-FON-02** | pesée et codes de balance | liées | — |

Bilan (révision du 2026-12-18) : 112 décisions recensées (17 D-STO, 14 D-CLO, 14 D-A, 15 D-INA, 6 D-IHM, 4 D-CERT, 2 D-TPE, 23 D-MET, 15 D-FON, 2 D-ARB) − 5 doublons fusionnés (D-STO-14, D-A05, D-A07, D-FON-04, D-FON-12) − 2 tranchées (D-STO-15, D-STO-17) = **105 ouvertes**. Points à vérifier : 20 V + 14 MV + 11 VF = 45 recensés − 7 fusionnés (MV-01 et VF-07 dans V-06, VF-08 dans V-19, MV-10 et VF-09 dans V-18, VF-01 dans V-23, VF-02 dans V-24) = **38 points**. **Révision du 2026-12-19** : + 47 décisions (30 D-CAT, 17 D-REF) − 1 doublon fusionné (D-CAT-19) = **159 recensées, 151 après fusion** ; 30 tranchées (2 constatées + 28 du lot 1) ; **123 ouvertes**.

---

## 4. Ordre de traitement recommandé

*Recalculé le 2026-12-18 (intégration de MET et FON) : 28 décisions en lot 1, 47 en lot 2, 30 en lot 3. Complété le 2026-12-19 (D-CAT, D-REF) : 42 en lot 1 (dont 28 tranchées), 77 en lot 2, 32 en lot 3.*

### 4.1 Lot 1 — indispensable avant de figer le noyau fiscal et d'initialiser le workspace (28 décisions)

Objectif : pouvoir créer le workspace (`Cargo.toml`, `deny.toml`, licences, liste des crates du périmètre fiscal), coder `tilo-domain` et `tilo-fiscal` (types, calculs et arrondis, compteurs, chaînage, clôtures) et **figer `canon_v = 1`, `code_v = 1` et le schéma des enregistrements scellés** (`TICKET`, `IMPRESSION`, `CLOTURE`, `JET`) sans refonte ultérieure. Le dossier de décision de chaque ligne est au § 7.

| Ordre | Décisions | Pourquoi maintenant |
|---|---|---|
| 1 | **D-CERT-04**, **D-CERT-01**, **D-CERT-02**, **D-CERT-03** | le référentiel de l'organisme peut imposer liste et ordre des champs signés, contenu du JET et du Z : à obtenir **avant** de figer les canons (MS R1). Le code peut démarrer en parallèle, pas le gel |
| 2 | **D-STO-13**, **D-MET-02** | licence et liste des crates du périmètre fiscal (`tilo-referentiel`) à inscrire dès le premier commit |
| 3 | **D-STO-06** | dépendances crypto de `tilo-fiscal` (signature / vérification, vecteurs ACVP en CI) |
| 4 | **D-INA-01**, **D-ARB-02** (→ finaliser l'**ADR 0002**) | trait `FiscalTx`, allocation sans trou et contraintes d'unicité réelles du DDL |
| 5 | **D-INA-10**, **D-CLO-10** | newtypes `Seq` / `NumDoc` et identifiants de source (`F-` pour la formation) |
| 6 | **D-ARB-01**, **D-CLO-05**, **D-INA-04**, **D-CLO-06**, **D-MET-21** | énumérations `nature` / `type_correction`, règle d'arrondi unique et symétrique de `tilo-domain` |
| 7 | **D-MET-03**, **D-MET-04**, **D-MET-05**, **D-MET-09**, **D-MET-10**, **D-MET-06**, **D-STO-09**, **D-CLO-04** | **format du ticket scellé** (canon `TICKET` : lignes parent / enfant, précisions, traçabilité, part de remise, lignes hors CA, opérateur) et calcul de TVA des menus |
| 8 | **D-MET-14**, **D-INA-12**, **D-INA-02** | canon `IMPRESSION` (gabarit) et catalogue du JET `code_v = 1` |
| 9 | **D-CLO-08** | calendrier fiscal (exercices) dans le moteur de clôture |

Les **6 décisions D-MET qui touchent le format des enregistrements scellés** sont D-MET-03, D-MET-04, D-MET-05, D-MET-09, D-MET-10 (canon `TICKET`) et D-MET-14 (canon `IMPRESSION`) ; D-MET-02, D-MET-06 et D-MET-21 sont en lot 1 parce qu'elles fixent la structure du workspace ou un calcul de `tilo-domain`. Tant que le lot 1 n'est pas tranché, coder avec les options par défaut **sans figer** les versions de canon.

**Complément du 2026-12-19 (lot 1 rouvert, 14 décisions ouvertes)** : D-CAT-01, D-CAT-06, D-CAT-22, D-REF-08 (compléments du canon `TICKET`, séance « canon v1 ») ; D-CAT-20, D-REF-03 (catalogue JET `code_v = 1`) ; D-CAT-17, D-CAT-25 (règles de calcul de `tilo-domain`) ; D-CAT-02, D-CAT-04, D-CAT-09, D-CAT-12, D-CAT-15, D-CAT-16 (structure du catalogue et des séries datées, à figer avant le DDL du référentiel).

### 4.2 Lot 2 — avant le premier poste fonctionnel (47 décisions)

- **Plateforme et IHM** : D-STO-16, D-IHM-05 ; D-IHM-01, D-IHM-02 et D-IHM-03 **tranchées le 2026-12-19** (validation de l'ADR 0004).
- **Clés, PKI et authentification du poste** : D-STO-02, D-STO-03 (délai IANA : lancer tôt), D-INA-15, D-INA-08 (addendum ADR 0001), D-MET-16.
- **Isolation, gouvernance et données de gestion** : D-STO-01, D-STO-10, D-MET-01.
- **Paramètres par défaut** (une séance) : D-STO-05, D-STO-11, D-CLO-01, D-CLO-02, D-CLO-03, D-CLO-07, D-CLO-11, D-CLO-14, D-INA-05, D-INA-06, D-INA-07, D-INA-09, D-INA-11.
- **Poste et JET** : D-INA-03, D-INA-14, D-MET-19 (codes `code_v = 2`).
- **Mode formation** : D-STO-12, D-CLO-09.
- **RGPD** : D-A11, D-MET-15.
- **Paiements et TPE** : D-TPE-01, D-MET-11, D-MET-12 (+ D-FON-12), D-FON-08.
- **Encaissement, pesée, tarification** : D-MET-07, D-MET-08, D-FON-02.
- **Restauration et sessions** : D-MET-17, D-MET-18, D-FON-13.
- **Périmètre MVP / V1** : D-FON-01, D-FON-07, D-FON-10, D-FON-15.
- **Catalogue et prix (ajout du 2026-12-19)** : D-CAT-03, D-CAT-05, D-CAT-07, D-CAT-08, D-CAT-10, D-CAT-11, D-CAT-13, D-CAT-14, D-CAT-18, D-CAT-21, D-CAT-23, D-CAT-24, D-CAT-26, D-CAT-27, D-CAT-28, D-CAT-30.
- **Référentiel (ajout du 2026-12-19)** : D-REF-01, D-REF-02, D-REF-04, D-REF-05, D-REF-06 (**tranchée le 2026-12-19**), D-REF-07, D-REF-09, D-REF-11, D-REF-12, D-REF-13, D-REF-14 (+ D-CAT-19), D-REF-15, D-REF-16, D-REF-17.

### 4.3 Lot 3 — avant certification et mise en production (30 décisions)

- **Infrastructure de confiance** : D-STO-04 (HSM), D-STO-07 (TSA, + D-A07), D-CLO-13.
- **Archivage** : D-A01, D-A02, D-A03, D-A04, D-A06, D-A08, D-A09, D-A10, D-A12, D-A13, D-A14, D-STO-08, D-CLO-12 (+ D-A05).
- **Comptabilité et traitements fiscaux à valider** : D-MET-13, D-MET-20 (+ D-FON-04), D-MET-22, D-MET-23.
- **Sécurité complémentaire** : D-INA-13, D-IHM-06 (mises à jour signées ML-DSA-87), D-DEP-01 (signature des images de conteneur, ajout du 2026-12-19).
- **Périmètre fonctionnel** : D-IHM-04 (sites web, **tranchée le 2026-12-19**, ADR 0004), D-TPE-02 (protocole TPE phase 2), D-FON-03, D-FON-05, D-FON-06, D-FON-09, D-FON-11, D-FON-14.
- **Catalogue et référentiel (ajout du 2026-12-19)** : D-CAT-29 (régime de la marge), D-REF-10 (durées RGPD).

Le **format d'archive `FR-TILO-ARCHIVE/1`** dépend aussi de D-CERT-02 (lot 1) et des normes de restitution de l'administration (§ 5).

---

## 5. Points [à vérifier] externes

Consolidation de MS § 14.2, CL § 18.2, AR § 21.4, IN § 12.2, OC § 6, § 8.2, § 11, de l'étude IHM, de MET § 8.2 (MV-xx) et de FON § 7.2 (VF-xx). Colonne « Qui » = interlocuteur (expert-comptable, certificateur, DGFiP, fournisseur, juriste…). « Décisions » = décisions du § 2 qui en dépendent.

| # | Point à vérifier | Qui | Comment | Décisions |
|---|---|---|---|---|
| V-01 | Référentiel **NF525** : version en vigueur, liste et ordre des champs signés, JET (événements, motifs, journal distinct ou non), mentions du duplicata et du Z, GT en valeur absolue, opérations provisoires | Infocert / AFNOR Certification | inscription (le référentiel est remis après inscription), demande de pré-audit / « attestation d'avancement » | D-CERT-02, D-INA-02, D-INA-12, D-CLO-04 |
| V-02 | Référentiel **LNE v1.8** en français ; acceptation de **ML-DSA-87 en parallèle d'ECDSA P-384**, du schéma « signature d'un TBS contenant le hash », de la règle de la signature orpheline, de l'agrégation des suppressions de panier, d'un Z de secours au démarrage | BYCYB (LNE) | demande écrite et réunion de cadrage avant devis ; obtenir la version FR | D-CERT-02, D-INA-12, D-CLO-03 |
| V-03 | Statut de l'**attestation éditeur** après 2027 : décret CIBS L. 216-40, mise à jour de BOI-CF-COM-20-60, modèle BOI-LETTRE-000242 version 2026 | juriste fiscal / expert-comptable | veille Légifrance (décrets R./D. 216-*) et BOFiP ; loi de finances 2027 (JO fin décembre 2026) | D-CERT-01, D-CERT-04 |
| V-04 | **Normes de restitution** des archives fixées par l'administration (CGI 286 I 3° bis dernier alinéa) ; arrêté FEC (continuité d'`EcritureNum`) | DGFiP (bureau GF-3C / service du contrôle fiscal), expert-comptable | BOFiP, arrêtés, impots.gouv.fr ; question écrite au service des impôts des entreprises si rien n'est publié | format `FR-TILO-ARCHIVE/1`, D-A01 à D-A04 |
| V-05 | Alignement du **BOFiP (§ 155, § 250)** et du référentiel LNE (exig. 11, 16, 17) sur **10 ans** ; marge de rétention + 1 an | expert-comptable, BYCYB | veille BOFiP ; question à l'organisme | D-CLO-09, D-A13, rétention WORM |
| V-06 *(+ MV-01, VF-07)* | Traitement TVA et CA des **bons polyvalents** (CGI 256 ter) et à usage unique, consignes, recharges cashless, dons, **pourboires**, **acomptes**, points de fidélité (remise ou moyen de paiement) ; mentions légales d'un ticket Z (TVA intracommunautaire, SIRET) ; mentions d'un bon d'avoir | **expert-comptable** | consultation écrite, sources primaires (CGI, BOFiP) | D-CLO-04, D-MET-06, D-MET-10, D-MET-13, D-MET-20, D-MET-23, D-FON-06 |
| V-07 | Premier exercice > 12 mois et archive « au plus un an ou un exercice » (LNE exig. 11) | BYCYB / Infocert | question écrite | D-CLO-08, D-A12 |
| V-08 | Durée de conservation des données du **mode école** (BOI § 50) | expert-comptable, organisme | lecture BOI § 50 + question à l'organisme | D-CLO-09 |
| V-09 | **Prestataires d'horodatage** qualifiés (liste de confiance ANSSI / eIDAS) acceptant **SHA-512** ; disponibilité d'un horodatage post-quantique | équipe projet | TSL ANSSI, demandes de devis à au moins trois TSA qualifiées, test d'une requête RFC 3161 en SHA-512 | D-STO-07, D-CLO-13 |
| V-10 | **HSM** avec `CKM_ML_DSA` (PKCS#11 3.2), micrologiciel ML-DSA, jetons matériels ML-DSA | équipe sécurité | demandes aux fabricants (fiches produit, certificats FIPS 140-3 / CC), test sur matériel prêté | D-STO-04 |
| V-11 | **TPM 2.0 v185** (ML-DSA) chez Infineon, ST, Nuvoton ; P-384 et SRK ECC P-384 / AES-256 sur les PC de caisse ciblés ; endurance des compteurs NV ; `tss-esapi` 8.x ; liaison CNG / Platform Crypto Provider sous Windows | équipe sécurité, fournisseurs de matériel | fiches techniques, banc d'essai sur les modèles retenus | D-STO-16, D-INA-15 |
| V-12 | `aws-lc-rs` : exposition du contexte ML-DSA, couverture ML-DSA par la validation FIPS 140-3 d'AWS-LC, compilation Windows ; audit indépendant de `fips204` ; ML-DSA dans X.509 (`rcgen`, `x509-cert`, `webpki`, RFC LAMPS final) | équipe projet | CMVP du NIST, dépôts et changelogs, compilation CI Windows et Linux | D-STO-06 |
| V-13 | ML-DSA dans **CMS** (`openssl cms` / `openssl ts`, crate `cms`) ; implémentation de référence **RFC 4998** (ERS) pour les tests croisés | équipe projet | test OpenSSL 3.5+ ; recherche d'implémentations (Java, C) pour vecteurs | D-A06, D-A14 |
| V-14 | **Object Lock COMPLIANCE chez Scaleway et OVHcloud** : rétention par défaut, écriture conditionnelle, `x-amz-checksum-sha512`, en-têtes de verrou en multipartie, taille maximale d'objet, journal d'accès | équipe infra | documentation fournisseurs + tests d'intégration en mode GOVERNANCE sur compartiments de test, puis support commercial | D-STO-08, D-A08 |
| V-15 | Durée de vie et normes des **disques optiques** d'archivage ; qualification d'un NAS WORM | équipe infra | normes ISO, fiches fabricants | D-STO-08 |
| V-16 | **Caisse-AP** : conditions de la licence de la spécification v3.20 (prix constaté le 2026-12-21 : 950 € ; droit de redistribuer un adaptateur compilé, mises à jour) ; **nexo Retailer** : spécifications gratuites sous EULA (constaté le 2026-12-21), prise en charge par les TPE vendus en France à vérifier ([etude-protocoles-tpe.md](etudes/etude-protocoles-tpe.md)) | équipe projet | Association du Paiement ; nexo standards ; banques acquéreuses | D-TPE-02 |
| V-17 | PostgreSQL 18/19 et pgaudit ; triggers `TRUNCATE` sur partitions, `event_triggers`, `SET ON PARAMETER` ; rusqlite 0.44 (authorizer, `SQLITE_DBCONFIG_DEFENSIVE`) | équipe projet | tests d'intégration sur la version cible | D-INA-01, D-INA-03 |
| V-18 *(+ MV-10, VF-09)* | Performances **ML-DSA-87** et paramètres **Argon2id** (mémoire, temps) supportables sur le matériel de caisse ciblé (dont ARM) ; matériel de référence (RAM, stockage) pour ENF-02, ENF-05, ENF-16 [à mesurer] | équipe projet, fournisseurs de matériel | bancs `criterion` sur le matériel retenu | D-STO-06, D-STO-16, D-MET-16 |
| V-19 *(+ VF-08)* | Calendrier **e-reporting** B2C (01/09/2027 pour les PME) et formats de la facture électronique du socle | expert-comptable | impots.gouv.fr, BOFiP | lot 3 (points d'extension MS § 12.4), D-FON-15 |
| V-20 | Crates d'outillage (`jiff`, `qrcode`, `cargo-mutants`, `cargo-public-api`, LazyFS, `libfaketime`, `typst` PDF/A) : versions et licences au moment de l'implémentation ; valeur `encoding` d'un CSV avec BOM dans Table Schema | équipe projet | crates.io, `cargo deny check` | D-A03, D-STO-13 |
| V-21 *(MV-07)* | Acceptation par le certificateur : prix libre sans `PRIX_MODIFIE`, devis accepté chargé sans `PRIX_MODIFIE`, absence de JET pour un panier web abandonné, granularité des imports de référentiel | **certificateur** (BYCYB / Infocert, avec V-01, V-02) | question écrite lors du cadrage | D-CERT-02, D-MET-02, D-MET-19 ; [MET § 8.2](conception/modele-donnees-metier.md) |
| V-22 *(MV-02)* | Ventilation de la TVA d'un menu : base de répartition admise (prix à la carte, coûts, forfait) | **expert-comptable** | consultation écrite, BOFiP TVA restauration | D-MET-06 ; [MET § 8.2](conception/modele-donnees-metier.md) |
| V-23 *(MV-03 + VF-01)* | Métrologie légale : mentions des préemballés à poids variable et des pesées ; instruments de pesage approuvés en vente directe ; une caisse qui calcule un prix depuis le poids d'une balance connectée est-elle évaluée avec la balance (IPFNA) ? | **organisme de métrologie / DGCCRF**, fabricant de balances | question écrite, fiches d'approbation | D-MET-08, D-FON-02 ; [MET § 8.2](conception/modele-donnees-metier.md), [FON § 7.2](specifications/fonctionnalites.md) |
| V-24 *(MV-04 + VF-02)* | Règles des titres-restaurant au 01/01/2027 : dématérialisation, plafond journalier, produits éligibles | **expert-comptable**, émetteurs de titres | textes en vigueur (code du travail, décrets) | D-FON-08, D-MET-10 ; [MET § 8.2](conception/modele-donnees-metier.md), [FON § 7.2](specifications/fonctionnalites.md) |
| V-25 *(VF-03)* | Exigibilité de la TVA sur les acomptes de livraisons de biens | **expert-comptable** | consultation écrite (CGI, BOFiP) | D-MET-20 (+ D-FON-04) ; [FON § 7.2](specifications/fonctionnalites.md) |
| V-26 *(VF-04)* | Mentions exactes de la note de prestation (arrêté de 1983) et de la note de restaurant (LEG-TICKET-03) | **juriste / DGCCRF** | textes, question écrite | D-FON-01 ; [FON § 7.2](specifications/fonctionnalites.md) |
| V-27 *(VF-05)* | Applicabilité de l'European Accessibility Act (loi de transposition) aux bornes et au e-commerce des petites entreprises | **juriste** | lecture de la loi de transposition et des exemptions micro-entreprises | D-FON-10 ; [FON § 7.2](specifications/fonctionnalites.md) |
| V-28 *(MV-05)* | Taux de TVA par territoire (Corse, DOM) et liste des classes fiscales à prévoir | **expert-comptable** | CGI, BOFiP | D-MET-02, D-MET-05 ; [MET § 8.2](conception/modele-donnees-metier.md) |
| V-29 *(MV-06)* | Mention exacte de franchise en base (art. 293 B) et mentions de facture (art. 242 nonies A ann. II CGI) | **expert-comptable** | CGI | D-FON-15 ; [MET § 8.2](conception/modele-donnees-metier.md) |
| V-30 *(MV-09)* | Compatibilité RGPD de la pseudonymisation (UUID client recopié) et de la conservation des factures ; durée de conservation commerciale des fiches clients | **DPO / CNIL** (référentiel « gestion commerciale ») | lecture du référentiel CNIL, avis du DPO | D-MET-15, D-STO-09, D-A11 ; [MET § 8.2](conception/modele-donnees-metier.md) |
| V-31 *(MV-11)* | Intégration du rôle `caisse_metier` dans la matrice des rôles PostgreSQL (IN § 3.2) | équipe projet | relecture IN § 3.2 | D-MET-01 ; [MET § 8.2](conception/modele-donnees-metier.md) |
| V-32 *(MV-08)* | Unicité de la facturation d'un ticket quand plusieurs sources peuvent facturer (hors ligne) | équipe projet (ingestion) ; **certificateur** | conception de l'ingestion, question écrite | D-FON-15 ; [MET § 8.2](conception/modele-donnees-metier.md) |
| V-33 *(MV-12)* | Cohérence TPE autonome / `PAIEMENT_TENTATIVE` (MS § 6.4 l'exige pour l'électronique intégré) | équipe projet | relecture MS § 6.4 | D-TPE-01 ; [MET § 8.2](conception/modele-donnees-metier.md) |
| V-34 *(MV-13)* | Remboursement d'un retour sur une carte cadeau ou un compte (recrédit) admissible comme « moyen d'origine » | **expert-comptable** | consultation écrite | D-INA-04, D-MET-12 ; [MET § 8.2](conception/modele-donnees-metier.md) |
| V-35 *(VF-06)* | Obligations d'information sur les allergènes (vrac, restauration) et support attendu du logiciel | **DGCCRF** | textes (règlement INCO), question écrite | — ; [FON § 7.2](specifications/fonctionnalites.md) |
| V-36 *(VF-10)* | Présence du FEC dans Dolibarr (étude fonctionnelle vs analyse de code) | équipe projet | relecture du code source de référence | D-MET-22 ; [FON § 7.2](specifications/fonctionnalites.md) |
| V-37 *(VF-11)* | Acceptabilité, pour les pilotes, d'un MVP sans facture ni balance | **utilisateur** (pilotes) | entretiens pilotes | D-FON-15, D-FON-02, D-FON-01 ; [FON § 7.2](specifications/fonctionnalites.md) |
| V-38 *(MV-14)* | Le régime de consommation recopié (D-MET-05) est-il exigé pour justifier un taux réduit en restauration lors d'un contrôle ? | **expert-comptable**, **certificateur** | consultation écrite | D-MET-05 ; [MET § 8.2](conception/modele-donnees-metier.md) |
| V-39 | Justificatif d'une vente à distance : le ticket proposé en ligne (original, puis un duplicata) suffit-il, ou faut-il l'envoyer sur un support durable avec la confirmation de commande ? Aucune source officielle propre au ticket de caisse trouvée le 2026-12-22 | **juriste**, **certificateur** | consultation écrite ; C. conso., textes nationaux non lus (Légifrance refusé) | [OC § 5.12](legal/obligations-caisse.md) (LEG-WEB-02) |
| V-40 | Droit de rétractation pour des plats ou produits portant une date de durabilité minimale : la fiche F10485 les exclut de l'exception des denrées périssables | **juriste** | lecture de C. conso. L. 221-28 sur Légifrance | [OC § 5.12](legal/obligations-caisse.md) (LEG-WEB-04) |
| V-41 | Contrats en ligne d'au moins 120 € : durée et contenu de l'archivage dû au consommateur (C. conso. L. 213-1, cité par la fiche F23455), et compatibilité avec l'effacement des coordonnées | **juriste** | lecture du texte et de son décret | [ADR 0006](adr/0006-site-poste-virtuel.md) |

---

## 6. Journal des décisions tranchées

Lot 1 tranché le 2026-12-18. *(délégation)* : l'utilisateur, non expert-comptable, a délégué explicitement ces choix à l'assistant après recherche (« lance les recherches et tranche au mieux ») ; ils sont **à confirmer** par l'expert-comptable ou le certificateur indiqué dans la fiche du § 7 avant le gel de `canon_v = 1` / `code_v = 1`. Sources de la recherche : loi n° 2026-103 art. 125 et ACTU-2026-00073 (attestation rétablie) ; BOI-TVA-LIQ-30-20-10-20 § 70 à 80 (ventilation des menus au prorata des prix à la carte) ; règles d'usage du titre-restaurant (aucun rendu de monnaie, C. trav. R. 3262-10 [à vérifier]) ; C. com. L. 123-12 et pratique comptable (premier exercice ≤ 24 mois).

| Date | ID | Option retenue | Report (ADR ou document source) |
|---|---|---|---|
| 2026-12-18 | D-STO-15 | ADR 0001 amendé (ML-KEM-1024 dans rustls) | [ADR 0001](adr/0001-cryptographie-post-quantique.md) |
| 2026-12-18 | D-STO-17 | TECH-STO-03 renvoie à l'ADR 0001 | [OC § 7](legal/obligations-caisse.md) |
| 2026-12-21 | D-STO-18 | c) version de livraison commune aux binaires serveur (`<semver>+<empreinte du périmètre fiscal>`) ; une source par binaire écartée (clés par source, confiance des postes, chaîne d'archives unique) *(délégation)* | [MS § 3.2](conception/modele-stockage.md), [perimetre-fiscal.md](certification/perimetre-fiscal.md) |
| 2026-12-18 | D-CERT-04 | a) logiciel édité et vendu à des tiers (licence ou SaaS multi-client) | [ADR 0003](adr/0003-diffusion-justification-licences.md) |
| 2026-12-18 | D-CERT-01 | a) certificat d'un organisme accrédité (l'attestation, rétablie par la loi n° 2026-103 art. 125, reste juridiquement instable : L. 80 O et 1770 duodecies ne visent que le certificat) *(délégation)* | [ADR 0003](adr/0003-diffusion-justification-licences.md) |
| 2026-12-18 | D-CERT-02 | a) LNE / BYCYB, à confirmer sur devis ; NF525 seulement si un client l'exige *(délégation)* | [ADR 0003](adr/0003-diffusion-justification-licences.md) |
| 2026-12-18 | D-CERT-03 | a) inscription immédiate pour obtenir le référentiel avant le gel des canons *(délégation)* | [ADR 0003](adr/0003-diffusion-justification-licences.md) |
| 2026-12-18 | D-STO-13 | `tilo-verify` (ex-`caisse-verify`) sous Apache-2.0 OR MIT ; reste du projet : c) propriétaire (suite de D-CERT-04 a) | [ADR 0003](adr/0003-diffusion-justification-licences.md) |
| 2026-12-18 | D-MET-02 | a) crate du référentiel dans le périmètre fiscal | registre ; report dans le document source à faire |
| 2026-12-18 | D-STO-06 | a) `aws-lc-rs` en signature + vérification différentielle RustCrypto (déjà en place dans `tilo-fiscal`) | ADR 0001 ; `crates/tilo-fiscal` |
| 2026-12-18 | D-INA-01 | a) registre monotone + `SELECT … FOR UPDATE` ; ADR 0002 accepté | [ADR 0002](adr/0002-allocation-sequences-et-verrous.md) (accepté) |
| 2026-12-18 | D-ARB-02 | a) aligner l'ADR 0002 et IN sur la contrainte d'unicité de MS | [ADR 0002](adr/0002-allocation-sequences-et-verrous.md) ; IN à aligner |
| 2026-12-18 | D-INA-10 | 8 chiffres minimum + suffixe de génération (`P03` → `P03B`) | registre ; report dans le document source à faire |
| 2026-12-18 | D-CLO-10 | a) préfixe `F-` | registre ; report dans le document source à faire |
| 2026-12-18 | D-ARB-01 | B) valeur `CORRECTION_REGLEMENT` conservée dès `canon_v = 1` ; D-CLO-05 ne porte que sur une nature dédiée | registre ; report dans le document source à faire |
| 2026-12-18 | D-CLO-05 | a) pas de nature dédiée au MVP (annulation + ré-émission) | registre ; report dans le document source à faire |
| 2026-12-18 | D-INA-04 | a) retour sans ticket d'origine interdit au MVP *(délégation)* | registre ; report dans le document source à faire |
| 2026-12-18 | D-CLO-06 | a) pas d'arrondi de caisse | registre ; report dans le document source à faire |
| 2026-12-18 | D-MET-21 | a) demi-unité en s'éloignant de zéro (symétrique) | registre ; report dans le document source à faire |
| 2026-12-18 | D-MET-03 | a) `role`, `parent_num`, `pu_ttc_affiche`, en-tête `COMPOSITION` *(délégation)* | registre ; report dans le document source à faire |
| 2026-12-18 | D-MET-04 | a) précisions non scellées (préparation seulement) | registre ; report dans le document source à faire |
| 2026-12-18 | D-MET-05 | b) `base_calcul` et `instrument_id` seuls ; le reste en `details` de JET *(délégation)* | registre ; report dans le document source à faire |
| 2026-12-18 | D-MET-09 | a) part de remise de ticket portée par ligne | registre ; report dans le document source à faire |
| 2026-12-18 | D-MET-10 | a) refus du surplus (le titre-restaurant ne donne jamais lieu à rendu) *(délégation)* | registre ; report dans le document source à faire |
| 2026-12-18 | D-MET-06 | c) deux modes par composition, a) prorata des prix à la carte par défaut (BOI-TVA-LIQ-30-20-10-20 § 70 à 80) *(délégation)* | registre ; report dans le document source à faire |
| 2026-12-18 | D-STO-09 | a) nom d'affichage court + identifiant technique de l'opérateur | registre ; report dans le document source à faire |
| 2026-12-18 | D-CLO-04 | a) champ `regime` dès v1, seule valeur `CA` autorisée *(délégation)* | registre ; report dans le document source à faire |
| 2026-12-18 | D-MET-14 | a) `gabarit {id, version, hash}` scellé dans le canon | registre ; report dans le document source à faire |
| 2026-12-18 | D-INA-12 | agrégation dans le ticket ou l'abandon (réversible) *(délégation)* | registre ; report dans le document source à faire |
| 2026-12-18 | D-INA-02 | a) JET miroirs obligatoires *(délégation)* | registre ; report dans le document source à faire |
| 2026-12-18 | D-CLO-08 | proposition CL § 4.5 : fin de mois obligatoire, exercice ≤ 24 mois (C. com. L123-12 : premier exercice au plus 24 mois) *(délégation)* | registre ; report dans le document source à faire |
| 2026-12-19 | D-IHM-01 | c) Tauri 2 + React 19 + Astryx, backend Rust local (au lieu de Leptos / egui) ; validation de l'ADR 0004 | [ADR 0004](adr/0004-stack-ihm-et-acces-donnees.md) (accepté) |
| 2026-12-19 | D-IHM-02 | a) WebView2 et WebKitGTK acceptés comme composants du système, exception consignée ; validation de l'ADR 0004 | [ADR 0004](adr/0004-stack-ihm-et-acces-donnees.md) (accepté) |
| 2026-12-19 | D-IHM-03 | c) Laravel Rust + Inertia + React 19 + Astryx ; validation de l'ADR 0004 | [ADR 0004](adr/0004-stack-ihm-et-acces-donnees.md) (accepté) |
| 2026-12-19 | D-IHM-04 | c) Laravel Rust, vues Jinja / htmx ou Inertia React selon les pages ; validation de l'ADR 0004 | [ADR 0004](adr/0004-stack-ihm-et-acces-donnees.md) (accepté) |
| 2026-12-19 | D-REF-06 | b) WebAuthn : ES384 accepté et préféré, ES256 toléré pour la seule ouverture de session du back-office (Windows Hello, Touch ID, Android) ; EdDSA et RS256 refusés ; aucune valeur probante (preuve fiscale : signatures du registre) | [addendum 1 à l'ADR 0001](adr/0001-addendum-1-second-facteur-webauthn.md) (accepté) ; `apps/tilo-backoffice` |
| 2026-12-21 | D-MCP-02 | b) politique `TILO_MCP_VALIDATION_FISCALE` : `HUMAIN` (défaut) ou `AGENT_MANDATE` (l'agent valide ses propositions par mandat, tracé au JET) ; décision par lot ; motif : pilotage par l'IA, aucune opération manuelle et répétitive | REF § 1.5 ; `apps/tilo-mcp`, `apps/tilo-backoffice`, `tilo-store-pg` (`importer_catalogue_valide`), `tilo-fiscal` (`PARAM_FISCAL_MODIFIE.validation?`) |
| 2026-12-21 | D-INT-01 | b) abstraction `TerminalPaiement`, simulateur et protocole de démonstration ; adaptateur Caisse-AP après achat *(délégation)* | `tilo-fiscal` (`paiement.rs`, `TypeEnr::PAIEMENT_TENTATIVE`), `crates/tilo-tpe`, `tilo-poste-noyau` (`paiement_carte.rs`), `apps/tilo-poste`, `tools/tilo-simulateur` |

---

## 7. Lot 1 — dossier de décision

Une fiche par décision du lot 1, dans l'ordre du § 4.1. « Si défaut retenu » = conséquence de l'option par défaut recommandée. « Qui tranche » : **utilisateur seul**, **avec expert-comptable** ou **avec certificateur**.

### D-CERT-04 — Modèle de diffusion du logiciel

- **Question** : Le logiciel sera-t-il vendu à des tiers ou utilisé en interne par un assujetti ?
- **Contexte** : Conditionne la voie de justification (l'attestation éditeur est exclue pour un usage interne, BOI § 375), l'opérateur de la PKI (D-STO-02) et le modèle d'isolation (D-STO-01).
- **Options** :
  - a) édition / vente à des tiers (SaaS ou licence) — + marché adressable, certificat réutilisable / − coût de certification et de support porté par l'éditeur
  - b) usage interne d'un assujetti — + périmètre réduit / − certificat obligatoire quand même, pas d'amortissement
- **Recommandation** : à préciser par l'utilisateur (choix d'activité, pas technique) ; la conception actuelle suppose a).
- **Décision** : **tranchée le 2026-12-18 : a) logiciel édité et vendu à des tiers (licence ou SaaS multi-client)**.
- **Si défaut retenu** : La conception reste valable pour a) ; b) simplifie la PKI (D-STO-02 b) sans changer le noyau.
- **Dépendances** : — ; ← D-CERT-01, D-STO-01, D-STO-02
- **Qui tranche** : utilisateur seul

### D-CERT-01 — Voie de justification fiscale

- **Question** : Certificat d'un organisme accrédité ou attestation individuelle de l'éditeur ?
- **Contexte** : Les textes 2027 (L. 80 O, art. 1770 duodecies) ne visent que le certificat ; l'attestation reste incertaine après 2027 (V-03).
- **Options** :
  - a) certificat — + seule voie sûre après 2027, argument commercial / − coût et délai d'audit
  - b) attestation éditeur — + gratuite et rapide / − statut incertain, exclue en usage interne
- **Recommandation** : **a) certificat** : seule voie juridiquement stable pour un logiciel destiné au marché.
- **Décision** : **tranchée le 2026-12-18 : a) certificat d'un organisme accrédité (l'attestation, rétablie par la loi n° 2026-103 art. 125, reste juridiquement instable : L. 80 O et 1770 duodecies ne visent que le certificat)**. Tranchée par l'assistant sur délégation explicite de l'utilisateur (« lance les recherches et tranche au mieux ») ; **à confirmer** par la personne citée dans « Qui tranche » avant le gel des canons.
- **Si défaut retenu** : Engagement d'un organisme (D-CERT-02/03) et budget d'audit ; le gel des canons attend le référentiel.
- **Dépendances** : D-CERT-04 ; V-03
- **Qui tranche** : utilisateur avec expert-comptable (ou juriste fiscal)

### D-CERT-02 — Organisme certificateur

- **Question** : LNE (BYCYB) ou NF525 (Infocert / AFNOR) ?
- **Contexte** : Le référentiel de l'organisme fixe liste et ordre des champs signés, contenu du JET et du Z. LNE v1.8 est public et déjà mappé ; NF525 n'est remis qu'après inscription.
- **Options** :
  - a) LNE / BYCYB — + référentiel lisible, exigences 1-21 déjà mappées / − notoriété commerciale moindre selon les secteurs
  - b) NF525 — + marque connue des clients / − référentiel inconnu avant inscription, risque de reprise des canons
- **Recommandation** : **a) LNE par défaut**, à confirmer sur devis ; NF525 seulement si un client l'exige.
- **Décision** : **tranchée le 2026-12-18 : a) LNE / BYCYB, à confirmer sur devis ; NF525 seulement si un client l'exige**. Tranchée par l'assistant sur délégation explicite de l'utilisateur (« lance les recherches et tranche au mieux ») ; **à confirmer** par la personne citée dans « Qui tranche » avant le gel des canons.
- **Si défaut retenu** : Les canons sont alignés sur LNE v1.8 ; ML-DSA-87 + ECDSA P-384 doit être accepté par écrit (V-02).
- **Dépendances** : D-CERT-01 ; V-01, V-02 ; ← D-INA-02, D-INA-12, D-MET-03/05/09/14, D-CLO-04
- **Qui tranche** : utilisateur avec certificateur (devis, cadrage)

### D-CERT-03 — Calendrier d'engagement avec l'organisme

- **Question** : S'inscrire maintenant ou après le MVP ?
- **Contexte** : Obtenir le référentiel et un pré-audit avant de figer `canon_v = 1` évite une refonte des formats scellés.
- **Options** :
  - a) inscription immédiate — + référentiel et pré-audit avant le gel / − dépense engagée tôt
  - b) après le MVP — + dépense différée / − risque de reprendre canons et JET
- **Recommandation** : **a)** : le coût d'une refonte des canons dépasse celui d'une inscription anticipée.
- **Décision** : **tranchée le 2026-12-18 : a) inscription immédiate pour obtenir le référentiel avant le gel des canons**. Tranchée par l'assistant sur délégation explicite de l'utilisateur (« lance les recherches et tranche au mieux ») ; **à confirmer** par la personne citée dans « Qui tranche » avant le gel des canons.
- **Si défaut retenu** : Prise de contact BYCYB (demande écrite, réunion de cadrage) dans les prochaines semaines.
- **Dépendances** : D-CERT-02
- **Qui tranche** : utilisateur avec certificateur

### D-STO-13 — Licence de `tilo-verify` et du projet

- **Question** : Quelle licence pour le vérificateur indépendant et pour le reste du projet ?
- **Contexte** : `tilo-verify` est vendorisé dans l'archive (D-A09) pour un contrôleur : une licence permissive est un prérequis. La licence doit figurer dans `Cargo.toml`, `deny.toml` et les en-têtes dès le premier commit.
- **Options** :
  - a) Apache-2.0 OR MIT — + standard Rust, compatible avec tout / − aucune protection du code
  - b) Apache-2.0 seul — + clause brevets / − moins usuel en Rust
  - c) projet propriétaire + `tilo-verify` libre — + protège le produit / − deux régimes à gérer
- **Recommandation** : **`tilo-verify` Apache-2.0 OR MIT** ; reste du projet : c) si diffusion commerciale (D-CERT-04 a), sinon a).
- **Décision** : **tranchée le 2026-12-18 : `tilo-verify` (ex-`caisse-verify`) sous Apache-2.0 OR MIT ; reste du projet : c) propriétaire (suite de D-CERT-04 a)**.
- **Si défaut retenu** : `tilo-verify` libre ; la licence du reste du projet doit être précisée en même temps.
- **Dépendances** : D-CERT-04 ; ← D-A09
- **Qui tranche** : utilisateur seul

### D-MET-02 — Tables versionnées du référentiel et crate `tilo-referentiel`

- **Question** : La crate du référentiel versionné est-elle dans le périmètre fiscal ?
- **Contexte** : Toute modification du référentiel (articles, taux, prix) émet un JET `PARAM_MODIFIE` et alimente le recalcul (TECH-VERS-01). MS § 3.5 ne liste que le catalogue de base.
- **Options** :
  - a) liste MET § 2.0.3, crate dans le périmètre fiscal — + JET garantis, audit cohérent / − périmètre de certification élargi
  - b) idem hors périmètre — + moins de code certifié / − émission de JET depuis du code non certifié
- **Recommandation** : **a)** : une crate qui émet des JET relève du périmètre fiscal.
- **Décision** : **tranchée le 2026-12-18 : a) crate du référentiel dans le périmètre fiscal**.
- **Si défaut retenu** : `tilo-referentiel` soumis aux règles de code fiscal (CLAUDE.md) et à la revue du certificateur.
- **Dépendances** : MS § 3.5, MS § 12.1 ; V-21, V-28
- **Qui tranche** : utilisateur seul

### D-STO-06 — Bibliothèque cryptographique de production

- **Question** : `aws-lc-rs` (+ vérification RustCrypto) ou 100 % Rust non audité ?
- **Contexte** : Dépendance centrale de `tilo-fiscal` (ML-DSA-87, ECDSA P-384, SHA-512) ; `ml-dsa` / `fips204` ne sont pas audités (V-12).
- **Options** :
  - a) `aws-lc-rs` en signature + vérification différentielle RustCrypto — + validation FIPS 140-3 d'AWS-LC, double implémentation / − code C, compilation Windows à qualifier
  - b) 100 % Rust — + chaîne pure Rust / − aucune implémentation auditée
- **Recommandation** : **a)** : implémentation validée pour signer, RustCrypto en contrôle croisé.
- **Décision** : **tranchée le 2026-12-18 : a) `aws-lc-rs` en signature + vérification différentielle RustCrypto (déjà en place dans `tilo-fiscal`)**.
- **Si défaut retenu** : `deny.toml` autorise `aws-lc-rs` ; CI Windows et Linux à mettre en place (V-12, V-18).
- **Dépendances** : ← D-A06, D-STO-04 ; V-12, V-18
- **Qui tranche** : utilisateur seul

### D-INA-01 — Allocation des compteurs serveur

- **Question** : Registre monotone `tete_chaine` + `FOR UPDATE` ou verrou consultatif + `SERIALIZABLE` ?
- **Contexte** : Rédigée en ADR 0002 (statut « proposé »). Fixe la forme du trait `FiscalTx` et de l'allocation sans trou.
- **Options** :
  - a) registre monotone + `SELECT … FOR UPDATE` — + contrôle par contraintes, pas de nouvelle signature / − tables et triggers supplémentaires
  - b) `pg_advisory_xact_lock` + `SERIALIZABLE` — + simple / − collisions de `hashtext`, conflits tardifs, signatures orphelines
- **Recommandation** : **a)**, en passant l'ADR 0002 en « accepté ».
- **Décision** : **tranchée le 2026-12-18 : a) registre monotone + `SELECT … FOR UPDATE` ; ADR 0002 accepté**.
- **Si défaut retenu** : MS § 3.6 et § 7 sont corrigés (suppression du verrou consultatif).
- **Dépendances** : — ; ↔ D-ARB-02 ; V-17
- **Qui tranche** : utilisateur seul

### D-ARB-02 — Contrainte d'unicité supposée par l'ADR 0002

- **Question** : La contrainte « (`source_id`, `chaine_index`) » de l'ADR 0002 existe-t-elle vraiment ?
- **Contexte** : Dans MS § 3.6 / § 3.7 et IN, `chaine_index` est une **table**, la position s'appelle `seq` ; la clé `PRIMARY KEY (source_id, seq)` existe dans MS mais IN ne la rappelle pas et l'ADR la nomme mal.
- **Options** :
  - a) confirmer et documenter (`PRIMARY KEY (source_id, seq)`, `UNIQUE (source_id, type_enr, num_doc)`, `UNIQUE (hash)` côté PostgreSQL et SQLite), rappel dans IN § 3.3 / § 3.9, test d'insertions concurrentes — + défense en profondeur démontrable / − amendement de l'ADR
  - b) s'appuyer sur le seul trigger `t_contiguite` — + rien à modifier / − une seule barrière, contournable par un rôle propriétaire
- **Recommandation** : **a)** : la contrainte existe déjà dans MS ; il suffit d'aligner l'ADR et IN.
- **Décision** : **tranchée le 2026-12-18 : a) aligner l'ADR 0002 et IN sur la contrainte d'unicité de MS**.
- **Si défaut retenu** : Amendement rédactionnel de l'ADR 0002 et d'IN ; pas de changement de schéma.
- **Dépendances** : D-INA-01
- **Qui tranche** : utilisateur seul

### D-INA-10 — Format des numéros et préfixe des sources successeurs

- **Question** : Combien de chiffres, et comment nommer la source qui remplace un poste ?
- **Contexte** : Fixe les newtypes `NumDoc` / `Seq` de `tilo-domain` et l'affichage sur les justificatifs ; un poste remplacé ne réutilise jamais une chaîne (IN § 5.8).
- **Options** :
  - 8 chiffres minimum + suffixe de génération (`P03` → `P03B`) — + lisible, sans collision / − numéros longs sur le ticket
  - variante : numérotation sans suffixe (nouvel identifiant de poste) — + plus court / − filiation moins visible
- **Recommandation** : **8 chiffres, suffixe de génération** (proposition IN § 5.3).
- **Décision** : **tranchée le 2026-12-18 : 8 chiffres minimum + suffixe de génération (`P03` → `P03B`)**.
- **Si défaut retenu** : Newtypes et gabarits d'impression fixés en conséquence.
- **Dépendances** : D-CLO-10
- **Qui tranche** : utilisateur seul

### D-CLO-10 — Préfixe des sources formation

- **Question** : `F-` ou `E-` pour les sources du mode formation ?
- **Contexte** : Les sources formation ont leurs propres têtes et ne touchent jamais les GT réels (exigence 3) ; MS § 9 dit encore `E-`.
- **Options** :
  - a) `F-` — + cohérent avec « FORMATION - NE PAS ENCAISSER » / − corriger MS § 9
  - b) `E-` (école, MS initial) — + aucun changement de MS / − incohérent avec la mention imprimée
- **Recommandation** : **a) `F-`**.
- **Décision** : **tranchée le 2026-12-18 : a) préfixe `F-`**.
- **Si défaut retenu** : MS § 9 passe de `E-*` à `F-*`.
- **Dépendances** : D-INA-10
- **Qui tranche** : utilisateur seul

### D-ARB-01 — Portée de D-CLO-05 (correction de moyen de paiement)

- **Question** : `CORRECTION_REGLEMENT` est-il interdit au MVP, ou seulement une nature dédiée à CA nul ?
- **Contexte** : CL § 18.3 (et le registre) titrent D-CLO-05 « type `CORRECTION_REGLEMENT` : non au MVP » ; IN § 4.2, CL § 3.2 point 6, MS § 3.4.1 et MET § 2.8 utilisent `type_correction = CORRECTION_REGLEMENT` dès `canon_v = 1` pour l'annulation de la voie « annulation + ré-émission ».
- **Options** :
  - A) lecture CL § 18.3 : supprimer la valeur `CORRECTION_REGLEMENT` au MVP — + énumération réduite / − correction de règlement indiscernable d'une annulation ordinaire, contredit IN, MS, MET
  - B) lecture IN § 4.2 : garder la valeur dès `canon_v = 1` ; D-CLO-05 ne porte que sur une **nature** dédiée à CA nul — + motif explicite dans le canon, aucune refonte / − corriger le libellé de CL § 18.3
- **Recommandation** : **B)** : déjà retenue par 4 documents sur 5 ; motif de correction traçable.
- **Décision** : **tranchée le 2026-12-18 : B) valeur `CORRECTION_REGLEMENT` conservée dès `canon_v = 1` ; D-CLO-05 ne porte que sur une nature dédiée**.
- **Si défaut retenu** : CL § 18.3 et la ligne D-CLO-05 du registre sont reformulées (« nature dédiée à CA nul »).
- **Dépendances** : D-CLO-05, D-INA-04
- **Qui tranche** : utilisateur seul

### D-CLO-05 — Nature de ticket dédiée à la correction de moyen de paiement

- **Question** : Faut-il une nature de ticket à CA nul (moyen A −x, moyen B +x) ?
- **Contexte** : Voie par défaut : `ANNULATION` / `CORRECTION_REGLEMENT` puis `VENTE` / `REEMISSION` ; le CA net est inchangé, le perpétuel absolu augmente (correction visible). Portée clarifiée par D-ARB-01.
- **Options** :
  - a) non au MVP (annulation + ré-émission) — + aucune nature nouvelle, règles de GT inchangées / − deux tickets imprimés pour une correction
  - b) oui — + un seul document / − nouvelle nature dans le canon, règles de Z et de GT spécifiques
- **Recommandation** : **a)** : réutilise les mécanismes existants ; b) reste possible en `canon_v = 2`.
- **Décision** : **tranchée le 2026-12-18 : a) pas de nature dédiée au MVP (annulation + ré-émission)**.
- **Si défaut retenu** : Énumération `nature` = `VENTE` / `ANNULATION` / `RETOUR`.
- **Dépendances** : D-INA-04, D-ARB-01
- **Qui tranche** : utilisateur seul

### D-INA-04 — Retour sans ticket d'origine

- **Question** : Accepter un retour sans référence au ticket d'origine ?
- **Contexte** : Fixe le typestate des corrections (définies seulement sur un `TicketScelle<Vente>`) et les natures du canon.
- **Options** :
  - a) interdit au MVP — + chaque correction cite un original scellé, contrôle simple / − refus commercial de certains retours
  - b) autorisé avec nature distincte et responsable — + souplesse commerciale / − risque de fraude, nature et contrôles supplémentaires
- **Recommandation** : **a)** : invariant fort (INV-INALT-06), extensible plus tard.
- **Décision** : **tranchée le 2026-12-18 : a) retour sans ticket d'origine interdit au MVP**. Tranchée par l'assistant sur délégation explicite de l'utilisateur (« lance les recherches et tranche au mieux ») ; **à confirmer** par la personne citée dans « Qui tranche » avant le gel des canons.
- **Si défaut retenu** : Les retours sans ticket passent par un geste commercial hors caisse ou sont refusés.
- **Dépendances** : — ; V-34
- **Qui tranche** : utilisateur avec expert-comptable

### D-CLO-06 — Arrondi de caisse (pièces de 1 et 2 centimes)

- **Question** : Faut-il un arrondi du total espèces ?
- **Contexte** : Fixe les règles de rendu de `tilo-domain`. La France n'a pas supprimé les pièces de 1 et 2 centimes.
- **Options** :
  - a) non — + aucune ligne d'arrondi, totaux exacts / − aucun
  - b) oui — + prêt pour une réforme / − ligne hors CA à créer, règles de Z supplémentaires
- **Recommandation** : **a) non** : aucune base légale en France aujourd'hui.
- **Décision** : **tranchée le 2026-12-18 : a) pas d'arrondi de caisse**.
- **Si défaut retenu** : Pas de ligne d'arrondi dans le canon ; à rouvrir si la réglementation change.
- **Dépendances** : —
- **Qui tranche** : utilisateur seul

### D-MET-21 — Sens de « demi supérieur » pour les montants négatifs

- **Question** : Comment arrondir une demi-unité négative ?
- **Contexte** : MS § 3.2 / CL § 3.3 disent « demi supérieur » sans préciser le signe ; une annulation doit être l'inverse **exact** de l'original (CL § 3.2).
- **Options** :
  - a) demi-unité en s'éloignant de zéro (symétrique) — + `arrondi(−x) = −arrondi(x)`, annulation exacte / − aucun
  - b) demi vers +∞ — + usage de certains tableurs / − annulation inexacte d'un centime possible
- **Recommandation** : **a)** : seule option compatible avec l'inverse exact.
- **Décision** : **tranchée le 2026-12-18 : a) demi-unité en s'éloignant de zéro (symétrique)**.
- **Si défaut retenu** : Règle unique de `tilo-domain` testée par propriété (`arrondi(−x) = −arrondi(x)`).
- **Dépendances** : —
- **Qui tranche** : utilisateur seul

### D-MET-03 — Lignes parent / enfant dans le canon `TICKET`

- **Question** : Comment représenter menus et compositions dans le ticket scellé ?
- **Contexte** : MS § 3.4.1 n'a pas de lien parent / enfant ; le menu doit rester lisible et la TVA ventilée par composant (D-MET-06).
- **Options** :
  - a) `role`, `parent_num`, `pu_ttc_affiche`, en-tête `COMPOSITION` à montants nuls hors `tva[]` — + ticket autoportant et lisible / − trois champs de plus
  - b) composants seuls avec `groupe_libelle` — + canon plus simple / − structure du menu perdue, retours partiels ambigus
- **Recommandation** : **a)** : autoportance du ticket et retours exacts.
- **Décision** : **tranchée le 2026-12-18 : a) `role`, `parent_num`, `pu_ttc_affiche`, en-tête `COMPOSITION`**. Tranchée par l'assistant sur délégation explicite de l'utilisateur (« lance les recherches et tranche au mieux ») ; **à confirmer** par la personne citée dans « Qui tranche » avant le gel des canons.
- **Si défaut retenu** : Trois champs ajoutés au canon `TICKET` v1 ; à soumettre au certificateur.
- **Dépendances** : D-CERT-02 ; ← D-MET-04, D-MET-06
- **Qui tranche** : utilisateur avec certificateur

### D-MET-04 — Options gratuites (précisions) dans le canon

- **Question** : Faut-il sceller les précisions (cuisson, sans oignon…) ?
- **Contexte** : Les précisions n'ont pas d'effet fiscal ; elles servent à la préparation (cuisine).
- **Options** :
  - a) non (préparation seulement) — + canon plus léger / − absentes du justificatif scellé
  - b) `lignes[].precisions[]` — + ticket complet / − volume, données libres dans le canon
- **Recommandation** : **a)** : pas d'effet fiscal, volume réduit.
- **Décision** : **tranchée le 2026-12-18 : a) précisions non scellées (préparation seulement)**.
- **Si défaut retenu** : Les précisions vivent dans les données de commande (`metier`), pas dans le canon.
- **Dépendances** : D-MET-03
- **Qui tranche** : utilisateur seul

### D-MET-05 — Champs de traçabilité additionnels du canon

- **Question** : Quels champs ajouter pour expliquer le prix, le taux et le règlement ?
- **Contexte** : Code article, classe fiscale, régime de consommation, règles de prix, `base_calcul`, `instrument_id`, table, couverts : utiles au contrôle mais coûteux en volume.
- **Options** :
  - a) tous — + ticket très explicatif / − volume, données sensibles
  - b) `base_calcul` et `instrument_id` seuls — + recalcul et rapprochement des soldes possibles / − le reste via JET
  - c) aucun — + canon minimal / − formule de TVA non vérifiable
- **Recommandation** : **b)** ; le reste en `details` de JET si nécessaire.
- **Décision** : **tranchée le 2026-12-18 : b) `base_calcul` et `instrument_id` seuls ; le reste en `details` de JET**. Tranchée par l'assistant sur délégation explicite de l'utilisateur (« lance les recherches et tranche au mieux ») ; **à confirmer** par la personne citée dans « Qui tranche » avant le gel des canons.
- **Si défaut retenu** : Deux champs ajoutés ; le régime de consommation n'est pas scellé (sous réserve V-38).
- **Dépendances** : D-CERT-02 ; V-38
- **Qui tranche** : utilisateur avec certificateur (et expert-comptable pour V-38)

### D-MET-09 — Part de remise de ticket par ligne

- **Question** : Recopier la part de remise de ticket sur chaque ligne ?
- **Contexte** : Une remise de ticket est répartie au plus fort reste (MET § 4.4) ; un retour partiel doit rembourser la part exacte.
- **Options** :
  - a) recopiée (`lignes[].part_remise_ticket`) — + retour exact sans recalcul / − un champ de plus
  - b) recalculée (`moteur_v`) — + canon plus court / − dépendance à la version du moteur pendant 10 ans
- **Recommandation** : **a)** : autoportance, pas de dépendance au moteur.
- **Décision** : **tranchée le 2026-12-18 : a) part de remise de ticket portée par ligne**.
- **Si défaut retenu** : Un champ ajouté au canon `TICKET` v1.
- **Dépendances** : D-CERT-02
- **Qui tranche** : utilisateur seul

### D-MET-10 — Surplus apporté par un moyen sans rendu

- **Question** : Que faire quand un titre-restaurant ou un chèque dépasse le total ?
- **Contexte** : Le titre-restaurant ne donne pas lieu à rendu ; option b) exige une ligne hors CA (D-CLO-04) dans le canon.
- **Options** :
  - a) refus — + aucun traitement fiscal nouveau / − le client doit compléter ses achats
  - b) surplus abandonné, ligne « écart » hors CA — + usage courant en restauration / − traitement fiscal à valider
  - c) surplus crédité sur un bon — + client satisfait / − bon à gérer, expiration (D-MET-13)
- **Recommandation** : **a)** au MVP ; b) après avis de l'expert-comptable.
- **Décision** : **tranchée le 2026-12-18 : a) refus du surplus (le titre-restaurant ne donne jamais lieu à rendu)**. Tranchée par l'assistant sur délégation explicite de l'utilisateur (« lance les recherches et tranche au mieux ») ; **à confirmer** par la personne citée dans « Qui tranche » avant le gel des canons.
- **Si défaut retenu** : Contrôle « total des règlements sans rendu ≤ total » ; pas de ligne d'écart dans le canon v1.
- **Dépendances** : D-CLO-04 ; V-24, V-06
- **Qui tranche** : utilisateur avec expert-comptable

### D-MET-06 — Base de ventilation du prix des menus

- **Question** : Comment répartir le prix d'un menu entre taux de TVA ?
- **Contexte** : Un menu mêle des taux différents (boisson alcoolisée 20 %, plat 10 %) ; la base de ventilation doit être justifiable (V-22).
- **Options** :
  - a) prorata des prix à la carte — + simple, usuel / − dépend des prix à la carte
  - b) poids fixés par composition — + stable / − paramétrage à justifier
  - c) les deux, choix par composition — + couvre tous les cas / − deux chemins à tester
- **Recommandation** : **c)**, avec a) par défaut.
- **Décision** : **tranchée le 2026-12-18 : c) deux modes par composition, a) prorata des prix à la carte par défaut (BOI-TVA-LIQ-30-20-10-20 § 70 à 80)**. Tranchée par l'assistant sur délégation explicite de l'utilisateur (« lance les recherches et tranche au mieux ») ; **à confirmer** par la personne citée dans « Qui tranche » avant le gel des canons.
- **Si défaut retenu** : Moteur de ventilation à deux modes dans `tilo-domain` ; mode retenu recopié par ligne.
- **Dépendances** : D-MET-03 ; V-06, V-22
- **Qui tranche** : utilisateur avec expert-comptable

### D-STO-09 — Nom de l'opérateur sur les tickets et dans le canon

- **Question** : Quel identifiant de l'opérateur sceller ?
- **Contexte** : Le canon est conservé 10 ans et ne peut pas être effacé (RGPD, D-MET-15).
- **Options** :
  - a) nom d'affichage court (prénom ou code) — + lisible, minimisation / − homonymes possibles
  - b) nom complet — + identification directe / − donnée personnelle conservée 10 ans
  - c) code seul — + minimisation maximale / − illisible pour le client
- **Recommandation** : **a)**, avec l'identifiant technique de l'opérateur à côté.
- **Décision** : **tranchée le 2026-12-18 : a) nom d'affichage court + identifiant technique de l'opérateur**.
- **Si défaut retenu** : Champ `operateur_libelle` court dans le canon.
- **Dépendances** : — ; ← D-MET-15 ; V-30
- **Qui tranche** : utilisateur seul

### D-CLO-04 — Lignes « hors chiffre d'affaires » (`regime`)

- **Question** : Prévoir dès `canon_v = 1` un champ de régime des lignes ?
- **Contexte** : Bons polyvalents, consignes, pourboires, écarts (D-MET-10, D-MET-23) ne sont pas du CA ; leur traitement attend l'expert-comptable (V-06).
- **Options** :
  - a) champ présent dès v1, seule valeur `CA` autorisée — + extension sans changer de canon / − champ inutile au début
  - b) pas de champ — + canon minimal / − `canon_v = 2` obligatoire dès le premier cas
- **Recommandation** : **a)** : réserve le champ sans engagement fiscal.
- **Décision** : **tranchée le 2026-12-18 : a) champ `regime` dès v1, seule valeur `CA` autorisée**. Tranchée par l'assistant sur délégation explicite de l'utilisateur (« lance les recherches et tranche au mieux ») ; **à confirmer** par la personne citée dans « Qui tranche » avant le gel des canons.
- **Si défaut retenu** : Champ `regime` = `CA` partout ; valeurs supplémentaires après V-06.
- **Dépendances** : V-06 ; ← D-MET-10, D-MET-11, D-MET-23
- **Qui tranche** : utilisateur avec expert-comptable

### D-MET-14 — Gabarit cité dans l'enregistrement `IMPRESSION`

- **Question** : Sceller l'identité du gabarit d'impression utilisé ?
- **Contexte** : Un duplicata doit pouvoir être rendu à l'identique ; sans référence au gabarit, la mise en page n'est pas prouvée.
- **Options** :
  - a) `gabarit {id, version, hash}` dans le canon — + rendu reproductible, contrôle des modifications de gabarit / − trois champs
  - b) non — + canon plus court / − rendu non prouvable
- **Recommandation** : **a)**.
- **Décision** : **tranchée le 2026-12-18 : a) `gabarit {id, version, hash}` scellé dans le canon**.
- **Si défaut retenu** : Gabarits versionnés et hachés (référentiel, D-MET-02).
- **Dépendances** : D-CERT-02 ; D-MET-02
- **Qui tranche** : utilisateur seul

### D-INA-12 — Suppressions de lignes d'un panier jamais présenté

- **Question** : Une entrée JET par suppression, ou agrégation dans la transaction du ticket ?
- **Contexte** : Volume du JET vs détail de la trace ; l'acceptation de l'agrégation par le certificateur est à vérifier (V-02).
- **Options** :
  - agrégées dans le ticket ou l'abandon, immédiates après justificatif provisoire — + volume maîtrisé / − acceptation à confirmer
  - une entrée par action — + traçabilité maximale / − volume élevé
- **Recommandation** : **agrégation** (réversible vers « une entrée par action »).
- **Décision** : **tranchée le 2026-12-18 : agrégation dans le ticket ou l'abandon (réversible)**. Tranchée par l'assistant sur délégation explicite de l'utilisateur (« lance les recherches et tranche au mieux ») ; **à confirmer** par la personne citée dans « Qui tranche » avant le gel des canons.
- **Si défaut retenu** : Canon `TICKET` / `VENTE_ABANDONNEE` porte la liste des suppressions.
- **Dépendances** : D-CERT-02 ; V-01, V-02
- **Qui tranche** : utilisateur avec certificateur

### D-INA-02 — JET « miroirs » des actions déjà enregistrées

- **Question** : Doubler par un JET les actions sensibles déjà représentées par un enregistrement métier ?
- **Contexte** : Liste IN § 6.3 ; fixe le catalogue fermé `code_v = 1`.
- **Options** :
  - a) oui — + JET autosuffisant pour le contrôle / − redondance
  - b) non — + pas de doublon / − le JET seul ne montre pas toutes les actions sensibles
- **Recommandation** : **a)** : un contrôleur lit le JET seul.
- **Décision** : **tranchée le 2026-12-18 : a) JET miroirs obligatoires**. Tranchée par l'assistant sur délégation explicite de l'utilisateur (« lance les recherches et tranche au mieux ») ; **à confirmer** par la personne citée dans « Qui tranche » avant le gel des canons.
- **Si défaut retenu** : Catalogue `code_v = 1` avec les miroirs de IN § 6.3.
- **Dépendances** : D-CERT-02 ; V-01 ; ← D-MET-19
- **Qui tranche** : utilisateur avec certificateur

### D-CLO-08 — Exercices à fin en milieu de mois ou de plus de 12 mois

- **Question** : Accepter des exercices atypiques dans le calendrier fiscal ?
- **Contexte** : Premier exercice souvent > 12 mois ; LNE exig. 11 parle d'une archive « au plus un an ou un exercice » (V-07).
- **Options** :
  - refus des fins en milieu de mois ; archive d'exercice jusqu'à 24 mois — + couvre les premiers exercices / − `CHECK` assoupli
  - variante : 12 mois max, archive intermédiaire forcée — + strict / − archives supplémentaires
- **Recommandation** : **proposition CL § 4.5**, sous réserve de V-07.
- **Décision** : **tranchée le 2026-12-18 : proposition CL § 4.5 : fin de mois obligatoire, exercice ≤ 24 mois (C. com. L123-12 : premier exercice au plus 24 mois)**. Tranchée par l'assistant sur délégation explicite de l'utilisateur (« lance les recherches et tranche au mieux ») ; **à confirmer** par la personne citée dans « Qui tranche » avant le gel des canons.
- **Si défaut retenu** : Calendrier fiscal de `tilo-fiscal` : fin de mois obligatoire, durée ≤ 24 mois.
- **Dépendances** : — ; V-07
- **Qui tranche** : utilisateur avec expert-comptable et certificateur

---

## 8. Journal des modifications du registre

| Date | Révision | Modifications |
|---|---|---|
| 2026-12-18 | création | 72 décisions recensées, 67 ouvertes, 2 tranchées constatées, lots 1 à 3 (17 / 30 / 20), points V-01 à V-20 |
| 2026-12-18 | révision « MET / FON » | ajout de D-MET-01 à 23 et D-FON-01 à 15 (D-FON-12 fusionnée dans D-MET-12, D-FON-04 dans D-MET-20) ; ajout des arbitrages D-ARB-01 (portée de D-CLO-05) et D-ARB-02 (contrainte d'unicité de l'ADR 0002) ; libellé de D-CLO-05 précisé ; points MV-01 à 14 et VF-01 à 11 intégrés (V-21 à V-38 ; 7 fusionnés dans V-06, V-18, V-19, V-23, V-24) ; incohérences de MET § 8.3 reportées au § 2.3 ; lots recalculés (28 / 47 / 30, total 105) ; ajout du dossier de décision du lot 1 (§ 7) |
| 2026-12-18 | lot 1 tranché | les 28 décisions du lot 1 passent en « tranchée » (§ 2.1, fiches du § 7, journal du § 6) ; 12 tranchées par délégation, à confirmer ; ADR 0002 accepté ; ADR 0003 créé (diffusion, justification fiscale, licences) |
| 2026-12-19 | révision « CAT / REF » | ajout de D-CAT-01 à 30 et D-REF-01 à 17 (§ 2.4) ; D-CAT-19 fusionnée dans D-REF-14 ; liaisons au § 3 ; lots complétés (42 / 77 / 32, total 151, 123 ouvertes ; lot 1 rouvert par 14 décisions) ; renommage `caisse-*` → `tilo-*` ; IHM : voir l'[ADR 0004](adr/0004-stack-ihm-et-acces-donnees.md) (proposé), qui propose de remplacer l'alternative Tauri + Leptos / egui de D-IHM-01 et D-IHM-02 |
| 2026-12-19 | validation de l'ADR 0004 | ADR 0004 accepté par l'utilisateur ; D-IHM-01 (Tauri 2 + React + Astryx), D-IHM-02 (a), D-IHM-03 (Laravel Rust + React + Astryx) et D-IHM-04 (Laravel Rust, Jinja / htmx ou Inertia React) tranchées (§ 2.1, § 3, § 4, journal du § 6) ; compteurs : 151 décisions, 32 tranchées, 119 ouvertes (14 / 74 / 31) ; D-IHM-05 et D-IHM-06 restent ouvertes |
| 2026-12-19 | D-REF-06 tranchée | D-REF-06 passe en « tranchée » (option b : ES256 toléré pour l'ouverture de session du back-office, ES384 préféré, EdDSA et RS256 refusés) ; addendum 1 à l'ADR 0001 accepté ; compteurs : 151 décisions, 33 tranchées, 118 ouvertes (14 / 73 / 31) |
| 2026-12-19 | serveur MCP | ajout de D-MCP-01 (compte de service du serveur MCP d'administration face à D-REF-06), ouverte, lot 2 ; compteurs : 152 décisions, 33 tranchées, 119 ouvertes (14 / 74 / 31) |
| 2026-12-19 | images Docker | ajout de D-DEP-01 (signature des images de conteneur : cosign keyless écarté, ECDSA P-256 interdit par l'ADR 0001), ouverte, lot 3 ; compteurs : 153 décisions, 33 tranchées, 120 ouvertes (14 / 74 / 32) |
| 2026-12-21 | D-MCP-02 tranchée | ajout de D-MCP-02 (validation des paramètres fiscaux par mandat de l'agent), tranchée le 2026-12-21 par l'utilisateur (option b) ; lien avec D-MCP-01 ; compteurs : 154 décisions, 34 tranchées, 120 ouvertes (14 / 74 / 32) |
| 2026-12-21 | compteurs générés | le paragraphe de compteurs empilés du § 2 est remplacé par un bloc généré (`bun scripts/compter-decisions.mjs --ecrire`, contrôle `--verifier`), avec le décideur de chaque décision tranchée (utilisateur ou délégation IA) ; mention « toutes ouvertes » du § 1.1 et du § 2.4 corrigée ; compteurs : 161 décisions, 38 tranchées (22 utilisateur, 16 délégation), 123 ouvertes (14 / 76 / 33) |
| 2026-12-21 | facturation (lot N) | ajout de D-FAC-01 à 09 (facture sur demande, Factur-X, e-reporting B2C) ; D-FAC-02, 07 et 08 tranchées par délégation ; compteurs régénérés |
| 2026-12-21 | D-CAT-31 tranchée | ajout de D-CAT-31 (portée d'établissements des articles, publiée dans le jeu signé), tranchée par délégation (option a) ; compteurs régénérés |
| 2026-12-21 | D-INT-01 tranchée | ajout de D-INT-01 (paiement par carte au TPE intégré : abstraction `tilo-tpe`, simulateur, protocole de démonstration, canon `PAIEMENT_TENTATIVE` avec phases `ACCEPTEE` et `ABANDONNEE`), tranchée par délégation (option b) ; D-TPE-02 et V-16 mis à jour (Caisse-AP 950 €, nexo gratuit sous EULA) ; étude [etude-protocoles-tpe.md](etudes/etude-protocoles-tpe.md) ; compteurs régénérés |
| 2026-12-22 | corrections de l'audit | ajout de D-FAC-10 (facture à régulariser après une correction en caisse), ouverte ; compteurs régénérés |
| 2026-12-22 | vente en ligne | ajout de D-FON-16 à D-FON-19 (paiement sans issue à minuit, montant différent, code du moyen, journée de l'issue), **proposées** et appliquées provisoirement, à trancher par l'utilisateur ; compteurs régénérés |
| 2026-12-22 | administration du site | ajout de D-FON-20 et D-FON-21, **proposées** et appliquées provisoirement, et des points V-39 à V-41 (droit de la consommation) ; ADR 0006 **proposé** ; compteurs régénérés |
| 2026-12-22 | second audit | ajout de D-CERT-05, D-A15, D-CAT-32, D-FON-22 à 25 et D-EXP-08 à 14, **ouvertes** (le comportement actuel figure dans les options) ; compteurs régénérés |
