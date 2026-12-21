# tilo-sync

Client de synchronisation poste → serveur de Tilo
([modele-stockage.md](../../docs/conception/modele-stockage.md) § 7). Crate propriétaire
(`LicenseRef-Tilo-Proprietaire`, ADR 0003).

- `FileEnvoi` : file d'envoi du poste (enregistrements scellés non acquittés, accusés reçus),
  tenue dans la base locale (outbox SQLite de `tilo-store-local`) ; `FileMemoire` pour les tests.
- `ClientSync` : client HTTPS mTLS (TLS 1.3, ML-KEM-1024, certificat ECDSA P-384 du poste,
  configuration `tilo_api_types::tls`) qui envoie les lots **dans l'ordre**, vérifie l'accusé
  `ACCUSE_RECEPTION` signé du serveur **avant** de l'enregistrer, renvoie à partir du numéro
  attendu sur 409 (trou côté serveur), s'arrête avec une erreur typée sur 422 / 423 / 403 / 404 et
  reprend après coupure réseau avec un délai exponentiel borné. Les renvois sont idempotents.
- `referentiel` : téléchargement du jeu de référentiel publié, **revérifié** avant application
  (TECH-STO-03, LEG-SECU-01).
- `commandes_table` : lecture de la file des commandes de la borne à table
  ([ADR 0005](../../docs/adr/0005-borne-commande-table.md), TECH-RES-01).

Le client ne modifie jamais un enregistrement : il lit la file et y **ajoute** des accusés
(LEG-INALT-01, règle 8). Dépendances internes : `tilo-fiscal`, `tilo-api-types`.

## Tests

```sh
cargo test -p tilo-sync
```

Le test de bout en bout `bout_en_bout_pg` lance un vrai `tilo-serveur` sur la base désignée par
`TILO_TEST_DATABASE_URL` ; sans elle, il est ignoré.
