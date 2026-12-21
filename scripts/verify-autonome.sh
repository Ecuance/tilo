#!/usr/bin/env bash
# Build autonome de tilo-verify HORS du workspace Tilo (ADR 0003 ; archivage.md, tilo-verify) :
# l'outil remis à l'administration doit se construire avec ses seules sources open source
# (tools/tilo-verify + crates/tilo-fiscal, Apache-2.0 OR MIT), sans aucune crate propriétaire.
#
#   scripts/verify-autonome.sh <dossier-vide> [arguments de cargo build…]
#
# Copie les deux crates dans <dossier>, écrit un manifeste de workspace minimal dérivé de
# Cargo.toml (mêmes [workspace.package], [workspace.dependencies] externes, lints et profils,
# seule dépendance interne : tilo-fiscal), reprend Cargo.lock (versions identiques, entrées
# inutiles élaguées par cargo) et rust-toolchain.toml, puis lance cargo build --release.
# Le binaire est dans <dossier>/target/release/tilo-verify.
set -euo pipefail

racine="$(cd "$(dirname "$0")/.." && pwd)"
dest="${1:?usage : $0 <dossier-vide> [arguments de cargo build]}"
shift
mkdir -p "$dest"
dest="$(cd "$dest" && pwd)"
# Seul un target/ restauré par le cache de la CI est admis dans le dossier de destination.
if [ -n "$(ls -A "$dest" | grep -vx target)" ]; then
  echo "erreur : $dest n'est pas vide" >&2
  exit 1
fi

mkdir -p "$dest/crates" "$dest/tools"
cp -R "$racine/crates/tilo-fiscal" "$dest/crates/tilo-fiscal"
cp -R "$racine/tools/tilo-verify" "$dest/tools/tilo-verify"
rm -rf "$dest/crates/tilo-fiscal/target" "$dest/tools/tilo-verify/target"
cp "$racine/Cargo.lock" "$racine/rust-toolchain.toml" "$dest/"

# Manifeste minimal : membres réduits aux deux crates, aucune exclusion, et suppression de toute
# dépendance interne (path = …) sauf tilo-fiscal.
awk '
  /^members[[:space:]]*=/ { print "members = [\"crates/tilo-fiscal\", \"tools/tilo-verify\"]"; next }
  /^exclude[[:space:]]*=/ { next }
  /^default-members[[:space:]]*=/ { saute = ($0 !~ /\]/); next }
  saute { if ($0 ~ /\]/) saute = 0; next }
  /path[[:space:]]*=/ && $1 != "tilo-fiscal" { next }
  { print }
' "$racine/Cargo.toml" > "$dest/Cargo.toml"

# Contrôle : plus aucune crate propriétaire déclarée.
if grep -n 'LicenseRef-Tilo-Proprietaire' "$dest"/crates/*/Cargo.toml "$dest"/tools/*/Cargo.toml; then
  echo "erreur : crate propriétaire dans les sources autonomes" >&2
  exit 1
fi

cd "$dest"
# Lock propre au sous-workspace (mêmes versions que le lock global, entrées inutiles élaguées) :
# ensuite, cargo build --locked fonctionne (D-A09).
cargo metadata --offline --format-version 1 >/dev/null 2>&1 || cargo metadata --format-version 1 >/dev/null
if [ "${TILO_SANS_BUILD:-}" = "1" ]; then exit 0; fi
cargo build --release -p tilo-verify "$@"
ls -l target/release/tilo-verify* | head -n 5
