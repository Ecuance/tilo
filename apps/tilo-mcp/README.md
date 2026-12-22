# tilo-mcp

Serveur **MCP** (Model Context Protocol) d'administration de Tilo : il expose à un agent (Claude
Code ou tout client MCP) les fonctions du back-office, avec **les mêmes droits** et les mêmes
garde-fous. SDK officiel [`rmcp`](https://github.com/modelcontextprotocol/rust-sdk) 3.16
(Apache-2.0), transport **stdio** par défaut, **HTTP streamable** en option (feature `http`).
Licence : `LicenseRef-Tilo-Proprietaire`.

Le serveur réutilise la bibliothèque du back-office (`apps/tilo-backoffice` : services, modèles,
registre) : aucune règle fiscale ni aucun SQL fiscal n'est réécrit ici.

## Identité et droits

- L'agent agit sous l'identité d'un **compte du back-office**, prouvée par un **jeton de service**
  (`tilo_mcp_<préfixe>_<secret>`, 256 bits d'aléa `aws-lc-rs`), stocké **haché en Argon2id**
  (table `backoffice.jetons_service`), avec un **rôle plafond** et une échéance (90 jours par
  défaut). Droits effectifs = droits du compte ∩ droits du rôle plafond, moins
  `CORRECTION` et `RESPONSABLE`, réservés à une personne au back-office. L'identité est **relue à
  chaque appel** : révocation, expiration ou désactivation du compte sont immédiates.
- Création et révocation (console du back-office ; le jeton n'est affiché qu'une fois) :

  ```sh
  cargo run -p tilo-backoffice -- jeton:creer <identifiant> "Agent Claude" --role LECTEUR --jours 30
  cargo run -p tilo-backoffice -- jeton:revoquer <prefixe>
  ```

- Ouverture de session : JET `CONNEXION` (méthode `JETON_SERVICE`, terminal `MCP`, opérateur
  `MCP:<identifiant>`). En production, ou dès que `TILO_SERVEUR_SOURCE` est renseignée, la session
  est refusée si cet événement ne peut pas être inscrit. Le journal technique (`tracing`, sur stderr) n'est **pas** le JET.

### Second facteur (D-REF-06) et décision ouverte D-MCP-01

L'agent ne peut pas présenter de clé WebAuthn. Le jeton tient lieu de facteur de possession non
interactif ; en contrepartie, par défaut :

- les **paramètres fiscaux** (classe fiscale, taux, matrice de TVA) sont **proposés**, groupés en
  **lots** (paramètre `lot`, par exemple « TVA restauration ») ; la décision dépend de la politique
  `TILO_MCP_VALIDATION_FISCALE` (D-MCP-02, ci-dessous) ;
- la **publication du catalogue** est **interdite** ; `TILO_MCP_PUBLICATION=AUTORISEE` l'active
  (elle exige en plus `confirmer: true`) ;
- la **création de comptes, le changement de rôle et la réactivation** sont interdits ;
  `TILO_MCP_GESTION_COMPTES=AUTORISEE` les active. Un compte `ADMIN` n'est jamais créé et un
  rôle n'est jamais élevé au-dessus de celui de l'appelant. La **désactivation** d'un compte reste
  toujours permise (mesure de sécurité).

Voir [D-MCP-01](../../docs/decisions-ouvertes.md) (ouverte).

### Validation des paramètres fiscaux (D-MCP-02, tranchée le 2026-12-21)

Décision de l'utilisateur : « l'objectif du projet est un site simple par pilotage IA ; les
opérations manuelles et répétitives ne doivent pas avoir lieu ». La double validation humaine
est un choix de conception (D-STO-10), pas une obligation légale.

| `TILO_MCP_VALIDATION_FISCALE` | Effet |
|---|---|
| `HUMAIN` (défaut, toute autre valeur) | l'agent propose ; un humain accepte ou refuse **chaque lot en une décision** au back-office (`/catalogue/propositions`). `propositions_valider` répond `POLITIQUE_HUMAIN` avec la marche à suivre (`activation.variable`, `activation.valeur`). |
| `AGENT_MANDATE` | l'agent valide **ses propres** propositions par mandat : `propositions_valider` (`ids`, `lot` ou `toutes`, `confirmer: true`) écrit chaque lot en une transaction, par le même chemin que le back-office (versions en ajout seul, JET `PARAM_FISCAL_MODIFIE` d'auteur `MCP:<compte>`, champ `validation` avec la mention « validation par mandat (politique AGENT_MANDATE) » et l'empreinte de la proposition). Les propositions d'un humain restent à la double validation. |

Chaque changement de politique effectif au démarrage est inscrit au JET (`PARAM_MODIFIE`, table
`mcp.politique_validation_fiscale`, politique avant et après, `politique_v`, version
logicielle) ; l'outil `identite` affiche la politique en vigueur. `propositions_refuser`
retire des propositions de l'agent (rien n'est écrit au registre). **Ce changement touche le
contrôle des paramètres fiscaux : à évaluer pour la justification fiscale (CLAUDE.md règle 10).**

## Outils (73)

| Famille | Outils | Droit requis |
|---|---|---|
| Identité | `identite` | — |
| Consultation fiscale | `tickets_lister`, `ticket_detail`, `clotures_lister`, `cloture_detail`, `grands_totaux`, `jet_lister` (filtres source, journée, code, gravité), `jet_detail`, `jet_codes`, `synchronisation_etat`, `archives_lister`, `tableau_de_bord` | `LECTURE_FISCALE` |
| Référentiel | `referentiel_consulter`, `comptes_lister` (sans secret) | `BACKOFFICE_ACCES`, `UTILISATEUR_GERER` |
| Catalogue (lecture) | `catalogue_consulter`, `catalogue_references`, `liste_prix_consulter`, `article_detail`, `promotions_lister`, `propositions_lister`, `catalogue_apercu` | `BACKOFFICE_ACCES` / gestionnaire |
| Catalogue (écriture, ajout seul) | `categorie_creer`, `categorie_modifier`, `liste_prix_creer`, `article_creer`, `article_modifier`, `categorie_reserver`, `prix_changer`, `promotion_creer`, `classe_fiscale_proposer`, `taux_proposer`, `regle_tva_proposer` (paramètre `lot`), `propositions_valider` (politique `AGENT_MANDATE`, `confirmer`), `propositions_refuser`, `catalogue_publier` | `CATALOGUE_GERER`, `PRIX_GERER`, `PARAM_FISCAL_PROPOSER`, `PARAM_FISCAL_VALIDER`, publication : gestionnaire + autorisation + `confirmer` |
| Exports et archives | `exports_lister`, `export_controle_creer`, `archive_produire` (`confirmer`), `ancrage_produire` (F-FIS-15 : têtes de chaîne horodatées RFC 3161, déposées en WORM si `TILO_S3_*` est configuré ; à planifier chaque jour) | `EXPORT_CONTROLE`, `ARCHIVE_GERER` |
| Comptes | `compte_creer`, `compte_changer_role`, `compte_desactiver`, `compte_reactiver` | `UTILISATEUR_GERER`, `DROITS_GERER` (+ autorisation) ; le rôle `GESTIONNAIRE`, qui porte ces deux droits, s'attribue par `tilo-backoffice` seulement |
| Organisation (ajout seul) | `etablissement_creer`, `etablissement_consulter`, `poste_enroler`, `poste_remplacer` (`confirmer`), `postes_lister` écriture : gestionnaire + politique `AGENT_MANDATE` (sinon `POLITIQUE_HUMAIN`) ; lecture : `BACKOFFICE_ACCES` |
| Bornes de table (F-RES-12) | `borne_enregistrer` (une borne par table : jeton remis une fois, URL, QR code SVG ; URL de base : paramètre `url_borne` ou `TILO_BORNE_URL_PUBLIQUE`), `bornes_lister`, `borne_revoquer` (`confirmer`) ; JET `PARAM_MODIFIE` | `CATALOGUE_GERER` |
| Restauration (F-RES-01, F-RES-02, F-RES-07) | `plan_salle_lire`, `plan_salle_definir`, `routage_cuisine_definir`, `bons_cuisine_lister`, `ecran_cuisine_enregistrer`, `ecrans_cuisine_lister`, `ecran_cuisine_revoquer` (`confirmer`) | `CATALOGUE_GERER` |
| Cuisine (F-RES-07, F-WEB-03) | `temps_preparation_lire`, `temps_preparation_definir` (rubrique absente conservée), `preparateurs_lister`, `preparateur_creer`, `preparateur_modifier`, `preparateur_effacer` (`confirmer`), `taches_avance_lister` ; JET `PARAM_MODIFIE`, jamais le prénom | `CATALOGUE_GERER` |
| Site de vente (F-WEB-01 à F-WEB-04) | `site_lire`, `site_definir` (rubrique absente conservée), `site_textes_definir` (`confirmer` : textes fournis ou validés par l'exploitant, jamais rédigés par l'agent), `site_commandes_lister` (commandes en cours, alertes, sans coordonnées) ; JET `PARAM_MODIFIE`. Annulation, levée d'une réservation et alertes : back-office seulement | `CATALOGUE_GERER`, `LECTURE_FISCALE` |
| Facturation (F-DOC-01, F-DOC-02, F-INT-03) | `facture_creer` (tickets désignés par leur numéro ; fiche client reprise par SIREN, identité seulement au premier appel ; montants recopiés des tickets, rien à valider), `facture_avoir` (avoir total, motif, `confirmer` ; miroir JET `CONTRE_PASSATION`), `factures_lister`, `facture_detail` (XML CII EN 16931, PDF en base64 sur demande, non PDF/A-3 : D-FAC-03), `ereporting_preparer` (lot pivot B2C d'une période depuis les Z, SHA-512, aucune transmission : D-FAC-05) | `FACTURE_EMETTRE`, `FACTURE_AVOIR`, `LECTURE_FISCALE` |
| Diagnostic | `integrite_controler` (export temporaire revérifié par `tilo-verify`), `archive_verifier`, `base_etat`, `dossier_justification` (F-FIS-20 : version et empreinte du périmètre, fichiers du périmètre, CHANGELOG-FISCAL, traçabilité, contrôle d'intégrité, manifeste SHA-512, écrit dans `TILO_MCP_ARCHIVES_REPERTOIRE` ou le répertoire temporaire) | `LECTURE_FISCALE` + `EXPORT_CONTROLE` |

Précisions sur les outils ajoutés :

- `categorie_creer` / `categorie_modifier` : code figé (`[A-Z0-9_-]`, 40 caractères), libellé
  (80 caractères), parent facultatif (sans cycle, 4 niveaux au plus), ordre ; la modification est
  une nouvelle version (l'ancienne reste dans l'historique).
- `article_creer` / `article_modifier` : paramètre `etablissements` (D-CAT-31) = portée de
  l'article (codes d'établissement ; `[]` : tous ; absent : portée de la version précédente).
- `categorie_reserver` : réserve en lot les articles d'une ou plusieurs catégories (code, UUID ou
  préfixe `EP_*`, sous-catégories comprises) à des établissements (`etablissements: []` lève la
  réservation) ; une nouvelle version par article concerné, sans validation ligne à ligne, puis
  `catalogue_publier` pour chaque établissement. Un article hors portée n'est plus publié pour
  les autres établissements, ni proposé par la grille du poste ou la carte de la borne.
- `liste_prix_creer` : `BASE` unique, en TTC et de priorité 0 (I-CAT-20, LEG-CAT-08), ou
  `ETABLISSEMENT` (au moins un établissement, priorité 10 par défaut), ou `CANAL` pour la vente en
  ligne (F-WEB-01), en TTC : code `WEB` (tous les sites) ou `WEB-<site>` (établissement du site
  obligatoire) ; devise `EUR` seule. La résolution des prix ne connaît que le canal et
  l'établissement : la liste `WEB-<site>` vaut pour tous les sites de cet établissement.
  Les autres types (zone, groupe de clients…) ne sont pas publiés dans le MVP.
- `regle_tva_proposer` : **proposition** d'une nouvelle version de la matrice de TVA d'un
  territoire (classe × régime → code de taux), sans écriture avant la double validation. Les
  entrées non redéfinies sont reprises à partir de l'effet (I-CAT-06) ; la matrice obtenue doit
  être totale pour chaque classe active (TECH-CAT-02, I-CAT-17). Les classes et séries de taux
  citées doivent déjà être **validées** : ordre de mise en place d'un catalogue neuf = taux et
  classes proposés puis validés, puis matrice proposée puis validée, puis articles et prix, puis
  publication (une classe active sans matrice bloque la publication).

- `etablissement_creer` / `poste_enroler` : nouvelles versions en ajout seul
  (`referentiel.etablissement_version`, `referentiel.poste_version`, migration 0004), JET
  `PARAM_FISCAL_MODIFIE` (domaine `ETABLISSEMENT` ou `POSTE`, précédé de `CLE_ENROLEMENT` pour un
  poste) dans la chaîne serveur principale, d'auteur `MCP:<compte>`. Chaque établissement non
  principal reçoit sa **propre chaîne serveur `SRV-<etab>`** (exigée par `tilo-fiscal` pour la
  publication de son référentiel). Ses clés sont **fournies par l'exploitant**, jamais créées par le
  serveur MCP : `tilo-backoffice cles:generer <TILO_MCP_POSTES_REPERTOIRE>/serveurs/SRV-<etab>`
  avant `etablissement_creer`, qui n'inscrit rien sans elles (les clés d'une installation antérieure,
  sous `cles-developpement/`, restent lues ; seule la fonctionnalité `pki-dev` en crée).
- `poste_enroler` produit un dossier de poste de **démonstration** hors dépôt
  (`<TILO_MCP_POSTES_REPERTOIRE>/P-<etab>-<poste>/`) : clés ML-DSA-87 + ECDSA P-384, certificat
  mTLS signé par l'autorité de développement, configuration pointant vers `TILO_MCP_SERVEUR_URL`
  et SPKI de la chaîne `SRV-<etab>`. Jamais pour la production (clés en clair sur disque).
- `poste_remplacer` enrôle la source **successeur** (`P01` → `P01B`) d'une caisse figée ou perdue
  (ADR 0002, D-INA-10), avec les JET `SOURCE_REMPLACEE` et, si une perte est déclarée,
  `PERTE_DONNEES`. Dans l'ordre : 1. si la caisse figée fonctionne, « Transmettre au serveur » ;
  2. `poste_remplacer` avec le numéro qu'elle affiche (`dernier_seq_poste`) et la déclaration du
  responsable (`aucune_perte` ou `perte`) ; 3. copier le dossier `P-<etab>-<poste>B` dans le
  répertoire de données de la caisse, puis « Ouvrir la nouvelle numérotation ». Ensuite, le serveur
  refuse (423) tout enregistrement nouveau de l'ancienne source.
- `catalogue_publier` publie chaque établissement visé par sa chaîne `SRV-<etab>` ; la réponse
  reprend la première publication au premier niveau, puis `publications`, `refus` (établissement et
  motif : un refus n'arrête pas les suivants) et `ignores` (un établissement non principal sans
  `TILO_MCP_POSTES_REPERTOIRE` est ignoré).
- `promotion_corriger` / `promotion_arreter` : nouvelle version, à publier. Une promotion commencée ne
  change plus que de libellé et de fin (LEG-CAT-11) ; à venir, elle est annulée par l'arrêt.
- `article_modifier` : les changements déjà programmés sont conservés et le contenu modifié y est
  reporté ; `version` (rendue par `article_consulter`) limite la modification aux champs changés.
- `borne_enregistrer` contrôle toutes les tables avant d'écrire ; si une écriture échoue ensuite,
  `interruption` accompagne les bornes déjà créées et leurs jetons.

Chaque outil d'écriture porte les annotations MCP (`readOnlyHint`, `destructiveHint`,
`idempotentHint`). Les erreurs sont structurées : `REFUS`, `POLITIQUE_HUMAIN`, `CONFIRMATION_REQUISE`,
`SAISIE_INVALIDE`, `INTROUVABLE`, `INDISPONIBLE`, `ERREUR_TECHNIQUE`.

**Absents par construction** : suppression ou modification d'une vente validée, contournement du
chaînage, SQL libre, écriture directe d'un paramètre fiscal. Toute écriture passe par les API du
back-office en ajout seul ; le JET indique l'auteur `MCP:<identifiant>` (LEG-INALT-02,
TECH-JET-01).

## Configuration

Mêmes variables que le back-office (`DATABASE_URL`, `TILO_DATABASE_URL`, `TILO_SERVEUR_SOURCE`,
`TILO_SIREN`, `TILO_CLE_MLDSA87`, `TILO_CLE_ECDSA_P384`, `TILO_EXPORTS_REPERTOIRE`), plus :

| Variable | Rôle | Défaut |
|---|---|---|
| `TILO_MCP_JETON` | jeton de service (obligatoire) | — |
| `TILO_MCP_PUBLICATION` | `AUTORISEE` pour permettre `catalogue_publier` | interdite |
| `TILO_MCP_GESTION_COMPTES` | `AUTORISEE` pour créer, changer de rôle, réactiver | interdite |
| `TILO_MCP_VALIDATION_FISCALE` | `AGENT_MANDATE` : l'agent valide ses propositions fiscales par mandat (D-MCP-02) | `HUMAIN` |
| `TILO_MCP_POSTES_REPERTOIRE` | racine des dossiers de poste et des clés fournies des chaînes `SRV-<etab>` (hors dépôt) | `~/.local/mcp/tilo-postes` |
| `TILO_MCP_SERVEUR_URL` | URL du serveur de synchronisation écrite dans la configuration des postes enrôlés | `https://127.0.0.1:8443` |
| `TILO_MCP_ARCHIVES_REPERTOIRE` | répertoire des archives vérifiables par `archive_verifier` | — |
| `TILO_MCP_HTTP_ADRESSE` | adresse du mode HTTP (boucle locale seulement) | `127.0.0.1:8765` |

Production d'archives (feature `archivage`) : `TILO_ARCHIVE_CLE_MLDSA87`,
`TILO_ARCHIVE_CLE_ECDSA_P384`, `TILO_ARCHIVE_TSA_URL`, `TILO_ARCHIVE_TSA_CERTIFICATS`,
`TILO_ARCHIVE_SORTIE` (les ancrages vont dans `<sortie>/ancrages`) ; dépôt WORM des ancrages :
`TILO_S3_POINT_ACCES`, `TILO_S3_SEAU`, `TILO_S3_PREFIXE`, `TILO_S3_CLE_ACCES`, `TILO_S3_SECRET`,
`TILO_S3_REGION`. Sans cette feature, `archive_produire` et `ancrage_produire` répondent
`INDISPONIBLE`.

`TILO_ARCHIVE_TSA_CERTIFICATS` est **obligatoire** pour `archive_produire` : empreintes SHA-512
(hexadécimal, séparées par des virgules) des certificats de la TSA reconnus. Sans elle, la
production est refusée, car l'origine du jeton RFC 3161 ne serait pas établie. L'agent ne peut
déroger ni à ce contrôle, ni à celui des sources incomplètes : une dérogation motivée, inscrite dans
`ARCHIVE_DEMANDEE`, ne passe que par l'outil `tilo-archivage`.

Jamais d'URL ni de secret dans le dépôt : variables d'environnement ou fichier hors dépôt.

## Claude Code

```sh
cargo build --release -p tilo-mcp
claude mcp add --scope local tilo-admin \
  -e TILO_MCP_JETON=<jeton> -e DATABASE_URL=<url> -e TILO_DATABASE_URL=<url> \
  -- /chemin/vers/target/release/tilo-mcp
```

Mode HTTP streamable (feature `http`, jeton exigé en `Authorization: Bearer`) :

```sh
cargo run -p tilo-mcp --features http -- http
claude mcp add --scope local --transport http tilo-admin http://127.0.0.1:8765/mcp \
  --header "Authorization: Bearer <jeton>"
```

## Tests

```sh
TILO_TEST_DATABASE_URL=… cargo test -p tilo-mcp   # client rmcp en mémoire, base tilo_mcp_fiscal_<pid>
```

Couverture : politique de validation fiscale (refus `POLITIQUE_HUMAIN` en `HUMAIN` ; en `AGENT_MANDATE`, politique tracée au démarrage, lot validé en un appel avec JET d'auteur `MCP:<compte>`, mention du mandat et empreinte de la proposition, `toutes`, retrait), lecture et refus d'écriture d'un lecteur, catégories (code figé, cycle refusé) et listes de prix (BASE unique, EUR) avec JET d'auteur MCP, proposition de matrice de TVA, rôle plafond et révocation immédiate,
édition du catalogue avec JET d'auteur MCP, gestion des comptes bornée et journalisée, export de
contrôle attesté (enregistrement `EXPORT` et miroir JET d'auteur `MCP:<compte>`, visible dans
l'export suivant) puis contrôle d'intégrité `INTEGRE`. La publication du catalogue inscrit l'auteur
(`origine` = `MCP:<compte>`, `second_facteur` = `false`) dans `REFERENTIEL_PUBLIE`.

## Écarts connus

- Les comptes du back-office ne sont pas versionnés (`version = 1` dans `PARAM_MODIFIE`) ; les JET
  de gestion des comptes portent encore l'auteur en texte (`MCP:<compte>`), format historique admis.
- Le JET d'une action sur un compte est écrit **avant** la modification de la table du
  back-office (bases distinctes, pas de transaction commune) : un échec laisse une trace sans effet,
  jamais un effet sans trace.
- Moyens de paiement, paramètres et établissements ne sont pas encore tenus côté serveur :
  `referentiel_consulter` les signale `disponible: false`.
