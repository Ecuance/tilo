// Fonctions communes aux scripts de documentation (bun). Aucun accès réseau ; lecture seule du dépôt.

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

export const RACINE = join(dirname(fileURLToPath(import.meta.url)), "..");
export const OBLIGATIONS = "docs/legal/obligations-caisse.md";

/** Identifiant d'exigence complet (famille et numéro), de la forme LEG-<FAMILLE>-<nn> ou TECH-<FAMILLE>-<nn>. */
export const MOTIF_EXIGENCE = /\b(?:LEG|TECH)-[A-Z]+-\d{2}\b/g;

/** Fichiers suivis par git (chemins à barres obliques), hors references/ et graft/. */
export function fichiersSuivis() {
  const sortie = Bun.spawnSync(["git", "ls-files", "-z"], { cwd: RACINE });
  if (sortie.exitCode !== 0) throw new Error("git ls-files a échoué");
  return new TextDecoder()
    .decode(sortie.stdout)
    .split("\0")
    .filter((f) => f && !f.startsWith("references/") && !f.startsWith("graft/"));
}

export function lire(relatif) {
  return readFileSync(join(RACINE, relatif), "utf8");
}

/**
 * Exigences définies dans docs/legal/obligations-caisse.md : première cellule d'une ligne de
 * table (« | LEG-INALT-01 | libellé | … »). Renvoie Map identifiant → libellé.
 */
export function exigencesDefinies() {
  const definies = new Map();
  for (const ligne of lire(OBLIGATIONS).split(/\r?\n/)) {
    const m = ligne.match(/^\|\s*\**((?:LEG|TECH)-[A-Z]+-\d{2})\**\s*\|([^|]*)\|/);
    if (m && !definies.has(m[1])) definies.set(m[1], m[2].trim());
  }
  return definies;
}

/** Extensions des fichiers texte parcourus pour les citations d'exigences. */
export const EXTENSIONS_TEXTE = /\.(rs|md|sql|ts|tsx|js|mjs|toml|yml|yaml|txt|json|html|css|sh)$/;
