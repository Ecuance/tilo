// Types de l'API du planning (apps/tilo-borne/src/planning.rs). Heures, quantités et retards
// arrivent déjà mis en forme par Rust.

export type Action = 'PRENDRE' | 'TERMINER' | 'RENDRE' | 'RETIRER' | 'REAFFECTER';

export interface Tache {
  id: string;
  /** Rang de l'état affiché, renvoyé avec l'action. */
  rang: number;
  groupe: 'MAINTENANT' | 'ENSUITE' | 'AVANCE';
  poste: string;
  libelle_poste: string;
  quantite: string;
  libelle: string;
  origine: string;
  promesse: string | null;
  debut: string | null;
  etat: 'A_FAIRE' | 'EN_COURS';
  preparateur: string | null;
  preparateur_id: string | null;
  retard: string | null;
  signal: {nature: 'ANNULEE' | 'REDUITE'; texte: string} | null;
  actions: Action[];
}

export interface Preparateur {
  id: string;
  nom: string;
}

export interface TacheAvance {
  id: string;
  libelle: string;
  quantite: string;
  libelle_poste: string;
  echeance: string;
  jours: string;
}

export interface Pilotage {
  quarts: string[];
  charge: {poste: string; libelle: string; capacite: number; quarts: {taches: number; pourcent: number}[]}[];
  taches_avance: TacheAvance[];
  postes: {code: string; libelle: string}[];
}

export interface Planning {
  heure: string;
  titre: string;
  ecran: string;
  role: 'PREPARATEUR' | 'RESPONSABLE';
  en_retard: number;
  retards_prevus: number;
  taches: Tache[];
  preparateurs: Preparateur[];
  alertes: string[];
  pilotage: Pilotage | null;
}

export interface DemandeAction {
  action: Action;
  rang: number;
  preparateur: string | null;
}

export interface SaisieTacheAvance {
  id: string;
  libelle: string;
  quantite: string;
  poste: string;
  duree_min: number | null;
  echeance: string;
  a_partir_du: string | null;
  jours: number[];
}

export interface ErreurApi {
  code: string;
  message: string;
}
