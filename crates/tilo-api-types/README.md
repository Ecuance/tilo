# tilo-api-types

Types d'échange du protocole de synchronisation poste → serveur de Tilo
([modele-stockage.md](../../docs/conception/modele-stockage.md) § 7.2, « MS ») et leur conversion
**stricte** vers les types de `tilo-fiscal`. Crate propriétaire (`LicenseRef-Tilo-Proprietaire`,
ADR 0003).

Le JSON n'est qu'un transport : la preuve reste le canon, l'empreinte SHA-512 et les deux
signatures (ML-DSA-87 + ECDSA P-384), recalculés et vérifiés par le serveur (LEG-INALT-01,
TECH-STO-03, [ADR 0001](../../docs/adr/0001-cryptographie-post-quantique.md)). Octets binaires en
base64 standard, empreintes en hexadécimal minuscule.

| Module | Contenu | Références |
|---|---|---|
| racine | `LotDto`, `AccuseDto`, `RefusDto`, `TAILLE_MAX_LOT` (500), `ErreurProtocole` | MS § 7.2, TECH-STO-06 |
| `referentiel` | manifeste et jeu de référentiel publié, téléchargé par les postes | TECH-STO-03, LEG-SECU-01 |
| `commandes_table` | commandes de la borne à table transmises aux postes | [ADR 0005](../../docs/adr/0005-borne-commande-table.md), TECH-RES-01 à 03 |
| `tls` | configuration TLS 1.3 commune : groupes ML-KEM-1024 seuls, AES-256-GCM, mTLS | ADR 0001 |
| `pki_dev` (feature `pki-dev`) | autorité et dossiers de poste **de démonstration** (MCP, simulateur) ; jamais en production | — |

Dépendances internes : `tilo-fiscal` seulement. Utilisée par `tilo-sync`, `tilo-store-pg`,
`tilo-serveur`, `tilo-borne`, `tilo-mcp` et `tilo-simulateur`.

## Tests

```sh
cargo test -p tilo-api-types
```
