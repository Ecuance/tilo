/**
 * Formatage À L'AFFICHAGE SEULEMENT des valeurs calculées par Rust (ADR 0004, décision 1).
 *
 * Aucune fonction de ce module ne calcule un montant : les centimes reçus du contrat IPC sont
 * convertis en texte par manipulation de chaînes (jamais de division ni de nombre flottant).
 * La saisie de l'opérateur est convertie en entier de centièmes par analyse de chaîne, puis
 * transmise à Rust qui la valide.
 */

const ESPACE_FINE = String.fromCodePoint(0x202f);
const ESPACE_INSECABLE = String.fromCodePoint(0xa0);

function verifierEntier(valeur: number, nom: string): void {
  if (!Number.isSafeInteger(valeur)) {
    throw new RangeError(`${nom} doit être un entier sûr (reçu : ${String(valeur)})`);
  }
}

function grouperMilliers(chiffres: string): string {
  return chiffres.replace(/\B(?=(\d{3})+(?!\d))/g, ESPACE_FINE);
}

/** 123456 -> « 1 234,56 € » ; -5 -> « -0,05 € ». */
export function formaterCentimes(centimes: number): string {
  verifierEntier(centimes, 'montant');
  const negatif = centimes < 0;
  const chiffres = String(centimes).replace('-', '').padStart(3, '0');
  const euros = grouperMilliers(chiffres.slice(0, -2));
  const cts = chiffres.slice(-2);
  return `${negatif ? '-' : ''}${euros},${cts}${ESPACE_INSECABLE}€`;
}

/** Points de base -> pourcentage : 550 -> « 5,5 % », 2000 -> « 20 % ». */
export function formaterTaux(pointsDeBase: number): string {
  verifierEntier(pointsDeBase, 'taux');
  const chiffres = String(pointsDeBase).padStart(3, '0');
  const entier = chiffres.slice(0, -2);
  const decimales = chiffres.slice(-2).replace(/0+$/, '');
  return `${entier}${decimales ? ',' + decimales : ''}${ESPACE_INSECABLE}%`;
}

/** Millièmes -> quantité : 1000 -> « 1 », 1500 -> « 1,5 », -2000 -> « -2 ». */
export function formaterQuantite(milliemes: number): string {
  verifierEntier(milliemes, 'quantité');
  const negatif = milliemes < 0;
  const chiffres = String(milliemes).replace('-', '').padStart(4, '0');
  const entier = grouperMilliers(chiffres.slice(0, -3));
  const decimales = chiffres.slice(-3).replace(/0+$/, '');
  return `${negatif ? '-' : ''}${entier}${decimales ? ',' + decimales : ''}`;
}

/**
 * Analyse une saisie décimale (deux chiffres après la virgule au plus) et renvoie l'entier
 * en centièmes : « 12,5 » -> 1250. Sert pour les montants (centimes) et les pourcentages
 * (points de base). Renvoie `null` si la saisie est invalide.
 */
export function analyserCentiemes(saisie: string): number | null {
  // \s couvre aussi les espaces insécables (U+00A0, U+202F).
  const s = saisie.replace(/[\s€%]/g, '');
  const m = /^(\d{1,13})(?:[.,](\d{0,2}))?$/.exec(s);
  if (!m) return null;
  const entier = m[1] ?? '0';
  const decimales = (m[2] ?? '').padEnd(2, '0');
  const valeur = Number.parseInt(entier + decimales, 10);
  return Number.isSafeInteger(valeur) ? valeur : null;
}

/**
 * Analyse une saisie de quantité (trois chiffres après la virgule au plus) et renvoie l'entier
 * en millièmes : « 1,5 » -> 1500. Renvoie `null` si la saisie est invalide.
 */
export function analyserMilliemes(saisie: string): number | null {
  const s = saisie.replace(/\s/g, '');
  const m = /^(\d{1,12})(?:[.,](\d{0,3}))?$/.exec(s);
  if (!m) return null;
  const valeur = Number.parseInt((m[1] ?? '0') + (m[2] ?? '').padEnd(3, '0'), 10);
  return Number.isSafeInteger(valeur) ? valeur : null;
}

/** Journée commerciale `AAAA-MM-JJ` -> « JJ/MM/AAAA » (manipulation de chaîne). */
export function formaterDateMetier(date: string): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date);
  return m ? `${m[3]}/${m[2]}/${m[1]}` : date;
}

/** Horodatage RFC 3339 -> date et heure locales en français. */
export function formaterHorodatage(rfc3339: string): string {
  const d = new Date(rfc3339);
  if (Number.isNaN(d.getTime())) return rfc3339;
  return new Intl.DateTimeFormat('fr-FR', {dateStyle: 'short', timeStyle: 'medium'}).format(d);
}
