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
| `src/cuisine.rs` | Écran des bons `/cuisine` (F-RES-07) : bons des postes, commandes des bornes et du site |
| `src/planning.rs` | Planning de préparation (F-RES-07, F-WEB-03) : `GET /api/cuisine/planning`, `POST /api/cuisine/taches/{tache}`, `POST /api/cuisine/taches-avance`, `POST /api/cuisine/taches-avance/{id}/retrait` |
| `ui-cuisine/` | Écran du planning, servi sous `/cuisine/planning` : mêmes outils que `ui/`, **aucun calcul** |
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
bun install --frozen-lockfile
(cd apps/tilo-borne/ui && bun run build)
(cd apps/tilo-borne/ui-cuisine && bun run build)
TILO_DATABASE_URL=… TILO_BORNE_UI=apps/tilo-borne/ui/dist \
TILO_BORNE_UI_CUISINE=apps/tilo-borne/ui-cuisine/dist \
TILO_BORNE_TLS_CERT=cert.pem TILO_BORNE_TLS_CLE=cle.pem cargo run -p tilo-borne
```

| Variable | Défaut | Rôle |
|---|---|---|
| `TILO_DATABASE_URL` | — | Registre du serveur (rôle applicatif) |
| `TILO_BORNE_ECOUTE` | `127.0.0.1:8444` | Adresse d'écoute |
| `TILO_BORNE_UI` | — | PWA construite (`ui/dist`) |
| `TILO_BORNE_UI_CUISINE` | — | Écran du planning construit (`ui-cuisine/dist`) ; absente : `/cuisine/planning` répond 404 |
| `TILO_BORNE_TERRITOIRE` | `METROPOLE` | Territoire de TVA (`METROPOLE`, `CORSE`) |
| `TILO_BORNE_DECALAGE_MIN` | — | Décalage local fixe en minutes. Absente : heure de Paris, passage à l'heure d'été compris (journée commerciale, D-BOR-05) |
| `TILO_BORNE_TLS_CERT` / `TILO_BORNE_TLS_CLE` | — | Certificat (ECDSA P-384) et clé PKCS#8, refusée si d'autres comptes peuvent la lire (`chmod 600`) |
| `TILO_BORNE_SANS_TLS` | — | `1` : HTTP clair, boucle locale seulement (développement, `bun run dev` relaie `/api`) |

## Planning de préparation

Écran enregistré par l'outil MCP `ecran_cuisine_enregistrer` ; `role` vaut `PREPARATEUR` (défaut)
ou `RESPONSABLE` (réaffectation et tâches d'avance). Adresse : `/cuisine/planning#jeton=…`.

Le jeton est gardé dans la tablette (stockage local) : après un redémarrage, l'écran se rouvre seul.
Une tablette perdue ou volée se révoque. Les tâches viennent de `tilo_preparation::travail`, partagé
avec le choix des créneaux du site ; une commande du site est promise pour le début de son créneau.

Essai en local sur une base neuve remplie de données fictives (affiche les adresses à ouvrir) :

```sh
(cd apps/tilo-borne/ui-cuisine && bun run build)
TILO_TEST_DATABASE_URL=postgres://… cargo run -p tilo-borne --example planning_demo
```

- Une action porte le rang de l'état affiché : renvoyée, elle n'a pas d'effet double ; dépassée par
  un autre écran, elle est refusée (**409** `TACHE`) avec la raison. L'écran garde une action sans
  réponse et la renvoie jusqu'à confirmation, même après un redémarrage.
- L'avancement est reporté sur le bon ou la commande du site après chaque action et à chaque
  lecture : une panne entre les deux se rattrape seule.
- « Prêt » ou « Servi » depuis `/cuisine` : le bon est marqué d'abord, ses tâches terminées ensuite.
  Un bon refusé laisse ses tâches à faire.
- `/cuisine` montre l'heure du dernier relevé et un bandeau si le serveur ne répond plus. Les
  commandes du site s'y affichent avec leur heure promise, sans bouton : elles se suivent au planning.
- L'état d'une commande de borne reste suivi par la caisse, même si toutes ses tâches sont
  terminées.
- Une annulation faite en caisse sur une commande de borne reprise est rapprochée par table et par
  article ; ce qui ne correspond à aucune tâche est signalé 30 minutes en haut de l'écran.

## Envoi d'une commande et limites

- `POST /api/commandes` accepte `total_affiche` (centimes) : s'il ne vaut plus le total recalculé
  (prix programmé, happy hour), **409** `CARTE_CHANGEE` et rien n'est enregistré ; la PWA montre
  l'ancien et le nouveau total. Ce montant ne sert qu'à comparer (TECH-RES-03).
- `POST /api/commandes` accepte une `cle` (UUID tiré par la PWA, gardé dans l'appareil jusqu'à une
  réponse certaine, même si le panier change ou si la page est rechargée). Renvoi du même panier : **200** et la commande déjà reçue. Même clé, autre panier :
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
  est indisponible, les commandes des bornes et du site s'affichent sur tous les écrans, avec un
  avertissement.

## Limites connues

- Allergènes : « information disponible sur demande » tant que le référentiel ne les porte pas
  (D-BOR-06, TECH-CAT-18).
- Navigateurs sans ML-KEM-1024 : mandataire TLS conforme ADR 0001 en frontal (D-BOR-03).
- Paiement à table : V2, comme poste virtuel enrôlé (LEG-CHAMP-04, F-ENC-19).
- Pas de service worker : la commande exige le réseau ; la PWA s'installe par son manifeste.

## Tests

- `cargo test -p tilo-borne` : calculs (carte, panier, bascule de prix), chemins statiques, QR, droits de la clé TLS ;
  `tests/integration/api_pg.rs` et `tests/integration/cuisine_pg.rs` (avec `TILO_TEST_DATABASE_URL`) : API, refus, renvois,
  limites, ajout seul, révocation, écran de cuisine ; `tests/integration/tls.rs` : connexions muettes ou lentes.
- `crates/tilo-poste-noyau/tests/borne_table_pg.rs` : commande → reprise au poste au même total →
  ticket fiscal cité par la commande → révocation.
- `tests/integration/planning_pg.rs` : planning, rôles, annulations, écrans simultanés, renvois.
- `cd ui && bun run test`, `cd ui-cuisine && bun run test` (Vitest) ; ce dernier essaie aussi la page `/cuisine`.
