#!/usr/bin/env bun
// Cohérence documentaire de Tilo (CLAUDE.md, CONTRIBUTING.md) :
//   1. membres du workspace Cargo (cargo metadata) tous cités dans CLAUDE.md, et leur nombre ;
//   2. identifiants d'exigence LEG-* / TECH-* cités dans le dépôt tous définis dans
//      docs/legal/obligations-caisse.md ;
//   3. liens relatifs des fichiers Markdown suivis par git tous valides (fichier ou dossier) ;
//   4. compteurs du registre des décisions à jour (scripts/compter-decisions.mjs) ;
//   5. matrice de traçabilité à jour (scripts/tracabilite.mjs) ;
//   6. exigences prioritaires toutes citées par un test ou dotées d'un état justifié
//      (docs/certification/etats-exigences.json).
//
//   bun scripts/verifier-docs.mjs     code de sortie 1 s'il y a un écart (liste complète affichée)

import { existsSync } from "node:fs";
import { dirname, join, normalize } from "node:path";
import { MOTIF_EXIGENCE, EXTENSIONS_TEXTE, RACINE, exigencesDefinies, fichiersSuivis, lire } from "./commun.mjs";
import { bloc, lireDecisions } from "./compter-decisions.mjs";
import { ETATS, MATRICE, ecartsEtats, matrice } from "./tracabilite.mjs";

const erreurs = [];
const fichiers = fichiersSuivis();

// 1. Membres du workspace
{
  const sortie = Bun.spawnSync(["cargo", "metadata", "--no-deps", "--format-version", "1"], { cwd: RACINE });
  if (sortie.exitCode !== 0) {
    erreurs.push("cargo metadata a échoué : " + new TextDecoder().decode(sortie.stderr));
  } else {
    const meta = JSON.parse(new TextDecoder().decode(sortie.stdout));
    const membres = new Set(meta.workspace_members);
    const noms = meta.packages.filter((p) => membres.has(p.id)).map((p) => p.name).sort();
    const claude = lire("CLAUDE.md");
    for (const nom of noms) {
      if (!claude.includes("`" + nom + "`")) erreurs.push(`CLAUDE.md : membre du workspace non cité : ${nom}`);
    }
    const annonce = claude.match(/Membres du workspace\*\* \((\d+)/);
    if (!annonce) erreurs.push("CLAUDE.md : mention « Membres du workspace** (N » absente");
    else if (Number(annonce[1]) !== noms.length)
      erreurs.push(`CLAUDE.md annonce ${annonce[1]} membres du workspace, cargo metadata en compte ${noms.length}`);
    console.log(`workspace : ${noms.length} membres`);
  }
}

// 2. Identifiants d'exigence
{
  const definies = exigencesDefinies();
  let citations = 0;
  for (const f of fichiers) {
    if (!EXTENSIONS_TEXTE.test(f) || f === MATRICE) continue;
    lire(f)
      .split(/\r?\n/)
      .forEach((ligne, i) => {
        for (const id of ligne.match(MOTIF_EXIGENCE) ?? []) {
          citations++;
          if (!definies.has(id))
            erreurs.push(`${f}:${i + 1} : exigence inexistante ${id} (absente de docs/legal/obligations-caisse.md)`);
        }
      });
  }
  console.log(`exigences : ${definies.size} définies, ${citations} citations contrôlées`);
}

// 3. Liens relatifs Markdown
{
  let liens = 0;
  for (const f of fichiers.filter((f) => f.endsWith(".md"))) {
    let dansCode = false;
    lire(f)
      .split(/\r?\n/)
      .forEach((ligne, i) => {
        if (/^\s*(```|~~~)/.test(ligne)) {
          dansCode = !dansCode;
          return;
        }
        if (dansCode) return;
        const sansCode = ligne.replace(/`[^`]*`/g, "");
        for (const m of sansCode.matchAll(/\]\(<?([^)\s>]+)>?(?:\s+"[^"]*")?\)/g)) {
          const cible = m[1];
          if (/^([a-z][a-z0-9+.-]*:|#)/i.test(cible)) continue; // URL absolue, mailto:, ancre locale
          liens++;
          let chemin = cible.split("#")[0];
          try {
            chemin = decodeURIComponent(chemin);
          } catch {
            // chemin laissé tel quel
          }
          if (!existsSync(normalize(join(RACINE, dirname(f), chemin))))
            erreurs.push(`${f}:${i + 1} : lien cassé → ${cible}`);
        }
      });
  }
  console.log(`liens relatifs : ${liens} contrôlés`);
}

// 4. Compteurs du registre des décisions
{
  const texte = lire("docs/decisions-ouvertes.md");
  if (!texte.includes(bloc(lireDecisions(texte))))
    erreurs.push("docs/decisions-ouvertes.md : compteurs périmés (bun scripts/compter-decisions.mjs --ecrire)");
}

// 5. Matrice de traçabilité
{
  if (!existsSync(join(RACINE, MATRICE)) || lire(MATRICE) !== matrice(fichiers))
    erreurs.push(`${MATRICE} : matrice périmée (bun scripts/tracabilite.mjs)`);
}

// 6. États des exigences
{
  if (!existsSync(join(RACINE, ETATS))) erreurs.push(`${ETATS} : absent`);
  else erreurs.push(...ecartsEtats(fichiers));
}

if (erreurs.length) {
  console.error(`\n${erreurs.length} écart(s) :`);
  for (const e of erreurs) console.error("  - " + e);
  process.exit(1);
}
console.log("documentation cohérente");
