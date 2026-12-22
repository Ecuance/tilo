import {vi} from 'vitest';

import {creerClient, type ClientPoste} from '../ipc/client';
import type {
  EtatPoste,
  Reponse,
  ReponsePoste,
  Requete,
  RequetePoste,
  VueDemarrage,
  VueGrille,
  VuePanier,
} from '../ipc/contrat';

export const panierVide: VuePanier = {
  mode: 'REEL',
  marquages: [],
  lignes: [],
  remises_ticket: [],
  totaux: {ht: 0, tva: 0, ttc: 0},
  regime: null,
  regimes: [],
  commande: null,
  nb_en_attente: 0,
};

/** Grille renvoyée par Rust (ARTICLES) : rien n'est filtré ni calculé par le front. */
export const grille: VueGrille = {
  categories: ['BOISSONS', 'BOUTIQUE'],
  articles: [
    {code: 'CAFE', libelle: 'Café', categorie: 'BOISSONS', pu: 180, taux_bp: 1000, promotion: false},
    {code: 'MUG', libelle: 'Mug Tilo', categorie: 'BOUTIQUE', pu: 1200, taux_bp: 2000, promotion: false},
  ],
  regime: 'SUR_PLACE',
  total: 2,
};

const chaine = (source: string) => ({
  tete: {source_id: source, seq: 3, hash: '00'.repeat(64)},
  session: null,
  date_close: null,
  dernieres_clotures: [],
  exercice: '2026',
  nb_tickets: 0,
});

export const session = {
  source_id: 'P-E01-P01',
  seq: 2,
  operateur_id: 'RESP-1',
  fond: 10000,
  attendu_especes: 10000,
  nb_tickets: 0,
  nets: {},
};

export function etatPoste(modif: Partial<EtatPoste> = {}): EtatPoste {
  return {
    mode: 'REEL',
    marquages: [],
    version: '0.1.0+test',
    operateur: null,
    lignes_panier: 0,
    reel: chaine('P-E01-P01'),
    formation: chaine('F-E01-P01'),
    en_ligne: false,
    en_attente_sync: 3,
    derniere_erreur_sync: null,
    bloque: null,
    journee_non_cloturee: null,
    verrouille: false,
    sync_suspendue: null,
    erreur_referentiel: null,
    paiements_sans_ticket: [],
    ...modif,
  };
}

export function demarrage(modif: Partial<VueDemarrage> = {}): VueDemarrage {
  return {
    version_contrat: 2,
    pret: true,
    refus: null,
    repertoire: 'C:\\donnees\\tilo',
    infos: {
      source: 'P-E01-P01',
      libelle_poste: 'Caisse 1',
      etablissement: 'Tilo développement',
      version_logicielle: '0.1.0+test',
      developpement: true,
      signataires: 'LOGICIELS_DEVELOPPEMENT',
      referentiel: 'DEVELOPPEMENT',
      seuil_ecart: 1000,
      moyens: [
        {code: 'ESPECES', libelle: 'Espèces', rendu_autorise: true},
        {code: 'CB', libelle: 'Carte bancaire', rendu_autorise: false},
      ],
      synchronisation: {active: false, demarree: false, url_serveur: null, erreur: null},
    },
    sauvegarde_disponible: null,
    sources_figees: [],
    successeur_local: false,
    ...modif,
  };
}

type Gestionnaire<Q, R> = (requete: Q) => R | undefined | Promise<R | undefined>;

/**
 * Transport simulé : chaque requête est enregistrée (vi.fn) et reçoit la réponse donnée par
 * le test ; rien n'est calculé ici non plus. Le client réel (creerClient) est utilisé.
 */
export function transportFactice(options: {
  etat?: EtatPoste;
  demarrage?: VueDemarrage;
  tilo?: Gestionnaire<Requete, Reponse>;
  poste?: Gestionnaire<RequetePoste, ReponsePoste>;
}) {
  const tilo = vi.fn(async (r: Requete): Promise<Reponse> => {
    const special = options.tilo ? await options.tilo(r) : undefined;
    if (special) return special;
    switch (r.type) {
      case 'ETAT':
        return {type: 'ETAT', donnees: options.etat ?? etatPoste()};
      case 'PANIER':
        return {type: 'PANIER', donnees: panierVide};
      case 'TICKETS':
        return {type: 'TICKETS', donnees: {mode: 'REEL', marquages: [], tickets: [], suivant: null}};
      case 'ARTICLES':
        return {type: 'ARTICLES', donnees: grille};
      case 'LISTE_CLOTURES':
        return {type: 'CLOTURES', donnees: []};
      case 'TPE':
        return {
          type: 'TPE',
          donnees: {
            terminal: {integre: false, code: null, protocole: null, mode_test: false},
            paiement: null,
            reconciliations: [],
            tentatives: [],
          },
        };
      default:
        return {type: 'OK'};
    }
  });
  const poste = vi.fn(async (r: RequetePoste): Promise<ReponsePoste> => {
    const special = options.poste ? await options.poste(r) : undefined;
    if (special) return special;
    switch (r.type) {
      case 'DEMARRAGE':
        return {type: 'DEMARRAGE', donnees: options.demarrage ?? demarrage()};
      case 'ARTICLES':
        return {type: 'ARTICLES', donnees: grille};
      case 'OPERATEURS':
        return {
          type: 'OPERATEURS',
          donnees: [
            {id: 'CAISSE-1', nom_affiche: 'Camille', role: 'CAISSIER'},
            {id: 'RESP-1', nom_affiche: 'Dominique', role: 'RESPONSABLE'},
          ],
        };
      case 'RELANCER_SYNCHRONISATION':
        return {type: 'OK'};
      case 'TICKETS':
        return {type: 'TICKETS', donnees: []};
      case 'EVALUER_COMPTAGE':
        return {type: 'COMPTAGE', donnees: {especes: 0, total: 0}};
      case 'EVALUER_REGLEMENTS':
        return {
          type: 'EVALUATION_REGLEMENTS',
          donnees: {du: 0, regle: 0, reste_du: 0, rendu: 0, validable: false, message: null},
        };
      default:
        throw {code: 'INATTENDUE', message: `requête non simulée : ${r.type}`};
    }
  });
  const client: ClientPoste = creerClient({tilo, poste});
  return {tilo, poste, client};
}
