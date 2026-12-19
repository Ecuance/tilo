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
  défaut). Droits effectifs = droits du compte ∩ droits du rôle plafond. L'identité est **relue à
  chaque appel** : révocation, expiration ou désactivation du compte sont immédiates.
- Création et révocation (console du back-office ; le jeton n'est affiché qu'une fois) :

  ```sh
  cargo run -p tilo-backoffice -- jeton:creer <identifiant> "Agent Claude" --role LECTEUR --jours 30
  cargo run -p tilo-backoffice -- jeton:revoquer <prefixe>
  ```

- Ouverture de session : JET `CONNEXION` (méthode `JETON_SERVICE`, terminal `MCP`, opérateur
  `MCP:<identifiant>`). Le journal technique (`tracing`, sur stderr) n'est **pas** le JET.

### Second facteur (D-REF-06) et décision ouverte D-MCP-01

L'agent ne peut pas présenter de clé WebAuthn. Le jeton tient lieu de facteur de possession non
interactif ; en contrepartie, par défaut :

- les **paramètres fiscaux** (classe fiscale, taux) sont seulement **proposés** : la validation
  reste humaine, au back-office, avec second facteur (double validation inchangée) ;
- la **publication du catalogue** est **interdite** ; `TILO_MCP_PUBLICATION=AUTORISEE` l'active
  (elle exige en plus `confirmer: true`) ;
- la **création de comptes, le changement de rôle et la réactivation** sont interdits ;
  `TILO_MCP_GESTION_COMPTES=AUTORISEE` les active. Un compte `ADMIN` n'est jamais créé et un
  rôle n'est jamais élevé au-dessus de celui de l'appelant. La **désactivation** d'un compte reste
  toujours permise (mesure de sécurité).

Voir [D-MCP-01](../../docs/decisions-ouvertes.md) (ouverte).

## Outils (37)

| Famille | Outils | Droit requis |
|---|---|---|
| Identité | `identite` | — |
| Consultation fiscale | `tickets_lister`, `ticket_detail`, `clotures_lister`, `cloture_detail`, `grands_totaux`, `jet_lister` (filtres source, journée, code, gravité), `jet_detail`, `jet_codes`, `synchronisation_etat`, `archives_lister`, `tableau_de_bord` | `LECTURE_FISCALE` |
| Référentiel | `referentiel_consulter`, `comptes_lister` (sans secret) | `BACKOFFICE_ACCES`, `UTILISATEUR_GERER` |
| Catalogue (lecture) | `catalogue_consulter`, `catalogue_references`, `article_detail`, `promotions_lister`, `propositions_lister`, `catalogue_apercu` | `BACKOFFICE_ACCES` / gestionnaire |
| Catalogue (écriture, ajout seul) | `article_creer`, `article_modifier`, `prix_changer`, `promotion_creer`, `classe_fiscale_proposer`, `taux_proposer`, `catalogue_publier` | `CATALOGUE_GERER`, `PRIX_GERER`, `PARAM_FISCAL_PROPOSER`, publication : gestionnaire + autorisation + `confirmer` |
| Exports et archives | `exports_lister`, `export_controle_creer`, `archive_produire` (`confirmer`) | `EXPORT_CONTROLE`, `ARCHIVE_GERER` |
| Comptes | `compte_creer`, `compte_changer_role`, `compte_desactiver`, `compte_reactiver` | `UTILISATEUR_GERER`, `DROITS_GERER` (+ autorisation) |
| Diagnostic | `integrite_controler` (export temporaire revérifié par `tilo-verify`), `archive_verifier`, `base_etat` | `LECTURE_FISCALE` + `EXPORT_CONTROLE` |

Chaque outil d'écriture porte les annotations MCP (`readOnlyHint`, `destructiveHint`,
`idempotentHint`). Les erreurs sont structurées : `REFUS`, `CONFIRMATION_REQUISE`,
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
| `TILO_MCP_ARCHIVES_REPERTOIRE` | répertoire des archives vérifiables par `archive_verifier` | — |
| `TILO_MCP_HTTP_ADRESSE` | adresse du mode HTTP (boucle locale seulement) | `127.0.0.1:8765` |

Production d'archives (feature `archivage`) : `TILO_ARCHIVE_CLE_MLDSA87`,
`TILO_ARCHIVE_CLE_ECDSA_P384`, `TILO_ARCHIVE_TSA_URL`, `TILO_ARCHIVE_TSA_CERTIFICATS`,
`TILO_ARCHIVE_SORTIE`. Sans cette feature, `archive_produire` répond `INDISPONIBLE`.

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

Couverture : lecture et refus d'écriture d'un lecteur, rôle plafond et révocation immédiate,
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
