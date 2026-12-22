#!/usr/bin/env bash
# Site de vente en ligne en local, paiement simulé compris (F-WEB-01 à F-WEB-04).
#
#   TILO_TEST_DATABASE_URL=postgres://… scripts/demo-site.sh        # puis http://localhost:8000
#   SERVER_PORT=8010 scripts/demo-site.sh
#
# Démarre un serveur fiscal de démonstration (base neuve, clés et certificats temporaires) et le
# site devant lui ; Ctrl-C arrête tout et supprime la base. Aucune valeur probante.
# Dépendances : cargo, bun, un PostgreSQL de développement où le rôle peut créer des bases.
set -euo pipefail
cd "$(dirname "$0")/.."

: "${TILO_TEST_DATABASE_URL:?URL du PostgreSQL de développement attendue}"

bun install --frozen-lockfile
(cd apps/tilo-site && bun run build)
exec cargo run -p tilo-simulateur --example site
