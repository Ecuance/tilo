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
  auth: {compte: Compte | null; peut_gerer_catalogue: boolean; second_facteur: boolean};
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

export interface VueResume {
  source_id: string;
  seq: number;
  numero: string;
  date_metier: string | null;
  horodatage: string | null;
  empreinte: string;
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
  prix: {liste: string; debut: string; fin: string | null; palier: string; montant: string}[];
}

export interface ListeProps {
  elements: VueResume[];
  total: number;
  page: number;
  par_page: number;
  source: string | null;
}
