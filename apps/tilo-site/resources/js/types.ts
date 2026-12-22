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

/** Total refusé à l'envoi et total d'aujourd'hui, formatés par Rust. */
export interface TotalChange {
  ancien: string;
  nouveau: string;
}

/** Panier calculé et formaté par Rust. */
export interface VuePanier {
  lignes: Ligne[];
  nombre: string;
  total: string;
  tva: string;
  jeu_hash: string;
  /** Total affiché (centimes), renvoyé tel quel à l'envoi : le serveur refuse s'il a changé. */
  total_affiche: number;
  mention: string;
}
