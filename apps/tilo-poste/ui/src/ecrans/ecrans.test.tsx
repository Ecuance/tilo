import {render, screen, within} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import {describe, expect, it} from 'vitest';
import {Theme} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';
import type {ReactNode} from 'react';

import {App} from '../App';
import {TicketImprime} from '../composants/TicketImprime';
import {ClientContext} from '../ipc/ClientContext';
import type {ClientPoste} from '../ipc/client';
import type {VuePanier, VueTicket} from '../ipc/contrat';
import {demarrage, etatPoste, panierVide, session, transportFactice} from '../test/clientFactice';
import {Connexion} from './Connexion';
import {Vente} from './Vente';

function avec(client: ClientPoste, enfant: ReactNode) {
  return render(
    <ClientContext.Provider value={client}>
      <Theme theme={neutralTheme} mode="light">
        {enfant}
      </Theme>
    </ClientContext.Provider>,
  );
}

const operateur = {id: 'RESP-1', nom_affiche: 'Dominique', role: 'RESPONSABLE'};
const operateurs = [
  {id: 'CAISSE-1', nom_affiche: 'Camille', role: 'CAISSIER'},
  {id: 'RESP-1', nom_affiche: 'Dominique', role: 'RESPONSABLE'},
];

describe('Connexion', () => {
  it("transmet l'opérateur choisi et le PIN saisi au pavé tactile à Rust", async () => {
    const {client, tilo} = transportFactice({
      tilo: (r) => (r.type === 'CONNEXION' ? {type: 'OPERATEUR', donnees: operateur} : undefined),
    });
    let connecte = false;
    avec(client, <Connexion operateurs={operateurs} onConnecte={() => (connecte = true)} />);
    await userEvent.click(screen.getByRole('button', {name: 'Dominique'}));
    const pave = screen.getByRole('group', {name: 'Pavé du code PIN'});
    for (const c of ['9', '8', '7', '6']) {
      await userEvent.click(within(pave).getByRole('button', {name: c}));
    }
    await userEvent.click(screen.getByRole('button', {name: 'Valider'}));
    expect(tilo).toHaveBeenCalledWith({type: 'CONNEXION', operateur_id: 'RESP-1', pin: '9876'});
    expect(connecte).toBe(true);
  });

  it('affiche en français l’erreur typée {code, message} renvoyée par Rust', async () => {
    const {client} = transportFactice({
      tilo: (r) => {
        if (r.type === 'CONNEXION') throw {code: 'AUTHENTIFICATION_REFUSEE', message: 'authentification refusée'};
        return undefined;
      },
    });
    avec(client, <Connexion operateurs={operateurs} onConnecte={() => {}} />);
    const pave = screen.getByRole('group', {name: 'Pavé du code PIN'});
    for (const c of ['0', '0', '0', '0']) {
      await userEvent.click(within(pave).getByRole('button', {name: c}));
    }
    await userEvent.click(screen.getByRole('button', {name: 'Valider'}));
    expect(await screen.findByText('Identifiant ou code PIN refusé')).toBeInTheDocument();
    expect(screen.getByText('authentification refusée')).toBeInTheDocument();
  });
});

describe('Vente', () => {
  const panier: VuePanier = {
    ...panierVide,
    lignes: [
      {
        num: 1,
        code_article: 'CAFE',
        libelle: 'Café',
        quantite_milli: 2000,
        pu: 180,
        brut: 360,
        taux_bp: 1000,
        remises: ['Remise 10 %'],
        remise_manuelle: null,
        prix_reference: null,
      },
    ],
    // Valeur volontairement différente de 2 x 1,80 : le front affiche ce que Rust renvoie.
    totaux: {ht: 327, tva: 33, ttc: 999},
  };

  it('affiche les montants renvoyés par Rust et envoie une intention AJOUTER_LIGNE', async () => {
    const {client, tilo} = transportFactice({
      tilo: (r) => (r.type === 'AJOUTER_LIGNE' ? {type: 'PANIER', donnees: panier} : undefined),
    });
    avec(
      client,
      <Vente
        panier={panier}
        onPanier={() => {}}
        onAbandon={() => {}}
        onEncaisser={() => {}}
      />,
    );
    expect(screen.getByLabelText('Total à payer')).toHaveTextContent('9,99');
    expect(screen.getByText('Remise 10 %')).toBeInTheDocument();
    await userEvent.click(await screen.findByRole('button', {name: /Ajouter Café/}));
    expect(tilo).toHaveBeenCalledWith({type: 'ARTICLES', categorie: null, recherche: null});
    expect(tilo).toHaveBeenCalledWith({type: 'AJOUTER_LIGNE', code_article: 'CAFE', quantite_milli: 1000});
  });
});

describe('Démarrage', () => {
  it('refus de démarrer affiché proprement si la base est altérée, sans aucune opération', async () => {
    const {client, tilo} = transportFactice({
      demarrage: demarrage({
        pret: false,
        refus: {code: 'BASE_ALTEREE', message: 'base fiscale altérée, démarrage refusé : chaînage rompu'},
      }),
    });
    avec(client, <App horsTauriAutorise />);
    expect(await screen.findByRole('heading', {name: 'Démarrage refusé'})).toBeInTheDocument();
    expect(screen.getByText('Base fiscale altérée')).toBeInTheDocument();
    expect(screen.getByText(/chaînage rompu/)).toBeInTheDocument();
    expect(tilo).not.toHaveBeenCalled();
  });

  it("refus de démarrer quand l'horloge a reculé : remise à l'heure demandée, aucune opération", async () => {
    const {client, tilo} = transportFactice({
      demarrage: demarrage({
        pret: false,
        refus: {
          code: 'HORLOGE_RECULEE',
          message: "horloge du poste reculée de 3600 s par rapport au dernier enregistrement fiscal",
        },
      }),
    });
    avec(client, <App horsTauriAutorise />);
    expect(await screen.findByRole('heading', {name: 'Démarrage refusé'})).toBeInTheDocument();
    expect(screen.getByText("Horloge reculée : caisse bloquée jusqu'à la remise à l'heure")).toBeInTheDocument();
    expect(screen.getByText(/remettez le poste à l'heure/)).toBeInTheDocument();
    expect(tilo).not.toHaveBeenCalled();
  });

  it('demande la connexion quand aucun opérateur et signale les clés de développement', async () => {
    const {client} = transportFactice({});
    avec(client, <App horsTauriAutorise />);
    expect(await screen.findByRole('heading', {name: 'Connexion'})).toBeInTheDocument();
    expect(screen.getByText(/signataires logiciels de développement/)).toBeInTheDocument();
    expect(screen.getByText(/Synchronisation désactivée \(3 en attente\)/)).toBeInTheDocument();
  });
});

describe('Mode formation', () => {
  it('affiche le bandeau permanent FORMATION - NE PAS ENCAISSER', async () => {
    const etat = etatPoste({
      mode: 'FORMATION',
      marquages: ['FORMATION'],
      operateur,
      formation: {...etatPoste().formation, session: {...session, source_id: 'F-E01-P01'}},
    });
    const {client} = transportFactice({etat});
    avec(client, <App horsTauriAutorise />);
    expect(await screen.findByText('FORMATION - NE PAS ENCAISSER')).toBeInTheDocument();
  });

  it("n'affiche pas le bandeau en mode réel", async () => {
    const etat = etatPoste({operateur, reel: {...etatPoste().reel, session}});
    const {client} = transportFactice({etat});
    avec(client, <App horsTauriAutorise />);
    expect(await screen.findByRole('button', {name: /Ajouter Café/})).toBeInTheDocument();
    expect(screen.queryByText('FORMATION - NE PAS ENCAISSER')).not.toBeInTheDocument();
  });
});

describe('TicketImprime', () => {
  it('porte les marquages DUPLICATA et FORMATION renvoyés par Rust', () => {
    const ticket: VueTicket = {
      numero: 'F-E01-P01-000001',
      source_id: 'F-E01-P01',
      seq: 4,
      hash: 'ab'.repeat(64),
      nature: 'VENTE',
      mode: 'FORMATION',
      marquages: ['FORMATION', 'DUPLICATA 2'],
      date_metier: '2026-12-19',
      horodatage: '2026-12-19T10:00:00.000Z',
      operateur: 'Camille',
      origine: null,
      lignes: [],
      tva: [],
      totaux: {ht: 1150, tva: 230, ttc: 1380},
      reglements: [{moyen: 'ESPECES', montant: 2000, rendu: 620}],
      hors_ligne: true,
    };
    render(
      <TicketImprime
        ticket={ticket}
        etablissement="Tilo développement"
        moyens={[{code: 'ESPECES', libelle: 'Espèces', rendu_autorise: true}]}
      />,
    );
    expect(screen.getByText('DUPLICATA 2')).toBeInTheDocument();
    expect(screen.getByText('FORMATION - NE PAS ENCAISSER')).toBeInTheDocument();
    expect(screen.getByText(/Rendu : 6,20/)).toBeInTheDocument();
    expect(screen.getByText(/Espèces : 20,00/)).toBeInTheDocument();
  });
});
