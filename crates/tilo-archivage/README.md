# tilo-archivage

Archivage fiscal d'exercice de Tilo (CLAUDE.md règle 7 ; conception :
[`docs/conception/archivage.md`](../../docs/conception/archivage.md), « AR »). Crate
**propriétaire** (ADR 0003) ; elle s'appuie sur `tilo-store-pg` (registre) et sur `tilo-verify`
(lecteur ZIP strict, vérification complète, jetons RFC 3161), si bien que l'archive est vérifiée par
le code même qui est remis au contrôleur.

## Procédure (`production::produire_archive`)

1. Exercice terminé et au moins un certificat de TSA reconnu exigés ; JET `ARCHIVE_DEMANDEE` dans
   `SRV-A`. Contrôle de complétude (AR § 4.2, `DepotPg::sources_incompletes`) : refus si un poste
   ou un site web enrôlé a des ventes sans Z, ou si rien ne prouve que tout l'exercice est reçu (ni
   enregistrement postérieur, ni clôture du dernier jour). Une source remplacée ou dont la perte est
   au JET (`PERTE_DONNEES`) n'est plus attendue. `--derogation-sources <motif>` et
   `--derogation-tsa <motif>` lèvent ces refus ; motif et sources sont inscrits dans
   `ARCHIVE_DEMANDEE`.
2. Plan (`DepotPg::planifier_archive`) : par source réelle, de la fin de l'archive précédente (ou
   `seq` 1) au dernier enregistrement daté de l'exercice ; source bloquée = refus.
3. Lecture des canons, signatures, état de reprise, pièces de contexte d'une couverture reprise
   (clôtures antérieures citées par les clôtures du segment), trousseau et jeux (instantané
   `REPEATABLE READ` en lecture seule) ; une version de référentiel absente du registre arrête
   l'archive.
4. Contenu (`contenu`) : données, index (sources, enregistrements, clôtures, totaux), notice
   `NOTICE_FR.md` et `NOTICE_FR.html`, sources de `tilo-verify` et `tilo-fiscal` embarquées à la
   compilation (`build.rs`, manifeste Cargo autonome), binaires `tilo-verify-*` facultatifs
   (`--outils`) ; manifeste `FR-TILO-ARCHIVE/1` avec `totaux_par_source` (Z et grand total
   perpétuel) et `archive_precedente` ; signature détachée ML-DSA-87 + ECDSA P-384, jeton RFC 3161
   du manifeste (SHA-512).
5. ZIP déterministe `FR-TILO-ZIP/1` (`zipw`), jeton du ZIP, sceau `.sig`, `.sha512`.
6. `tilo_verify::archive::verifier_archive` : code 0 ou 3 exigé, sinon rien n'est inscrit.
   Sauf dérogation, chaque jeton doit avoir une signature vérifiée et un certificat reconnu.
7. Écriture exclusive des cinq fichiers (dont la preuve RFC 4998 initiale `.zip.ers.1`) dans un
   répertoire de travail `.en-cours-<empreinte>` de la sortie, enregistrement `ARCHIVE` et miroir
   JET dans une transaction de `SRV-A`, puis publication sous le nom définitif, sans écrasement :
   un ZIP publié est toujours inscrit. Toute erreur après l'étape 1 donne `ARCHIVE_ECHEC`.
   Un arrêt entre l'inscription et la publication est repris par le `produire` suivant
   (`reprendre_publications`) ; un répertoire de travail dont l'archive n'est pas inscrite n'est
   jamais publié et peut être retiré à la main.

Dépôt (`production::deposer_archive`) : vérification locale, enregistrement `ARCHIVE` de `SRV-A`
exigé pour l'empreinte du ZIP, dépôt des objets (ZIP, `.sha512`,
`.sig`, `.tsr`, chaque `.ers.<n>`) en S3 Object
Lock `COMPLIANCE` avec `If-None-Match: *`, relecture de chacun (mode, rétention, SHA-512),
JET `ARCHIVE_DEPOSEE` puis `ARCHIVE_VERIFIEE`. Rétention : fin d'exercice + 10 ans + marge
(1 an par défaut, `retention`), posée au lendemain 00:00 UTC. Un dépôt interrompu se relance tel
quel : un objet déjà présent (HTTP 412) n'est accepté que s'il est identique, en `COMPLIANCE` et
retenu assez longtemps ; sinon le dépôt échoue, sans jamais écraser.

## Outil

```text
tilo-archivage produire --debut 2027-01-01 --fin 2027-12-31 --sortie ./archives --raison-sociale "…" --tsa-certificat <sha512> [--derogation-sources "<motif>"]
tilo-archivage verifier ./archives/archive-123456789-2027-A-000001.zip --ancre ancre.json --tsa-certificat <sha512>
tilo-archivage deposer ./archives/archive-123456789-2027-A-000001.zip
tilo-archivage rehorodater ./archives --tsa-certificat <sha512> [--age-max-jours 730] [--preavis-jours 90] [--forcer] [--deposer]
```

Ré-horodatage RFC 4998 (`rehorodatage`) : pour chaque archive dont le dernier horodatage est plus
vieux que `--age-max-jours` ou dont le certificat de TSA expire dans `--preavis-jours`, un seul
jeton couvre l'arbre de hachage des empreintes de renouvellement de toutes les preuves échues ;
chaque nouvelle preuve `<nom>.zip.ers.<n+1>` (préfixe de l'ancienne + un `ArchiveTimeStamp`) est
vérifiée par `tilo-verify` puis écrite sans écrasement, et le passage est inscrit au JET
`REHORODATAGE` de `SRV-A`. Une archive en échec est inscrite (`ARCHIVE_ECHEC`) sans arrêter les
autres ; le code de sortie est alors 1. `--deposer` dépose en WORM toutes les preuves locales qui y
manquent, y compris celles d'un passage précédent. À planifier (cron, timer systemd) : la commande ne fait rien si aucune preuve n'est échue.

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
reconnu → code 1 ; dépôt sur un S3 factice (suppression refusée, dépôt interrompu repris,
objet différent, mal verrouillé ou trop peu retenu refusé) ; export de
contrôle de `SRV-A` vérifié = 0. Client RFC 3161 HTTP testé contre la TSA simulée servie en local.
Deux exercices successifs (poste réel : tickets et Z de `tilo-scellement`, ingérés) : deux archives
à 0, totaux et grand total perpétuel recoupés, série `tilo-verify dossier --derniere-archive` = 0, ré-horodatage
forcé (`.ers.2`) vérifié puis déposé ; preuve altérée (1), preuve initiale retirée (2), archive
retirée de la série et archive précédente substituée (1) détectées.

## Écarts provisoires (à reprendre)

- S3 : client interne SigV4 (HMAC-SHA-256 et `x-amz-content-sha256` imposés par le **protocole**,
  non probants) au lieu de l'AWS SDK ; style chemin ; TLS par défaut de `reqwest` (pas de
  préférence ML-KEM-1024 imposée pour ces connexions sortantes).
- RFC 4998 : une seule séquence d'horodatages (`ArchiveTimeStampChain`) ; pas de renouvellement
  d'algorithme de hachage (SHA-512 seul) ; planification laissée au système (cron).
- Contenu : pas d'index CSV du JET ; notice en HTML autoportant plutôt qu'en PDF/A-2u (aucune
  crate permissive simple ne produit un PDF/A avec polices incorporées ; le HTML reste lisible
  sans outil spécifique) ; dépendances de `tilo-verify` non vendorisées (`Cargo.lock` seulement) ;
  binaires fournis par l'opérateur (`--outils`), non reproduits par l'archiveur ;
  `periode_metier` = exercice, établissements non renseignés par l'outil.
- Le sceau ne cite pas l'enregistrement `ARCHIVE` (inscrit après) ; pas de projection
  `fiscal.archive` ni de file `technique.archive_tache` (état relu dans la chaîne `SRV-A`).
- TSA simulée pour les tests seulement ; choix du prestataire qualifié eIDAS à trancher.
