/**
 * Contrat JSON de l'API de la borne (apps/tilo-borne/src/api.rs, types de tilo-api-types).
 * Montants en centimes entiers et quantités en millièmes, calculés par Rust ; la PWA les affiche.
 */

export interface VueBorne {
  borne_id: string;
  etablissement: string;
  table: string;
  libelle: string;
  mention: string;
  mention_allergenes: string;
}

export interface CategorieCarte {
  code: string;
  libelle: string;
  ordre: number;
}

export interface ArticleCarte {
  code: string;
  libelle: string;
  categorie: string;
  /** Prix facturé pour une unité, promotions comprises. */
  pu_ttc: number;
  /** Prix plus avantageux à partir d'une quantité ; absent s'il n'y en a pas. */
  prix_par_quantite?: {quantite_min_milli: number; total_ttc: number}[];
  prix_barre: number | null;
  taux_bp: number | null;
}

export interface Carte {
  jeu_hash: string;
  categories: CategorieCarte[];
  articles: ArticleCarte[];
  mention_allergenes: string;
}

export interface LigneDemandee {
  code_article: string;
  quantite_milli: number;
}

export interface LigneCommande {
  code_article: string;
  libelle: string;
  quantite_milli: number;
  pu_ttc: number;
  total_ttc: number;
  taux_bp: number | null;
}

export interface PanierCalcule {
  lignes: LigneCommande[];
  total_ht: number;
  total_tva: number;
  total_ttc: number;
  jeu_hash: string;
  mention: string;
}

export type EtatCommande = 'RECUE' | 'PRISE_EN_CHARGE' | 'EN_PREPARATION' | 'SERVIE' | 'ENCAISSEE' | 'ANNULEE';

export interface Commande {
  commande_id: string;
  numero: number;
  etablissement: string;
  table: string;
  borne_id: string;
  lignes: LigneCommande[];
  total_ttc: number;
  jeu_hash: string;
  recue_le: string;
  etat: EtatCommande;
  ticket?: {source_id: string; seq: number; numero: string; hash: string} | null;
}

export type NatureDemande = 'APPEL_SERVEUR' | 'ADDITION';

export interface Demande {
  demande_id: number;
  etablissement: string;
  table: string;
  nature: NatureDemande;
  emise_le: string;
}

export interface ErreurApi {
  code: string;
  message: string;
}
