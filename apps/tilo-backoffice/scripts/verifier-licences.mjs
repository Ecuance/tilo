#!/usr/bin/env node
// Contrôle des licences des dépendances npm du back-office Tilo (ADR 0004, décision 9) ;
// même script que apps/tilo-poste/ui.
//
// - Inventaire : `npm query "*"` (outil intégré à npm : aucune dépendance supplémentaire, donc
//   aucune licence ni vulnérabilité de plus à contrôler) ; dépendances de développement
//   comprises, ou --production pour ne garder que ce qui est livré dans l'application.
// - Liste blanche : lue dans deny.toml à la racine du dépôt (même politique que cargo-deny),
//   complétée par licences-exceptions.json (dérogations nominatives validées, avec motif).
// - Expressions SPDX : « A OR B » acceptée si l'une est autorisée, « A AND B » si toutes le sont.
// - Sortie non nulle si une dépendance est hors liste ou sans licence déclarée.
import {execSync} from 'node:child_process';
import {existsSync, readFileSync} from 'node:fs';
import {dirname, join} from 'node:path';
import {fileURLToPath} from 'node:url';

const ui = join(dirname(fileURLToPath(import.meta.url)), '..');
const denyToml = join(ui, '..', '..', 'deny.toml');
const production = process.argv.includes('--production');

function listeBlanche() {
  const texte = readFileSync(denyToml, 'utf8');
  const bloc = /\[licenses\][\s\S]*?allow\s*=\s*\[([\s\S]*?)\]/.exec(texte);
  if (!bloc) throw new Error('liste allow introuvable dans deny.toml');
  return new Set([...bloc[1].matchAll(/"([^"]+)"/g)].map((m) => m[1]));
}

function exceptions() {
  const f = join(ui, 'licences-exceptions.json');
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
  if (typeof p.license === 'string') return p.license;
  if (p.license && typeof p.license.type === 'string') return p.license.type;
  if (Array.isArray(p.licenses)) return p.licenses.map((l) => l.type ?? l).join(' OR ');
  return '';
}

const permis = listeBlanche();
const derogations = exceptions();
// Sous Windows, npm est un script .cmd : commande passée au shell, sélecteur constant.
const sortie = execSync(production ? 'npm query .prod' : 'npm query "*"', {
  cwd: ui,
  encoding: 'utf8',
  maxBuffer: 64 * 1024 * 1024,
});
const paquets = JSON.parse(sortie).filter((p) => p.location && p.location !== '' && !p.private);

const vus = new Set();
const refus = [];
for (const p of paquets) {
  const id = `${p.name}@${p.version}`;
  if (vus.has(id)) continue;
  vus.add(id);
  if (derogations[id] || derogations[p.name]) continue;
  const licence = licenceDe(p);
  if (!licence || !autorisee(licence, permis)) refus.push({id, licence: licence || '(aucune)', dev: Boolean(p.dev)});
}

console.log(
  `Licences npm : ${vus.size} paquet(s) contrôlé(s)${production ? ' (production)' : ' (production et développement)'}.`,
);
console.log(`Liste blanche (deny.toml) : ${[...permis].join(', ')}`);
if (refus.length > 0) {
  console.error(`\n${refus.length} dépendance(s) hors liste blanche (à valider ou à remplacer) :`);
  for (const r of refus) console.error(`  - ${r.id} : ${r.licence}${r.dev ? ' (développement)' : ''}`);
  console.error('\nDérogation : ajouter « paquet@version » et son motif dans licences-exceptions.json après validation.');
  process.exit(1);
}
console.log('Aucune dépendance hors liste.');
