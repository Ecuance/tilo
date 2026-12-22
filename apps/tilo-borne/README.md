# tilo-borne — borne de commande à table

Fonctionnalité **F-RES-12**, décision **[ADR 0005](../../docs/adr/0005-borne-commande-table.md)**, exigences
**TECH-RES-01 à 03** ([obligations-caisse.md](../../docs/legal/obligations-caisse.md) § 7.2). Licence :
propriétaire (ADR 0003).

Le client scanne le QR code de sa table : une PWA affiche la carte publiée, le panier, envoie la
commande, suit son état (reçue, prise en charge, en préparation, servie) et permet d'appeler un
serveur ou de demander l'addition. La commande **n'est pas une vente** : un poste de caisse la
reprend dans un panier et l'encaisse (ticket chaîné et doublement signé), puis la commande cite ce
ticket.

## Composants

| Élément | Rôle |
|---|---|
| `src/calcul.rs` | Carte et panier calculés par `tilo-domain` / `tilo-referentiel` sur le jeu publié (canal `CAISSE`, régime `SUR_PLACE`, journée locale) |
| `src/catalogue.rs` | Cache du jeu publié par établissement, rechargé et revérifié quand la publication change ; les articles réservés à d'autres établissements (portée d'établissements publiée dans le jeu signé, D-CAT-31) ne sont ni dans le jeu de l'établissement ni acceptés par la résolution |
| `src/api.rs` | API JSON (`/api/borne`, `/api/carte`, `/api/panier`, `/api/commandes`, `/api/demandes`), jeton en `Authorization: Bearer`, en-têtes de sécurité, `no-store` |
| `apps/tilo-mcp/src/qr.rs` | URL `<base>/#jeton=…` et QR code SVG, produits par l'outil MCP `borne_enregistrer` (module du MCP depuis l'assainissement des frontières) |
| `src/tls.rs` | HTTPS TLS 1.3, ML-KEM-1024 et AES-256-GCM seulement (ADR 0001) |
| `ui/` | PWA React 19 + Astryx (bun, Vite, Vitest) : **aucun calcul**, affichage des valeurs de Rust |

Persistance : schéma `borne` de `tilo-store-pg` (migrations `0005_borne_table.sql` et
`0010_borne_idempotence.sql`), en ajout seul.
Côté caisse : file `GET /v1/etablissements/{etab}/commandes-table` de `tilo-serveur` (mTLS),
lue par `tilo-sync` ; écran « Tables » du poste (reprendre et encaisser, en préparation, servie,
annuler, demandes traitées).

## Mise en service (pilotée par l'IA)

1. Publier le catalogue (outils MCP du catalogue).
2. `borne_enregistrer` : établissement, liste des tables, libellé, URL publique (`url_borne` ou
   `TILO_BORNE_URL_PUBLIQUE`). Chaque table reçoit un jeton (affiché une seule fois), une URL et un
   QR code SVG à imprimer. JET `PARAM_MODIFIE` inscrit avec l'auteur.
3. QR perdu ou table supprimée : `borne_revoquer` (`confirmer = true`), puis nouvel enregistrement.

## Lancement

```sh
cd apps/tilo-borne/ui && bun install --frozen-lockfile && bun run build
TILO_DATABASE_URL=… TILO_BORNE_UI=apps/tilo-borne/ui/dist \
TILO_BORNE_TLS_CERT=cert.pem TILO_BORNE_TLS_CLE=cle.pem cargo run -p tilo-borne
```

| Variable | Défaut | Rôle |
|---|---|---|
| `TILO_DATABASE_URL` | — | Registre du serveur (rôle applicatif) |
| `TILO_BORNE_ECOUTE` | `127.0.0.1:8444` | Adresse d'écoute |
| `TILO_BORNE_UI` | — | PWA construite (`ui/dist`) |
| `TILO_BORNE_TERRITOIRE` | `METROPOLE` | Territoire de TVA (`METROPOLE`, `CORSE`) |
| `TILO_BORNE_DECALAGE_MIN` | — | Décalage local fixe en minutes. Absente : heure de Paris, passage à l'heure d'été compris (journée commerciale, D-BOR-05) |
| `TILO_BORNE_TLS_CERT` / `TILO_BORNE_TLS_CLE` | — | Certificat (ECDSA P-384) et clé PKCS#8 |
| `TILO_BORNE_SANS_TLS` | — | `1` : HTTP clair, boucle locale seulement (développement, `bun run dev` relaie `/api`) |

## Envoi d'une commande et limites

- `POST /api/commandes` accepte une `cle` (UUID tiré par la PWA pour le panier, gardé jusqu'à la
  réponse). Renvoi du même panier : **200** et la commande déjà reçue. Même clé, autre panier :
  **409** `CLE_REUTILISEE`. Sans clé : chaque envoi crée une commande.
- Par table : 6 commandes par minute et 20 commandes ouvertes sur 12 heures ; au-delà, **429**
  `LIMITE`. La file des postes rend au plus les 500 commandes ouvertes les plus récentes.
- **QR code photographié** : le jeton de la table donne le droit de commander sans être sur
  place. Ces limites bornent l'abus sans l'empêcher ; le personnel contrôle chaque commande avant
  de l'encaisser. En cas d'abus, `borne_revoquer` coupe le jeton aussitôt, puis on imprime un
  nouveau QR code.
- Connexions : 1 024 au plus et 256 par adresse (derrière un mandataire, tous les clients ont la
  même), refus immédiat au-delà ; poignée de main TLS en 10 s, en-têtes en 60 s, requête en 20 s,
  durée de vie de 10 minutes (`tls::Limites`).
- Écran de cuisine : un écran limité à un poste de préparation n'agit que sur ses bons. Si la carte
  est indisponible, les commandes des bornes s'affichent sur tous les écrans, avec un
  avertissement.

## Limites connues

- Allergènes : « information disponible sur demande » tant que le référentiel ne les porte pas
  (D-BOR-06, TECH-CAT-18).
- Navigateurs sans ML-KEM-1024 : mandataire TLS conforme ADR 0001 en frontal (D-BOR-03).
- Paiement à table : V2, comme poste virtuel enrôlé (LEG-CHAMP-04, F-ENC-19).
- Pas de service worker : la commande exige le réseau ; la PWA s'installe par son manifeste.

## Tests

- `cargo test -p tilo-borne` : calculs (carte, panier, bascule de prix), chemins statiques, QR ;
  `tests/integration/api_pg.rs` et `tests/integration/cuisine_pg.rs` (avec `TILO_TEST_DATABASE_URL`) : API, refus, renvois,
  limites, ajout seul, révocation, écran de cuisine ; `tests/integration/tls.rs` : connexions muettes ou lentes.
- `crates/tilo-poste-noyau/tests/borne_table_pg.rs` : commande → reprise au poste au même total →
  ticket fiscal cité par la commande → révocation.
- `cd ui && bun run test` (Vitest).
