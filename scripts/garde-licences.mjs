#!/usr/bin/env bun
// Garde-licences du workspace Cargo (ADR 0003, LICENSING.md ; CLAUDE.md, « Indépendance et
// licences ») : une crate open source ne dépend JAMAIS d'une crate propriétaire.
//
// Lit `cargo metadata` (graphe résolu, toutes fonctionnalités, toutes cibles) et parcourt, depuis
// chaque crate open source (tilo-fiscal, tilo-verify), les dépendances normales et de build (les
// dev-dependencies ne sont pas livrées). Échoue si une crate du workspace atteinte est sous
// LicenseRef-Tilo-Proprietaire (ou sans licence), ou si une racine n'est plus sous
// « Apache-2.0 OR MIT ».
//
// Usage (racine du dépôt) : bun scripts/garde-licences.mjs [--metadata fichier.json]
import {readFileSync} from 'node:fs';
import {spawnSync} from 'node:child_process';

const RACINES = ['tilo-fiscal', 'tilo-verify'];
const LICENCE_OUVERTE = 'Apache-2.0 OR MIT';
const PROPRIETAIRE = 'LicenseRef-Tilo-Proprietaire';

function metadata() {
  const i = process.argv.indexOf('--metadata');
  if (i >= 0 && process.argv[i + 1]) return JSON.parse(readFileSync(process.argv[i + 1], 'utf8'));
  const r = spawnSync('cargo', ['metadata', '--format-version', '1', '--all-features', '--locked'], {
    encoding: 'utf8',
    maxBuffer: 1 << 30,
  });
  if (r.status !== 0) {
    console.error(r.stderr);
    throw new Error('cargo metadata a échoué');
  }
  return JSON.parse(r.stdout);
}

const meta = metadata();
const paquets = new Map(meta.packages.map((p) => [p.id, p]));
const membres = new Set(meta.workspace_members);
const noeuds = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
const nom = (id) => paquets.get(id)?.name ?? id;

const erreurs = [];
for (const racine of RACINES) {
  const id = [...membres].find((m) => nom(m) === racine);
  if (!id) {
    erreurs.push(`${racine} : absente du workspace`);
    continue;
  }
  const licence = paquets.get(id).license;
  if (licence !== LICENCE_OUVERTE) erreurs.push(`${racine} : licence « ${licence} » au lieu de « ${LICENCE_OUVERTE} »`);
  // Parcours en largeur, en gardant le chemin pour le diagnostic.
  const chemins = new Map([[id, [racine]]]);
  const file = [id];
  while (file.length > 0) {
    const courant = file.shift();
    for (const dep of noeuds.get(courant)?.deps ?? []) {
      // dep_kinds : kind null (normale) ou "build" ; "dev" exclu (non livrée).
      const livree = (dep.dep_kinds ?? []).some((k) => k.kind === null || k.kind === 'build');
      if (!livree || chemins.has(dep.pkg)) continue;
      const chemin = [...chemins.get(courant), nom(dep.pkg)];
      chemins.set(dep.pkg, chemin);
      file.push(dep.pkg);
      if (membres.has(dep.pkg)) {
        const l = paquets.get(dep.pkg).license;
        if (!l || l.includes(PROPRIETAIRE)) {
          erreurs.push(`${racine} dépend de ${nom(dep.pkg)} (${l ?? 'sans licence'}) : ${chemin.join(' -> ')}`);
        }
      }
    }
  }
  const internes = [...chemins.keys()].filter((p) => membres.has(p) && p !== id).map(nom);
  console.log(`${racine} (${licence}) : ${chemins.size - 1} dépendance(s) livrée(s), crates du workspace : ${internes.join(', ') || 'aucune'}`);
}

if (erreurs.length > 0) {
  console.error(`\nGarde-licences : ${erreurs.length} violation(s) de l'ADR 0003 :`);
  for (const e of erreurs) console.error(`  - ${e}`);
  process.exit(1);
}
console.log('Garde-licences : aucune crate propriétaire dans le graphe des crates open source.');
