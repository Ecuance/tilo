// Cérémonies WebAuthn côté navigateur : les options viennent de Rust (JSON WebAuthn niveau 3),
// la réponse est renvoyée telle quelle (toJSON) et vérifiée en Rust (ES384 préférée, ES256 tolérée : D-REF-06).
// Aucune décision de sécurité n'est prise ici.

type JsonOptions = Record<string, unknown>;

interface PkcStatique {
  parseCreationOptionsFromJSON(options: JsonOptions): CredentialCreationOptions['publicKey'];
  parseRequestOptionsFromJSON(options: JsonOptions): CredentialRequestOptions['publicKey'];
}

interface IdentifiantJson {
  toJSON(): unknown;
}

/** Vrai si le navigateur sait sérialiser les options et réponses WebAuthn en JSON. */
export function webauthnDisponible(): boolean {
  const pkc = (globalThis as unknown as {PublicKeyCredential?: Partial<PkcStatique>}).PublicKeyCredential;
  return typeof pkc?.parseCreationOptionsFromJSON === 'function' && typeof pkc.parseRequestOptionsFromJSON === 'function';
}

function pkc(): PkcStatique {
  return (globalThis as unknown as {PublicKeyCredential: PkcStatique}).PublicKeyCredential;
}

/** Enrôlement : rend la réponse sérialisée (chaîne JSON) à envoyer dans le champ `reponse`. */
export async function inscrire(options: JsonOptions): Promise<string> {
  const publicKey = pkc().parseCreationOptionsFromJSON(options);
  const cle = (await navigator.credentials.create({publicKey})) as unknown as IdentifiantJson | null;
  if (!cle) throw new Error('Enrôlement annulé.');
  return JSON.stringify(cle.toJSON());
}

/** Authentification : rend l'assertion sérialisée (chaîne JSON). */
export async function authentifier(options: JsonOptions): Promise<string> {
  const publicKey = pkc().parseRequestOptionsFromJSON(options);
  const cle = (await navigator.credentials.get({publicKey})) as unknown as IdentifiantJson | null;
  if (!cle) throw new Error('Authentification annulée.');
  return JSON.stringify(cle.toJSON());
}

/** Instant saisi dans un champ `datetime-local` → RFC 3339 UTC (vide : null). */
export function versIso(local: string): string | null {
  if (!local) return null;
  const d = new Date(local);
  return Number.isNaN(d.getTime()) ? null : d.toISOString();
}
