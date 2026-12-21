# tilo-serveur

Serveur fiscal de Tilo (axum, mTLS) : reçoit les enregistrements chaînés et doublement signés des
postes (synchronisation en ajout seul, règle 8), les vérifie, les inscrit au registre PostgreSQL et
renvoie des accusés signés par sa **chaîne serveur** ; sert aussi le référentiel publié aux postes.
Licence propriétaire (ADR 0003).

## Configuration (variables d'environnement)

| Variable | Rôle | Défaut |
|---|---|---|
| `TILO_DATABASE_URL` | registre PostgreSQL (jamais dans le dépôt) | obligatoire |
| `TILO_SERVEUR_SOURCE` | source de la chaîne serveur (`SRV-<etab>`) | obligatoire |
| `TILO_SIREN` | SIREN de l'exploitant | obligatoire |
| `TILO_SERVEUR_LIBELLE` | libellé de la chaîne | `Serveur Tilo` |
| `TILO_CLE_MLDSA87`, `TILO_CLE_ECDSA_P384` | clés PKCS#8 de la chaîne (ADR 0001, clés distinctes) | obligatoires |
| `TILO_TLS_CERT`, `TILO_TLS_CLE`, `TILO_TLS_CA_POSTES` | certificat serveur et autorité des postes (mTLS) | obligatoires avec TLS |
| `TILO_ECOUTE` | adresse d'écoute | `127.0.0.1:8443` |
| `TILO_SANS_TLS` | `1` : HTTP clair, boucle locale et développement uniquement | — |
| `TILO_MIGRER` | `1` : applique les migrations au démarrage | — |

Au démarrage, la chaîne est enrôlée et un changement de version logicielle y est inscrit
automatiquement (JET `VERSION_LOGICIEL`, TECH-JET-01, TECH-VERS-01, règle 10).

## Une chaîne serveur par établissement

`tilo-fiscal` exige que le référentiel d'un établissement soit publié par la chaîne `SRV-<etab>`
(CAT § 8.1 règle 2) et un poste n'accepte que les accusés et référentiels signés par la chaîne dont
il détient les SPKI. Un établissement créé par le MCP (`etablissement_creer`) reçoit donc sa
propre chaîne ; dans le MVP, **une instance de `tilo-serveur` sert un établissement** (démarrée
avec `TILO_SERVEUR_SOURCE=SRV-<etab>` et les clés de cette chaîne). Le service multi-chaînes dans
une même instance est l'écart E-ORG-02 ([schema-referentiel § 14](../../docs/conception/schema-referentiel.md)).
Les JET d'organisation (créations d'établissement, enrôlements) restent dans la chaîne principale.

Le simulateur [`tools/tilo-simulateur`](../../tools/tilo-simulateur/README.md) démarre ce serveur
en interne avec la chaîne de l'établissement simulé.

## Binaire annexe

`tilo-catalogue` : publication du catalogue en ligne de commande (mêmes variables de chaîne).
