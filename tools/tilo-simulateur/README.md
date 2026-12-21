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
| `--graine` | 2027 | Graine de l'aléa : même graine, même service |
| `--postes` | `TILO_SIM_POSTES_REPERTOIRE`, `TILO_MCP_POSTES_REPERTOIRE` ou `~/.local/mcp/tilo-postes` | Racine des dossiers de poste |
| `--exports` | `<postes>/exports-simulation` | Exports de contrôle et ancres |
| `--categories` | `PZ_` | Préfixe des catégories vendues (vide : toutes) |
| `--date-debut` | — | Première journée souhaitée (`AAAA-MM-JJ`) |
| `--sans-coupure` | — | Pas de coupure réseau |
| `--courte` | — | Un seul service, quelques tickets (tests) |
| `--migrer`, `--migrer-seulement` | — | Migrations du registre (développement) |
| `--json` | — | Rapport JSON au lieu du texte |

Rapport : par poste et par journée, tickets (ventes, annulations, retours, hors ligne), CA TTC,
encaissements CB / espèces, Z (numéro, grand total perpétuel) ; TVA par taux (rapport X pris
juste avant le Z) ; têtes poste / serveur ; résultat `tilo-verify` et chemin de chaque export.
Code de sortie 0 seulement si tout est synchronisé et vérifié.

## Préalables (pilotage par l'agent, outils MCP)

1. `etablissement_creer` (code, enseigne, adresse) ;
2. `poste_enroler` pour chaque caisse (rôle `SALLE`, `COMPTOIR` ou `BAR`) : source, clés, certificat
   et dossier de démonstration ;
3. `catalogue_publier` (un jeu par établissement).

## Tests

`tests/journee_pg.rs` : base PostgreSQL neuve, établissement `E01` et trois postes enrôlés,
catalogue de test publié, journée courte avec coupure réseau, puis journée suivante ; têtes
synchronisées et `tilo-verify` à 0 pour chaque poste. Ignoré sans `TILO_TEST_DATABASE_URL`.

## Limites connues

- Horloge à décalage fixe (+60 min, comme `HorlogeSysteme`) : pas d'heure d'été.
- Une seule autorité de démonstration signe les certificats des postes et du serveur (en
  production : PKI distinctes, MS § 7.1).
- La version logicielle des postes et du serveur démarré par le simulateur est celle du binaire
  `tilo-simulateur` : tout changement de binaire produit un JET `VERSION_LOGICIEL` (règle 10).
