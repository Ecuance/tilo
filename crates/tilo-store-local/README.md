# tilo-store-local

Stockage fiscal du poste de caisse Tilo : base SQLite locale en **ajout seul** qui sert aussi de
file d'envoi vers le serveur. Crate propriétaire (ADR 0003).

| Élément | Réalisation | Références |
|---|---|---|
| Fichier | `rusqlite` (SQLite embarqué), WAL, `synchronous = FULL`, `locking_mode = EXCLUSIVE` par défaut, `DEFENSIVE`, `trusted_schema = OFF`, tables `STRICT`, `application_id` par mode | MS § 3.7, D-INA-03 |
| Schéma | migrations versionnées (`user_version` + table `migration`), triggers `<t>_no_upd` / `<t>_no_del` sur toutes les tables, contiguïté revérifiée par trigger, signatures en table séparée, tête déduite de la chaîne (vue `tete_chaine`) | LEG-INALT-01, INV-01/02 |
| Écriture | `sceller_et_ajouter` : `BEGIN IMMEDIATE`, tête relue sous verrou, scellement `tilo-fiscal` par l'appelant (signataires en paramètre), `EtatChaine::avancer`, insertion, validation ; un échec ne consomme aucun numéro | ADR 0002 |
| Démarrage | `quick_check`, `foreign_key_check`, empreinte du schéma, genèses recalculées, chaînes vérifiées (deux implémentations), accusés cohérents ; sinon `ErreurStoreLocal::BaseAlteree` | INA § 3.13 |
| Outbox | trait `FileEnvoi` : lots bornés par `seq`, accusés en ajout seul, état acquitté par jointure, idempotence | MS § 7.2, § 7.3 |
| Formation | fichier distinct (`ecole-<source>.db`), mode inscrit, sources `F-*` seulement (API et trigger) | MS § 9, INV-10 |

## Reste à faire

- Authorizer SQLite (couche 2, INA § 3.11), `integrity_check` après arrêt anormal.
- Segmentation par exercice (`segment_genese`), vérification depuis le dernier Z au lieu de la chaîne complète.
- Anti-retour (dernier ACK et état du signataire dans `technique.db`), signature orpheline, état `RESTAURE`.
- Projections (`ticket`, `jet`, `cloture`…), référentiel local, table `politique` et certificats.
