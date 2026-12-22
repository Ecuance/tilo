import type {LigneDemandee} from './api/types';

const CLE_ENVOI = 'tilo-borne-envoi';
/** Au-delà, le client de la table a changé : l'envoi n'est plus proposé. */
const DUREE_MS = 30 * 60_000;

/** Envoi dont la réponse n'est pas connue : gardé même si la page est rechargée. */
export interface EnvoiSansReponse {
  /** Clé de la commande : un renvoi avec la même clé ne crée pas de doublon. */
  cle: string;
  lignes: LigneDemandee[];
  /** Instant de l'envoi (ms Unix). */
  le: number;
}

export function lireEnvoi(): EnvoiSansReponse | null {
  try {
    const lu = JSON.parse(window.localStorage.getItem(CLE_ENVOI) ?? 'null') as EnvoiSansReponse | null;
    return lu && Date.now() - lu.le < DUREE_MS ? lu : null;
  } catch {
    return null;
  }
}

export const retenirEnvoi = (e: EnvoiSansReponse) => window.localStorage.setItem(CLE_ENVOI, JSON.stringify(e));

export const oublierEnvoi = () => window.localStorage.removeItem(CLE_ENVOI);
