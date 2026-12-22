/**
 * Contrat IPC du poste (VERSION_CONTRAT = 2) : les types viennent EXCLUSIVEMENT de Rust
 * (src/ipc/genere/, générés par ts-rs depuis tilo-poste-noyau et src-tauri/src/contrat.rs ;
 * test Rust types_typescript_a_jour). Ce module n'ajoute que des aides d'affichage : aucun
 * calcul de montant, de taux ni de total (ADR 0004, décision 1).
 */
import type {ErreurIpc} from './genere/ErreurIpc';

export type {AutorisationDto} from './genere/AutorisationDto';
export type {ComptageDto} from './genere/ComptageDto';
export type {CoupureDto} from './genere/CoupureDto';
export type {ErreurIpc} from './genere/ErreurIpc';
export type {EtatPoste} from './genere/EtatPoste';
export type {FiltreTicketsDto} from './genere/FiltreTicketsDto';
export type {MotifTiroirDto} from './genere/MotifTiroirDto';
export type {MotifVerrouillageDto} from './genere/MotifVerrouillageDto';
export type {VueFichierSauvegarde} from './genere/VueFichierSauvegarde';
export type {VueHeureCorrigee} from './genere/VueHeureCorrigee';
export type {VueSauvegarde} from './genere/VueSauvegarde';
export type {VueVerificationIntegrite} from './genere/VueVerificationIntegrite';
export type {PageTickets} from './genere/PageTickets';
export type {LigneRetourDto} from './genere/LigneRetourDto';
export type {NatureMouvementDto} from './genere/NatureMouvementDto';
export type {ReglementDto} from './genere/ReglementDto';
export type {RemiseDto} from './genere/RemiseDto';
export type {Reponse} from './genere/Reponse';
export type {ReponsePoste} from './genere/ReponsePoste';
export type {Requete} from './genere/Requete';
export type {RequetePoste} from './genere/RequetePoste';
export type {TypeRemiseDto} from './genere/TypeRemiseDto';
export type {VueArticleGrille} from './genere/VueArticleGrille';
export type {VueCloture} from './genere/VueCloture';
export type {VueComptage} from './genere/VueComptage';
export type {VueCommandeTable} from './genere/VueCommandeTable';
export type {VueCommandesTable} from './genere/VueCommandesTable';
export type {VueCommandeRetrait} from './genere/VueCommandeRetrait';
export type {VueCommandesRetrait} from './genere/VueCommandesRetrait';
export type {VueDemandeTable} from './genere/VueDemandeTable';
export type {VueLigneCommandeTable} from './genere/VueLigneCommandeTable';
export type {VueDemarrage} from './genere/VueDemarrage';
export type {VueSourceFigee} from './genere/VueSourceFigee';
export type {VueEvaluationReglements} from './genere/VueEvaluationReglements';
export type {VueEspecesX} from './genere/VueEspecesX';
export type {VueFermeture} from './genere/VueFermeture';
export type {VueGrille} from './genere/VueGrille';
export type {VueImpression} from './genere/VueImpression';
export type {VueInfosPoste} from './genere/VueInfosPoste';
export type {VueMoyen} from './genere/VueMoyen';
export type {VueMoyenX} from './genere/VueMoyenX';
export type {VueNatureX} from './genere/VueNatureX';
export type {VueOperateur} from './genere/VueOperateur';
export type {VueOperateurConnu} from './genere/VueOperateurConnu';
export type {VuePanier} from './genere/VuePanier';
export type {VuePanierAttente} from './genere/VuePanierAttente';
export type {VueSoldeAvoir} from './genere/VueSoldeAvoir';
export type {VueRapportX} from './genere/VueRapportX';
export type {VueSession} from './genere/VueSession';
export type {VueTicket} from './genere/VueTicket';
export type {VueTicketResume} from './genere/VueTicketResume';
export type {VueTva} from './genere/VueTva';
export type {VueEvaluationRetour} from './genere/VueEvaluationRetour';
export type {VueLigneRetournable} from './genere/VueLigneRetournable';
export type {VueResumeTicket} from './genere/VueResumeTicket';
export type {VueTiroir} from './genere/VueTiroir';
export type {ActionTpe} from './genere/ActionTpe';
export type {StatutPaiementCarte} from './genere/StatutPaiementCarte';
export type {VuePaiementCarte} from './genere/VuePaiementCarte';
export type {VueTentativeCarte} from './genere/VueTentativeCarte';
export type {VueTerminal} from './genere/VueTerminal';
export type {VueTpe} from './genere/VueTpe';
export type {ModePartageDto} from './genere/ModePartageDto';
export type {PartScissionDto} from './genere/PartScissionDto';
export type {VueBon} from './genere/VueBon';
export type {VueCouvertLigne} from './genere/VueCouvertLigne';
export type {VueEnvoi} from './genere/VueEnvoi';
export type {VueEvenementService} from './genere/VueEvenementService';
export type {VueLigneBon} from './genere/VueLigneBon';
export type {VuePartage} from './genere/VuePartage';
export type {VuePlanSalle} from './genere/VuePlanSalle';
export type {VueTable} from './genere/VueTable';
export type {VueTableOuverte} from './genere/VueTableOuverte';
export type {VueTableSalle} from './genere/VueTableSalle';
export type {VueZone} from './genere/VueZone';

export const VERSION_CONTRAT = 2;

/** Marquage du mode formation (CLAUDE.md règle 4), renvoyé par Rust dans `marquages`. */
export const MARQUAGE_FORMATION = 'FORMATION';

/** Données d'une variante de réponse `{type, donnees}`. */
export type DonneesDe<R extends {type: string}, K extends R['type']> =
  Extract<R, {type: K}> extends {donnees: infer D} ? D : null;

/** Extrait les données d'une réponse en vérifiant sa variante. */
export function extraire<R extends {type: string}, K extends R['type']>(reponse: R, type: K): DonneesDe<R, K> {
  if (reponse.type !== type) {
    const erreur: ErreurIpc = {
      code: 'REPONSE_INATTENDUE',
      message: `Réponse « ${reponse.type} » reçue au lieu de « ${type} ».`,
    };
    throw erreur;
  }
  return ('donnees' in reponse ? reponse.donnees : null) as DonneesDe<R, K>;
}

/** Titres français des codes d'erreur stables (noyau et application). */
export const TITRES_ERREURS: Record<string, string> = {
  BASE_ALTEREE: 'Base fiscale altérée',
  STOCKAGE: 'Erreur du stockage local',
  REFUS_FISCAL: 'Refus fiscal',
  JET: 'Journal des événements refusé',
  REFUS_METIER: 'Opération refusée',
  DONNEE: 'Donnée incohérente',
  NON_CONNECTE: 'Aucun opérateur connecté',
  AUTHENTIFICATION_REFUSEE: 'Identifiant ou code PIN refusé',
  COMPTE_VERROUILLE: 'Compte verrouillé après plusieurs échecs',
  HABILITATION: 'Habilitation insuffisante',
  SESSION_REQUISE: 'Session de caisse requise',
  PANIER_VIDE: 'Panier vide',
  INTERDIT: 'Opération interdite',
  DOCUMENT_INCONNU: 'Document introuvable',
  RECONSTRUCTION_IMPOSSIBLE: "Ticket d'origine non reconstructible",
  CATALOGUE: 'Article inconnu',
  HORLOGE: 'Horloge indisponible',
  HORLOGE_RECULEE: "Horloge reculée : caisse bloquée jusqu'à la remise à l'heure",
  CONFIGURATION: 'Configuration invalide',
  BLOQUE: 'Poste bloqué : redémarrage requis',
  VERROU: 'Erreur interne',
  PERIPHERIQUE: 'Périphérique en erreur',
  REPERTOIRE: 'Répertoire de données inaccessible',
  CLES: 'Clés de signature indisponibles',
  VERSION: 'Version logicielle indéterminée',
  SOURCE_FIGEE: 'Numérotation figée après une restauration',
  COMPOSANTS_DEVELOPPEMENT: "Poste non prêt pour l'exploitation",
  SAUVEGARDE: 'Sauvegarde ou restauration refusée',
  SYNCHRONISATION: 'Envoi au serveur en échec',
  PLANCHER_INCONNU: 'Dernier numéro transmis au serveur inconnu',
  SAUVEGARDE_ABSENTE: 'Aucune sauvegarde disponible',
  REPONSE_INATTENDUE: 'Réponse inattendue',
  INATTENDUE: 'Erreur inattendue',
};

export function estErreurIpc(e: unknown): e is ErreurIpc {
  return (
    typeof e === 'object' &&
    e !== null &&
    typeof (e as {code?: unknown}).code === 'string' &&
    typeof (e as {message?: unknown}).message === 'string'
  );
}

/** Toute erreur reçue d'une commande, sous la forme typée `{code, message}`. */
export function versErreur(e: unknown): ErreurIpc {
  if (estErreurIpc(e)) return e;
  if (e instanceof Error) return {code: 'INATTENDUE', message: e.message};
  return {code: 'INATTENDUE', message: String(e)};
}

/** Titre français d'un code d'erreur. */
export function titreErreur(code: string): string {
  return TITRES_ERREURS[code] ?? 'Opération refusée';
}

export const LIBELLES_NATURES: Record<string, string> = {
  VENTE: 'Vente',
  ANNULATION: 'Annulation',
  RETOUR: 'Retour',
};

export const LIBELLES_NIVEAUX: Record<string, string> = {
  J: 'Clôture journalière (Z)',
  M: 'Clôture mensuelle',
  A: "Clôture d'exercice",
};

/** Régimes de consommation (codes renvoyés par Rust, CAT § 7.1). */
export const LIBELLES_REGIMES: Record<string, string> = {
  SUR_PLACE: 'Sur place',
  A_EMPORTER: 'À emporter',
  LIVRAISON: 'Livraison',
  SANS_OBJET: 'Sans objet',
};

/** Natures d'impression (enregistrement IMPRESSION). */
export const LIBELLES_IMPRESSIONS: Record<string, string> = {
  ORIGINAL: 'Original imprimé',
  DUPLICATA: 'Duplicata imprimé',
  ECHEC_IMPRESSION: "Échec d'impression tracé",
};

/** Motifs d'ouverture du tiroir sans vente (liste fermée du JET TIROIR_SANS_VENTE). */
export const LIBELLES_MOTIFS_TIROIR: Record<string, string> = {
  MONNAIE: 'Faire de la monnaie',
  CONTROLE: 'Contrôle du tiroir',
  FOND: 'Fond de caisse',
  AUTRE: 'Autre motif',
};

/** Moyen qui émet un bon d'avoir en remboursement d'un retour (F-COR-03). */
export const MOYEN_AVOIR_EMIS = 'AVOIR_EMIS';
/** Moyen qui utilise un bon d'avoir en paiement (référence : numéro du ticket de retour, F-PAI-08). */
export const MOYEN_AVOIR_UTILISE = 'AVOIR_UTILISE';

/** Moyens proposés en paiement d'une vente (un bon s'émet seulement sur un retour). */
export function moyensPaiement<M extends {code: string}>(moyens: M[]): M[] {
  return moyens.filter((m) => m.code !== MOYEN_AVOIR_EMIS && m.code !== MOYEN_AVOIR_UTILISE);
}

/** Moyens proposés en remboursement d'un retour (un bon déjà émis ne rembourse pas). */
export function moyensRemboursement<M extends {code: string}>(moyens: M[]): M[] {
  return moyens.filter((m) => m.code !== MOYEN_AVOIR_UTILISE);
}

/** Libellé d'un moyen de paiement à partir des moyens renvoyés par Rust. */
export function libelleMoyen(moyens: {code: string; libelle: string}[], code: string): string {
  return moyens.find((m) => m.code === code)?.libelle ?? code;
}
