# Décisions d'architecture (ADR)

Toute décision d'architecture importante fait l'objet d'un ADR (CLAUDE.md, « Conventions de
développement »). Un changement cryptographique exige un ADR, l'événement JET `CRYPTO_POLITIQUE` et
l'évaluation d'une nouvelle justification fiscale (ADR 0001, règle 10). Les décisions plus fines
sont tenues au [registre des décisions ouvertes](../decisions-ouvertes.md).

| ADR | Titre | Statut | Date | Décision en bref | Registre |
|---|---|---|---|---|---|
| [0001](0001-cryptographie-post-quantique.md) | Cryptographie : plus haut niveau, résistante au quantique | accepté | 2026-12-18 (amendé le 2026-12-18 : TLS ML-KEM-1024) | SHA-512, ML-DSA-87 + ECDSA P-384, ML-KEM-1024, AES-256-GCM, crypto-agilité | D-STO-06, D-STO-15 |
| [0001-A1](0001-addendum-1-second-facteur-webauthn.md) | Second facteur WebAuthn du back-office | accepté | 2026-12-19 | ES384 préféré, ES256 toléré pour la seule ouverture de session ; aucune valeur probante | D-REF-06 |
| [0002](0002-allocation-sequences-et-verrous.md) | Allocation des numéros fiscaux sans trou et verrous de tête de chaîne | accepté | 2026-12-18 | registre monotone `tete_chaine` + `SELECT … FOR UPDATE`, TECH-NUM-01 | D-INA-01, D-ARB-02 |
| [0003](0003-diffusion-justification-licences.md) | Diffusion du logiciel, justification fiscale et licences | accepté | 2026-12-18 | logiciel édité et vendu, certificat LNE visé, `tilo-fiscal` et `tilo-verify` sous Apache-2.0 OR MIT, reste propriétaire | D-CERT-01 à 04, D-STO-13 |
| [0004](0004-stack-ihm-et-acces-donnees.md) | Stack des interfaces (IHM) et accès aux données | accepté | 2026-12-19 | Laravel Rust + Inertia + React 19 + Astryx, poste Tauri 2, SQL explicite pour le fiscal, PostgreSQL 18, Valkey | D-IHM-01 à 04 |
| [0005](0005-borne-commande-table.md) | Borne de commande à table | accepté (délégation) | 2026-12-21 | PWA `apps/tilo-borne`, commande non fiscale encaissée par un poste, TECH-RES-01 à 03 | D-BOR-01 à 07 |
| [0006](0006-site-poste-virtuel.md) | Site de vente en ligne : poste virtuel tenu par le serveur | **proposé** | 2026-12-22 | chaîne `WEB-<site>` signée par le serveur, site sans clé ni accès à la base, annulation demandée au back-office et exécutée par le serveur, planning non fiscal | D-FON-03, D-FON-09, D-FON-16 à 21 |

## Rédiger un ADR

- Nom : `NNNN-titre-court.md` (numéro suivant) ; un amendement d'un ADR accepté est un addendum
  `NNNN-addendum-N-titre.md`.
- En-tête : **Statut** (proposé, accepté, remplacé par …), date, décideur (utilisateur ou
  délégation), exigences liées (`LEG-*`, `TECH-*`), décisions du registre.
- Sections : Contexte, Décision, Conséquences (dont l'effet sur les 4 critères fiscaux et la
  nécessité d'une nouvelle justification), Historique.
- Ajouter la ligne dans ce tableau, dans [CLAUDE.md](../../CLAUDE.md) (documents de référence) et
  dans [SUMMARY.md](../SUMMARY.md).
