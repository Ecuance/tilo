# ADR 0002 — Allocation des numéros fiscaux sans trou et verrous de tête de chaîne

- **Statut** : accepté (2026-12-18 ; décisions D-INA-01 a et D-ARB-02 a du registre `docs/decisions-ouvertes.md`)
- **Portée** : allocation des positions de chaîne (`chaine_index`) et des numéros fiscaux (tickets, clôtures, JET, impressions) sur le poste (SQLite) et sur le serveur (PostgreSQL) ; reprise après un crash pendant la signature ; reprise après une restauration ou un retour arrière d'une tête de chaîne.
- **Exigences liées** : LEG-INALT-01, LEG-INALT-02, LEG-INALT-03 (`docs/legal/obligations-caisse.md`) ; `CLAUDE.md` règle 8 (aucun `UPDATE` / `DELETE` sur les tables fiscales, numérotation continue) ; TECH-NUM-01 (exigence **proposée** dans `docs/conception/modele-stockage.md` § 1.2, pas encore reportée dans `obligations-caisse.md`) ; ADR 0001 (chaînage SHA-512, double signature ML-DSA-87 + ECDSA P-384).

## Contexte

La numérotation des tickets, des clôtures et des événements du JET doit être continue, strictement croissante et sans trou par source. Un trou doit pouvoir s'expliquer, sinon le contrôleur le lit comme une suppression. Chaque enregistrement est chaîné (SHA-512 du précédent) et doublement signé (ADR 0001). Numéro et chaînage avancent donc ensemble.

Contraintes relevées :

1. **Les séquences PostgreSQL laissent des trous.** `nextval()` n'est jamais annulé, même en cas de `ROLLBACK`, et une séquence peut sauter des valeurs (cache, crash, bascule de réplica). `SERIAL` et `IDENTITY` reposent sur les séquences. Par ailleurs, `setval` ou `ALTER SEQUENCE … RESTART` réinitialisent une séquence sans laisser de trace fiscale.
2. **Les postes travaillent hors ligne.** Chaque poste est une source qui numérote seule dans sa base SQLite. Le serveur ne fait que recevoir et contre-signer : il n'existe pas de compteur central partagé.
3. **Sur le serveur, plusieurs sources écrivent en parallèle** : poste virtuel web `WEB-<site>`, source serveur d'établissement `SRV-<etab>`, source d'assujetti `SRV-A`. La r1 du modèle de stockage sérialisait l'allocation par `pg_advisory_xact_lock(hashtext(source_id))`. Ce verrou a plusieurs défauts :
   - deux sources peuvent tomber sur la même valeur de hachage (collisions de `hashtext`) ;
   - il n'est lié à aucune ligne, donc aucune contrainte ne vérifie qu'il a bien été pris ;
   - un rôle qui l'oublie peut écrire quand même ;
   - il ne fournit pas la valeur précédente (hash, index) de façon atomique.
   L'isolement `SERIALIZABLE` a aussi été envisagé ; il est discuté dans les alternatives.
4. **Le processus peut tomber pendant la signature.** Une signature peut exister (journal du HSM ou du TPM, mémoire) pour une position dont la transaction n'a pas été validée. Il faut décider si cette position peut être signée à nouveau.
5. **Une restauration de sauvegarde, ou le retour arrière d'une tête de chaîne** (poste remplacé, base SQLite restaurée), ramène une chaîne à un état antérieur. Des numéros peuvent alors avoir déjà été émis et remis au client. Les réutiliser créerait deux enregistrements différents sous le même numéro.

## Décision

| Sujet | Décision |
|---|---|
| Source de vérité de la numérotation | Un **registre de tête par chaîne** : `fiscal.tete_chaine` (`source_id`, `chaine_index`, `hash_dernier`, état) et `fiscal.tete_compteur` (compteurs par nature : ticket, clôture par niveau, JET, impression). Le poste a l'équivalent en SQLite. |
| Allocation | **Dans la transaction qui insère l'enregistrement** : lire la tête, calculer `n + 1`, chaîner et signer, insérer, avancer la tête, valider. En cas d'échec, tout est annulé et le numéro n'a jamais existé. |
| Poste (SQLite) | Transaction `BEGIN IMMEDIATE` : le verrou d'écriture est pris dès le début, donc pas d'erreur de verrou en cours de transaction. Mode WAL, `synchronous = FULL`, `locking_mode = EXCLUSIVE` (défaut D-INA-03). Un seul écrivain par poste. |
| Serveur (PostgreSQL) | Fonction `fiscal.verrouiller_tete(source_id)` qui fait `SELECT … FOR UPDATE` sur la ligne de `fiscal.tete_chaine`. Isolement **READ COMMITTED**, `lock_timeout = 5s`. Ordre de verrouillage fixe : **source du poste → `SRV-<etab>` → `SRV-A`**, pour éviter les interblocages. |
| Contrôle en base | Triggers : `t_contiguite` refuse tout `chaine_index` ou numéro différent de `tete + 1` et tout `hash_prec` différent du hash de tête ; `t_avancer_tete` avance la tête dans la même transaction ; `t_monotone` interdit tout recul du registre. Le registre n'est écrit que par ces triggers ; aucun rôle applicatif n'a `UPDATE` dessus. |
| Séquences | **Aucune `SEQUENCE`, `SERIAL` ni `IDENTITY` pour un numéro fiscal.** Les séquences ne servent qu'aux clés techniques sans valeur probante (tables du schéma `technique`). |
| Crash pendant la signature (signature orpheline) | Une position déjà signée mais jamais validée **peut être signée à nouveau** pour le contenu réellement validé. Le hash abandonné doit être publié : événement JET `SIGNATURE_ORPHELINE` (position, hash abandonné, cause) émis dans la transaction suivante. Ce hash est ensuite **refusé partout** (INV-INALT-13) : il ne peut pas servir de `hash_prec`, être présenté comme justificatif ou être reçu par le serveur. Le compteur monotone du TPM ou du HSM (fréquence : défaut D-INA-15) sert à détecter un retour arrière. |
| Retour arrière ou restauration d'une tête | **Pas de renumérotation et pas de réutilisation d'un numéro.** La chaîne restaurée passe à l'état `RESTAURE` (figée en écriture). Une **source successeur** est créée avec un suffixe de génération (`P03` → `P03B`, défaut D-INA-10). Elle repart de 1, et sa genèse référence le dernier hash connu de la chaîne d'origine et la raison (`SOURCE_REMPLACEE` / restauration). Les numéros émis entre la sauvegarde et l'incident restent attribués à la source d'origine, et le serveur réconcilie à partir de ce qu'il a reçu. |

Règles :

1. Un numéro n'est visible (écran, ticket imprimé, API) qu'une fois la transaction validée.
2. Pendant le verrou de tête, la signature (HSM ou logiciel) est la seule opération lente autorisée. Aucun appel réseau vers un tiers (TSA, S3) n'est fait sous ce verrou.
3. `fiscal.verrouiller_tete` est la seule voie d'écriture sur une chaîne serveur. Les fonctions `OperationsFiscales` l'appellent. Si un écrivain l'omet, `t_contiguite` refuse toute insertion qui n'est pas exactement `tete + 1` avec le bon `hash_prec`, et la contrainte d'unicité sur (`source_id`, `chaine_index`) fait échouer la seconde de deux insertions concurrentes.
4. Les sources formation (`F-…`, défaut D-CLO-10) ont leurs propres têtes et n'alimentent jamais les têtes réelles.

## Conséquences

- **Positives**
  - Numérotation sans trou démontrable : chaque numéro correspond à exactement un enregistrement validé, ou à une signature orpheline publiée.
  - Le contrôle repose sur des contraintes en base et non sur une convention de code.
  - Pas de collision de hachage, et le hash précédent est lu sous le verrou.
  - Le même modèle s'applique au poste et au serveur.
- **Négatives**
  - L'allocation est sérialisée par source. Le débit d'une source est limité par la durée de la signature tenue sous verrou (≈ quelques ms en logiciel, plus avec un HSM réseau) **[à mesurer]**. Pour le web, on répartit la charge sur plusieurs sources `WEB-<site>-<n>`.
  - Une transaction expirée sur `lock_timeout` doit être réessayée par l'application.
  - Il faut gérer les états `RESTAURE` et successeur, et les présenter au contrôleur. La lecture d'un établissement porte alors sur plusieurs chaînes par poste physique.
  - La re-signature d'une position orpheline doit être expliquée au certificateur. Le risque correspondant (un contenu signé non publié par position) est compensé par la publication obligatoire et le refus du hash orphelin.
- **À surveiller** : temps d'attente du verrou (métrique), nombre de signatures orphelines (une alerte dès la première), nombre de sources successeurs.

## Alternatives écartées

| Alternative | Raison du rejet |
|---|---|
| `SEQUENCE` / `SERIAL` / `IDENTITY` pour les numéros fiscaux | Trous après `ROLLBACK`, crash ou cache ; réinitialisation possible par `setval` / `RESTART` ; non applicable au poste hors ligne. |
| `pg_advisory_xact_lock(hashtext(source_id))` (r1) | Collisions de `hashtext` entre sources ; verrou non lié à une ligne, donc non vérifiable par une contrainte ; contournable par un rôle qui l'omet ; ne fournit pas la tête de façon atomique. |
| Isolement `SERIALIZABLE` | Les conflits sont détectés tard (échecs de sérialisation à la validation, après une signature coûteuse). Il faut réessayer, et donc signer à nouveau, ce qui multiplie les signatures orphelines. Le prédicat porte sur `max(chaine_index)`, qui est fragile, et les autres tables sont pénalisées. |
| Refus strict de signer à nouveau une position déjà signée (r1) | Après un crash pendant la signature, la chaîne serait bloquée définitivement ou il faudrait sauter un numéro (un trou). La publication du hash orphelin garde la continuité et la traçabilité. |
| Renuméroter après une restauration | Deux enregistrements différents porteraient le même numéro (l'un déjà remis au client), ce qui casse l'inaltérabilité. |
| Compteur de numérotation partagé entre postes ou centralisé | Incompatible avec le fonctionnement hors ligne ; il crée un point de contention et de défaillance unique. |

## Sources

- `docs/conception/modele-stockage.md` : § 1.2 (TECH-NUM-01), § 3.6 (registres monotones et triggers), § 5.4.3, § 6.5, § 7.2, § 7.5, § 7.6, § 10.7, § 14.3 (D-INA-01).
- `docs/conception/inalterabilite-jet.md` : § 2.5, § 3.9, § 5 (registres, signature orpheline, source successeur) ; D-INA-01, D-INA-03, D-INA-10, D-INA-15.
- `docs/conception/clotures-grands-totaux.md` : sources formation `F-` (D-CLO-10), numérotation des clôtures par niveau.
- `docs/adr/0001-cryptographie-post-quantique.md`.
- PostgreSQL, *Sequence Manipulation Functions* : https://www.postgresql.org/docs/current/functions-sequence.html
- PostgreSQL, *Explicit Locking* (verrous de ligne, `FOR UPDATE`, verrous consultatifs) : https://www.postgresql.org/docs/current/explicit-locking.html ; *Transaction Isolation* : https://www.postgresql.org/docs/current/transaction-iso.html
- SQLite, *BEGIN TRANSACTION* : https://www.sqlite.org/lang_transaction.html ; *Write-Ahead Logging* : https://www.sqlite.org/wal.html
