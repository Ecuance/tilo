# tilo-site

Site de vente en ligne de Tilo (F-WEB-01 à F-WEB-04) : **Laravel Rust 0.4** + Inertia + React 19 +
Astryx ([ADR 0004](../../docs/adr/0004-stack-ihm-et-acces-donnees.md)). Licence :
`LicenseRef-Tilo-Proprietaire`.

Le site n'a **ni base de données ni clé fiscale**. Il affiche ce que `tilo-serveur` calcule et
enregistre (`/v1/web/{site}/…`, en mTLS avec le certificat `WEB-<site>`). Une instance sert un site.

## Essayer en local

```sh
TILO_TEST_DATABASE_URL=postgres://… scripts/demo-site.sh   # puis http://localhost:8000
```

Le script construit le front, puis démarre un serveur de démonstration (base neuve, clés et
certificats temporaires, catalogue de test) et le site, paiement simulé compris. Ctrl-C arrête tout
et supprime la base.

## Parcours

| Page | Rôle |
|---|---|
| `/` | carte à emporter, sans alcool |
| `/panier`, `/retrait`, `/coordonnees` | panier calculé par le serveur, créneau, coordonnées et confirmation |
| `/commandes/{id}` | suivi, relu au serveur à chaque affichage |
| `POST /commandes/{id}/ticket` | remise du ticket, sur clic seulement : original, un duplicata, puis refus |
| `/mentions-legales`, `/conditions-de-vente`, `/allergenes` | textes saisis au back-office |
| `POST /paiements/notification` | notification du prestataire, relayée telle quelle au serveur |
| `/paiement-simule/{transaction}` | prestataire simulé, jamais en production |

## Choix

- **Nom de la bibliothèque** : `tilo_site` et non `app`, nom attendu par Laravel Rust, parce que
  `tilo-e2e` dépend déjà de la bibliothèque `app` du back-office ; `src/app.rs` déclare donc
  lui-même la découverte de la configuration.
- **Une seule commande par envoi** : la clé tirée à l'affichage du formulaire accompagne chaque
  renvoi. Si la réponse du serveur se perd, le client confirme de nouveau et retrouve sa commande.
- **Lien de suivi** : `/commandes/<id>#<secret>`. Le navigateur n'envoie jamais ce qui suit `#` : la
  page poste le secret, que la session chiffrée garde ensuite. Il n'est ni journalisé, ni transmis
  au prestataire de paiement.
- **Ticket** : affiché tel que le serveur le rend, conservé nulle part. Chaque remise est comptée.
- **Notification** : corps et signature relayés sans être lus, 64 Kio au plus. C'est la seule route
  sans CSRF.
- **Sécurité des pages** : CSP `default-src 'none'`, scripts et styles du site seulement ;
  `Referrer-Policy: no-referrer` ; `Cache-Control: no-store` hors `/build/`. À cause de la CSP, le
  serveur Vite de développement ne fonctionne pas : relancer `bun run build` après une modification.
- **Cookies** : session et jeton CSRF, strictement nécessaires, donc sans bandeau.
- **Prix affiché** : le formulaire renvoie le total montré au client. S'il ne vaut plus le total
  recalculé par le serveur (prix programmé, happy hour), rien n'est commandé : l'ancien et le
  nouveau total s'affichent, et le client confirme de nouveau. Ce montant ne sert qu'à comparer.
- **Session** : 8 jours sans visite par défaut (`SESSION_LIFETIME`, en minutes), pour couvrir les
  7 jours de créneaux. Les requêtes d'une même session passent une à la fois, et un envoi va à son
  terme même si le navigateur coupe la connexion. Le verrou est en mémoire : une instance par site.
- **Débit** : par adresse (préfixe /56 en IPv6) et par minute, 600 pages, 120 choix de créneau,
  120 visiteurs sans session, 30 essais de lien de suivi et 240 notifications ; au-delà, 429. La
  carte est gardée 10 secondes, les créneaux 5 secondes ; le panier n'est jamais mis en cache.
- **Limite de commandes** : le serveur reçoit une étiquette de l'adresse du client (HMAC-SHA-512,
  clé tirée à chaque démarrage), jamais l'adresse. Un en-tête de mandataire n'est cru que si
  `TILO_MANDATAIRES_CONFIANCE` le déclare.

## Configuration

Variables décrites dans [`.env.example`](.env.example). `APP_KEY`, `TILO_SITE`, `TILO_SERVEUR_URL`
et les trois chemins TLS sont obligatoires : le site refuse de démarrer sans eux, ou si la clé
privée est lisible par d'autres comptes. En production, le placer derrière un mandataire TLS et
déclarer ce dernier dans `TILO_MANDATAIRES_CONFIANCE`, ou y écrire `aucun` si le site est exposé
directement : vide ou illisible, la variable empêche le démarrage.

## Vérifier

```sh
cargo test -p tilo-site                       # parcours contre un serveur factice
cargo test -p tilo-e2e site_vente_pg::        # serveur réel, PostgreSQL, prestataire simulé
cd apps/tilo-site && bun run build && bun run test && bun run licences
```
