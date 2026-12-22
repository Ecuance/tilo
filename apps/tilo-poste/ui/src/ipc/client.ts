/**
 * Client IPC : deux commandes Tauri, `tilo` (requêtes du noyau) et `poste` (compléments de
 * l'application). Les fonctions ci-dessous ne font que construire des intentions typées et
 * extraire la variante de réponse attendue : aucun calcul (ADR 0004, décision 1).
 */
import {invoke, isTauri} from '@tauri-apps/api/core';

import {extraire} from './contrat';
import type {
  ActionTpe,
  AutorisationDto,
  ComptageDto,
  FiltreTicketsDto,
  LigneRetourDto,
  ModePartageDto,
  MotifTiroirDto,
  MotifVerrouillageDto,
  NatureMouvementDto,
  PartScissionDto,
  ReglementDto,
  RemiseDto,
  Reponse,
  ReponsePoste,
  Requete,
  RequetePoste,
} from './contrat';

/** Vrai si le front tourne dans l'application Tauri (et non dans un simple navigateur). */
export function dansTauri(): boolean {
  return isTauri();
}

/** Transport des deux commandes (Tauri en production, simulé dans les tests). */
export interface Transport {
  tilo(requete: Requete): Promise<Reponse>;
  poste(requete: RequetePoste): Promise<ReponsePoste>;
}

export const transportTauri: Transport = {
  tilo: (requete) => invoke<Reponse>('tilo', {requete}),
  poste: (requete) => invoke<ReponsePoste>('poste', {requete}),
};

/** Client du poste : une fonction par intention. */
export function creerClient(t: Transport) {
  const tilo = t.tilo.bind(t);
  const poste = t.poste.bind(t);
  return {
    demarrage: async () => extraire(await poste({type: 'DEMARRAGE'}), 'DEMARRAGE'),
    operateurs: async () => extraire(await poste({type: 'OPERATEURS'}), 'OPERATEURS'),
    evaluerReglements: async (reglements: ReglementDto[]) =>
      extraire(await poste({type: 'EVALUER_REGLEMENTS', reglements}), 'EVALUATION_REGLEMENTS'),
    evaluerComptage: async (comptage: ComptageDto) =>
      extraire(await poste({type: 'EVALUER_COMPTAGE', comptage}), 'COMPTAGE'),
    evaluerRetour: async (numero: string, lignes: LigneRetourDto[]) =>
      extraire(await poste({type: 'EVALUER_RETOUR', numero, lignes}), 'MONTANT'),
    tickets: async () => extraire(await poste({type: 'TICKETS'}), 'TICKETS'),
    ticket: async (numero: string) => extraire(await poste({type: 'TICKET', numero}), 'TICKET'),
    // Démarrage refusé : heure confirmée par un responsable (TECH-HORO-01, HEURE_CORRIGEE) ou
    // restauration de la dernière sauvegarde vérifiée (F-ADM-04, JET RESTAURATION) ; Rust
    // vérifie le PIN et le rôle, puis redémarre le poste.
    corrigerHeureDemarrage: async (responsable_id: string, pin: string) =>
      extraire(await poste({type: 'CORRIGER_HEURE_DEMARRAGE', responsable_id, pin}), 'DEMARRAGE'),
    restaurerSauvegarde: async (responsable_id: string, pin: string, accepte_plancher_inconnu = false) =>
      extraire(await poste({type: 'RESTAURER_SAUVEGARDE', responsable_id, pin, accepte_plancher_inconnu}), 'DEMARRAGE'),
    // Source figée ou perdue (ADR 0002) : source successeur sur accord d'un responsable, et
    // consultation en lecture seule de l'ancienne.
    ouvrirSourceSuccesseur: async (responsable_id: string, pin: string) =>
      extraire(await poste({type: 'OUVRIR_SOURCE_SUCCESSEUR', responsable_id, pin}), 'DEMARRAGE'),
    ticketsFiges: async (source: string, avant_seq: number | null = null) =>
      extraire(
        await poste({
          type: 'TICKETS_FIGES',
          source,
          filtre: {date_du: null, date_au: null, session_seq: null, avant_seq, limite: null},
        }),
        'TICKETS_FIGES',
      ),
    ticketFige: async (source: string, numero: string) =>
      extraire(await poste({type: 'TICKET_FIGE', source, numero}), 'TICKET'),
    // Envoi au serveur suspendu après un refus définitif : relance par l'opérateur (F-SYN-02).
    relancerSynchronisation: async () => extraire(await poste({type: 'RELANCER_SYNCHRONISATION'}), 'OK'),

    etat: async () => extraire(await tilo({type: 'ETAT'}), 'ETAT'),
    connexion: async (operateur_id: string, pin: string) =>
      extraire(await tilo({type: 'CONNEXION', operateur_id, pin}), 'OPERATEUR'),
    deconnexion: async () => extraire(await tilo({type: 'DECONNEXION'}), 'OK'),
    // Verrouillage sans perte du panier et changement rapide d'opérateur (F-SEC-03).
    verrouiller: async (motif: MotifVerrouillageDto) => extraire(await tilo({type: 'VERROUILLER', motif}), 'OK'),
    changerOperateur: async (operateur_id: string, pin: string) =>
      extraire(await tilo({type: 'CHANGER_OPERATEUR', operateur_id, pin}), 'OPERATEUR'),
    // Heure confirmée par un responsable quand l'horloge a reculé (TECH-HORO-01).
    corrigerHeure: async (responsable_id: string, pin: string) =>
      extraire(await tilo({type: 'CORRIGER_HEURE', responsable_id, pin}), 'HEURE_CORRIGEE'),
    // Sauvegarde vérifiée (F-ADM-04) et vérification d'intégrité (F-FIS-06) à la demande.
    sauvegarder: async () => extraire(await tilo({type: 'SAUVEGARDER'}), 'SAUVEGARDE'),
    verifierIntegrite: async () => extraire(await tilo({type: 'VERIFIER_INTEGRITE'}), 'VERIFICATION_INTEGRITE'),
    ouvrirSession: async (fond: ComptageDto) =>
      extraire(await tilo({type: 'OUVRIR_SESSION', fond}), 'SESSION'),
    panier: async () => extraire(await tilo({type: 'PANIER'}), 'PANIER'),
    ajouterLigne: async (code_article: string, quantite_milli: number) =>
      extraire(await tilo({type: 'AJOUTER_LIGNE', code_article, quantite_milli}), 'PANIER'),
    retirerLigne: async (num: number, motif: string | null = null) =>
      extraire(await tilo({type: 'RETIRER_LIGNE', num, motif}), 'PANIER'),
    remiseLigne: async (num: number, remise: RemiseDto) =>
      extraire(await tilo({type: 'REMISE_LIGNE', num, remise}), 'PANIER'),
    remiseTicket: async (remise: RemiseDto) =>
      extraire(await tilo({type: 'REMISE_TICKET', remise}), 'PANIER'),
    abandonnerPanier: async (motif: string) =>
      extraire(await tilo({type: 'ABANDONNER_PANIER', motif}), 'OK'),
    // `commande` : identifiant du panier (VuePanier.commande), une relance rend le même ticket (F-ENC-16).
    valider: async (reglements: ReglementDto[], commande: string | null = null) =>
      extraire(await tilo({type: 'VALIDER', reglements, commande}), 'TICKET'),
    // TPE intégré (F-PAI-04) : paiement, reprise, annulation ; tentatives scellées par Rust.
    tpe: async (action: ActionTpe) => extraire(await tilo({type: 'TPE', action}), 'TPE'),
    // Prix modifié à la volée (F-ENC-07) : accord d'un responsable pour un caissier.
    modifierPrix: async (num: number, pu: number, motif: string, responsable: AutorisationDto | null = null) =>
      extraire(await tilo({type: 'MODIFIER_PRIX', num, pu, motif, responsable}), 'PANIER'),
    // Paniers en attente (F-ENC-09) : non fiscaux, conservés par Rust après redémarrage.
    mettreEnAttente: async (nom: string | null = null) =>
      extraire(await tilo({type: 'METTRE_EN_ATTENTE', nom}), 'PANIERS_ATTENTE'),
    paniersAttente: async () => extraire(await tilo({type: 'PANIERS_ATTENTE'}), 'PANIERS_ATTENTE'),
    reprendrePanier: async (id: string) => extraire(await tilo({type: 'REPRENDRE_PANIER', id}), 'PANIER'),
    abandonnerAttente: async (id: string, motif: string) =>
      extraire(await tilo({type: 'ABANDONNER_ATTENTE', id, motif}), 'PANIERS_ATTENTE'),
    // Commandes à table des bornes (F-RES-12) : file relue par Rust, reprise rejouée par le catalogue.
    commandesTable: async () => extraire(await tilo({type: 'COMMANDES_TABLE'}), 'COMMANDES_TABLE'),
    reprendreCommandeTable: async (commande_id: string) =>
      extraire(await tilo({type: 'REPRENDRE_COMMANDE_TABLE', commande_id}), 'PANIER'),
    marquerCommandeTable: async (commande_id: string, etat: string) =>
      extraire(await tilo({type: 'MARQUER_COMMANDE_TABLE', commande_id, etat}), 'COMMANDES_TABLE'),
    masquerAvisTables: async () => extraire(await tilo({type: 'MASQUER_AVIS_TABLES'}), 'COMMANDES_TABLE'),
    traiterDemandeTable: async (demande_id: number) =>
      extraire(await tilo({type: 'TRAITER_DEMANDE_TABLE', demande_id}), 'COMMANDES_TABLE'),
    // Commandes du site à remettre au comptoir (F-WEB-03).
    commandesRetrait: async () => extraire(await tilo({type: 'COMMANDES_RETRAIT'}), 'COMMANDES_RETRAIT'),
    reserverRetrait: async (commande_id: string) =>
      extraire(await tilo({type: 'RESERVER_RETRAIT', commande_id}), 'COMMANDES_RETRAIT'),
    libererRetrait: async (commande_id: string) =>
      extraire(await tilo({type: 'LIBERER_RETRAIT', commande_id}), 'COMMANDES_RETRAIT'),
    encaisserRetrait: async (commande_id: string) =>
      extraire(await tilo({type: 'ENCAISSER_RETRAIT', commande_id}), 'PANIER'),
    remettreRetrait: async (commande_id: string) =>
      extraire(await tilo({type: 'REMETTRE_RETRAIT', commande_id}), 'COMMANDES_RETRAIT'),
    // Service à table (F-RES-01 à 05) : plan, tables ouvertes, envoi en préparation et partage, tout
    // calculé par Rust (bons différentiels, parts au centime).
    planSalle: async () => extraire(await tilo({type: 'PLAN_SALLE'}), 'PLAN_SALLE'),
    ouvrirTable: async (table: string, couverts: number | null = null) =>
      extraire(await tilo({type: 'OUVRIR_TABLE', table, couverts}), 'TABLE'),
    poserTable: async () => extraire(await tilo({type: 'POSER_TABLE'}), 'PLAN_SALLE'),
    envoyerPreparation: async () => extraire(await tilo({type: 'ENVOYER_PREPARATION'}), 'ENVOI'),
    transfererTable: async (de: string, vers: string) =>
      extraire(await tilo({type: 'TRANSFERER_TABLE', de, vers}), 'PLAN_SALLE'),
    fusionnerTables: async (source: string, cible: string) =>
      extraire(await tilo({type: 'FUSIONNER_TABLES', source, cible}), 'PLAN_SALLE'),
    affecterCouvert: async (num: number, couvert: number | null) =>
      extraire(await tilo({type: 'AFFECTER_COUVERT', num, couvert}), 'TABLE'),
    scinderTable: async (lignes: PartScissionDto[]) =>
      extraire(await tilo({type: 'SCINDER_TABLE', lignes}), 'TABLE'),
    calculerPartage: async (partage: ModePartageDto) =>
      extraire(await tilo({type: 'CALCULER_PARTAGE', partage}), 'PARTAGE'),
    // Solde d'un bon d'avoir, déduit des enregistrements scellés (F-PAI-08).
    soldeAvoir: async (numero: string) => extraire(await tilo({type: 'SOLDE_AVOIR', numero}), 'SOLDE_AVOIR'),
    annuler: async (numero: string, motif_code: string, motif: string | null) =>
      extraire(await tilo({type: 'ANNULER', numero, motif_code, motif}), 'TICKET'),
    retourner: async (
      numero: string,
      lignes: LigneRetourDto[],
      remboursements: ReglementDto[],
      motif_code: string,
      motif: string | null,
    ) => extraire(await tilo({type: 'RETOURNER', numero, lignes, remboursements, motif_code, motif}), 'TICKET'),
    mouvementEspeces: async (
      nature: NatureMouvementDto,
      montant: number,
      motif_code: string,
      motif: string | null,
      justificatif: string | null,
    ) => extraire(await tilo({type: 'MOUVEMENT_ESPECES', nature, montant, motif_code, motif, justificatif}), 'SESSION'),
    fermerSession: async (comptage: ComptageDto, motif_ecart: string | null) =>
      extraire(await tilo({type: 'FERMER_SESSION', comptage, motif_ecart}), 'FERMETURE'),
    clotureZ: async (cascade_mensuelle: boolean | null) =>
      extraire(await tilo({type: 'CLOTURE_Z', cascade_mensuelle}), 'CLOTURES'),
    // Duplicata : motif obligatoire ; accord d'un responsable dès le 2e (D-INA-06, JET DUPLICATA).
    duplicata: async (numero: string, motif: string, responsable: AutorisationDto | null = null) =>
      extraire(await tilo({type: 'DUPLICATA', numero, motif, responsable}), 'TICKET'),
    // Original du ticket (IMPRESSION ORIGINAL, une seule remise).
    imprimer: async (numero: string) => extraire(await tilo({type: 'IMPRIMER', numero}), 'IMPRESSION'),
    // Grille d'articles du référentiel appliqué : prix, taux, catégories et recherche en Rust.
    articles: async (categorie: string | null = null, recherche: string | null = null) =>
      extraire(await tilo({type: 'ARTICLES', categorie, recherche}), 'ARTICLES'),
    // Régime de consommation du ticket (sur place / à emporter), avant la première ligne.
    choisirRegime: async (regime: string) => extraire(await tilo({type: 'CHOISIR_REGIME', regime}), 'PANIER'),
    // Rapport X : lecture intermédiaire non fiscale, sans remise à zéro (JET RAPPORT_X).
    rapportX: async (imprimer: boolean) => extraire(await tilo({type: 'RAPPORT_X', imprimer}), 'RAPPORT_X'),
    // Clôtures scellées du mode courant, puis impression depuis leur canon (original, duplicatas).
    listeClotures: async (limite: number | null = null) =>
      extraire(await tilo({type: 'LISTE_CLOTURES', limite}), 'CLOTURES'),
    imprimerCloture: async (seq: number, motif: string | null = null, responsable: AutorisationDto | null = null) =>
      extraire(await tilo({type: 'IMPRIMER_CLOTURE', seq, motif, responsable}), 'IMPRESSION'),
    entrerFormation: async (responsable_id: string, pin: string) =>
      extraire(await tilo({type: 'ENTRER_FORMATION', responsable_id, pin}), 'ETAT'),
    sortirFormation: async () => extraire(await tilo({type: 'SORTIR_FORMATION'}), 'ETAT'),

    // Consultation des tickets scellés relus depuis la base locale (persistants, paginés).
    pageTickets: async (filtre: Partial<FiltreTicketsDto> = {}) =>
      extraire(
        await tilo({
          type: 'TICKETS',
          filtre: {date_du: null, date_au: null, session_seq: null, avant_seq: null, limite: null, ...filtre},
        }),
        'TICKETS',
      ),
    lireTicket: async (numero: string) => extraire(await tilo({type: 'LIRE_TICKET', numero}), 'TICKET'),
    // Tiroir sans vente : JET TIROIR_SANS_VENTE scellé avant toute commande physique.
    ouvrirTiroir: async (motif: MotifTiroirDto, commentaire: string | null, responsable: AutorisationDto | null = null) =>
      extraire(await tilo({type: 'OUVRIR_TIROIR', motif, commentaire, responsable}), 'TIROIR'),
    retirerRemiseLigne: async (num: number) => extraire(await tilo({type: 'RETIRER_REMISE_LIGNE', num}), 'PANIER'),
    retirerRemiseTicket: async (indice: number) =>
      extraire(await tilo({type: 'RETIRER_REMISE_TICKET', indice}), 'PANIER'),
    // Retour : quantités retournables et remboursement exact calculés par Rust (prorata, cumul).
    evaluerRetourDetail: async (numero: string, lignes: LigneRetourDto[]) =>
      extraire(await tilo({type: 'EVALUER_RETOUR', numero, lignes}), 'EVALUATION_RETOUR'),
  };
}

export type ClientPoste = ReturnType<typeof creerClient>;

export const clientTauri: ClientPoste = creerClient(transportTauri);
