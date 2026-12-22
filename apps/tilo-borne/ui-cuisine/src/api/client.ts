import type {DemandeAction, ErreurApi, Planning, SaisieTacheAvance} from './types';

/** Jeton de l'écran : le même que celui de l'écran des bons (/cuisine). */
export const CLE_JETON = 'tilo-kds-jeton';
/** Au-delà, le serveur est considéré comme injoignable. */
const DELAI_MS = 10_000;

/** Erreur renvoyée par l'API (code stable et message en français). */
export class ErreurPlanning extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.code = code;
  }

  /** La demande a pu se perdre : elle est renvoyée telle quelle (le serveur l'exécute une fois). */
  get aRenvoyer(): boolean {
    return this.code === 'RESEAU' || this.code === 'INDISPONIBLE';
  }
}

/**
 * Lit le jeton du fragment `#jeton=` (jamais envoyé au serveur), puis l'efface de l'adresse.
 * L'onglet garde son écran ; le stockage local le retrouve après un redémarrage de la tablette, le
 * jeton n'étant remis qu'une fois. Un écran perdu se révoque.
 */
export function lireJeton(fenetre: Window = window): string | null {
  const jeton = new URLSearchParams(fenetre.location.hash.replace(/^#/, '')).get('jeton');
  if (jeton) {
    fenetre.sessionStorage.setItem(CLE_JETON, jeton);
    fenetre.localStorage.setItem(CLE_JETON, jeton);
    fenetre.history.replaceState(null, '', fenetre.location.pathname + fenetre.location.search);
    return jeton;
  }
  return fenetre.sessionStorage.getItem(CLE_JETON) ?? fenetre.localStorage.getItem(CLE_JETON);
}

/** Toute action rend le planning à jour. */
export interface ClientPlanning {
  /** Partie publique du jeton : distingue les écrans ouverts sur une même tablette. */
  ecran: string;
  lire: () => Promise<Planning>;
  agir: (tache: string, demande: DemandeAction) => Promise<Planning>;
  ajouterAvance: (saisie: SaisieTacheAvance) => Promise<Planning>;
  retirerAvance: (id: string) => Promise<Planning>;
}

export function creerClient(jeton: string | null, transport: typeof fetch = fetch): ClientPlanning {
  async function appel(methode: 'GET' | 'POST', chemin: string, corps?: unknown): Promise<Planning> {
    if (!jeton) {
      throw new ErreurPlanning('JETON', 'Écran non reconnu : ouvrez l’adresse remise à son enregistrement.');
    }
    let reponse: Response;
    try {
      reponse = await transport(chemin, {
        method: methode,
        headers: {
          Authorization: `Bearer ${jeton}`,
          ...(corps === undefined ? {} : {'Content-Type': 'application/json'}),
        },
        body: corps === undefined ? undefined : JSON.stringify(corps),
        cache: 'no-store',
        signal: AbortSignal.timeout(DELAI_MS),
      });
      if (reponse.ok) return (await reponse.json()) as Planning;
    } catch {
      throw new ErreurPlanning('RESEAU', 'Serveur injoignable.');
    }
    let e: ErreurApi = {code: 'INDISPONIBLE', message: 'Service momentanément indisponible.'};
    try {
      e = (await reponse.json()) as ErreurApi;
    } catch {
      // Corps non JSON : erreur de serveur ou de relais, message générique ; une saisie refusée
      // avant l'API (4xx) ne doit pas être renvoyée sans fin.
      if (reponse.status < 500) e = {code: 'REFUS', message: `Demande refusée (${reponse.status}).`};
    }
    throw new ErreurPlanning(e.code, e.message);
  }

  return {
    ecran: jeton?.split('_').slice(0, 3).join('_') ?? '',
    lire: () => appel('GET', '/api/cuisine/planning'),
    agir: (tache, demande) => appel('POST', `/api/cuisine/taches/${encodeURIComponent(tache)}`, demande),
    ajouterAvance: (saisie) => appel('POST', '/api/cuisine/taches-avance', saisie),
    retirerAvance: (id) => appel('POST', `/api/cuisine/taches-avance/${encodeURIComponent(id)}/retrait`),
  };
}

export function clientNavigateur(): ClientPlanning {
  return creerClient(lireJeton());
}
