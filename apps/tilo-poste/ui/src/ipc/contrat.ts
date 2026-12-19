/**
 * Miroir TypeScript du contrat IPC Rust (src-tauri/src/contrat.rs, VERSION_CONTRAT = 1).
 *
 * PROVISOIRE : écrit à la main ; à générer depuis Rust (ADR 0004, « Typage partagé »).
 * Montants en centimes entiers, quantités en millièmes, taux en points de base : jamais de
 * calcul côté front, seulement du formatage (src/format/montant.ts).
 */

export const VERSION_CONTRAT = 1;

export type CodeErreur =
  | 'non_connecte'
  | 'pin_invalide'
  | 'droits_insuffisants'
  | 'session_absente'
  | 'session_deja_ouverte'
  | 'panier_vide'
  | 'panier_non_vide'
  | 'article_inconnu'
  | 'ligne_inconnue'
  | 'ticket_inconnu'
  | 'reglement_insuffisant'
  | 'reglement_invalide'
  | 'remise_invalide'
  | 'montant_invalide'
  | 'operation_refusee'
  | 'interne';

export interface ErreurContrat {
  code: CodeErreur;
  message: string;
}

export type ModeVue = 'reel' | 'formation';
export type RoleVue = 'caissier' | 'responsable';

export interface OperateurVue {
  id: string;
  nom: string;
  role: RoleVue;
}

export interface SessionVue {
  id: string;
  ouverteLe: string;
  fondCentimes: number;
  nbTickets: number;
  totalTtcCentimes: number;
}

export interface ArticleVue {
  id: string;
  libelle: string;
  categorie: string;
  prixTtcCentimes: number;
  tauxTvaPb: number;
}

export interface LigneVue {
  id: number;
  articleId: string;
  libelle: string;
  quantiteMilliemes: number;
  prixUnitaireCentimes: number;
  brutCentimes: number;
  remiseCentimes: number;
  montantTtcCentimes: number;
  tauxTvaPb: number;
}

export interface VentilationTvaVue {
  tauxTvaPb: number;
  htCentimes: number;
  tvaCentimes: number;
  ttcCentimes: number;
}

export interface PanierVue {
  lignes: LigneVue[];
  remiseTicketCentimes: number;
  totalHtCentimes: number;
  totalTvaCentimes: number;
  totalTtcCentimes: number;
  ventilationTva: VentilationTvaVue[];
}

export type EtatSynchro = 'en_ligne' | 'synchronisation' | 'hors_ligne' | 'erreur';

export interface SynchroVue {
  etat: EtatSynchro;
  enAttente: number;
  derniereSynchro: string | null;
  message: string;
}

export interface EtatPosteVue {
  versionContrat: number;
  versionLogicielle: string;
  etablissement: string;
  poste: string;
  mode: ModeVue;
  operateur: OperateurVue | null;
  session: SessionVue | null;
  panier: PanierVue;
  synchro: SynchroVue;
  provisoire: boolean;
}

export type MoyenPaiement = 'especes' | 'carte_bancaire' | 'cheque' | 'titre_restaurant';

export interface ReglementVue {
  moyen: MoyenPaiement;
  montantCentimes: number;
}

export type NatureTicket = 'vente' | 'annulation' | 'retour';

export interface TicketVue {
  numero: string;
  nature: NatureTicket;
  horodatage: string;
  operateur: string;
  lignes: LigneVue[];
  remiseTicketCentimes: number;
  totalHtCentimes: number;
  totalTvaCentimes: number;
  totalTtcCentimes: number;
  ventilationTva: VentilationTvaVue[];
  reglements: ReglementVue[];
  renduCentimes: number;
  referenceOrigine: string | null;
  motif: string | null;
  mentionDuplicata: string | null;
  formation: boolean;
  empreinteCourte: string | null;
}

export interface TicketResumeVue {
  numero: string;
  nature: NatureTicket;
  horodatage: string;
  totalTtcCentimes: number;
  corrige: boolean;
}

export interface EvaluationReglementsVue {
  totalDuCentimes: number;
  totalRegleCentimes: number;
  resteDuCentimes: number;
  renduCentimes: number;
  validable: boolean;
  message: string | null;
}

export type NatureMouvement = 'apport' | 'retrait' | 'ouverture_tiroir';

export interface MouvementVue {
  id: string;
  nature: NatureMouvement;
  montantCentimes: number;
  motif: string;
  horodatage: string;
}

export interface TotalMoyenVue {
  moyen: MoyenPaiement;
  montantCentimes: number;
}

export interface RapportFermetureVue {
  sessionId: string;
  fondCentimes: number;
  especesVentesCentimes: number;
  apportsCentimes: number;
  retraitsCentimes: number;
  attenduCentimes: number;
  compteCentimes: number;
  ecartCentimes: number;
  parMoyen: TotalMoyenVue[];
}

export interface ClotureZVue {
  numero: string;
  horodatage: string;
  nbVentes: number;
  nbCorrections: number;
  totalHtCentimes: number;
  totalTvaCentimes: number;
  totalTtcCentimes: number;
  ventilationTva: VentilationTvaVue[];
  parMoyen: TotalMoyenVue[];
  grandTotalPerpetuelCentimes: number;
  formation: boolean;
  empreinteCourte: string | null;
}

export type CibleRemise = {type: 'ticket'} | {type: 'ligne'; ligneId: number};
export type NatureRemise =
  | {type: 'pourcentage'; pointsDeBase: number}
  | {type: 'montant'; centimes: number}
  | {type: 'aucune'};

export interface DemandeRemise {
  cible: CibleRemise;
  nature: NatureRemise;
}

export interface DemandeReglement {
  moyen: MoyenPaiement;
  montantCentimes: number;
}

export type NatureCorrection = {type: 'annulation'} | {type: 'retour'; ligneIds: number[]};

export interface DemandeCorrection {
  numeroTicket: string;
  nature: NatureCorrection;
  motif: string;
  moyenRemboursement: MoyenPaiement;
}

export interface DemandeMouvement {
  nature: NatureMouvement;
  montantCentimes: number;
  motif: string;
}

export interface LigneComptage {
  valeurCentimes: number;
  quantite: number;
}

export const MOYENS: MoyenPaiement[] = ['especes', 'carte_bancaire', 'cheque', 'titre_restaurant'];

export const LIBELLES_MOYENS: Record<MoyenPaiement, string> = {
  especes: 'Espèces',
  carte_bancaire: 'Carte bancaire',
  cheque: 'Chèque',
  titre_restaurant: 'Titre-restaurant',
};

export const LIBELLES_NATURES: Record<NatureTicket, string> = {
  vente: 'Vente',
  annulation: 'Annulation',
  retour: 'Retour',
};

export function estErreurContrat(e: unknown): e is ErreurContrat {
  return (
    typeof e === 'object' &&
    e !== null &&
    typeof (e as {code?: unknown}).code === 'string' &&
    typeof (e as {message?: unknown}).message === 'string'
  );
}

/** Message affichable pour toute erreur reçue d'une commande. */
export function messageErreur(e: unknown): string {
  if (estErreurContrat(e)) return e.message;
  if (e instanceof Error) return e.message;
  return String(e);
}
