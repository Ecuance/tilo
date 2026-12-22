# tilo-store-local

Stockage fiscal du poste de caisse Tilo : base SQLite locale en **ajout seul** qui sert aussi de
file d'envoi vers le serveur. Crate propriétaire (ADR 0003).

| Élément | Réalisation | Références |
|---|---|---|
| Fichier | `rusqlite` (SQLite embarqué), WAL, `synchronous = FULL`, `locking_mode = EXCLUSIVE` par défaut, `DEFENSIVE`, `trusted_schema = OFF`, `recursive_triggers = ON`, authorizer (ni `UPDATE` / `DELETE` fiscal, ni DDL), tables `STRICT`, `application_id` par mode | MS § 3.7, D-INA-03 |
| Schéma | migrations versionnées (`user_version` + table `migration`), triggers `<t>_no_upd` / `<t>_no_del` sur toutes les tables, contiguïté revérifiée par trigger, signatures en table séparée, tête déduite de la chaîne (vue `tete_chaine`) | LEG-INALT-01, INV-01/02 |
| Écriture | `sceller_et_ajouter` : `BEGIN IMMEDIATE`, tête relue sous verrou, scellement `tilo-fiscal` par l'appelant (signataires en paramètre), `EtatChaine::avancer`, insertion, validation ; un échec ne consomme aucun numéro | ADR 0002 |
| Lots atomiques | `StoreLocal::lot` → `LotEcriture` : plusieurs enregistrements (une ou plusieurs chaînes, enrôlement compris) scellés et insérés dans **une** transaction `BEGIN IMMEDIATE`, chaque scellement voyant la tête avancée par le précédent ; `valider` ou rien (erreur, panique, arrêt brutal : aucune écriture partielle, aucun trou) ; lot empoisonné après une erreur | CL § 6.3, INA § 6.3 règle 1, D-INA-02 |
| Démarrage | `quick_check`, `foreign_key_check`, empreinte du schéma, genèses recalculées, chaînes vérifiées (deux implémentations), accusés cohérents ; sinon `ErreurStoreLocal::BaseAlteree` | INA § 3.13 |
| Outbox | trait `FileEnvoi` : lots bornés par `seq`, accusés en ajout seul, état acquitté par jointure, idempotence | MS § 7.2, § 7.3 |
| Encaissements | table non fiscale `encaissement` (migration 2, ajout seul) : panier, commande à table ou crédit carte → ticket, écrite dans la transaction du ticket ; idempotence conservée au redémarrage | F-ENC-16, TECH-RES-02 |
| Vérification sans arrêt | `preparer_verification`, `lire_tranche`, `verifier_tranche`, `conclure_verification` : chaîne relue par tranches sur une tête figée, calculs hors du verrou de la caisse | F-FIS-06 |
| Sauvegarde, restauration | copie `VACUUM INTO` vérifiée avant publication, restauration refusée sous un plancher connu, fichiers et répertoires synchronisés sur disque | F-ADM-04, TECH-NUM-01 |
| Formation | fichier distinct (`ecole-<source>.db`), mode inscrit, sources `F-*` seulement (API et trigger) | MS § 9, INV-10 |

Tests des lots (`tests/integration/lot.rs`) : lot valide contigu, échec au milieu du lot, panique, arrêt
brutal simulé (instantané des fichiers base + WAL avant la validation), lot sur deux chaînes,
enrôlement et premier enregistrement atomiques.

## Reste à faire

- Authorizer SQLite : restriction des `INSERT` et liste blanche des `PRAGMA` (INA § 3.11) ;
  `integrity_check` après arrêt anormal.
- Segmentation par exercice (`segment_genese`), vérification depuis le dernier Z au lieu de la chaîne complète.
- Anti-retour : état du signataire, signature orpheline, état `RESTAURE` (le dernier accusé est copié hors de la base par `tilo-poste-noyau`).
- Projections (`ticket`, `jet`, `cloture`…), table `politique` et certificats. Le référentiel
  local est un fichier distinct (`CacheReferentiel`, `referentiel-<source>.db`, ajout seul) ; la
  colonne `ref_jeu` sur les tickets (CAT § 6.4) n'est pas encore posée : la preuve du jeu utilisé
  est le JET `REFERENTIEL_APPLIQUE` qui précède la vente dans la chaîne.
