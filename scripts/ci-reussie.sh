#!/usr/bin/env bash
# Contrôle de livraison (TECH-VERS-01) : attend puis exige que la CI complète (ci.yml, lancée par
# une poussée, donc sans filtre de chemins) ait réussi sur EXACTEMENT le commit livré. Une
# exécution de PR ne suffit pas : ses jobs peuvent avoir été ignorés par les filtres.
#
#   GH_TOKEN=… scripts/ci-reussie.sh <owner/depot> <sha complet>
#
# Lecture seule (droit « actions: read »). La dernière exécution fait foi ; la relancer suffit après
# un incident. Toute réponse absente ou inattendue fait échouer le contrôle.
# Variables : ATTENTE_MAX_S (6000), PAS_S (30), APPARITION_MAX_S (300, délai de création de
# l'exécution).
set -euo pipefail

depot="${1:?dépôt owner/nom attendu}"
sha="${2:?SHA du commit attendu}"
[[ "$sha" =~ ^[0-9a-f]{40}$ ]] || { echo "::error::SHA complet attendu : $sha"; exit 1; }
attente_max="${ATTENTE_MAX_S:-6000}"
apparition_max="${APPARITION_MAX_S:-300}"
pas="${PAS_S:-30}"

while :; do
  # Une panne passagère de l'API ne fait pas échouer la livraison : on réessaie jusqu'au délai.
  if ! ligne="$(gh api --method GET "repos/$depot/actions/workflows/ci.yml/runs" \
    -f head_sha="$sha" -f event=push -F per_page=100 \
    --jq '.workflow_runs | sort_by(.id) | last | if . == null then "absente - -"
          else "\(.status) \(.conclusion // "-") \(.html_url)" end')"; then
    ligne="illisible - -"
  fi
  read -r etat conclusion url <<< "$ligne"
  case "$etat" in
    completed)
      if [ "$conclusion" = success ]; then
        echo "CI réussie sur $sha : $url"
        exit 0
      fi
      echo "::error::CI « $conclusion » sur $sha : livraison refusée ($url)"
      exit 1
      ;;
    absente)
      if [ "$SECONDS" -ge "$apparition_max" ]; then
        echo "::error::aucune exécution de la CI (poussée) sur $sha : livraison refusée"
        exit 1
      fi
      ;;
  esac
  if [ "$SECONDS" -ge "$attente_max" ]; then
    echo "::error::CI non terminée sur $sha après $attente_max s (état : $etat) : livraison refusée"
    exit 1
  fi
  echo "CI « $etat » sur $sha, nouvel essai dans $pas s"
  sleep "$pas"
done
