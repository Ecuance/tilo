// Modèles d'affichage reçus de Rust (src/services/*.rs) : montants déjà formatés, jamais
// recalculés côté navigateur (ADR 0004 § 1).

export interface Compte {
  id: number;
  identifiant: string;
  nom: string;
  role: string;
  actif: boolean;
}

export interface Partage {
  auth: {compte: Compte | null; peut_gerer_catalogue: boolean; second_facteur: boolean; verification?: 'VERIFIER' | 'ENROLER' | null; droits?: string[]};
  [cle: string]: unknown;
}

export interface VueTaux {
  taux_bp: number;
  taux: string;
  base_ht: string;
  tva: string;
  ttc: string;
}

export interface VueJour {
  date: string;
  nb_tickets: number;
  ht: string;
  tva: string;
  ttc: string;
  ttc_centimes: number;
  taux: VueTaux[];
}

export interface VueTableau {
  jours: VueJour[];
  taux: VueTaux[];
  ht: string;
  tva: string;
  ttc: string;
  nb_tickets: number;
  nb_formation: number;
}

export interface VueSignature {
  algorithme: string;
  cle: string;
  role: string;
}

export interface VueEnregistrement {
  source_id: string;
  seq: number;
  type_enr: string;
  numero: string;
  empreinte: string;
  precedent: string;
  politique: string;
  signatures: VueSignature[];
  canon: unknown;
}

export interface VueMontants {
  ht: string;
  tva: string;
  ttc: string;
}

export interface VueTicket {
  mode: string;
  nature: string;
  correction: string | null;
  etablissement: string;
  poste: string;
  operateur: string | null;
  date_metier: string;
  horodatage: string;
  lignes: {
    num: number;
    code: string;
    libelle: string;
    quantite: string;
    pu: string;
    remise: string | null;
    taux: string | null;
    net_ttc: string;
  }[];
  tva: VueTaux[];
  totaux: VueMontants;
  reglements: {moyen: string; montant: string; rendu: string | null}[];
  hors_ligne: boolean;
  version_logicielle: string;
}

export interface VueCloture {
  mode: string;
  niveau: string;
  perimetre: string;
  numero_niveau: number;
  date_debut: string;
  date_fin: string;
  horodatage: string;
  nb_tickets: number | null;
  ca: VueMontants;
  tva: VueTaux[];
  gt_periode: VueMontants;
  perpetuel: VueMontants;
  version_logicielle: string;
}

export interface VueJet {
  code: string;
  gravite: string;
  source: string;
  date_metier: string;
  horodatage: string;
  operateur: string | null;
  mode: string;
  details: Record<string, unknown>;
  version_logicielle: string;
}

export interface VueArticle {
  id: string;
  code: string;
  libelle: string;
  version: number;
  effet: string;
  actif: boolean;
  /** Prochain changement programmé (AAAA-MM-JJ). */
  change_le: string | null;
  prix: {liste: string; debut: string; fin: string | null; palier: string; montant: string}[];
}

/** Filtres des listes du registre, normalisés par Rust. */
export interface Filtres {
  source: string | null;
  du: string | null;
  au: string | null;
  code: string | null;
  gravite: string | null;
  niveau: string | null;
}

export interface PageListe<T> {
  elements: T[];
  total: number;
  page: number;
  par_page: number;
  source: string | null;
  filtres: Filtres;
  tronque?: boolean;
}

export interface VueLigneTicket {
  source_id: string;
  seq: number;
  numero: string;
  date_metier: string | null;
  horodatage: string | null;
  nature: string;
  mode: string;
  ttc: string;
  empreinte: string;
}

export interface VueLigneCloture {
  source_id: string;
  seq: number;
  numero: string;
  niveau: string;
  perimetre: string;
  mode: string;
  date_debut: string;
  date_fin: string;
  ca_ttc: string;
  perpetuel_ttc: string;
  empreinte: string;
}

export interface VuePerpetuel {
  source_id: string;
  mode: string;
  numero: string;
  seq: number;
  date_fin: string;
  ht: string;
  tva: string;
  ttc: string;
}

export interface VueLigneJet {
  source_id: string;
  seq: number;
  numero: string;
  date_metier: string | null;
  horodatage: string | null;
  code: string;
  libelle: string;
  gravite: string;
  operateur: string | null;
  resume_details: string;
  empreinte: string;
}

export interface VueSource {
  source_id: string;
  nature: string;
  libelle: string;
  enrole_le: string;
  dernier_seq: number;
  dernier_recu_le: string | null;
  dernier_horodatage: string | null;
  retard_heures: number | null;
  statut: string;
  motif_blocage: string | null;
  quarantaines: number;
}

export interface VueArchive {
  source_id: string;
  seq: number;
  numero: string;
  nom: string;
  nature: string;
  mode: string;
  exercice: string;
  periode: string;
  couverture: string[];
  zip_sha512: string;
  zip_taille: number;
  jetons_tsa: number;
  retain_until: string;
  destinations: string[];
  horodatage: string;
  statut: string;
}

export interface VueExport {
  id: number;
  nom: string;
  demandeur: string;
  finalite: string;
  cree_le: string;
  sources: number;
  enregistrements: number;
  jeux: number;
  cles: number;
  /** Référence de l'enregistrement fiscal EXPORT qui atteste l'export (null : export antérieur). */
  trace: string | null;
  fichiers: string[];
}

/** Ligne de la liste des factures (montants formatés par Rust). */
export interface VueLigneFacture {
  numero: string;
  nature: string;
  date_emission: string;
  client: string;
  client_siren: string;
  ttc: string;
  lien: string | null;
}

/** Détail d'une facture (F-DOC-01, F-DOC-02). */
export interface VueFacture {
  numero: string;
  nature: string;
  date_emission: string;
  cadre: string;
  categorie: string;
  vendeur: string;
  client: string;
  tickets: string[];
  origine: string | null;
  motif: string | null;
  annulee_par: string | null;
  lignes: {num: number; libelle: string; quantite: string; taux: string; ht: string; ttc: string}[];
  tva: [string, string, string, string][];
  total_ht: string;
  total_tva: string;
  total_ttc: string;
  auteur: string;
  empreinte: string;
  avertissements: string[];
}
