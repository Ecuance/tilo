# tilo-serveur

Serveur fiscal de Tilo (axum, mTLS) : reçoit les enregistrements chaînés et doublement signés des
postes (synchronisation en ajout seul, règle 8), les vérifie, les inscrit au registre PostgreSQL et
renvoie des accusés signés par sa **chaîne serveur** ; sert aussi le référentiel publié aux postes.
Licence propriétaire (ADR 0003).

## Configuration (variables d'environnement)

| Variable | Rôle | Défaut |
|---|---|---|
| `TILO_DATABASE_URL` | registre PostgreSQL, rôle applicatif `caisse_app` (jamais dans le dépôt) | obligatoire |
| `TILO_MIGRATION_DATABASE_URL` | rôle de migration ; lue par `tilo-serveur migrer` seulement | — |
| `TILO_ENVIRONNEMENT` | `production` ou `developpement` | `production` |
| `TILO_SITES` | fichier JSON des sites de vente en ligne ([docker.md](../../docs/deploiement/docker.md)) | aucun |
| `TILO_SERVEUR_SOURCE` | source de la chaîne serveur (`SRV-<etab>`) | obligatoire |
| `TILO_SIREN` | SIREN de l'exploitant | obligatoire |
| `TILO_SERVEUR_LIBELLE` | libellé de la chaîne | `Serveur Tilo` |
| `TILO_CLE_MLDSA87`, `TILO_CLE_ECDSA_P384` | clés PKCS#8 de la chaîne (ADR 0001, clés distinctes) | obligatoires |
| `TILO_TLS_CERT`, `TILO_TLS_CLE`, `TILO_TLS_CA_POSTES` | certificat serveur et autorité des postes (mTLS) | obligatoires avec TLS |
| `TILO_TLS_LCR_POSTES` | listes de révocation PEM des certificats de poste, une par autorité ; relues au redémarrage | aucune |
| `TILO_CONNEXIONS_MAX` | connexions simultanées | 1024 |
| `TILO_CONNEXIONS_PAR_IP` | connexions simultanées par IPv4 ou préfixe IPv6 /56 ; à relever derrière un relais TCP, qui présente une seule adresse | 64 |
| `TILO_ECOUTE` | adresse d'écoute | `127.0.0.1:8443` |
| `TILO_SANS_TLS` | `1` : HTTP clair, boucle locale, refusé en production | — |
| `TILO_MIGRER` | `1` : applique les migrations au démarrage, refusé en production | — |

Les fichiers de clés privées doivent être en `0600` ou `0400` (`0640` ou `0440` s'ils appartiennent à
root) : sinon le démarrage est refusé, avec la commande `chmod` à lancer.

`tilo-serveur migrer` applique les migrations puis s'arrête. Toute la configuration est contrôlée avant
la première écriture. En production, la base l'est aussi (INA § 3.2 et § 3.8) : le serveur refuse de
démarrer ou s'ouvre en lecture seule. Ne jamais laisser **deux livraisons différentes** servir la même
base. Détails : [docker.md, « Migrations et démarrage »](../../docs/deploiement/docker.md).

SIGINT et SIGTERM arrêtent l'écoute et laissent 8 secondes aux requêtes en cours. Une chaîne occupée
par une autre écriture répond 503 `OCCUPE` : réessayer.

Une connexion est fermée si la poignée de main TLS dépasse 10 s ou si une requête HTTP/1.1 se fait
attendre plus de 60 s ; un corps doit être reçu en 120 s (408 sinon).

Mettre le serveur à jour **avant** les postes : un type d'enregistrement ou un code JET qu'il ne
connaît pas est refusé (422 `NON_PRIS_EN_CHARGE`), et accepté après la mise à jour.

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
