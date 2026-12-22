import type {Carte, Commande, Demande, ErreurApi, LigneDemandee, NatureDemande, PanierCalcule, VueBorne} from './types';

/** Clé de stockage local du jeton de la borne (une borne = une table, ADR 0005). */
export const CLE_JETON = 'tilo-borne-jeton';

/** Erreur renvoyée par l'API (code stable et message en français destiné au client). */
export class ErreurBorne extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.code = code;
  }
}

/**
 * Lit le jeton du fragment `#jeton=` (jamais envoyé au serveur dans l'URL ni dans le Referer),
 * le conserve en stockage local et efface le fragment de la barre d'adresse.
 */
export function lireJeton(fenetre: Window = window): string | null {
  const fragment = fenetre.location.hash.replace(/^#/, '');
  const jeton = new URLSearchParams(fragment).get('jeton');
  if (jeton) {
    fenetre.localStorage.setItem(CLE_JETON, jeton);
    fenetre.history.replaceState(null, '', fenetre.location.pathname + fenetre.location.search);
    return jeton;
  }
  return fenetre.localStorage.getItem(CLE_JETON);
}

export interface ClientBorne {
  borne: () => Promise<VueBorne>;
  carte: () => Promise<Carte>;
  calculer: (lignes: LigneDemandee[]) => Promise<PanierCalcule>;
  /** `cle` : UUID propre au panier ; un renvoi avec la même clé rend la commande déjà reçue. */
  commander: (lignes: LigneDemandee[], cle: string) => Promise<Commande>;
  commandes: () => Promise<Commande[]>;
  demander: (nature: NatureDemande) => Promise<Demande>;
}

/** Client HTTP de l'API de la borne ; `jeton` est envoyé en `Authorization: Bearer`. */
export function creerClient(jeton: string | null, transport: typeof fetch = fetch): ClientBorne {
  async function appel<T>(chemin: string, corps?: unknown): Promise<T> {
    if (!jeton) {
      throw new ErreurBorne('JETON', 'Borne non reconnue : scannez le QR code posé sur la table.');
    }
    let reponse: Response;
    try {
      reponse = await transport(chemin, {
        method: corps === undefined ? 'GET' : 'POST',
        headers: {
          Authorization: `Bearer ${jeton}`,
          ...(corps === undefined ? {} : {'Content-Type': 'application/json'}),
        },
        body: corps === undefined ? undefined : JSON.stringify(corps),
        cache: 'no-store',
      });
    } catch {
      throw new ErreurBorne('RESEAU', 'Connexion perdue : réessayez dans un instant.');
    }
    if (!reponse.ok) {
      let e: ErreurApi = {code: 'INDISPONIBLE', message: 'Service momentanément indisponible : appelez le personnel.'};
      try {
        e = (await reponse.json()) as ErreurApi;
      } catch {
        // Corps non JSON : message générique conservé.
      }
      throw new ErreurBorne(e.code, e.message);
    }
    return (await reponse.json()) as T;
  }

  return {
    borne: () => appel<VueBorne>('/api/borne'),
    carte: () => appel<Carte>('/api/carte'),
    calculer: (lignes) => appel<PanierCalcule>('/api/panier', {lignes}),
    commander: (lignes, cle) => appel<Commande>('/api/commandes', {lignes, cle}),
    commandes: () => appel<Commande[]>('/api/commandes'),
    demander: (nature) => appel<Demande>('/api/demandes', {nature}),
  };
}

/** Client du navigateur : jeton lu dans l'URL ou le stockage local. */
export function clientNavigateur(): ClientBorne {
  return creerClient(lireJeton());
}
