# ADR 0001 — Addendum 1 : second facteur WebAuthn du back-office

- **Statut** : **proposé** (2026-12-19), non accepté. À trancher avec D-REF-06.
- **Portée** : authentification des comptes du back-office (`apps/tilo-backoffice`). Aucun enregistrement fiscal n'est signé par ce mécanisme.
- **Exigences liées** : D-REF-06, REF § 1.5 (double validation des paramètres fiscaux), LEG-SECU-* (contrôle d'accès aux fonctions fiscales).

## Contexte

Le second facteur du back-office (D-REF-06) protège les écritures fiscales faites depuis le web : import et édition du catalogue, validation d'une proposition de paramètre fiscal, publication du jeu. WebAuthn (W3C, niveau 3) est le seul standard ouvert, sans licence ni SDK propriétaire, qui résiste à l'hameçonnage. Trois points du protocole s'écartent de l'ADR 0001 :

1. **SHA-256 imposé** : l'empreinte de l'identifiant de RP (`rpIdHash`) et celle du `clientDataJSON` sont en SHA-256, fixées par la spécification. Elles ne sont pas paramétrables.
2. **Aucun algorithme post-quantique** n'est disponible chez les authentificateurs du marché à ce jour ; ML-DSA n'est pas enregistré pour WebAuthn dans les implémentations courantes.
3. **ES384 peu répandu** : les authentificateurs de plateforme (Windows Hello, Touch ID / Face ID, Android) annoncent surtout ES256, RS256 ou EdDSA (Ed25519), tous interdits par l'ADR 0001. Certaines clés FIDO2 matérielles gèrent ES384, mais la prise en charge varie selon le modèle et le micrologiciel ; elle doit être qualifiée clé par clé **[à vérifier sur le matériel retenu]**.

## Proposition

- Le second facteur **authentifie une session** ; il ne produit **aucune preuve fiscale conservée**. Il est donc hors du champ des signatures probantes de l'ADR 0001 (ML-DSA-87 + ECDSA P-384 sur chaque enregistrement fiscal), qui restent inchangées : chaque écriture du back-office est signée par la chaîne serveur et tracée au JET avec l'auteur et les validateurs.
- La durée de vie de ce qui est protégé se compte en minutes (défi de 5 minutes, session). Une attaque quantique future sur ECDSA ne permettrait pas de rejouer une session passée ni de forger un enregistrement fiscal.
- **Implémentation retenue** (`services/webauthn.rs`) : **ES384 seul** (COSE -35, courbe P-384, vérification ECDSA P-384 / SHA-384 par aws-lc-rs) ; ES256, EdDSA et RS256 refusés à l'enrôlement ; attestation `none` (aucune confiance accordée au fabricant) ; compteur de signatures strictement croissant (détection des clones) ; défis à usage unique liés au compte. SHA-256 n'est utilisé que là où le protocole l'impose (`rpIdHash`, `clientDataHash`), jamais pour l'intégrité d'une donnée conservée.
- **Codes de secours** : 10 codes de 60 bits, hachés en Argon2id (paramètres des mots de passe), usage unique, régénération qui invalide les anciens.

## Options à trancher

| Option | Effet | Risque |
|---|---|---|
| a) **ES384 seul** (implémenté) | Conforme à l'esprit de l'ADR 0001 | Matériel à acheter et à qualifier ; authentificateurs de plateforme exclus |
| b) ES256 toléré pour la seule authentification de session | Large parc compatible (passkeys de plateforme) | Écart explicite à l'ADR 0001 (P-256 interdit) ; à limiter à l'authentification, jamais à une signature conservée |
| c) TOTP HMAC-SHA-512 (RFC 6238) en repli | Sans matériel spécifique | Sensible à l'hameçonnage ; secret partagé à protéger (AES-256-GCM) |

Recommandation : **a)** tant que le parc de clés est maîtrisé ; **c)** comme repli si un site ne peut pas s'équiper ; **b)** seulement par une décision explicite inscrite au registre D-REF-06. Toute évolution donne lieu à un événement JET `CRYPTO_POLITIQUE` si elle change la politique de vérification des écritures (ce n'est pas le cas du second facteur seul).
