# ADR 0001 — Cryptographie : plus haut niveau, résistante au quantique

- **Statut** : accepté (2026-12-18), amendé le 2026-12-18 (TLS : ML-KEM-1024 disponible dans rustls)
- **Portée** : toutes les crates et applications. Le périmètre fiscal est concerné en priorité : chaînage, signatures, clôtures, archives, synchronisation, mises à jour.
- **Exigences liées** : LEG-SECU-*, LEG-ARCH-*, LEG-CONS-*, TECH-STO-* (voir `docs/legal/obligations-caisse.md`)

## Contexte

- Les données fiscales doivent rester **probantes au moins 10 ans** (LPF L. 102 B modifié par la loi n° 2026-534). Une archive signée en 2027 doit donc rester vérifiable et non falsifiable vers 2038 ou au-delà, période où un ordinateur quantique capable de casser la cryptographie actuelle (CRQC) est plausible. Un attaquant qui casse ECDSA ou RSA pourrait **forger d'anciens enregistrements** et ruiner la preuve d'inaltérabilité.
- **NSA, FAQ CNSA 2.0 v2.2 (octobre 2026)** :
  - algorithmes : AES-256, ML-KEM-1024, ML-DSA-87 (toutes signatures, logiciel compris), SHA-384 ou SHA-512, LMS/XMSS à arbre unique pour le logiciel ;
  - calendrier : nouvelles acquisitions conformes au 01/01/2027, usage obligatoire au 31/12/2031 ;
  - P-256 déprécié. SHA-256 et SHA-3 ne sont pas des hash d'usage général. SLH-DSA, HashML-DSA, HSS et XMSS^MT ne sont pas admis ;
  - pas de certificat composite : PKI parallèles.
- **ANSSI, avis du 04/12/2026** : hybridation entre algorithmes classiques éprouvés et post-quantiques, jeux de paramètres au plus haut niveau, crypto-agilité, migration des systèmes sensibles avant fin 2030, qualification post-quantique exigée à partir de 2027-2028.
- **Certification fiscale** : le référentiel LNE v1.8 cite ECDSA, Ed25519, RSA-PSS et HMAC-SHA-256 ; NF525 accepterait RSA-PSS ou ECDSA ≥ 256 bits **[à vérifier sur le référentiel]**. Une signature **seulement** post-quantique risque d'être refusée aujourd'hui.

## Décision : critère de conception « plus haut niveau, cible post-quantique »

Toute fonction cryptographique utilise **le jeu de paramètres le plus élevé** des standards retenus. La **résistance au quantique est obligatoire** pour tout ce qui protège l'intégrité et l'authenticité dans la durée. Un algorithme classique ne reste que lorsqu'un tiers l'impose (certification, interopérabilité), et **toujours en parallèle** d'un algorithme post-quantique, jamais seul.

| Fonction | Choix | Remarques |
|---|---|---|
| Hash (chaînage, Merkle, manifestes, empreintes) | **SHA-512** (FIPS 180-4) | Plus haut niveau SHA-2 admis par CNSA 2.0. SHA-256, SHA-1, MD5 et CRC interdits. SHA-3 interdit hors usages internes prescrits |
| Signature post-quantique | **ML-DSA-87** (FIPS 204, mode « pur », pas HashML-DSA) | Sur **chaque** enregistrement fiscal et sur chaque clôture, manifeste d'archive et rotation de clé |
| Signature classique (compatibilité certification) | **ECDSA P-384 / SHA-384** | En parallèle, jamais seule. Clé et certificat distincts (PKI parallèle, pas de certificat composite). P-256, Ed25519 et RSA < 3072 interdits |
| Signature du logiciel et des mises à jour | **ML-DSA-87**, en option **LMS SHA-256/192 à arbre unique** avec état géré en HSM | En plus de la signature Authenticode / plateforme |
| Échange de clés (TLS / mTLS) | **ML-KEM-1024** (FIPS 203) : groupe pur \`MLKEM1024\` ou hybride \`SECP384R1MLKEM1024\`, tous deux disponibles dans rustls 0.23.49 (amendement du 2026-12-18 : aucun écart transitoire nécessaire). X25519MLKEM768 interdit | TLS 1.3 uniquement |
| Chiffrement symétrique | **AES-256-GCM** (ou AES-256-GCM-SIV pour les clés stockées) | — |
| Dérivation de clés / aléa | HKDF-SHA-512, DRBG conforme NIST SP 800-90A/B/C (aléa du système d'exploitation) | Pas de SHA-256 en KDF ou DRBG |
| Horodatage | RFC 3161 qualifié eIDAS, plus **ré-horodatage périodique** des archives (Evidence Records, RFC 4998) dès qu'un prestataire post-quantique est disponible | Le jeton classique est complété, pas remplacé |

### Règles

1. **Double signature parallèle** : chaque enregistrement fiscal porte deux signatures indépendantes (ML-DSA-87 + ECDSA P-384), chacune avec sa propre clé et son propre certificat. La vérification exige **les deux** tant que la politique de vérification en vigueur l'impose.
2. **Crypto-agilité** :
   - chaque signature porte `alg_id` et `key_id`, chaque empreinte porte `hash_alg` ;
   - un enregistrement peut porter N signatures ;
   - les politiques de vérification sont versionnées.
   - Cela permet d'abandonner ECDSA, prévu vers 2031 selon le calendrier CNSA 2.0 et la position du référentiel fiscal, **sans réécrire les chaînes**.
3. **Les clés post-quantiques ne quittent jamais leur conteneur** : HSM pour le serveur et la CA. Pour le poste, conteneur matériel si disponible, sinon clé chiffrée en AES-256-GCM scellée par le TPM, ce qui doit être déclaré dans le dossier de conformité. L'arbitrage est détaillé dans la conception du stockage.
4. **Bibliothèques open source uniquement**, licences permissives : implémentations conformes aux FIPS 203/204 publiés (pas « Kyber/Dilithium » d'avant la normalisation). Vecteurs de test officiels NIST (ACVP) dans la CI.
5. Tout changement d'algorithme ou de paramètre est un **changement du périmètre fiscal** : ADR, événement JET `CRYPTO_POLITIQUE`, et évaluation du besoin de nouvelle justification (certificat ou attestation).

## Conséquences

- Taille : une signature ML-DSA-87 fait 4 627 octets, une clé publique 2 592 octets. Environ 4,7 Ko de plus par enregistrement, soit quelques Go par poste sur 10 ans : acceptable.
- Les TPM 2.0 actuels ne gèrent pas ML-DSA **[à vérifier]**. La protection de la clé post-quantique du poste est plus faible que celle de la clé ECDSA tant qu'il n'existe pas de matériel adapté. C'est atténué par la synchronisation rapide, la contre-signature du serveur (HSM) et les clôtures.
- Coût de calcul ML-DSA-87 négligeable à l'échelle d'une caisse (quelques centaines de µs à quelques ms par signature **[à mesurer]**).
- Les études antérieures qui mentionnaient SHA-256 / ECDSA P-256 sont **remplacées** sur ce point par cet ADR.

## Sources

- NSA, *CNSA 2.0 and Quantum Computing FAQ*, v2.2, octobre 2026 (U/OO/6072712-26), p. 7-8, 11-17, 24, 28-30
- ANSSI, *Avis sur les avancées permises par l'IA et leur impact sur la cryptographie*, 04/12/2026 : https://cyber.gouv.fr/actualites/avis-de-lanssi-sur-avancees-permises-par-lia-et-leur-impact-sur-la-cryptographie/
- NIST FIPS 203 (ML-KEM), FIPS 204 (ML-DSA), FIPS 180-4 (SHA-2), SP 800-208 (LMS/XMSS)
- RFC 3161 (horodatage), RFC 4998 (Evidence Record Syntax)
