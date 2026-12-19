import {vi} from 'vitest';

import type {ClientPoste} from '../ipc/client';
import type {EtatPosteVue, PanierVue} from '../ipc/contrat';

export const panierVide: PanierVue = {
  lignes: [],
  remiseTicketCentimes: 0,
  totalHtCentimes: 0,
  totalTvaCentimes: 0,
  totalTtcCentimes: 0,
  ventilationTva: [],
};

export function etatPoste(modif: Partial<EtatPosteVue> = {}): EtatPosteVue {
  return {
    versionContrat: 1,
    versionLogicielle: '0.1.0+test',
    etablissement: 'E001',
    poste: 'P01',
    mode: 'reel',
    operateur: null,
    session: null,
    panier: panierVide,
    synchro: {etat: 'hors_ligne', enAttente: 3, derniereSynchro: null, message: 'hors ligne'},
    provisoire: true,
    ...modif,
  };
}

/** Client IPC factice : chaque commande est un mock, rien n'est calculé ici non plus. */
export function clientFactice(etat: EtatPosteVue): ClientPoste {
  return {
    etat: vi.fn().mockResolvedValue(etat),
    articles: vi.fn().mockResolvedValue([
      {id: 'cafe', libelle: 'Café', categorie: 'Boissons', prixTtcCentimes: 180, tauxTvaPb: 1000},
      {id: 'mug', libelle: 'Mug Tilo', categorie: 'Boutique', prixTtcCentimes: 1200, tauxTvaPb: 2000},
    ]),
    connexion: vi.fn().mockResolvedValue({id: 'op-1', nom: 'Camille', role: 'caissier'}),
    deconnexion: vi.fn().mockResolvedValue(null),
    ouvrirSession: vi.fn(),
    ajouterLigne: vi.fn().mockResolvedValue(panierVide),
    retirerLigne: vi.fn(),
    appliquerRemise: vi.fn(),
    viderPanier: vi.fn().mockResolvedValue(panierVide),
    evaluerReglements: vi.fn().mockResolvedValue({
      totalDuCentimes: 0,
      totalRegleCentimes: 0,
      resteDuCentimes: 0,
      renduCentimes: 0,
      validable: false,
      message: null,
    }),
    validerVente: vi.fn(),
    corrigerTicket: vi.fn(),
    tickets: vi.fn().mockResolvedValue([]),
    consulterTicket: vi.fn(),
    duplicata: vi.fn(),
    mouvementEspeces: vi.fn(),
    evaluerComptage: vi.fn().mockResolvedValue(0),
    fermerSession: vi.fn(),
    clotureZ: vi.fn(),
    definirModeFormation: vi.fn(),
    synchro: vi.fn(),
  } as unknown as ClientPoste;
}
