#!/usr/bin/env bun
// Contrôle des licences des dépendances JavaScript des fronts Tilo (ADR 0004, décision 9).
// Script identique dans apps/tilo-poste/ui, apps/tilo-borne/ui et apps/tilo-backoffice. Usage : bun run licences
// (ou licences:production).
//
// - Inventaire : parcours de node_modules tel qu'installé par bun (bun install --frozen-lockfile,
//   bun.lock versionné), sans npm ni dépendance supplémentaire : chaque dossier de paquet
//   (node_modules/<nom>, node_modules/@portée/<nom>, node_modules imbriqués, magasin isolé
//   node_modules/.bun/*) est lu dans son package.json. Toutes les dépendances installées sont
//   contrôlées, développement compris ; --production restreint à la fermeture des
//   dependencies / optionalDependencies / peerDependencies du package.json racine (ce qui est
//   livré), résolue comme le fait Node (dossiers node_modules ascendants).
// - Liste blanche : lue dans deny.toml à la racine du dépôt (même politique que cargo-deny),
//   complétée par licences-exceptions.json (dérogations nominatives validées, avec motif).
// - Expressions SPDX : « A OR B » acceptée si l'une est autorisée, « A AND B » si toutes le sont.
// - Sortie non nulle si une dépendance est hors liste, sans champ licence, sans package.json
//   lisible, ou si une dépendance de production déclarée n'est pas installée.
import {existsSync, readdirSync, readFileSync, realpathSync, statSync} from 'node:fs';
import {dirname, join} from 'node:path';
import {fileURLToPath} from 'node:url';

const racineFront = join(dirname(fileURLToPath(import.meta.url)), '..');
const production = process.argv.includes('--production');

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
    return statSync(chemin).isDirectory(); // suit les liens (magasin isolé de bun)
  } catch {
    return false;
  }
}

// Inventaire : chemin réel du paquet -> {nom, version, licence, chemin}.
const paquets = new Map();
const anomalies = [];

function lirePaquet(dossier) {
  if (!estDossier(dossier)) return;
  const reel = realpathSync(dossier);
  if (paquets.has(reel)) return;
  const manifeste = join(reel, 'package.json');
  let p;
  try {
    p = JSON.parse(readFileSync(manifeste, 'utf8'));
  } catch {
    // Dossier sans package.json lisible : signalé (paquet installé non contrôlable).
    paquets.set(reel, null);
    anomalies.push(dossier);
    return;
  }
  paquets.set(reel, {nom: p.name ?? '(sans nom)', version: p.version ?? '(sans version)', manifeste: p, chemin: reel});
  parcourirNodeModules(join(reel, 'node_modules'));
}

function parcourirNodeModules(nm) {
  if (!estDossier(nm)) return;
  for (const entree of readdirSync(nm)) {
    const chemin = join(nm, entree);
    if (entree === '.bun') {
      // Magasin du linker « isolated » : .bun/<nom>@<version>/node_modules/...
      for (const s of readdirSync(chemin)) parcourirNodeModules(join(chemin, s, 'node_modules'));
    } else if (entree.startsWith('.')) {
      // .bin, .cache, .vite… : pas des paquets.
    } else if (entree.startsWith('@')) {
      if (estDossier(chemin)) for (const s of readdirSync(chemin)) lirePaquet(join(chemin, s));
    } else {
      lirePaquet(chemin);
    }
  }
}

// Résolution « à la Node » d'une dépendance depuis le dossier d'un paquet.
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

function fermetureProduction(manifesteRacine) {
  const livres = new Set();
  const manquants = [];
  const file = [{depuis: racineFront, manifeste: manifesteRacine, racine: true}];
  while (file.length > 0) {
    const {depuis, manifeste, racine} = file.shift();
    const obligatoires = Object.keys(manifeste.dependencies ?? {});
    const facultatives = [
      ...Object.keys(manifeste.optionalDependencies ?? {}),
      ...Object.keys(manifeste.peerDependencies ?? {}),
    ];
    for (const [nom, requis] of [...obligatoires.map((n) => [n, true]), ...facultatives.map((n) => [n, false])]) {
      const reel = resoudre(depuis, nom);
      if (!reel) {
        // Dépendance facultative absente (autre plateforme, pair non installé) : rien de livré.
        if (requis) manquants.push(`${nom} (requis par ${racine ? 'package.json' : manifeste.name})`);
        continue;
      }
      if (livres.has(reel)) continue;
      livres.add(reel);
      if (!paquets.has(reel)) lirePaquet(reel);
      const info = paquets.get(reel);
      if (info) file.push({depuis: reel, manifeste: info.manifeste, racine: false});
    }
  }
  return {livres, manquants};
}

const nodeModules = join(racineFront, 'node_modules');
if (!estDossier(nodeModules)) {
  console.error('node_modules absent : lancer « bun install --frozen-lockfile » avant le contrôle.');
  process.exit(1);
}
const permis = listeBlanche();
const derogations = exceptions();
const manifesteRacine = JSON.parse(readFileSync(join(racineFront, 'package.json'), 'utf8'));
parcourirNodeModules(nodeModules);
const {livres, manquants} = fermetureProduction(manifesteRacine);

const vus = new Set();
const refus = [];
for (const [reel, info] of paquets) {
  if (!info) continue;
  if (production && !livres.has(reel)) continue;
  const id = `${info.nom}@${info.version}`;
  if (vus.has(id)) continue;
  vus.add(id);
  if (derogations[id] || derogations[info.nom]) continue;
  const licence = licenceDe(info.manifeste);
  if (!licence || !autorisee(licence, permis)) {
    refus.push({id, licence: licence || '(champ licence absent)', dev: !livres.has(reel)});
  }
}

console.log(
  `Licences : ${vus.size} paquet(s) contrôlé(s)${production ? ' (production)' : ' (production et développement)'}.`,
);
console.log(`Liste blanche (deny.toml) : ${[...permis].join(', ')}`);
let echec = false;
if (anomalies.length > 0) {
  echec = true;
  console.error(`\n${anomalies.length} dossier(s) de node_modules sans package.json lisible :`);
  for (const a of anomalies) console.error(`  - ${a}`);
}
if (manquants.length > 0) {
  echec = true;
  console.error(`\n${manquants.length} dépendance(s) de production non installée(s) (bun install --frozen-lockfile) :`);
  for (const m of manquants) console.error(`  - ${m}`);
}
if (refus.length > 0) {
  echec = true;
  console.error(`\n${refus.length} dépendance(s) hors liste blanche (à valider ou à remplacer) :`);
  for (const r of refus) console.error(`  - ${r.id} : ${r.licence}${r.dev ? ' (développement)' : ''}`);
  console.error('\nDérogation : ajouter « paquet@version » et son motif dans licences-exceptions.json après validation.');
}
if (echec) process.exit(1);
console.log('Aucune dépendance hors liste.');
