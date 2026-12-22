#!/usr/bin/env bun
// Contrôle des licences des dépendances JavaScript des fronts Tilo (ADR 0004, décision 9 ;
// CLAUDE.md, « Indépendance et licences »). Script unique du paquet interne @tilo/outils-front,
// utilisé par apps/tilo-poste/ui, apps/tilo-backoffice, apps/tilo-borne/ui et
// apps/tilo-borne/ui-cuisine (workspace bun de la racine du dépôt). Usage, depuis un front : bun run licences (ou licences:production).
//
// - Front contrôlé : le répertoire courant (bun run exécute le script dans le dossier du paquet),
//   ou le dossier passé par --front <chemin>.
// - Inventaire : fermeture des dépendances du package.json du front, résolue « à la Node »
//   (dossiers node_modules ascendants, chemins réels) : fonctionne avec le linker « isolated »
//   (magasin node_modules/.bun de la racine) comme avec « hoisted ». Sans --production :
//   dependencies, devDependencies, optionalDependencies, peerDependencies du front, puis
//   dependencies / optionalDependencies / peerDependencies de chaque paquet atteint (tout ce
//   qui est installé pour ce front). Avec --production : fermeture des seules dependencies /
//   optionalDependencies / peerDependencies du front (ce qui est livré).
// - Paquets du workspace (hors node_modules, ex. @tilo/outils-front) : propriétaires, non
//   contrôlés eux-mêmes, mais leurs dépendances le sont.
// - Liste blanche : lue dans deny.toml à la racine du dépôt (même politique que cargo-deny),
//   complétée par licences-exceptions.json du front (dérogations nominatives validées, motif).
// - Expressions SPDX : « A OR B » acceptée si l'une est autorisée, « A AND B » si toutes le sont.
// - Sortie non nulle si une dépendance est hors liste, sans champ licence, sans package.json
//   lisible, ou si une dépendance requise n'est pas installée.
import {existsSync, readFileSync, realpathSync, statSync} from 'node:fs';
import {dirname, join, resolve, sep} from 'node:path';

const args = process.argv.slice(2);
const production = args.includes('--production');
const iFront = args.indexOf('--front');
const racineFront = realpathSync(resolve(iFront >= 0 && args[iFront + 1] ? args[iFront + 1] : process.cwd()));

function trouverDenyToml() {
  let d = racineFront;
  for (;;) {
    const f = join(d, 'deny.toml');
    if (existsSync(f)) return f;
    const parent = dirname(d);
    if (parent === d) throw new Error('deny.toml introuvable au-dessus de ' + racineFront);
    d = parent;
  }
}

function listeBlanche() {
  const texte = readFileSync(trouverDenyToml(), 'utf8');
  const bloc = /\[licenses\][\s\S]*?allow\s*=\s*\[([\s\S]*?)\]/.exec(texte);
  if (!bloc) throw new Error('liste allow introuvable dans deny.toml');
  // Commentaires TOML retirés avant d'extraire les identifiants.
  const sansCommentaires = bloc[1].replace(/#.*$/gm, '');
  return new Set([...sansCommentaires.matchAll(/"([^"]+)"/g)].map((m) => m[1]));
}

function exceptions() {
  const f = join(racineFront, 'licences-exceptions.json');
  return existsSync(f) ? (JSON.parse(readFileSync(f, 'utf8')).exceptions ?? {}) : {};
}

function autorisee(expr, permis) {
  let e = expr.trim();
  while (/^\(.*\)$/.test(e)) e = e.slice(1, -1).trim();
  if (/\sOR\s/i.test(e)) return e.split(/\s+OR\s+/i).some((x) => autorisee(x, permis));
  if (/\sAND\s/i.test(e)) return e.split(/\s+AND\s+/i).every((x) => autorisee(x, permis));
  return permis.has(e);
}

function licenceDe(p) {
  if (typeof p.license === 'string') return p.license.trim();
  if (p.license && typeof p.license.type === 'string') return p.license.type.trim();
  if (Array.isArray(p.licenses)) {
    return p.licenses
      .map((l) => (typeof l === 'string' ? l : l?.type))
      .filter((l) => typeof l === 'string' && l.trim() !== '')
      .join(' OR ');
  }
  return '';
}

function estDossier(chemin) {
  try {
    return statSync(chemin).isDirectory(); // suit les liens (magasin isolé de bun, workspaces)
  } catch {
    return false;
  }
}

// Résolution « à la Node » d'une dépendance depuis le dossier (réel) d'un paquet.
function resoudre(depuis, nom) {
  let d = depuis;
  for (;;) {
    const candidat = join(d, 'node_modules', nom);
    if (estDossier(candidat)) return realpathSync(candidat);
    const parent = dirname(d);
    if (parent === d) return null;
    d = parent;
  }
}

const estDuWorkspace = (reel) => !reel.split(sep).includes('node_modules');

if (!estDossier(join(racineFront, 'node_modules')) && !estDossier(join(dirname(trouverDenyToml()), 'node_modules'))) {
  console.error('node_modules absent : lancer « bun install --frozen-lockfile » à la racine du dépôt.');
  process.exit(1);
}

const permis = listeBlanche();
const derogations = exceptions();
const manifesteRacine = JSON.parse(readFileSync(join(racineFront, 'package.json'), 'utf8'));

// Parcours en largeur : chemin réel -> {nom, version, manifeste, dev}.
const paquets = new Map();
const anomalies = [];
const manquants = [];

function sections(manifeste, racine) {
  const obligatoires = Object.keys(manifeste.dependencies ?? {});
  const facultatives = [
    ...Object.keys(manifeste.optionalDependencies ?? {}),
    ...Object.keys(manifeste.peerDependencies ?? {}),
  ];
  const dev = racine && !production ? Object.keys(manifeste.devDependencies ?? {}) : [];
  return [
    ...obligatoires.map((n) => ({nom: n, requis: true, dev: false})),
    ...dev.map((n) => ({nom: n, requis: true, dev: true})),
    ...facultatives.map((n) => ({nom: n, requis: false, dev: false})),
  ];
}

const file = [{depuis: racineFront, manifeste: manifesteRacine, racine: true, dev: false, nom: manifesteRacine.name}];
while (file.length > 0) {
  const {depuis, manifeste, racine, dev: devParent, nom: parent} = file.shift();
  for (const {nom, requis, dev} of sections(manifeste, racine)) {
    const reel = resoudre(depuis, nom);
    if (!reel) {
      // Dépendance facultative absente (autre plateforme, pair non installé) : rien d'installé.
      if (requis) manquants.push(`${nom} (requis par ${parent})`);
      continue;
    }
    const estDev = devParent || dev;
    const deja = paquets.get(reel);
    if (deja !== undefined) {
      if (deja && !estDev) deja.dev = false;
      continue;
    }
    let p;
    try {
      p = JSON.parse(readFileSync(join(reel, 'package.json'), 'utf8'));
    } catch {
      paquets.set(reel, null);
      anomalies.push(reel);
      continue;
    }
    paquets.set(reel, {nom: p.name ?? nom, version: p.version ?? '(sans version)', manifeste: p, dev: estDev, reel});
    file.push({depuis: reel, manifeste: p, racine: false, dev: estDev, nom: p.name ?? nom});
  }
}

const vus = new Set();
const refus = [];
for (const info of paquets.values()) {
  if (!info || estDuWorkspace(info.reel)) continue;
  const id = `${info.nom}@${info.version}`;
  if (vus.has(id)) continue;
  vus.add(id);
  if (derogations[id] || derogations[info.nom]) continue;
  const licence = licenceDe(info.manifeste);
  if (!licence || !autorisee(licence, permis)) {
    refus.push({id, licence: licence || '(champ licence absent)', dev: info.dev});
  }
}

console.log(
  `Licences de ${manifesteRacine.name} : ${vus.size} paquet(s) contrôlé(s)${production ? ' (production)' : ' (production et développement)'}.`,
);
console.log(`Liste blanche (deny.toml) : ${[...permis].join(', ')}`);
let echec = false;
if (anomalies.length > 0) {
  echec = true;
  console.error(`\n${anomalies.length} paquet(s) installé(s) sans package.json lisible :`);
  for (const a of anomalies) console.error(`  - ${a}`);
}
if (manquants.length > 0) {
  echec = true;
  console.error(`\n${manquants.length} dépendance(s) requise(s) non installée(s) (bun install --frozen-lockfile) :`);
  for (const m of manquants) console.error(`  - ${m}`);
}
if (refus.length > 0) {
  echec = true;
  console.error(`\n${refus.length} dépendance(s) hors liste blanche (à valider ou à remplacer) :`);
  for (const r of refus) console.error(`  - ${r.id} : ${r.licence}${r.dev ? ' (développement)' : ''}`);
  console.error('\nDérogation : ajouter « paquet@version » et son motif dans licences-exceptions.json du front après validation.');
}
if (echec) process.exit(1);
console.log('Aucune dépendance hors liste.');
