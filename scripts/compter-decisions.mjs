#!/usr/bin/env bun
// Compteurs du registre des décisions ouvertes (docs/decisions-ouvertes.md), générés à partir des
// tables du § 2 au lieu d'être tenus à la main.
//
//   bun scripts/compter-decisions.mjs              affiche les compteurs
//   bun scripts/compter-decisions.mjs --ecrire     réécrit le bloc entre les marqueurs du registre
//   bun scripts/compter-decisions.mjs --verifier   code de sortie 1 si le bloc n'est pas à jour
//
// Règles de lecture (une ligne de table « | D-… | » = une décision) :
// - § 2.1 et § 2.4 : décisions du registre ; la colonne « Lot » est la dernière cellule valant 1, 2 ou 3 ;
// - une décision est tranchée si sa ligne contient « Tranché » ; § 2.2 : décisions de MS déjà tranchées ;
// - décideur d'une décision tranchée : « délégation IA » si la ligne mentionne « délégation »
//   (décision prise par l'assistant sur délégation explicite de l'utilisateur), sinon « utilisateur ».

import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const RACINE = join(dirname(fileURLToPath(import.meta.url)), "..");
const REGISTRE = join(RACINE, "docs", "decisions-ouvertes.md");
const DEBUT = "<!-- compteurs:debut (généré par bun scripts/compter-decisions.mjs --ecrire, ne pas éditer) -->";
const FIN = "<!-- compteurs:fin -->";

export function lireDecisions(texte) {
  let section = "";
  const decisions = [];
  for (const ligne of texte.split(/\r?\n/)) {
    const titre = ligne.match(/^#{2,3} (\d+(?:\.\d+)?)/);
    if (titre) section = titre[1];
    if (!/^\| D-/.test(ligne) || !["2.1", "2.2", "2.4"].includes(section)) continue;
    const cellules = ligne.split("|").slice(1, -1).map((c) => c.trim());
    const id = cellules[0].match(/^D-(?:[A-Z]+-\d+|A\d+)/)?.[0];
    if (!id) throw new Error(`identifiant illisible : ${cellules[0]}`);
    const lot = cellules.filter((c) => /^[123]$/.test(c)).pop() ?? null;
    const tranchee = section === "2.2" || /Tranch[ée]/.test(ligne);
    const decideur = tranchee ? (/d[ée]l[ée]gation/i.test(ligne) ? "délégation IA" : "utilisateur") : null;
    decisions.push({ section, id, lot, tranchee, decideur });
  }
  const vus = new Set();
  for (const d of decisions) {
    if (vus.has(d.id)) throw new Error(`décision en double dans le § 2 : ${d.id}`);
    vus.add(d.id);
  }
  return decisions;
}

export function bloc(decisions) {
  const registre = decisions.filter((d) => d.section !== "2.2");
  const ms = decisions.filter((d) => d.section === "2.2");
  const tranchees = registre.filter((d) => d.tranchee);
  const ouvertes = registre.filter((d) => !d.tranchee);
  const parLot = (liste, lot) => liste.filter((d) => d.lot === lot).length;
  const ids = (liste) => liste.map((d) => d.id).join(", ") || "—";
  const parDecideur = (qui) => tranchees.filter((d) => d.decideur === qui);
  const lignes = [
    DEBUT,
    "",
    "| Compteur | Total | Lot 1 | Lot 2 | Lot 3 |",
    "|---|---|---|---|---|",
    `| Décisions du registre (§ 2.1 et § 2.4, après fusion des doublons) | **${registre.length}** | ${parLot(registre, "1")} | ${parLot(registre, "2")} | ${parLot(registre, "3")} |`,
    `| dont tranchées | **${tranchees.length}** | ${parLot(tranchees, "1")} | ${parLot(tranchees, "2")} | ${parLot(tranchees, "3")} |`,
    `| dont **ouvertes** | **${ouvertes.length}** | ${parLot(ouvertes, "1")} | ${parLot(ouvertes, "2")} | ${parLot(ouvertes, "3")} |`,
    `| Décisions de MS déjà tranchées (§ 2.2, hors lot) | ${ms.length} | — | — | — |`,
    "",
    "| Décideur des décisions tranchées | Nombre | Décisions |",
    "|---|---|---|",
    `| utilisateur | ${parDecideur("utilisateur").length} | ${ids(parDecideur("utilisateur"))} |`,
    `| délégation IA (assistant, sur délégation explicite de l'utilisateur) | ${parDecideur("délégation IA").length} | ${ids(parDecideur("délégation IA"))} |`,
    "",
    FIN,
  ];
  return lignes.join("\n");
}

function principal() {
  const mode = process.argv[2] ?? "";
  const texte = readFileSync(REGISTRE, "utf8");
  const attendu = bloc(lireDecisions(texte));
  const i = texte.indexOf(DEBUT);
  const j = texte.indexOf(FIN);
  if (mode === "--ecrire" || mode === "--verifier") {
    if (i < 0 || j < i) {
      console.error(`marqueurs absents de ${REGISTRE}`);
      process.exit(2);
    }
    const actuel = texte.slice(i, j + FIN.length);
    if (mode === "--verifier") {
      if (actuel !== attendu) {
        console.error("compteurs du registre périmés : lancer bun scripts/compter-decisions.mjs --ecrire");
        process.exit(1);
      }
      console.log("compteurs du registre à jour");
      return;
    }
    writeFileSync(REGISTRE, texte.slice(0, i) + attendu + texte.slice(j + FIN.length));
    console.log("compteurs du registre réécrits");
    return;
  }
  console.log(attendu);
}

if (import.meta.main) principal();
