# tilo-simulateur

Simulateur de service de restaurant Tilo, **de bout en bout** et sans raccourci fiscal :

- chaque poste est un vrai `tilo-poste-noyau` (base SQLite locale en ajout seul, chaînage
  SHA-512, double signature ML-DSA-87 + ECDSA P-384, JET) ouvert sur le **dossier de
  démonstration** créé par l'outil MCP `poste_enroler` (`tilo-poste.json`, clés
  `cles-developpement/`, certificat client mTLS, clés publiques du serveur) ;
- le référentiel (catalogue, prix, TVA) est le jeu **publié** pour l'établissement
  (`catalogue_publier`), téléchargé et vérifié par `tilo-sync` ;
- le serveur est le vrai `tilo-serveur` (axum, PostgreSQL en ajout seul), démarré par le
  simulateur en TLS 1.3 + mTLS (ML-KEM-1024), avec le certificat émis par l'autorité de
  démonstration des postes ;
- en fin de simulation, chaque poste est exporté (export de contrôle) puis vérifié par
  `tilo-verify` avec sa tête attendue : **code 0 exigé**.

Licence : propriétaire (ADR 0003). Aucune valeur probante : clés et autorité de démonstration.

## Une journée simulée

| Heure | Événement |
|---|---|
| 10:45 | Référentiel rafraîchi, connexion de l'opérateur, ouverture de session (fond 150 €) |
| 11:50 | Première commande à emporter au comptoir |
| 12:00 – 14:15 | Service du midi : tables en salle (sur place), commandes à emporter au comptoir (quelques-unes sur place), boissons au bar ; cafés au bar 13:30 – 14:30 |
| 18:30 – 19:45 | Apéritifs au bar |
| 19:00 – 22:30 | Service du soir |
| 19:30 – 21:30 | **Coupure réseau** du bar (première journée) : ventes hors ligne, JET `HORS_LIGNE`, puis reprise et rattrapage (`EN_LIGNE`, `SYNC_OK`) |
| 20:15 | **Retour** d'un article au comptoir : avoir remboursé en espèces |
| 23:10 | Rapport X (JET `RAPPORT_X`), fermeture de session avec comptage exact du tiroir et des cartes |
| 23:15 | **Z** (et M / A en cascade en fin de mois ou d'exercice) |

Paiements : carte, espèces (avec rendu de monnaie la moitié du temps), mixtes. Au moins une
**annulation** par journée (erreur de saisie : contre-passation puis nouvelle saisie). Les régimes
de consommation (sur place, à emporter) donnent les taux du référentiel (CAT § 7.1).

Les rôles viennent des fiches de poste (`SALLE`, `COMPTOIR`, `BAR`) ; un rôle absent est repris
par la salle. Les articles vendus sont ceux de la grille du poste dont la catégorie commence par
`--categories` (`PZ_` par défaut), classés par catégorie (pizzas, plats, entrées, desserts,
boissons, cafés).

## Chaîne serveur de l'établissement

Le serveur interne signe avec la chaîne `SRV-<etab>` de l'établissement (E-ORG-02) : ses clés de
démonstration sont lues dans `<postes>/serveurs/SRV-<etab>/cles-developpement/` (créées par
`etablissement_creer`) ; à défaut, la chaîne vient des variables `TILO_SERVEUR_SOURCE`,
`TILO_CLE_MLDSA87` et `TILO_CLE_ECDSA_P384`. Un poste qui n'a encore aucun enregistrement acquitté
est **rattaché** à cette chaîne (configuration et SPKI réécrits dans son dossier) ; un poste déjà
acquitté ne l'est jamais (pas de changement de serveur en cours de vie).

## Temps simulé

Chaque poste a une horloge manuelle. La première journée est la plus tardive de : aujourd'hui,
`--date-debut`, la mise en service des postes, le **lendemain de la dernière activité** de chaque
poste (lue dans sa base locale). Une simulation relancée reprend donc toujours après la précédente :
jamais de recul d'horloge (INV-INALT-14). Les dossiers de poste doivent être **persistants** : un
dossier supprimé ou restauré alors que le serveur connaît une position plus avancée est refusé
(pas de fourche, règle 8).

## Utilisation

```bash
# Variables du serveur (mêmes noms que tilo-serveur ; URL et clés jamais dans le dépôt)
export TILO_DATABASE_URL=…            # registre PostgreSQL
export TILO_SERVEUR_SOURCE=SRV-DEV TILO_SIREN=000000000
export TILO_CLE_MLDSA87=…/mldsa87.pk8 TILO_CLE_ECDSA_P384=…/ecdsa-p384.pk8

tilo-simulateur --migrer-seulement                 # migrations du registre (développement)
tilo-simulateur --etablissement PIZZ --jours 2 --couverts 80 --graine 2027
tilo-simulateur --courte --sans-coupure --json     # journée courte, rapport JSON
```

| Option | Défaut | Rôle |
|---|---|---|
| `--etablissement` | `PIZZ` | Établissement simulé (ses postes enrôlés) |
| `--jours` | 1 | Journées consécutives |
| `--couverts` | 80 | Couverts par journée (45 % midi, 55 % soir) |
| `--tpe` | — | Sert en plus un TPE simulé réseau (protocole de démonstration `TILO-TPE-SIM/1`, F-PAI-04, D-INT-01) sur l'adresse donnée, par exemple `127.0.0.1:8899` ; poste : section `[tpe]` avec `adresse = "127.0.0.1:8899"` |
| `--graine` | 2027 | Graine de l'aléa : même graine, même service |
| `--postes` | `TILO_SIM_POSTES_REPERTOIRE`, `TILO_MCP_POSTES_REPERTOIRE` ou `~/.local/mcp/tilo-postes` | Racine des dossiers de poste |
| `--exports` | `<postes>/exports-simulation` | Exports de contrôle et ancres |
| `--categories` | `PZ_` | Préfixe des catégories vendues (vide : toutes) |
| `--date-debut` | — | Première journée souhaitée (`AAAA-MM-JJ`) |
| `--sans-coupure` | — | Pas de coupure réseau |
| `--courte` | — | Un seul service, quelques tickets (tests) |
| `--migrer`, `--migrer-seulement` | — | Migrations du registre (développement) |
| `--json` | — | Rapport JSON au lieu du texte |
| `--salle` | — | Scénario « service à table au poste » (plan, cuisine, transfert, fusion, additions partagées ; voir plus bas) |
| `--servir` | — | Serveur de démonstration pour l'application de caisse, jusqu'à Ctrl-C (voir plus bas) |
| `--ecoute` | `127.0.0.1:8443` | Adresse d'écoute de `--servir` |

Rapport : par poste et par journée, tickets (ventes, annulations, retours, hors ligne), CA TTC,
encaissements CB / espèces, Z (numéro, grand total perpétuel) ; TVA par taux (rapport X pris
juste avant le Z) ; têtes poste / serveur ; résultat `tilo-verify` et chemin de chaque export.
Code de sortie 0 seulement si tout est synchronisé et vérifié.

## Service à table au poste : plan, cuisine, additions partagées (`--salle`)

Scénario du module restauration (F-RES-01, F-RES-02, F-RES-04, F-RES-05), de bout en bout sur la
caisse `--poste` :

1. **Plan de salle** défini au serveur par `tilo-store-pg` comme l'outil MCP `plan_salle_definir`
   (zones Salle et Terrasse, tables S1 à S4, T1, T2 ; postes de préparation : cuisine sur l'écran de
   cuisine, poste par défaut, et bar sur l'imprimante du poste, routé par les catégories de
   boissons) : version, JET `PARAM_MODIFIE` avec l'auteur `SIM-DEMO`. La caisse le reçoit avec la
   file des commandes à table.
2. **Tables** S1, S2, T1 ouvertes, commandées puis envoyées en préparation (bons différentiels par
   poste ; le dessert de S1 part dans un second bon) ; les bons sont transmis au serveur et relus
   dans le registre (écran de cuisine, F-RES-07).
3. **Transfert** de S2 vers S3 puis **fusion** de T1 dans S3 (journal de service non fiscal).
4. **Additions** : S1 détache une part **par article** (un ticket), puis paie le reste en **trois
   parts égales** (un ticket, trois règlements) ; S3 paie **par couvert** (un ticket, un règlement
   par couvert). Les parts sont calculées par `tilo-domain` au centime (D-RES-02).
5. Fermeture comptée, **Z**, synchronisation, export de contrôle et **`tilo-verify` (code 0
   exigé)**.

```sh
cargo run -p tilo-simulateur -- --salle --etablissement PIZZ --poste P01
```

## Service à table : commande à la borne → ticket fiscal (`--borne`)

Scénario de démonstration de la borne de commande à table (F-RES-12, ADR 0005), de bout en bout :

1. **Bornes de démonstration** : une borne par table (`DEMO1`… `DEMO<n>`, libellé « Démonstration
   service à table ») enregistrée par `tilo-store-pg` comme l'outil MCP `borne_enregistrer` :
   jeton remis une seule fois au simulateur, JET `PARAM_MODIFIE` avec l'auteur `SIM-DEMO` dans la
   chaîne serveur de l'établissement (horodatage réel). Les bornes d'une démonstration interrompue
   sont d'abord révoquées.
2. **Tables** (une toutes les 20 minutes à partir de 12:00, heure simulée de la caisse) : la table
   lit sa carte (`GET /api/carte` : seulement les catégories de l'établissement, préfixe
   `--categories` contrôlé), calcule son panier (`POST /api/panier`) puis commande
   (`POST /api/commandes`, recalculée par la borne) par l'**API HTTP réelle** de `tilo-borne` ;
   la 2ᵉ table envoie sa commande **en double**, la 3ᵉ **appelle le serveur** ; chaque table
   **demande l'addition** (`POST /api/demandes`).
3. **Caisse** `--poste` (vrai `tilo-poste-noyau`, synchronisation mTLS avec le vrai
   `tilo-serveur`) : lit la file `commandes-table`, **annule le doublon** (`ANNULEE`, aucun ticket :
   une commande n'est pas une vente, TECH-RES-01), traite l'appel, **reprend** la commande dans un
   panier **au même total** que la borne (TECH-RES-03, écart = échec), la passe `EN_PREPARATION`
   puis `SERVIE`, traite l'addition et **encaisse** (CB, espèces avec rendu, mixte) : ticket chaîné
   et doublement signé, cité par la commande `ENCAISSEE` (numéro et SHA-512 contrôlés,
   TECH-RES-02).
4. **Suivi côté borne** : après chaque étape, `GET /api/commandes` de la table ; le rapport donne
   les états observés (`RECUE → PRISE_EN_CHARGE → EN_PREPARATION → SERVIE → ENCAISSEE`, ou
   `RECUE → ANNULEE`).
5. **Fin de service** : X, fermeture de session comptée, **Z**, synchronisation finale (têtes
   identiques), export de contrôle et `tilo-verify` (**code 0 exigé**), puis révocation des bornes
   de démonstration (JET `PARAM_MODIFIE`).

| Option | Défaut | Rôle |
|---|---|---|
| `--borne` | — | Lance ce scénario au lieu de la journée de restaurant |
| `--borne-url` | borne servie par le simulateur (`127.0.0.1:<port libre>`) | Borne déjà lancée (binaire `tilo-borne`) |
| `--poste` | `P01` | Caisse qui encaisse (dossier de démonstration exigé ; sinon enrôler une caisse de démonstration par `poste_enroler` et la désigner ici) |
| `--tables` | 5 | Tables équipées (1 à 20 ; 4 au moins pour voir doublon et appel) |

### Rejouer la démonstration sur la base de développement

```bash
cargo build -p tilo-borne -p tilo-simulateur
export TILO_DATABASE_URL="$(ssh -n -o BatchMode=yes docker@freya.home.loc cat arcane/projects/tilo-pgrust/tilo-database-url)"
# Borne réelle, HTTP clair en boucle locale (développement uniquement)
TILO_BORNE_SANS_TLS=1 TILO_BORNE_ECOUTE=127.0.0.1:8445 ./target/debug/tilo-borne &
# Clés de démonstration hors dépôt : ~/.local/mcp/tilo-postes (caisses, autorité, SRV-PIZZ)
TILO_SIREN=000000000 ./target/debug/tilo-simulateur --etablissement PIZZ --borne \
  --borne-url http://127.0.0.1:8445 --poste P01 --tables 5 --graine 2027
```

Chaque exécution ouvre la journée suivant la dernière activité de la caisse (jamais de recul
d'horloge) et crée de nouvelles bornes `DEMO*` (révoquées en fin de scénario).

Exécution du 2026-12-21 sur `tilo_dev` (journée simulée 2026-12-24, caisse `P-PIZZ-P01`) :

| Table | Commande | Lignes | TTC borne = caisse | États vus par la borne | Ticket |
|---|---|---|---|---|---|
| DEMO1 | n° 1 | 8 | 98,50 € | RECUE → PRISE_EN_CHARGE → EN_PREPARATION → SERVIE → ENCAISSEE | PIZZ-P01-00000042 (CB) |
| DEMO2 | n° 2 | 5 | 48,10 € | idem | PIZZ-P01-00000043 (espèces) |
| DEMO2 | n° 3 (doublon) | 5 | 48,10 € (non reprise) | RECUE → ANNULEE | aucun |
| DEMO3 | n° 4 | 4 | 34,00 € | idem | PIZZ-P01-00000044 (espèces + CB) |
| DEMO4 | n° 5 | 10 | 95,40 € | idem | PIZZ-P01-00000045 (CB) |
| DEMO5 | n° 6 | 7 | 86,10 € | idem | PIZZ-P01-00000046 (espèces) |

6 commandes passées, 5 encaissées (362,10 € TTC : 325,56 € HT, TVA 36,54 €), 1 annulée sans
ticket ; 6 demandes traitées (1 appel, 5 additions) ; carte : 10 catégories `PZ_*`, 30 articles
(les 8 catégories `EP_*` de l'épicerie écartées) ; Z n° 3 de P01 (CA 362,10 €, grand total
perpétuel 2 745,70 €) ; têtes locale et serveur 90 ; `tilo-verify` : **code 0** (91
enregistrements, 0 anomalie) ; 5 bornes de démonstration révoquées.

## Servir l'application de caisse (`--servir`)

Serveur de démonstration **longue durée** pour l'application Tauri du poste (`apps/tilo-poste`) :
aucune simulation, le **même serveur fiscal réel** que pendant une simulation (`tilo-serveur`,
PostgreSQL en ajout seul, TLS 1.3 + mTLS ML-KEM-1024, chaîne `SRV-<etab>` signée ML-DSA-87 +
ECDSA P-384) reste en écoute jusqu'à **Ctrl-C** (arrêt propre : connexions en cours terminées).
Il sert la synchronisation montante des postes (accusés signés, trous et divergences refusés,
règle 8), la publication du référentiel (D-CAT-20) et la file `commandes-table` des bornes
(F-RES-12).

- Autorité : `<postes>/autorite/` (celle des dossiers de démonstration) ; certificat serveur émis
  par elle pour `127.0.0.1` et `localhost` (`serveur-SRV-<etab>.pem`).
- Clés de la chaîne serveur : `<postes>/serveurs/SRV-<etab>/cles-developpement/` (sinon variables
  `TILO_SERVEUR_SOURCE` / `TILO_CLE_*`, comme la simulation).
- `--ecoute` (défaut `127.0.0.1:8443`) doit correspondre à `url_serveur` des `tilo-poste.json`.
- Au démarrage, le bilan donne l'URL, la chaîne serveur et les **postes connus** (fiche, tête
  serveur, dossier) avec les incohérences détectées **sans rien réécrire** : `url_serveur` ou
  `serveur_id` différents, synchronisation désactivée, dernière activité postérieure à
  aujourd'hui.
- Le simulateur n'ouvre **aucun** dossier de poste dans ce mode : la base locale appartient à
  l'application. Ne pas lancer de simulation sur la même caisse pendant que l'application est
  ouverte.

```bash
cargo build -p tilo-simulateur
export TILO_DATABASE_URL="$(ssh -n -o BatchMode=yes docker@freya.home.loc cat arcane/projects/tilo-pgrust/tilo-database-url)"
TILO_SIREN=000000000 ./target/debug/tilo-simulateur --etablissement PIZZ --servir --ecoute 127.0.0.1:8443
```

Puis, dans un autre terminal, l'application de la caisse P01 ouverte **sur place** dans son
dossier de démonstration (variable de développement `TILO_POSTE_REPERTOIRE`, voir
[apps/tilo-poste/README.md](../../apps/tilo-poste/README.md)) ; ne jamais copier le dossier :
une copie de la base fourcherait la chaîne fiscale (règle 8) :

```bash
cd apps/tilo-poste/ui
TILO_POSTE_REPERTOIRE="$HOME/.local/mcp/tilo-postes/P-PIZZ-P01" bun run tauri dev
```

Bornes (facultatif) : lancer `tilo-borne` à côté (même base, voir « Rejouer la démonstration ») ;
la caisse relit la file `commandes-table` à chaque cycle de synchronisation.

**Horloge** : une caisse dont les journées ont été **simulées en avance** (bilan : « dernière
activité le … postérieure à aujourd'hui ») a une chaîne datée après l'horloge système de
l'application. Ne pas y vendre avant cette date (jamais de recul d'horloge, INV-INALT-14) :
enrôler plutôt une caisse neuve (`poste_enroler`) pour la démonstration en temps réel.

Test : `tests/journee_pg.rs` (`servir_l_application_de_caisse_pg`) : serveur sur un port libre,
bilan (3 postes, écart d'URL signalé), puis synchronisation réelle de la caisse P01 pendant le
service (référentiel publié, chaîne acquittée, têtes identiques, file `commandes-table`), arrêt
propre.

## Préalables (pilotage par l'agent, outils MCP)

1. `etablissement_creer` (code, enseigne, adresse) ;
2. `poste_enroler` pour chaque caisse (rôle `SALLE`, `COMPTOIR` ou `BAR`) : source, clés, certificat
   et dossier de démonstration ;
3. `catalogue_publier` (un jeu par établissement).

## Tests

`tests/journee_pg.rs` : base PostgreSQL neuve, établissement `E01` et trois postes enrôlés,
catalogue de test publié, journée courte avec coupure réseau, puis journée suivante ; têtes
synchronisées et `tilo-verify` à 0 pour chaque poste ; service à table par la borne (4 tables,
doublon annulé sans ticket, totaux identiques, états suivis, Z égal aux tickets des tables,
`tilo-verify` à 0, bornes révoquées). Ignoré sans `TILO_TEST_DATABASE_URL`.

## Limites connues

- Horloge à décalage fixe (+60 min, comme `HorlogeSysteme`) : pas d'heure d'été.
- Une seule autorité de démonstration signe les certificats des postes et du serveur (en
  production : PKI distinctes, MS § 7.1).
- La version logicielle des postes et du serveur démarré par le simulateur est celle du binaire
  `tilo-simulateur` : tout changement de binaire produit un JET `VERSION_LOGICIEL` (règle 10).
