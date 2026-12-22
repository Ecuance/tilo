#!/usr/bin/env bun
// Matrice de traçabilité des exigences (préparation de la certification, D-CERT-02 ; TECH-VERS-01 :
// périmètre fiscal identifié) : pour chaque exigence LEG-* / TECH-* définie dans
// docs/legal/obligations-caisse.md, les fichiers de code, de tests et de documentation qui la citent.
//
//   bun scripts/tracabilite.mjs              (ré)écrit docs/certification/tracabilite.md
//   bun scripts/tracabilite.mjs --verifier   code de sortie 1 si la matrice n'est pas à jour
//
// Classement d'une citation : « tests » si le fichier est sous un dossier tests/, est un *.test.ts(x),
// ou si la citation suit un #[cfg(test)] dans un fichier Rust ; « docs » pour le Markdown ; « code »
// sinon. Le document légal, la matrice et les états déclarés ne comptent pas comme citations.
//
// État d'une exigence : « couvert » si au moins un test la cite ; sinon, ou en cas de réserve, l'état
// et le motif déclarés dans docs/certification/etats-exigences.json (partiel, non applicable, à
// faire) ; « non évalué » à défaut. verifier-docs.mjs refuse une exigence prioritaire non évaluée.
// La matrice est déterministe (aucune date) : elle ne change que si les citations changent.

import { writeFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { EXTENSIONS_TEXTE, MOTIF_EXIGENCE, OBLIGATIONS, RACINE, exigencesDefinies, fichiersSuivis, lire } from "./commun.mjs";

export const MATRICE = "docs/certification/tracabilite.md";
export const ETATS = "docs/certification/etats-exigences.json";
const MAX_LISTE = 12;
const ETATS_DECLARABLES = ["partiel", "non applicable", "à faire"];
const NON_EVALUE = "non évalué";

/**
 * Exigences prioritaires pour le dossier de certification : celles qui portent les quatre critères
 * (inaltérabilité, sécurisation, conservation, archivage), les données, les tickets et les
 * versions, et toutes les traductions techniques hors catalogue (exigences candidates).
 */
const PRIORITAIRE = /^(LEG-(INALT|SECU|CONS|CLOT|ARCH|DATA|TICKET|VERS)|TECH-(?!CAT-)[A-Z]+)-\d{2}$/;

function classer(f, ligneIndex, debutTests) {
  if (f.endsWith(".md")) return "docs";
  if (/(^|\/)tests\//.test(f) || /\.test\.tsx?$/.test(f)) return "tests";
  if (f.endsWith(".rs") && debutTests >= 0 && ligneIndex > debutTests) return "tests";
  return "code";
}

function citations(definies, fichiers) {
  const usages = new Map([...definies.keys()].map((id) => [id, { code: new Set(), tests: new Set(), docs: new Set() }]));
  for (const f of fichiers) {
    if (!EXTENSIONS_TEXTE.test(f) || f === MATRICE || f === ETATS || f === OBLIGATIONS) continue;
    const lignes = lire(f).split(/\r?\n/);
    const debutTests = lignes.findIndex((l) => l.trim() === "#[cfg(test)]");
    lignes.forEach((ligne, i) => {
      for (const id of ligne.match(MOTIF_EXIGENCE) ?? []) {
        usages.get(id)?.[classer(f, i, debutTests)].add(f);
      }
    });
  }
  return usages;
}

const etatDe = (id, usages, declares) =>
  declares[id]?.etat ?? (usages.get(id).tests.size ? "couvert" : NON_EVALUE);

/** Écarts entre les états déclarés, les exigences définies et les citations des tests. */
export function ecartsEtats(fichiers = fichiersSuivis()) {
  const definies = exigencesDefinies();
  const usages = citations(definies, fichiers);
  const declares = JSON.parse(lire(ETATS));
  const ecarts = [];
  for (const [id, d] of Object.entries(declares)) {
    if (!definies.has(id)) {
      ecarts.push(`${ETATS} : exigence inexistante ${id}`);
      continue;
    }
    if (!ETATS_DECLARABLES.includes(d.etat))
      ecarts.push(`${ETATS} : ${id} : état « ${d.etat} » inconnu (${ETATS_DECLARABLES.join(", ")} ; « couvert » se déduit des tests)`);
    if (typeof d.motif !== "string" || !d.motif.trim()) ecarts.push(`${ETATS} : ${id} : motif absent`);
    if (d.etat !== "partiel" && usages.get(id).tests.size)
      ecarts.push(`${ETATS} : ${id} déclarée « ${d.etat} » mais citée par ${[...usages.get(id).tests].sort()[0]}`);
  }
  for (const id of definies.keys()) {
    if (PRIORITAIRE.test(id) && etatDe(id, usages, declares) === NON_EVALUE)
      ecarts.push(`${id} : exigence prioritaire sans test qui la cite ni état justifié dans ${ETATS}`);
  }
  return ecarts;
}

export function matrice(fichiers = fichiersSuivis()) {
  const definies = exigencesDefinies();
  const usages = citations(definies, fichiers);
  const declares = JSON.parse(lire(ETATS));
  const liste = (ensemble) => {
    const tries = [...ensemble].sort();
    if (!tries.length) return "—";
    const vus = tries.slice(0, MAX_LISTE).map((f) => `[${f}](../../${f})`);
    if (tries.length > MAX_LISTE) vus.push(`… et ${tries.length - MAX_LISTE} autres`);
    return vus.join("<br>");
  };
  const ids = [...definies.keys()].sort((a, b) => a.localeCompare(b, "fr", { numeric: true }));
  const avecCode = ids.filter((id) => usages.get(id).code.size).length;
  const avecTests = ids.filter((id) => usages.get(id).tests.size).length;
  const orphelines = ids.filter((id) => {
    const u = usages.get(id);
    return !u.code.size && !u.tests.size && !u.docs.size;
  });
  const etat = (id) => etatDe(id, usages, declares);
  const nombre = (e) => ids.filter((id) => etat(id) === e).length;
  const celluleEtat = (id) => {
    const motif = declares[id]?.motif;
    return `**${etat(id)}**` + (motif ? ` : ${motif.replace(/\|/g, "\\|")}` : "");
  };
  const libelle = (id) => {
    const t = definies.get(id).replace(/\*\*/g, "").replace(/\|/g, "\\|");
    return t.length > 110 ? t.slice(0, 107).trimEnd() + "…" : t;
  };
  const sortie = [
    "# Matrice de traçabilité des exigences",
    "",
    "> **Fichier généré** par `bun scripts/tracabilite.mjs` : ne pas l'éditer à la main. Contrôle : `bun scripts/tracabilite.mjs --verifier` (aussi fait par `bun scripts/verifier-docs.mjs`).",
    "",
    `Exigences définies dans [obligations-caisse.md](../legal/obligations-caisse.md), avec les fichiers suivis par git qui les citent (CLAUDE.md : « citer l'identifiant d'exigence »). Une citation dans un dossier \`tests/\`, un \`*.test.ts(x)\` ou après \`#[cfg(test)]\` compte comme test. La présence d'une citation ne prouve pas la conformité : elle indique où la chercher.`,
    "",
    `**État** : « couvert » = au moins un test cite l'exigence, sans réserve déclarée ; « partiel », « non applicable » et « à faire » sont déclarés avec leur motif dans [etats-exigences.json](etats-exigences.json) ; « non évalué » = aucun test ne la cite et aucun état n'est déclaré (cela ne dit pas si elle est satisfaite). Une exigence prioritaire (données, inaltérabilité, sécurisation, conservation, clôtures, archivage, tickets, versions et exigences \`TECH-*\` hors catalogue) ne peut pas rester « non évalué » : \`bun scripts/verifier-docs.mjs\` échoue.`,
    "",
    "| Indicateur | Valeur |",
    "|---|---|",
    `| Exigences définies | ${ids.length} |`,
    `| citées dans le code | ${avecCode} |`,
    `| citées dans les tests | ${avecTests} |`,
    ...["couvert", ...ETATS_DECLARABLES, NON_EVALUE].map((e) => `| état « ${e} » | ${nombre(e)} |`),
    `| citées nulle part hors du document légal | ${orphelines.length} |`,
    "",
    "| Exigence | Libellé | État | Code | Tests | Docs |",
    "|---|---|---|---|---|---|",
    ...ids.map((id) => {
      const u = usages.get(id);
      return `| ${id} | ${libelle(id)} | ${celluleEtat(id)} | ${liste(u.code)} | ${liste(u.tests)} | ${u.docs.size || "—"} |`;
    }),
    "",
  ];
  return sortie.join("\n");
}

function principal() {
  const attendu = matrice();
  if (process.argv[2] === "--verifier") {
    let actuel = "";
    try {
      actuel = lire(MATRICE);
    } catch {
      // absente
    }
    if (actuel !== attendu) {
      console.error(`${MATRICE} périmée : lancer bun scripts/tracabilite.mjs`);
      process.exit(1);
    }
    console.log("matrice de traçabilité à jour");
    return;
  }
  mkdirSync(dirname(join(RACINE, MATRICE)), { recursive: true });
  writeFileSync(join(RACINE, MATRICE), attendu);
  console.log(`${MATRICE} écrite`);
}

if (import.meta.main) principal();
