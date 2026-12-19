# tilo-archivage

Archivage fiscal d'exercice de Tilo (CLAUDE.md règle 7 ; conception :
[`docs/conception/archivage.md`](../../docs/conception/archivage.md), « AR »). Crate
**propriétaire** (ADR 0003) ; elle s'appuie sur `tilo-store-pg` (registre) et sur `tilo-verify`
(lecteur ZIP strict, vérification complète, jetons RFC 3161), si bien que l'archive est vérifiée par
le code même qui est remis au contrôleur.

## Procédure (`production::produire_archive`)

1. Exercice terminé exigé ; JET `ARCHIVE_DEMANDEE` dans `SRV-A`.
2. Plan (`DepotPg::planifier_archive`) : par source réelle, de la fin de l'archive précédente (ou
   `seq` 1) au dernier enregistrement daté de l'exercice ; source bloquée = refus.
3. Lecture des canons, signatures, état de reprise, trousseau et jeux (instantané
   `REPEATABLE READ` en lecture seule).
4. Contenu (`contenu`), manifeste `FR-TILO-ARCHIVE/1`, signature détachée ML-DSA-87 + ECDSA P-384,
   jeton RFC 3161 du manifeste (SHA-512).
5. ZIP déterministe `FR-TILO-ZIP/1` (`zipw`), jeton du ZIP, sceau `.sig`, `.sha512`.
6. `tilo_verify::archive::verifier_archive` : code 0 ou 3 exigé, sinon rien n'est inscrit.
7. Écriture exclusive des quatre fichiers (jamais d'écrasement), puis enregistrement `ARCHIVE` et
   miroir JET dans une transaction de `SRV-A` ; toute erreur après l'étape 1 donne `ARCHIVE_ECHEC`.

Dépôt (`production::deposer_archive`) : vérification locale, dépôt des quatre objets en S3 Object
Lock `COMPLIANCE` avec `If-None-Match: *`, relecture (mode, rétention, taille, SHA-512 du ZIP),
JET `ARCHIVE_DEPOSEE` puis `ARCHIVE_VERIFIEE`. Rétention : fin d'exercice + 10 ans + marge
(1 an par défaut, `retention`), posée au lendemain 00:00 UTC.

## Outil

```text
tilo-archivage produire --debut 2027-01-01 --fin 2027-12-31 --sortie ./archives --raison-sociale "…"
tilo-archivage verifier ./archives/archive-123456789-2027-A-000001.zip --ancre ancre.json --tsa-certificat <sha512>
tilo-archivage deposer ./archives/archive-123456789-2027-A-000001.zip
```

Variables : `TILO_DATABASE_URL`, `TILO_SIREN`, `TILO_ARCHIVE_CLE_MLDSA87`,
`TILO_ARCHIVE_CLE_ECDSA_P384` (PKCS#8 DER, provisoire en attendant le HSM),
`TILO_ARCHIVE_TSA_URL`, `TILO_S3_POINT_ACCES`, `TILO_S3_SEAU`, `TILO_S3_PREFIXE`,
`TILO_S3_REGION`, `TILO_S3_CLE_ACCES`, `TILO_S3_SECRET`, `TILO_ARCHIVE_MARGE_ANNEES`. Aucune
sous-commande ne supprime ni ne purge.

## Tests

Unitaires : vecteur SigV4 de la documentation AWS, ZIP déterministe relu par `tilo-verify`, jetons
de la TSA simulée vérifiés (empreinte, nonce, altération), rétention, arbre RFC 4998. Bout en bout
sur PostgreSQL (`TILO_TEST_DATABASE_URL`, ignoré sinon) : exercice → archive → `tilo-verify` = 0 ;
octet modifié ou enregistrement modifié dans un ZIP reconstruit → code 1 ; certificat de TSA non
reconnu → code 1 ; dépôt sur un S3 factice (suppression refusée, second dépôt refusé) ; export de
contrôle de `SRV-A` vérifié = 0. Client RFC 3161 HTTP testé contre la TSA simulée servie en local.

## Écarts provisoires (à reprendre)

- S3 : client interne SigV4 (HMAC-SHA-256 et `x-amz-content-sha256` imposés par le **protocole**,
  non probants) au lieu de l'AWS SDK ; style chemin ; TLS par défaut de `reqwest` (pas de
  préférence ML-KEM-1024 imposée pour ces connexions sortantes).
- RFC 4998 : arbre de hachage, chemins réduits et empreinte de renouvellement seulement (`ers`) ;
  pas d'encodage DER `EvidenceRecord` ni de tâche `REHORODATAGE` planifiée.
- Contenu : pas d'index CSV du JET ni des clôtures, pas de restitution PDF, pas de binaire
  `tilo-verify` embarqué (`outils/SOURCES.txt` seulement), `totaux_par_source` vide,
  `periode_metier` = exercice, établissements non renseignés par l'outil.
- Le sceau ne cite pas l'enregistrement `ARCHIVE` (inscrit après) ; pas de projection
  `fiscal.archive` ni de file `technique.archive_tache` (état relu dans la chaîne `SRV-A`).
- TSA simulée pour les tests seulement ; choix du prestataire qualifié eIDAS à trancher.
- Une seconde archive d'exercice signale `ARCHIVE_COUVERTURE_ABSENTE` (code 2) dans `tilo-verify`
  pour les enregistrements `ARCHIVE` antérieurs (contrôle existant à adapter).
