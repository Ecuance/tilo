# tilo-backoffice

Back-office web de Tilo : **Laravel Rust 0.4** (bêta, MIT) + Inertia + React 19 + Astryx
([ADR 0004](../../docs/adr/0004-stack-ihm-et-acces-donnees.md)). Licence : `LicenseRef-Tilo-Proprietaire`.

## Périmètre (MVP)

- Comptes back-office (schéma PostgreSQL `backoffice`, ORM Laravel) : mots de passe **Argon2id**
  (64 Mio, 3 passes, 4 voies ; jamais le bcrypt par défaut de Laravel ; 4 calculs simultanés au
  plus), 5 essais par identifiant et adresse (un essai rendu toutes les 3 minutes), 20 par minute et par adresse,
  rôles `ADMIN` / `GESTIONNAIRE` / `COMPTABLE` / `CONTROLEUR` / `LECTEUR`, traduits en droits du
  référentiel (REF § 9 : `LECTURE_FISCALE`, `EXPORT_CONTROLE`, `CATALOGUE_GERER`, `PARAM_FISCAL_*`…) ;
  le contrôleur (F-SEC-05) n'a que la lecture et les exports de contrôle.
- **Second facteur WebAuthn** (D-REF-06, tranchée le 2026-12-19) : **ES384** acceptée et préférée,
  **ES256** tolérée pour la seule ouverture de session (Windows Hello, Touch ID, Android ; aucune
  valeur probante), EdDSA et RS256 refusés ; attestation `none`, compteur de signatures contrôlé, 10 codes de secours hachés en Argon2id
  (usage unique). Un compte qui a une clé la présente à la connexion. Politique
  `TILO_SECOND_FACTEUR` : `DROITS_FISCAUX` (défaut, toute écriture fiscale exige une vérification
  dans la session, export de contrôle compris) ou `AUCUN` (développement seulement : ignoré, avec une
  erreur au journal technique, quand `APP_ENV=production`, valeur par défaut). Le premier enrôlement se fait avec le seul mot de
  passe (amorçage), les suivants après vérification. Une clé perdue ou volée se **retire** sur
  `/compte/securite`, ou en console (`cle-securite:lister`, `cle-securite:retirer`) : retrait daté,
  jamais effacé, inscrit au JET (`SECRET_UTILISATEUR_MODIFIE`) ; la dernière clé en service ne se
  retire pas sans remplaçante. Après un vol, changer aussi le mot de passe, ce qui ferme les sessions.
  Sans clé vérifiée, un bandeau prévient avant la saisie ; la vérification se fait sur place. Écarts au protocole : [addendum 1 à l'ADR
  0001](../../docs/adr/0001-addendum-1-second-facteur-webauthn.md) (accepté le 2026-12-19).
- Catalogue : articles et prix datés relus par `tilo-store-pg` ; import d'un fichier
  (`importer_catalogue` : JET `PARAM_*`). Un fichier qui apporte une classe fiscale, un taux ou une
  règle de TVA n'est pas écrit : il devient une proposition (`/catalogue/propositions`), acceptée
  en bloc par un autre gestionnaire dans sa propre session, avec son second facteur ; publication d'un jeu (`publier_catalogue` : JET
  `REFERENTIEL_PUBLIE` doublement signé).
- **Édition du catalogue** (`/catalogue/articles`, `/catalogue/promotions`) : chaque formulaire
  produit une nouvelle version (ajout seul) écrite par `importer_catalogue` ; montants saisis
  convertis en centimes par Rust ; prix et taux jamais rétroactifs (I-CAT-06) ; codes-barres GS1
  contrôlés (écart provisoire à D-CAT-27 : portés par la version d'article) ; promotions annoncées
  avec **prix de référence 30 jours** calculé et figé en Rust (LEG-CAT-11 ; chaînes de réductions
  et périssables non calculées). La fiche d'un article montre la version en vigueur et ses
  **changements programmés** : une modification immédiate s'y ajoute sans les annuler. Une promotion
  se **corrige** ou s'**arrête** par une nouvelle version (LEG-INALT-01) ; commencée, seuls son
  libellé et sa fin changent. Une saisie faite sur une version dépassée est refusée. **Aperçu** du jeu avant publication (`/catalogue/apercu`).
  **Listes de prix** (`/catalogue/listes`) : création de la liste de la vente en ligne (type
  `CANAL`, code `WEB` ou `WEB-<site>`, F-WEB-01).
  Catégories (code, libellé, parent, ordre), autres listes de prix (`BASE` TTC unique, établissement)
  et matrice de TVA : services `version_categorie`, `version_liste` et `version_regle_tva`
  (proposition, double validation) exposés par le serveur MCP ; **pas encore de formulaire** au
  back-office (écart provisoire : créer par `tilo-mcp` ou par import de fichier). Une proposition
  de matrice (`REGLE_TVA`) se décide sur `/catalogue/propositions` comme une classe ou un taux.
- **Cuisine** (`/cuisine`, F-RES-07, droit `CATALOGUE_GERER`) : temps et capacités des postes, temps
  propres à un article, préparateurs (ajout, renommage, désactivation, effacement confirmé), tâches
  d'avance en lecture. Paramètres non fiscaux, inscrits au JET (`PARAM_MODIFIE`, sans prénom) après
  second facteur ; une saisie faite sur une version dépassée est refusée.
- **Site de vente** (`/site/commandes`, `/site/reglages`, F-WEB-01 à F-WEB-04) : commandes et leur
  suivi, commandes payées et jamais retirées (montrées à part, jamais closes d'office), alertes, réglages, créneaux et textes obligatoires (aucun texte n'est proposé ; site fermé
  tant qu'il en manque). Annuler une commande (droit `CORRECTION`, motif obligatoire) inscrit une
  demande que `tilo-serveur` exécute : remboursement, puis inverse exact du ticket. Lever la
  réservation d'un poste et traiter une alerte demandent le droit `RESPONSABLE` ; toute écriture
  exige le second facteur. Coordonnées des clients : seulement pour ces deux droits.
- **Paramètres fiscaux pilotés par l'IA** (`/catalogue/propositions`, D-MCP-02) : les versions
  figées (empreinte SHA-512) ne sont écrites qu'à la décision, en une transaction par lot, avec leur
  JET `PARAM_FISCAL_MODIFIE`. La page affiche la **politique en vigueur** (dernière trace JET de
  `TILO_MCP_VALIDATION_FISCALE`) :
  - `AGENT_MANDATE` : **aucune action demandée** ; la page est un **journal lisible** de « ce que
    l'IA a changé », regroupé par opération (« TVA restauration paramétré : 3 taux, 5 classes
    fiscales, 1 matrice de TVA »), avec l'auteur, la date, la mention du mandat et le lien vers la
    trace JET (`/journal/<source>/<seq>`) ;
  - `HUMAIN` (défaut) : **une seule décision par lot** — un récapitulatif « l'IA propose : TVA
    restauration » et un bouton Accepter / Refuser (`POST /catalogue/lots/acceptation`,
    `/catalogue/lots/refus`), après second facteur, par un autre compte que l'auteur (double
    validation, validateurs au JET : l'auteur puis ce compte).

  La saisie manuelle d'une classe ou d'un taux reste disponible, repliée (cas exceptionnel).

### Principe d'ergonomie : l'IA pilote, le commerçant ne valide pas ligne à ligne

Décision de l'utilisateur (2026-12-21) : « l'objectif du projet est un site simple par pilotage
IA ; les opérations manuelles et répétitives ne doivent pas avoir lieu ». Une liste de lignes à
valider une à une est un non-sens ergonomique. Règles pour toute page du back-office :

1. L'IA regroupe son travail en **opérations cohérentes** (lots) ; l'écran présente l'opération
   (ce qu'elle change, en une phrase), jamais la liste brute des enregistrements.
2. Quand l'exploitant a délégué (politique `AGENT_MANDATE`), l'écran **rend compte** (journal
   lisible, lien vers la preuve JET) et ne demande rien.
3. Quand une décision humaine est exigée, elle est **unique par opération** (Accepter / Refuser),
   le détail restant consultable mais replié.
4. Revenir en arrière se fait par une **nouvelle version** (ajout seul, LEG-INALT-01), jamais par
   une suppression ; un bouton « annuler ce changement » par lot est une évolution prévue, non livrée.

## Périmètre (suite)

- **Consultation et reporting fiscal en lecture seule** (droit `LECTURE_FISCALE`) : tickets filtrés
  par source et journée (F-BO-01) ; clôtures Z / M / exercice filtrées par niveau et derniers
  **grands totaux perpétuels** lus dans les clôtures signées (F-BO-03) ; **JET filtrable** par source,
  journée, code du catalogue et gravité (F-FIS-04, filtrage en Rust sur le canon décodé) ;
  **synchronisation** des postes (tête, dernière réception, blocage, quarantaines, seuil de retard)
  et rapport « trous et anomalies » relié aux événements JET (F-ADM-07, F-BO-07) ; **état des
  archives** (`ARCHIVE` de `SRV-A`, statut déduit du JET d'archivage). Empreinte recalculée au détail.
- **Exports de contrôle** (`/exports`, droit `EXPORT_CONTROLE`) : `DepotPg::exporter_et_attester`
  (instantané `READ ONLY`, toutes les chaînes **JET compris**, format `tilo-verify`, `manifeste.json`
  = SHA-512 de chaque fichier) dans `TILO_EXPORTS_REPERTOIRE` (défaut `storage/exports`), fichiers
  téléchargeables. Chaque export est attesté par un **enregistrement fiscal `EXPORT`** (canon v1 :
  périmètre, période, format, SHA-512 du manifeste, auteur avec origine `BACKOFFICE` et second
  facteur, version logicielle) et son **miroir JET `EXPORT`**, chaînés et doublement signés dans la
  chaîne serveur, en une transaction (INA § 11.3, ADR 0002). L'export N est attesté par
  l'enregistrement visible dans les exports suivants et l'archive. `backoffice.exports_controle` n'est
  qu'un index (colonne « Trace fiscale » : source et seq de l'enregistrement), pas une preuve.
- **Accès au JET** (TECH-JET-01, `services::journal_acces`) : `CONNEXION`, `DECONNEXION`,
  `ECHEC_CONNEXION`, `COMPTE_VERROUILLE`, `SECRET_UTILISATEUR_MODIFIE`, et `PARAM_MODIFIE` pour les
  comptes et jetons créés en console. Jamais la saisie ni l'adresse IP ; un identifiant inconnu est
  inscrit `INCONNU`. Échecs agrégés (D-INA-09) : 1 à 5, puis 10, 20, 40… par série de 24 heures. Le
  verrou porte sur le couple identifiant et adresse : un tiers ne bloque pas le compte d'autrui.
- **Auteur au JET** : imports, propositions, validations et publications du catalogue inscrivent
  l'auteur (`compte`, `role`, `origine`, `second_facteur`) dans le JET (`PARAM_*`,
  `REFERENTIEL_PUBLIE`).
- **Jetons de service** du serveur MCP d'administration ([`apps/tilo-mcp`](../tilo-mcp/README.md)) :
  `jeton:creer` / `jeton:revoquer`, empreinte Argon2id, rôle plafond, échéance (D-MCP-01) ;
  droits `UTILISATEUR_GERER` et `DROITS_GERER` (rôle `ADMIN`).
- Tableau de bord (366 jours au plus, journée à l'heure de Paris) : CA par journée et par taux, agrégé en Rust par `tilo_fiscal::cloture::Agregats`
  (formation exclue). React n'affiche que des chaînes formatées par Rust.

Aucune route ne modifie ni ne supprime une donnée fiscale ; aucun SQL fiscal n'est écrit ici.

## Toolchain et workspace

Laravel Rust 0.4 exige **Rust ≥ 1.99**. Depuis le passage de tout le projet en **Rust 1.100.1**
(`rust-toolchain.toml` racine), l'application est un **membre du workspace** : même `Cargo.lock`,
même politique `cargo deny` et mêmes lints que le reste.

```sh
cargo fmt --all --check && cargo clippy -p tilo-backoffice --all-targets -- -D warnings
TILO_TEST_DATABASE_URL=… cargo test -p tilo-backoffice   # bases tilo_backoffice_test* et tilo_backoffice_fiscal_test
cargo deny check                                          # depuis la racine
bun install --frozen-lockfile && bun run build && bun run test && bun run licences   # front (bun)
cargo run -p tilo-backoffice -- migrate                   # tables du schéma backoffice, après les migrations du registre
cargo run -p tilo-backoffice -- compte:creer <identifiant> "<nom>" --role ADMIN
cargo run -p tilo-backoffice                              # http://127.0.0.1:8000
```

## Clés de la chaîne serveur

Les clés de signature (ML-DSA-87 et ECDSA P-384, distinctes) sont lues depuis des fichiers
**PKCS#8 DER hors dépôt** :

```sh
cargo run -p tilo-backoffice -- cles:generer /chemin/hors/depot   # mldsa87.pk8, ecdsa-p384.pk8 (jamais écrasés, 0600 sous Unix)
export TILO_SERVEUR_SOURCE=SRV-E01 TILO_SIREN=123456789
export TILO_CLE_MLDSA87=/chemin/hors/depot/mldsa87.pk8 TILO_CLE_ECDSA_P384=/chemin/hors/depot/ecdsa-p384.pk8
export TILO_WEBAUTHN_RP_ID=bo.exemple.fr TILO_WEBAUTHN_ORIGINE=https://bo.exemple.fr
```

Sans ces variables, le back-office de **développement** (`APP_ENV=local`) reste en lecture seule et
ses accès ne sont pas inscrits au JET. En **production**, ou dès que `TILO_SERVEUR_SOURCE` est
renseignée, une connexion qui ne peut pas être inscrite est refusée (503), comme les commandes
`compte:*` et `jeton:*`. La chaîne `SRV-A` n'accepte pas les accès : utiliser `SRV-<etablissement>`.

Derrière un mandataire TLS, déclarer ses adresses dans `TILO_MANDATAIRES_CONFIANCE` (adresses ou
réseaux CIDR séparés par des virgules). Vide (défaut) : l'adresse annoncée par `X-Forwarded-For` est
ignorée et tous les clients partagent la limite d'essais du mandataire. `*` est refusé.
Le test `tests/tilo-e2e/tests/backoffice_edition.rs` couvre la
chaîne complète : clés exportées en PKCS#8, import avec double validation, édition, publication,
puis téléchargement et revérification du jeu par un poste (`tilo-sync`, serveur réel en mTLS).
