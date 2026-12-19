/**
 * Client IPC : une fonction par commande Tauri du contrat (src-tauri/src/contrat.rs).
 * Aucun calcul ici : les arguments sont des intentions, les retours sont affichés tels quels.
 * Les noms d'arguments sont en camelCase (convention Tauri pour les paramètres snake_case).
 */
import {invoke, isTauri} from '@tauri-apps/api/core';

import type {
  ArticleVue,
  ClotureZVue,
  DemandeCorrection,
  DemandeMouvement,
  DemandeReglement,
  DemandeRemise,
  EtatPosteVue,
  EvaluationReglementsVue,
  LigneComptage,
  MouvementVue,
  OperateurVue,
  PanierVue,
  RapportFermetureVue,
  SessionVue,
  SynchroVue,
  TicketResumeVue,
  TicketVue,
} from './contrat';

/** Vrai si le front tourne dans l'application Tauri (et non dans un simple navigateur). */
export function dansTauri(): boolean {
  return isTauri();
}

export const poste = {
  etat: () => invoke<EtatPosteVue>('etat_poste'),
  articles: () => invoke<ArticleVue[]>('lister_articles'),
  connexion: (pin: string) => invoke<OperateurVue>('connexion_pin', {pin}),
  deconnexion: () => invoke<null>('deconnexion'),
  ouvrirSession: (fondCentimes: number) => invoke<SessionVue>('ouvrir_session', {fondCentimes}),
  ajouterLigne: (articleId: string, quantiteMilliemes: number) =>
    invoke<PanierVue>('ajouter_ligne', {articleId, quantiteMilliemes}),
  retirerLigne: (ligneId: number) => invoke<PanierVue>('retirer_ligne', {ligneId}),
  appliquerRemise: (demande: DemandeRemise) => invoke<PanierVue>('appliquer_remise', {demande}),
  viderPanier: () => invoke<PanierVue>('vider_panier'),
  evaluerReglements: (reglements: DemandeReglement[]) =>
    invoke<EvaluationReglementsVue>('evaluer_reglements', {reglements}),
  validerVente: (reglements: DemandeReglement[]) =>
    invoke<TicketVue>('valider_vente', {reglements}),
  corrigerTicket: (demande: DemandeCorrection) => invoke<TicketVue>('corriger_ticket', {demande}),
  tickets: () => invoke<TicketResumeVue[]>('lister_tickets'),
  consulterTicket: (numero: string) => invoke<TicketVue>('consulter_ticket', {numero}),
  duplicata: (numero: string) => invoke<TicketVue>('duplicata', {numero}),
  mouvementEspeces: (demande: DemandeMouvement) =>
    invoke<MouvementVue>('mouvement_especes', {demande}),
  evaluerComptage: (lignes: LigneComptage[]) => invoke<number>('evaluer_comptage', {lignes}),
  fermerSession: (comptage: LigneComptage[]) =>
    invoke<RapportFermetureVue>('fermer_session', {comptage}),
  clotureZ: () => invoke<ClotureZVue>('cloture_z'),
  definirModeFormation: (actif: boolean) =>
    invoke<EtatPosteVue>('definir_mode_formation', {actif}),
  synchro: () => invoke<SynchroVue>('etat_synchronisation'),
};

export type ClientPoste = typeof poste;
