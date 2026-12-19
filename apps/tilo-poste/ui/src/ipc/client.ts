/**
 * Client IPC : deux commandes Tauri, `tilo` (requêtes du noyau) et `poste` (compléments de
 * l'application). Les fonctions ci-dessous ne font que construire des intentions typées et
 * extraire la variante de réponse attendue : aucun calcul (ADR 0004, décision 1).
 */
import {invoke, isTauri} from '@tauri-apps/api/core';

import {extraire} from './contrat';
import type {
  AutorisationDto,
  ComptageDto,
  FiltreTicketsDto,
  LigneRetourDto,
  MotifTiroirDto,
  NatureMouvementDto,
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
    articles: async () => extraire(await poste({type: 'ARTICLES'}), 'ARTICLES'),
    evaluerReglements: async (reglements: ReglementDto[]) =>
      extraire(await poste({type: 'EVALUER_REGLEMENTS', reglements}), 'EVALUATION_REGLEMENTS'),
    evaluerComptage: async (comptage: ComptageDto) =>
      extraire(await poste({type: 'EVALUER_COMPTAGE', comptage}), 'COMPTAGE'),
    evaluerRetour: async (numero: string, lignes: LigneRetourDto[]) =>
      extraire(await poste({type: 'EVALUER_RETOUR', numero, lignes}), 'MONTANT'),
    tickets: async () => extraire(await poste({type: 'TICKETS'}), 'TICKETS'),
    ticket: async (numero: string) => extraire(await poste({type: 'TICKET', numero}), 'TICKET'),

    etat: async () => extraire(await tilo({type: 'ETAT'}), 'ETAT'),
    connexion: async (operateur_id: string, pin: string) =>
      extraire(await tilo({type: 'CONNEXION', operateur_id, pin}), 'OPERATEUR'),
    deconnexion: async () => extraire(await tilo({type: 'DECONNEXION'}), 'OK'),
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
    valider: async (reglements: ReglementDto[]) =>
      extraire(await tilo({type: 'VALIDER', reglements}), 'TICKET'),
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
    duplicata: async (numero: string, motif: string) =>
      extraire(await tilo({type: 'DUPLICATA', numero, motif}), 'TICKET'),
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
