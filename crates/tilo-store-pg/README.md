# tilo-store-pg

Registre fiscal du serveur Tilo sur PostgreSQL (`sqlx`), **en ajout seul**
([modele-stockage.md](../../docs/conception/modele-stockage.md) § 3.6 et § 7.2,
[ADR 0002](../../docs/adr/0002-allocation-sequences-et-verrous.md)). Crate propriétaire
(`LicenseRef-Tilo-Proprietaire`, ADR 0003). Cible : PostgreSQL 18 (ADR 0004) ; en développement,
base pgrust du homelab.

## Rôle

- **Migrations embarquées** (`migrations/`) : schéma `fiscal`, triggers qui interdisent
  `UPDATE` / `DELETE` / `TRUNCATE` (LEG-INALT-01, TECH-STO-01), registre monotone des têtes de
  chaîne et contrôle de contiguïté (TECH-NUM-01), catalogue versionné, organisation, borne de table
  (TECH-RES-02). Rôles séparés : `sql/roles-admin.sql`.
- **Enrôlement** d'une source (genèse calculée par `tilo-fiscal`, clés publiques).
- **Ingestion d'un lot** : verrou de ligne de la tête (`SELECT … FOR UPDATE`), idempotence, refus
  des trous et des forks, **vérification complète par `tilo-fiscal`** (hash, chaînage, compteurs,
  politique, double signature vérifiée par deux implémentations), décodage strict de chaque type et **recalcul des clôtures**
  (module `controle`, CL § 9), puis insertion (règle 8).
- **Chaîne du serveur** (`SRV-<etab>`) : accusé `ACCUSE_RECEPTION` doublement signé dans la même
  transaction ; au refus, JET `TROU_DETECTE`, `FORK_DETECTE` + `SOURCE_BLOQUEE` ou
  `ANOMALIE_INTEGRITE` (TECH-JET-01, TECH-JET-02), une seule fois par anomalie.
- Modules : `catalogue` (édition et publication du référentiel), `organisation`
  (établissements, caisses), `borne`, `consultation`, `export` (export de contrôle vérifié par
  `tilo-verify`, TECH-ACCES-01), `archivage` (registre des archives, LEG-ARCH-*),
  `administration`, `demarrage` (contrôle de la base au démarrage, INA § 3.2 et § 3.8), `trousseau`
  (seules les clés liées par la genèse d'une source sont admises, TECH-STO-03).
- **Verrous** : chaque connexion attend un verrou cinq secondes au plus ; au-delà,
  `ErreurDepot::VerrouOccupe`, rien n'est écrit et l'opération peut être recommencée.

Aucune fonction de modification ni de suppression n'existe, par construction : le blocage d'une
source passe par `fiscal.bloquer_source`, qui inscrit le blocage par ajout.

## Tests

Les tests d'intégration exigent une base PostgreSQL désignée par `TILO_TEST_DATABASE_URL`
(jamais d'URL ni de secret dans le dépôt). Sans elle ils sont ignorés, sauf si `CI` est définie ou si
`TILO_EXIGER_PG=1` : ils échouent alors (`TILO_EXIGER_PG=0` en dispense). Le dépôt des tests travaille
sous les droits réels du service (`caisse_app`) ; les falsifications passent par le propriétaire.

Une migration qui touche `fiscal` ou `referentiel` change l'empreinte du schéma : le test
`demarrage::schema_attendu` donne la nouvelle valeur de `EMPREINTE_SCHEMA`.

```sh
cargo test -p tilo-store-pg
```
