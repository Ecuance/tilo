#!/usr/bin/env bash
# Publie le miroir public en lecture seule de tilo-fiscal + tilo-verify (Apache-2.0 OR MIT ; ADR 0003)
# dans le dépôt github.com/Ecuance/tilo-verify. Le monorepo reste la seule source de vérité : aucun
# développement dans le miroir. Sources produites par scripts/verify-autonome.sh (sans compilation).
#
#   scripts/publier-miroir-verify.sh [--pousser]
set -euo pipefail
racine="$(cd "$(dirname "$0")/.." && pwd)"
travail="$(mktemp -d)"
trap 'rm -rf "$travail"' EXIT
git clone -q --depth 1 git@github.com:Ecuance/tilo-verify.git "$travail/miroir" 2>/dev/null || git init -q -b main "$travail/miroir"
TILO_SANS_BUILD=1 "$racine/scripts/verify-autonome.sh" "$travail/src"
cd "$travail/miroir"
find . -mindepth 1 -maxdepth 1 ! -name .git -exec rm -rf {} +
cp -R "$travail/src/." .
rm -rf target
cp "$racine/scripts/miroir-README.md" README.md
cp crates/tilo-fiscal/LICENSE-APACHE crates/tilo-fiscal/LICENSE-MIT .
rev="$(git -C "$racine" rev-parse --short HEAD)"
git add -A
if git diff --cached --quiet; then echo "miroir à jour"; exit 0; fi
git commit -q -m "Miroir de Ecuance/tilo@$rev (tilo-fiscal + tilo-verify)"
if [ "${1:-}" = "--pousser" ]; then
  git remote get-url origin >/dev/null 2>&1 || git remote add origin git@github.com:Ecuance/tilo-verify.git
  git push -q origin HEAD:main
  echo "miroir poussé ($rev)"
fi
