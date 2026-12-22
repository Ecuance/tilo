/** Données partagées par toutes les pages. */
export interface Partage {
  [cle: string]: unknown;
  nom: string;
  /** Paiements simulés : jamais en production. */
  simulation: boolean;
  /** Commandes passées dans ce navigateur, la plus récente d'abord. */
  commandes: string[];
}

/** Ligne calculée et formatée par Rust. */
export interface Ligne {
  code: string;
  libelle: string;
  quantite: string;
  prix: string;
  total: string;
  /** Le total de la ligne comprend une promotion. */
  promotion: boolean;
}

/** Panier calculé et formaté par Rust. */
export interface VuePanier {
  lignes: Ligne[];
  nombre: string;
  total: string;
  tva: string;
  jeu_hash: string;
  mention: string;
}
