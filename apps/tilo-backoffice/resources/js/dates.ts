/** Jour `AAAA-MM-JJ` → `JJ/MM/AAAA`. */
export function jourFr(jour: string): string {
  return jour.split('-').reverse().join('/');
}

/** Instant RFC 3339 → heure du navigateur, en français (affichage seulement). */
export function instantFr(instant: string): string {
  const d = new Date(instant);
  return Number.isNaN(d.getTime()) ? instant : d.toLocaleString('fr-FR', {dateStyle: 'short', timeStyle: 'short'});
}

/** Instant RFC 3339 → valeur d'un champ `datetime-local`. */
export function versLocal(instant: string | null): string {
  if (!instant) return '';
  const d = new Date(instant);
  if (Number.isNaN(d.getTime())) return '';
  const p = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}`;
}
