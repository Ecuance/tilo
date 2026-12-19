# ADR 0001 — Addendum 1 : second facteur WebAuthn du back-office

- **Statut** : **accepté le 2026-12-19** (proposé le même jour). Décision de l'utilisateur sur D-REF-06 : **option b)**, ES256 toléré pour la seule ouverture de session du back-office.
- **Portée** : authentification des comptes du back-office (`apps/tilo-backoffice`). Aucun enregistrement fiscal n'est signé par ce mécanisme.
- **Exigences liées** : D-REF-06 (tranchée le 2026-12-19), REF § 1.5 (double validation des paramètres fiscaux), LEG-SECU-* (contrôle d'accès aux fonctions fiscales).

## Contexte

Le second facteur du back-office (D-REF-06) protège les écritures fiscales faites depuis le web : import et édition du catalogue, validation d'une proposition de paramètre fiscal, publication du jeu. WebAuthn (W3C, niveau 3) est le seul standard ouvert, sans licence ni SDK propriétaire, qui résiste à l'hameçonnage. Trois points du protocole s'écartent de l'ADR 0001 :

1. **SHA-256 imposé** : l'empreinte de l'identifiant de RP (`rpIdHash`) et celle du `clientDataJSON` sont en SHA-256, fixées par la spécification. Elles ne sont pas paramétrables.
2. **Aucun algorithme post-quantique** n'est disponible chez les authentificateurs du marché à ce jour ; ML-DSA n'est pas enregistré pour WebAuthn dans les implémentations courantes.
3. **ES384 peu répandu** : les authentificateurs de plateforme (Windows Hello, Touch ID / Face ID, Android) annoncent surtout ES256, RS256 ou EdDSA (Ed25519). Certaines clés FIDO2 matérielles gèrent ES384, mais la prise en charge varie selon le modèle et le micrologiciel **[à vérifier sur le matériel retenu]**.

## Décision

- Le second facteur **authentifie une session** ; il n'a **aucune valeur probante** et ne produit aucune preuve fiscale conservée. Il est hors du champ des signatures probantes de l'ADR 0001 (ML-DSA-87 + ECDSA P-384 sur chaque enregistrement fiscal), qui restent **inchangées** : chaque écriture du back-office est signée par la chaîne serveur et tracée au JET avec l'auteur et les validateurs. La preuve fiscale repose sur les signatures du registre, jamais sur WebAuthn.
- La durée de vie de ce qui est protégé se compte en minutes (défi de 5 minutes, session). Une attaque future sur ECDSA (quantique ou non) ne permettrait ni de rejouer une session passée ni de forger un enregistrement fiscal.
- **Algorithmes acceptés** (`services/webauthn.rs`) :
  - **ES384** (COSE -35, courbe P-384, ECDSA P-384 / SHA-384) : **accepté et préféré**, proposé en premier dans `pubKeyCredParams` ;
  - **ES256** (COSE -7, courbe P-256, ECDSA P-256 / SHA-256) : **toléré pour la seule ouverture de session du back-office** (authentificateurs intégrés Windows Hello, Touch ID, Android). C'est un écart explicite et borné à l'ADR 0001 (P-256 y est interdit pour l'intégrité et l'authenticité dans la durée) : P-256 n'est jamais utilisé pour signer ni vérifier une donnée conservée ;
  - **EdDSA** (COSE -8), **RS256** (COSE -257) et tout autre algorithme : **refusés** à l'enrôlement ; une clé dont la courbe ne correspond pas à l'algorithme annoncé est refusée.
- **Mise en œuvre** : vérification par aws-lc-rs (implémentation retenue par l'ADR 0001) ; algorithme de chaque clé enregistré à l'enrôlement (colonne `alg` de `backoffice.cles_webauthn`) et imposé à la vérification ; attestation `none` (aucune confiance accordée au fabricant) ; compteur de signatures strictement croissant (détection des clones) ; défis à usage unique liés au compte. SHA-256 n'est utilisé que là où le protocole l'impose (`rpIdHash`, `clientDataHash`, et la signature ES256 elle-même), jamais pour l'intégrité d'une donnée conservée.
- **Codes de secours** : 10 codes de 60 bits, hachés en Argon2id (paramètres des mots de passe), usage unique, régénération qui invalide les anciens.
- **Politique** : `TILO_SECOND_FACTEUR=DROITS_FISCAUX` (défaut) : toute écriture fiscale exige un second facteur vérifié dans la session, quel que soit l'algorithme (ES384 ou ES256) de la clé présentée.

## Options étudiées

| Option | Effet | Risque | Sort |
|---|---|---|---|
| a) ES384 seul | Conforme à l'esprit de l'ADR 0001 | Matériel à acheter et à qualifier ; authentificateurs de plateforme exclus | écartée (parc) ; ES384 reste préféré |
| b) ES256 toléré pour la seule authentification de session | Large parc compatible (passkeys de plateforme) | Écart borné à l'ADR 0001, sans valeur probante | **retenue le 2026-12-19** |
| c) TOTP HMAC-SHA-512 (RFC 6238) en repli | Sans matériel spécifique | Sensible à l'hameçonnage ; secret partagé à protéger (AES-256-GCM) | non retenue ; possible plus tard par décision |

## Conséquences

- Aucun changement de la politique de vérification des écritures fiscales : pas d'événement JET `CRYPTO_POLITIQUE`, pas de nouvelle justification fiscale (les 4 critères ne sont pas touchés).
- Un retour à « ES384 seul » se ferait par une nouvelle décision : les clés ES256 déjà enrôlées devraient alors être retirées (l'algorithme de chaque clé est connu).
- À réexaminer quand un algorithme post-quantique sera disponible pour WebAuthn chez les authentificateurs du marché.
