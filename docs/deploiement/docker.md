# Déploiement par conteneurs Docker

> **Mode démonstration ≠ production fiscale.** Le lancement rapide (`docker-compose.yml`)
> génère des clés de signature et des certificats **jetables** dans un volume, sans HSM ni
> cérémonie, n'utilise **aucun horodatage qualifié** (RFC 3161), **aucun stockage WORM** et
> **aucune sauvegarde**. Il sert à découvrir Tilo, jamais à enregistrer des ventes réelles.
> Tilo n'est ni certifié ni attesté (voir le [README](../../README.md)).

## Images publiées

Construites par [`.github/workflows/docker.yml`](../../.github/workflows/docker.yml) à partir de
[`docker/Dockerfile`](../../docker/Dockerfile) (une cible par image) et publiées sur
[ghcr.io/ecuance](https://github.com/orgs/Ecuance/packages?repo_name=tilo) :

| Image | Contenu | Licence | Port / santé |
|---|---|---|---|
| `ghcr.io/ecuance/tilo-serveur` | serveur de stockage fiscal (`tilo-serveur`) et outil `tilo-catalogue` | `LicenseRef-Tilo-Proprietaire` | 8443 (TLS 1.3 + mTLS) ; `GET /sante` avec un certificat de poste |
| `ghcr.io/ecuance/tilo-backoffice` | back-office (Laravel Rust) et son front (construit par bun) | `LicenseRef-Tilo-Proprietaire` | 8000 (HTTP) ; `GET /up` |
| `ghcr.io/ecuance/tilo-mcp` | serveur MCP d'administration (stdio ; `http` en option) | `LicenseRef-Tilo-Proprietaire` | 8765 sur la boucle locale (mode `http`) |
| `ghcr.io/ecuance/tilo-borne` | borne de commande à table (`tilo-borne`, F-RES-12) et sa PWA, écran du planning de préparation (F-RES-07, `/cuisine/planning`), construits par bun | `LicenseRef-Tilo-Proprietaire` | 8444 (HTTPS, TLS 1.3 + ML-KEM-1024) ; profil compose `borne` |
| `ghcr.io/ecuance/tilo-site` | site de vente en ligne (`tilo-site`, F-WEB-01 à 04) et son front (construit par bun), sans base ni clé fiscale | `LicenseRef-Tilo-Proprietaire` | 8000 (HTTP) ; `GET /up` ; hors compose, démonstration par `scripts/demo-site.sh` |
| `ghcr.io/ecuance/tilo-verify` | vérificateur d'intégrité pour les contrôleurs | **Apache-2.0 OR MIT** | — |
| `ghcr.io/ecuance/tilo-outils` | outils d'exploitation lancés à la demande : `tilo-certificat-site`, `tilo-renouveler-certificat`, `tilo-archivage` (voir « Outils d'exploitation ») | `LicenseRef-Tilo-Proprietaire` | — |
| `ghcr.io/ecuance/tilo-demo-amorcage` | **démonstration uniquement** : clés, certificats et `APP_KEY` jetables | `LicenseRef-Tilo-Proprietaire` | — |

Étiquettes : `edge` et `sha-<commit>` pour chaque commit de `main` ; `X.Y.Z` et `X.Y` pour
chaque tag `vX.Y.Z` (le tag doit égaler la version du workspace). Les images sont construites
une seule fois, poussées par empreinte, essayées (compose de bout en bout), puis ce sont ces
mêmes empreintes qui reçoivent les étiquettes (aucune reconstruction). Aucune étiquette n'est posée
si la CI complète n'a pas réussi **sur le même commit**, ou si l'empreinte du périmètre fiscal n'est
pas publiée dans [CHANGELOG-FISCAL.md](../../CHANGELOG-FISCAL.md) (TECH-VERS-01,
[`controles-livraison.yml`](../../.github/workflows/controles-livraison.yml)) ; après une CI relancée
avec succès, relancer les jobs en échec du workflow Docker. Plateforme : `linux/amd64`
(arm64 à venir, avec des exécuteurs natifs). Chaque image publiée porte une **attestation de
provenance** (SLSA, `mode=max`) et un **SBOM** produits par BuildKit, consultables par
`docker buildx imagetools inspect <image> --format '{{json .Provenance}}'` (ou `.SBOM`).

Caractéristiques communes :

- construction multi-étapes, toolchain Rust **1.100.1** (identique à `rust-toolchain.toml`,
  contrôlée par la CI), `Cargo.lock` figé (`--locked`), cache des dépendances par cargo-chef ;
- image finale `gcr.io/distroless/cc-debian13:nonroot` (sans shell ni gestionnaire de paquets),
  utilisateur **non root** 65532 ; l'image d'amorçage de démonstration est une Debian slim
  (openssl, curl) ;
- labels OCI : source, révision (commit), version, licence ;
- **version logicielle** (CLAUDE.md, règle 10) : les chaînes du serveur portent la version de
  livraison `<semver>+<empreinte du périmètre fiscal>`, commune à tous les binaires serveur
  (D-STO-18, [perimetre-fiscal.md](../certification/perimetre-fiscal.md) § 5) ;
  `/usr/share/tilo/VERSION` contient `<semver>+<SHA-512 du binaire>`, qui identifie le fichier livré
  (`/usr/share/tilo/<outil>.version` dans `tilo-outils`) ;
- **aucun secret dans les images** : clés PKCS#8, certificats mTLS, URL de base et `APP_KEY` sont
  fournis à l'exécution (variables, volumes, secrets Docker). Aucune clé de production n'est
  générée au démarrage.

Les images n'ont pas d'instruction `HEALTHCHECK` (pas de client HTTP dans une image distroless) :
la santé se contrôle depuis l'extérieur par `/up` et `/sante` (voir « Vérifier » ci-dessous).

## Démarrage en 3 commandes (démonstration)

Prérequis : Docker Engine 24+ avec Compose v2, `openssl` sur l'hôte.

```sh
git clone https://github.com/Ecuance/tilo.git && cd tilo
cp .env.exemple .env && echo "TILO_PG_MOT_DE_PASSE=$(openssl rand -hex 24)" >> .env
docker compose up -d
```

Puis créer le premier administrateur (mot de passe demandé, 12 caractères au moins selon la
politique du back-office) et ouvrir <http://localhost:8000> :

```sh
docker compose exec backoffice tilo-backoffice compte:creer admin "Administrateur" --role ADMIN
```

Ce que fait `docker compose up` :

1. `postgres` : PostgreSQL 18 (base `tilo`, extension `btree_gist` disponible), volume `postgres` ;
2. `amorcage` (une seule fois) : clés de la chaîne serveur ML-DSA-87 + ECDSA P-384 (PKCS#8, par
   `tilo-backoffice cles:generer`), autorité, certificat serveur et certificat du poste
   `P-E01-P01` (ECDSA P-384), `APP_KEY` du back-office, dans le volume `demo` ;
3. `serveur-migrations` (`tilo-serveur migrer`) : migrations fiscales sous le rôle propriétaire, puis
   `roles` : connexion ouverte au rôle applicatif `caisse_app` ;
4. `serveur`, sous `caisse_app` : contrôle de la base, enrôlement de la chaîne `SRV-E01`, écoute
   mTLS sur 8443 ;
5. `backoffice-migrations` puis `backoffice`, sous `caisse_app` : tables du schéma `backoffice`
   (créé par l'étape 3), puis l'application sur 8000. Les serveurs MCP et la borne se connectent eux
   aussi sous `caisse_app`.

Valkey n'est pas déployé : le back-office n'en a pas besoin à ce stade (sessions en base, cache
en mémoire).

Les ports ne sont publiés que sur la boucle locale (`TILO_PUBLICATION_HOTE=127.0.0.1`).
Le second facteur WebAuthn est exigé pour les écritures fiscales et l'export de contrôle
(`TILO_SECOND_FACTEUR` ; `AUCUN` est ignoré tant que `APP_ENV` vaut `production`, le défaut) ;
`http://localhost` est un contexte sécurisé pour les navigateurs.

### Vérifier

```sh
docker compose ps -a
docker compose run --rm --no-deps amorcage sante     # /up (back-office) et /sante (mTLS)
docker compose logs -f serveur backoffice
```

### Construire les images localement

```sh
docker compose build                    # toutes les cibles de docker/Dockerfile
TILO_VERSION=local docker compose build && TILO_VERSION=local docker compose up -d
```

### Serveur MCP d'administration (optionnel)

Créer un jeton de service (affiché une seule fois), le placer dans `.env` (`TILO_MCP_JETON=`),
puis :

```sh
docker compose exec backoffice tilo-backoffice jeton:creer admin "Agent" --role LECTEUR --jours 30
# stdio, par exemple pour Claude Code :
claude mcp add --scope local tilo-admin -- docker compose -f "$PWD/docker-compose.yml" --profile mcp run --rm -i -T mcp
# HTTP streamable (Linux, ou Docker Desktop avec le réseau « host » activé) :
docker compose --profile mcp-http up -d mcp-http
claude mcp add --scope local --transport http tilo-admin http://127.0.0.1:8765/mcp --header "Authorization: Bearer <jeton>"
```

`tilo-mcp` n'écoute en HTTP que sur la boucle locale (choix de sécurité de l'application) : le
service `mcp-http` partage donc le réseau de l'hôte et joint PostgreSQL par le port publié
`127.0.0.1:55432`. Toute exposition au-delà passe par un mandataire TLS 1.3 (ADR 0001).

### Vérifier un export avec tilo-verify

```sh
docker compose cp backoffice:/var/lib/tilo/exports ./exports
docker run --rm -v "$PWD/exports:/donnees:ro" ghcr.io/ecuance/tilo-verify:edge export /donnees/<export>
```

L'outil ne demande ni réseau (`--network none` possible) ni secret.

### Outils d'exploitation (tilo-outils)

Image sans service ni port : le premier argument est le nom de l'outil (`--help` pour ses options).
Elle ne contient ni clé ni autorité, et la PKI de démonstration (`pki-dev`) en est exclue, ce que la
construction contrôle. À lancer sur la machine qui détient les fichiers, sous le compte qui les
possède : les clés privées sont en `0600`.

```sh
docker run --rm --network none --user "$(id -u):$(id -g)" -v "$PWD/dossiers:/donnees" \
  ghcr.io/ecuance/tilo-outils:X.Y.Z tilo-certificat-site --racine /donnees --site SHOP1
docker run --rm --network none --user "$(id -u):$(id -g)" -v "$PWD/dossiers:/donnees" \
  ghcr.io/ecuance/tilo-outils:X.Y.Z tilo-renouveler-certificat --racine /donnees --source P-E01-P03
docker run --rm ghcr.io/ecuance/tilo-outils:X.Y.Z tilo-archivage --help
```

`/donnees` contient `autorite/` et les dossiers des postes et des sites. `tilo-archivage` lit sa
configuration dans l'environnement (base, clés de `SRV-A`, TSA, S3 : en-tête de
[tilo-archivage.rs](../../crates/tilo-archivage/src/bin/tilo-archivage.rs)) ; `--env-file` évite de
laisser des secrets dans l'historique du terminal.

### Arrêter, réinitialiser

```sh
docker compose down          # conserve les volumes (base, clés de démonstration, exports)
docker compose down -v       # SUPPRIME la base et les clés de démonstration
```

`down -v` détruit des enregistrements chaînés : acceptable pour une démonstration, **interdit**
pour des données fiscales réelles (CLAUDE.md, règles 1 et 6).

## Production : ce que la démonstration ne fait pas

| Sujet | Démonstration | Exigé en production |
|---|---|---|
| Clés de signature (ML-DSA-87, ECDSA P-384) | générées en clair dans un volume | générées et conservées hors conteneur (HSM à venir, MS § 5.2), montées en lecture seule par des secrets Docker / Kubernetes, en `0400` pour le compte du service (uid 65532) ou en `0440` à root avec son groupe (le mode `0444` par défaut est refusé au démarrage) ; jamais générées au démarrage |
| Certificats mTLS | autorité unique jetable | PKI des postes et du serveur distinctes et gérées (D-STO-02, D-STO-03) |
| Rôle de base de données | `caisse_app` pour les services, propriétaire pour les seules migrations ; même mot de passe par défaut | mots de passe distincts, celui de migration absent des services ; `tilo-serveur migrer` avant chaque mise à jour, puis `tilo-backoffice migrate` sous `caisse_app` (voir « Migrations et démarrage ») |
| Contrôle de la base | anomalies signalées au journal (`TILO_ENVIRONNEMENT=developpement`) | `TILO_ENVIRONNEMENT` absent ou `production` : refus de démarrer ou lecture seule |
| Horodatage | aucun | TSA RFC 3161 (`TILO_ARCHIVE_TSA_URL`), ré-horodatage RFC 4998 |
| Archives | aucune | archive annuelle scellée sur stockage objet WORM (S3 Object Lock, mode compliance), rétention ≥ 10 ans |
| Sauvegardes | aucune | sauvegardes PostgreSQL chiffrées et testées ; aucune purge sans archive vérifiée |
| Exposition | boucle locale, HTTP pour le back-office | TLS 1.3 (groupes ML-KEM-1024) devant le back-office, adresses du mandataire déclarées dans `TILO_MANDATAIRES_CONFIANCE` (sinon tous les clients partagent la même limite d'essais), second facteur WebAuthn |
| Accès au back-office | inscrits au JET de la chaîne `SRV-E01` | chaîne serveur `SRV-<etablissement>` obligatoire : sans elle, ou si le JET est indisponible, aucune connexion n'est ouverte (TECH-JET-01) |
| Borne de commande | jetons de QR permanents | QR photographié : le nombre de commandes est borné (6 par minute, 20 ouvertes par borne), mais révoquer et réimprimer le QR en cas d'abus |
| Images | étiquette `edge` | version figée (`X.Y.Z`) épinglée par empreinte ; tout changement d'image est un **changement de version logicielle** inscrit au JET |

Signature des images : les images ne sont **pas signées** pour l'instant. La signature cosign
« keyless » (Sigstore) repose sur ECDSA P-256, interdit par l'ADR 0001 ; la question est
suivie par la décision ouverte **D-DEP-01** ([registre](../decisions-ouvertes.md)), à rapprocher
de D-IHM-06. Les attestations de provenance et le SBOM ne remplacent pas une signature.

### Migrations et démarrage

1. **Rôles** : la première migration crée `caisse_app` sans droit de connexion. L'administrateur lance
   ensuite [`roles-admin.sql`](../../crates/tilo-store-pg/sql/roles-admin.sql), puis fixe le mot de
   passe par `\password caisse_app`.
2. **Migrations** : `tilo-serveur migrer`, avec `TILO_MIGRATION_DATABASE_URL` pour seule variable (rôle
   propriétaire). `TILO_MIGRER=1` et `TILO_SANS_TLS=1` sont refusés en production.
3. **Mise à jour** : arrêter l'ancienne version, migrer, démarrer la nouvelle. **Ne jamais laisser
   deux livraisons différentes servir la même base**, donc pas de déploiement progressif
   (*rolling update*) : chacune inscrirait à son tour sa version au JET des chaînes `SRV-…` et `WEB-…`,
   et l'historique des versions (règle 10) ne dirait plus laquelle a scellé quoi. Rien n'empêche
   techniquement une ancienne instance de redémarrer.
4. **Contrôle au démarrage** (INA § 3.2 et § 3.8) : paramètre de durabilité ou rôle trop puissant,
   le serveur refuse de démarrer ; schéma, trigger, droit ou registre altéré, il s'ouvre en
   **lecture seule** (écritures refusées en 503 `LECTURE_SEULE`, vente en ligne fermée). Dans les deux
   cas, l'anomalie est inscrite au JET (`ANOMALIE_INTEGRITE`). Les postes continuent hors ligne et
   renvoient leurs lots après l'intervention.
5. **Arrêt** : à SIGTERM, le serveur n'accepte plus de connexion et laisse 8 secondes aux requêtes en
   cours. Garder un délai d'arrêt d'au moins 10 secondes (défaut de Docker).

## Site de vente en ligne (F-WEB-01 à F-WEB-04)

`tilo-serveur` sert les sites décrits par le fichier JSON que désigne `TILO_SITES` (absent : aucun
site). `TILO_ENVIRONNEMENT` vaut `production` par défaut ; seule la valeur `developpement` admet le
prestataire de paiement simulé. **Aucun prestataire réel n'est encore intégré** (D-FON-09) : en
production, un site ne peut proposer que le paiement au retrait (sans la clé `vente`).

```json
{
  "sites": [{
    "site": "SHOP1",
    "etablissement": "E01",
    "territoire": "METROPOLE",
    "cloture_retrait_min": 0,
    "vente": {
      "siret": "<SIRET>", "nom": "<nom>", "adresse": "<adresse>", "libelle": "Commande en ligne",
      "cle_mldsa87": "/secrets/web-shop1/mldsa87.pk8",
      "cle_ecdsa_p384": "/secrets/web-shop1/ecdsa-p384.pk8",
      "mise_en_service": "2027-01-04",
      "exercices": [{ "id": "2027", "debut": "2027-01-01", "fin": "2027-12-31" }],
      "delai_issue_min": 15,
      "tenue_max_min": 60,
      "prestataire": { "type": "SIMULE", "secret": "/secrets/web-shop1/notification" }
    }
  }]
}
```

| Clé | Sens |
|---|---|
| `territoire` | `METROPOLE` (défaut) ou `CORSE` |
| `cloture_retrait_min` | minutes après la fin de la journée du créneau avant de clore une commande à payer au retrait jamais retirée (0 par défaut, D-FON-20) |
| `delai_issue_min` | attente après minuit avant de sceller `INCONNUE` un paiement sans issue (15 par défaut, D-FON-16) |
| `tenue_max_min` | tenue d'un créneau quand le prestataire est injoignable (60 par défaut, 15 au moins) : la commande est peut-être payée, sa place reste prise jusque-là |
| `exercices` | dans l'ordre, celui de la mise en service d'abord ; ajouter le suivant avant la fin du dernier, puis redémarrer. Un avertissement quotidien paraît au journal 60 jours avant ; passé le dernier jour, aucun paiement en ligne n'est ouvert |

1. **Clés de signature du site** : une paire par site, distincte de celles du serveur et des postes
   (`tilo-backoffice cles:generer <dossier>`), fichiers privés en `0600`.
2. **Certificat mTLS du site** : sur la machine qui détient l'autorité,
   `tilo-certificat-site --racine <dossiers> --site SHOP1` (image `tilo-outils`) écrit `WEB-SHOP1/tls/site.pem` et
   `site.cle.pem`, à remettre au site. 13 mois par défaut ; `--renouveler` avant l'échéance, puis
   redémarrer le site. L'ancien certificat se révoque par `TILO_TLS_LCR_POSTES`. Si le certificat du
   serveur vient d'une autre PKI, déposer son autorité dans `autorite/ca-serveur.pem` : les postes
   enrôlés ensuite s'y fieront.
3. **Réglages** : au back-office (`/site/reglages`) ou par le serveur MCP (`site_definir`,
   `site_textes_definir`), définir le site, ses créneaux et ses textes obligatoires. Le site reste
   fermé tant qu'un texte manque ; Tilo n'en fournit aucun.
4. Publier le catalogue pour le site, puis démarrer le serveur : il enrôle `WEB-SHOP1` et l'inscrit
   au JET.

## Sauvegarde et restauration du serveur (F-ADM-04)

La sauvegarde protège contre la perte du serveur ; elle n'est **jamais** une archive fiscale
(l'archive annuelle scellée reste l'unique preuve à conserver 10 ans, CLAUDE.md règles 6 et 7).

1. **Sauvegarde continue** : archivage des WAL et sauvegarde de base périodique de PostgreSQL
   18 par un outil générique (pgBackRest, ou `pg_basebackup` + `archive_command`), dépôt
   chiffré AES-256 hors du serveur (D-EXP-01), sauvegarde complète au moins hebdomadaire.
2. **Test mensuel de restauration** sur une instance isolée, suivi des contrôles du point 4.
3. **Restauration** : serveur et back-office arrêtés, restauration de la dernière sauvegarde
   cohérente (point dans le temps le plus récent), **jamais** de modification manuelle des
   tables du schéma `fiscal`.
4. **Vérification avant remise en service** (rien n'est rouvert tant qu'elle échoue) :
   - export de contrôle puis `tilo-verify export <répertoire> --ancrage <dernier ancrage>` :
     code 1 `ANCRAGE_TRONCATURE` signifie que la restauration a perdu des enregistrements
     déjà ancrés (le dernier ancrage, horodaté RFC 3161, est relu dans le seau WORM) ;
   - ou l'outil MCP `integrite_controler`, puis `ancrage_produire` pour un nouvel ancrage.
5. **Postes** : ils détiennent la suite de leurs chaînes. Une restauration serveur antérieure
   à des lots déjà accusés crée un écart que l'ingestion refuse (trou) et inscrit au JET ; la
   resynchronisation à partir de la tête serveur reste à outiller (voir
   [couverture MVP](../specifications/couverture-mvp.md), F-ADM-04).
6. **Traçabilité** : consigner la restauration (date, point restauré, opérateur, résultat de
   `tilo-verify`) dans le registre d'exploitation ; l'événement JET `RESTAURATION` côté
   serveur reste à implémenter.

## Variables d'environnement

Celles de chaque application, documentées dans leur README :
[tilo-serveur](../../apps/tilo-serveur/src/main.rs), [tilo-backoffice](../../apps/tilo-backoffice/README.md),
[tilo-mcp](../../apps/tilo-mcp/README.md), [tilo-site](../../apps/tilo-site/README.md). Celles du lancement rapide sont dans
[`.env.exemple`](../../.env.exemple). Ajouts propres aux images :

| Image | Variable fixée | Valeur |
|---|---|---|
| tilo-serveur | `TILO_ECOUTE` | `0.0.0.0:8443` (mTLS obligatoire hors boucle locale) |
| tilo-backoffice | `APP_BASE_PATH`, `SERVER_HOST`, `SERVER_PORT`, `APP_ENV` | `/app`, `0.0.0.0`, `8000`, `production` |
| tilo-borne | `TILO_BORNE_ECOUTE` | `0.0.0.0:8444` ; heure de Paris avec heure d'été par défaut, `TILO_BORNE_DECALAGE_MIN` impose un décalage fixe |
| tilo-site | `APP_BASE_PATH`, `SERVER_HOST`, `SERVER_PORT`, `APP_ENV` | `/app`, `0.0.0.0`, `8000`, `production` ; mandataire TLS devant, déclaré par `TILO_MANDATAIRES_CONFIANCE` (`aucun` si le site est exposé directement ; vide ou illisible, le site refuse de démarrer) |
| tilo-site | `TILO_SITE_SESSIONS` | `/var/lib/tilo/sessions` (volume conseillé : sans lui, les paniers se perdent au redémarrage) |
| tilo-backoffice | `TILO_EXPORTS_REPERTOIRE` | `/var/lib/tilo/exports` (volume conseillé) |

Le back-office lit `APP_KEY` dans l'environnement ou dans le fichier `.env` du répertoire
courant : la démonstration place ce répertoire dans le volume d'amorçage ; en production,
fournir `APP_KEY` par un secret.
