#!/usr/bin/env bash
# Vérification rapide avant commit, limitée aux paquets touchés (boucle de développement des
# agents, docs/dev/productivite.md). Ne remplace pas la vérification complète exigée avant de
# fusionner (CLAUDE.md, « Conventions de développement ») : elle la prépare.
#
#   scripts/verifier-rapide.sh                 # paquets modifiés depuis la base de fusion avec main
#   scripts/verifier-rapide.sh --dependants    # + paquets du workspace qui en dépendent
#   scripts/verifier-rapide.sh --tout          # tout le workspace (équivaut à la vérification complète)
#   scripts/verifier-rapide.sh --base origin/main --sans-tests
#   scripts/verifier-rapide.sh -p tilo-fiscal  # paquets imposés (option répétable)
#
# Étapes : cargo fmt --all --check ; cargo clippy -p … --all-targets -- -D warnings ;
# cargo test -p … ; cargo deny check si Cargo.toml / Cargo.lock / deny.toml changent ;
# bun run build et bun run test pour un front touché (bun, jamais npm : CLAUDE.md).
# Les tests PostgreSQL ne tournent que si TILO_TEST_DATABASE_URL est définie (sinon ignorés).
# Dépendances : git, cargo, jq (bun pour les fronts).
set -euo pipefail

base=""
dependants=0
tout=0
clippy=1
tests=1
fronts=1
paquets_imposes=()

while [[ $# -gt 0 ]]; do
  case "$1" in
    --base) base="$2"; shift 2 ;;
    --dependants) dependants=1; shift ;;
    --tout) tout=1; shift ;;
    --sans-clippy) clippy=0; shift ;;
    --sans-tests) tests=0; shift ;;
    --sans-fronts) fronts=0; shift ;;
    -p|--paquet) paquets_imposes+=("$2"); shift 2 ;;
    -h|--help) sed -n '2,17p' "$0"; exit 0 ;;
    *) echo "option inconnue : $1" >&2; exit 2 ;;
  esac
done

racine="$(git rev-parse --show-toplevel)"
cd "$racine"
command -v jq >/dev/null || { echo "jq est requis (cargo metadata)" >&2; exit 2; }

# jq natif Windows écrit des fins de ligne CRLF : on les retire.
jqx() { jq "$@" | tr -d '\r'; }
etape() { printf '\n==> %s\n' "$*"; }
debut=$SECONDS

if [[ -z "$base" ]]; then
  for candidat in main origin/main; do
    if git rev-parse -q --verify "$candidat" >/dev/null; then base="$candidat"; break; fi
  done
fi
point="$(git merge-base HEAD "$base")"

# Fichiers modifiés : commits depuis la base de fusion, index, copie de travail, non suivis.
mapfile -t fichiers < <({
  git diff --name-only "$point" HEAD
  git diff --name-only --cached
  git diff --name-only
  git ls-files --others --exclude-standard
} | sort -u)

if [[ ${#fichiers[@]} -eq 0 && ${#paquets_imposes[@]} -eq 0 && $tout -eq 0 ]]; then
  echo "Aucun changement depuis $base ($point) : rien à vérifier."
  exit 0
fi

meta="$(cargo metadata --format-version 1 --locked)"
# "nom<TAB>dossier relatif" pour chaque membre du workspace, du plus long dossier au plus court.
mapfile -t membres < <(jqx -r --arg r "$(jqx -r .workspace_root <<<"$meta")" '
  .workspace_members as $m
  | .packages[] | select(.id as $i | $m | index($i))
  | [.name, (.manifest_path | gsub("\\\\"; "/") | ltrimstr(($r | gsub("\\\\"; "/")) + "/") | rtrimstr("/Cargo.toml"))]
  | @tsv' <<<"$meta" | awk -F'\t' '{ print length($2) "\t" $0 }' | sort -rn | cut -f2-)

declare -A touches=()
racine_cargo=0
deny=0
fronts_touches=()
for f in "${fichiers[@]}"; do
  case "$f" in
    Cargo.toml|Cargo.lock|rust-toolchain.toml|.cargo/*) racine_cargo=1; deny=1 ;;
    deny.toml) deny=1 ;;
    */Cargo.toml) deny=1 ;;
  esac
  case "$f" in
    apps/tilo-poste/ui/*) fronts_touches+=("apps/tilo-poste/ui") ;;
    apps/tilo-borne/ui/*) fronts_touches+=("apps/tilo-borne/ui") ;;
    apps/tilo-borne/ui-cuisine/*) fronts_touches+=("apps/tilo-borne/ui-cuisine") ;;
    apps/tilo-backoffice/resources/*|apps/tilo-backoffice/package.json|apps/tilo-backoffice/bun.lock|apps/tilo-backoffice/vite.config.*)
      fronts_touches+=("apps/tilo-backoffice") ;;
    apps/tilo-site/resources/*|apps/tilo-site/package.json|apps/tilo-site/vite.config.*)
      fronts_touches+=("apps/tilo-site") ;;
  esac
  for ligne in "${membres[@]}"; do
    nom="${ligne%%$'\t'*}"; dossier="${ligne#*$'\t'}"
    if [[ "$f" == "$dossier/"* ]]; then touches["$nom"]=1; break; fi
  done
done

for p in "${paquets_imposes[@]}"; do touches["$p"]=1; done

if [[ $dependants -eq 1 && ${#touches[@]} -gt 0 ]]; then
  # Fermeture des dépendants inverses dans le workspace (graphe résolu de cargo metadata).
  mapfile -t ajouts < <(jqx -r --argjson cibles "$(printf '%s\n' "${!touches[@]}" | jqx -R . | jqx -s .)" '
    . as $root
    | ($root.workspace_members) as $m
    | ($root.packages | map({key: .id, value: .name}) | from_entries) as $noms
    | [$root.resolve.nodes[] | select(.id as $i | $m | index($i))
       | {nom: $noms[.id], deps: [.dependencies[] | $noms[.]]}] as $g
    | def ferme($s): ([$g[] | select(.deps - ($s) != .deps) | .nom] + $s | unique) as $t
        | if ($t | length) == ($s | length) then $s else ferme($t) end;
      ferme($cibles)[]' <<<"$meta")
  for p in "${ajouts[@]}"; do touches["$p"]=1; done
fi

selection=()
if [[ $tout -eq 1 || $racine_cargo -eq 1 ]]; then
  selection=(--workspace)
  [[ $racine_cargo -eq 1 && $tout -eq 0 ]] && echo "Cargo.toml, Cargo.lock ou .cargo/ racine modifié : tout le workspace est vérifié."
else
  for p in $(printf '%s\n' "${!touches[@]}" | sort); do selection+=(-p "$p"); done
fi

echo "Base : $base ($(git rev-parse --short "$point")), ${#fichiers[@]} fichier(s) modifié(s)."
if [[ ${#selection[@]} -gt 0 ]]; then echo "Paquets : ${selection[*]}"; else echo "Aucun paquet Rust touché."; fi

etape "cargo fmt --all --check"
cargo fmt --all --check

if [[ ${#selection[@]} -gt 0 ]]; then
  if [[ $clippy -eq 1 ]]; then
    etape "cargo clippy ${selection[*]} --all-targets -- -D warnings"
    cargo clippy "${selection[@]}" --all-targets --locked -- -D warnings
  fi
  if [[ $tests -eq 1 ]]; then
    [[ -z "${TILO_TEST_DATABASE_URL:-}" ]] && echo "(TILO_TEST_DATABASE_URL absente : tests PostgreSQL ignorés)"
    if cargo nextest --version >/dev/null 2>&1; then
      etape "cargo nextest run ${selection[*]} (+ doctests)"
      cargo nextest run "${selection[@]}" --locked
      cargo test "${selection[@]}" --doc --locked
    else
      etape "cargo test ${selection[*]}"
      cargo test "${selection[@]}" --locked
    fi
  fi
fi

if [[ $deny -eq 1 ]]; then
  etape "cargo deny check (dépendances modifiées)"
  cargo deny check
fi

if [[ $fronts -eq 1 && ${#fronts_touches[@]} -gt 0 ]]; then
  for d in $(printf '%s\n' "${fronts_touches[@]}" | sort -u); do
    etape "front $d : bun install --frozen-lockfile, build, test"
    ( cd "$d" && bun install --frozen-lockfile && bun run build && if jq -e '.scripts.test' package.json >/dev/null; then bun run test; fi )
  done
fi

printf '\nVérification rapide réussie en %ss.\n' "$((SECONDS - debut))"
