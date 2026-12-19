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
import type {PanierVue, TicketVue} from '../ipc/contrat';
import {clientFactice, etatPoste, panierVide} from '../test/clientFactice';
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

const operateur = {id: 'op-2', nom: 'Dominique', role: 'responsable' as const};
const session = {id: 'P01-S0001', ouverteLe: '2026-12-19T10:00:00Z', fondCentimes: 10000, nbTickets: 0, totalTtcCentimes: 0};

describe('Connexion', () => {
  it('transmet le PIN saisi au pavé tactile à Rust', async () => {
    const client = clientFactice(etatPoste());
    let connecte = false;
    avec(client, <Connexion onConnecte={() => (connecte = true)} />);
    const pave = screen.getByRole('group', {name: 'Pavé du code PIN'});
    for (const c of ['1', '2', '3', '4']) {
      await userEvent.click(within(pave).getByRole('button', {name: c}));
    }
    await userEvent.click(screen.getByRole('button', {name: 'Valider'}));
    expect(client.connexion).toHaveBeenCalledWith('1234');
    expect(connecte).toBe(true);
  });
});

describe('Vente', () => {
  const panier: PanierVue = {
    ...panierVide,
    lignes: [
      {
        id: 1,
        articleId: 'cafe',
        libelle: 'Café',
        quantiteMilliemes: 2000,
        prixUnitaireCentimes: 180,
        brutCentimes: 360,
        remiseCentimes: 0,
        montantTtcCentimes: 360,
        tauxTvaPb: 1000,
      },
    ],
    totalHtCentimes: 327,
    totalTvaCentimes: 33,
    // Valeur volontairement différente de 2 x 1,80 : le front affiche ce que Rust renvoie.
    totalTtcCentimes: 999,
    ventilationTva: [{tauxTvaPb: 1000, htCentimes: 327, tvaCentimes: 33, ttcCentimes: 360}],
  };

  it('affiche les montants renvoyés par Rust et envoie une intention à la touche', async () => {
    const client = clientFactice(etatPoste());
    avec(client, <Vente articles={[{id: 'cafe', libelle: 'Café', categorie: 'Boissons', prixTtcCentimes: 180, tauxTvaPb: 1000}]} panier={panier} onPanier={() => {}} onEncaisser={() => {}} />);
    expect(screen.getByLabelText('Total à payer')).toHaveTextContent('9,99');
    expect(screen.getByText('2')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', {name: /Ajouter Café/}));
    expect(client.ajouterLigne).toHaveBeenCalledWith('cafe', 1000);
  });
});

describe('Mode formation', () => {
  it('affiche le bandeau permanent FORMATION - NE PAS ENCAISSER', async () => {
    const client = clientFactice(etatPoste({mode: 'formation', poste: 'F01', operateur, session}));
    avec(client, <App horsTauriAutorise />);
    expect(await screen.findByText('FORMATION - NE PAS ENCAISSER')).toBeInTheDocument();
    expect(screen.getByText(/Hors ligne \(3 en attente\)/)).toBeInTheDocument();
  });

  it("n'affiche pas le bandeau en mode réel", async () => {
    const client = clientFactice(etatPoste({operateur, session}));
    avec(client, <App horsTauriAutorise />);
    expect(await screen.findByRole('button', {name: /Ajouter Café/})).toBeInTheDocument();
    expect(screen.queryByText('FORMATION - NE PAS ENCAISSER')).not.toBeInTheDocument();
  });

  it('demande la connexion quand aucun opérateur', async () => {
    const client = clientFactice(etatPoste());
    avec(client, <App horsTauriAutorise />);
    expect(await screen.findByRole('heading', {name: 'Connexion'})).toBeInTheDocument();
  });
});

describe('TicketImprime', () => {
  it('porte les mentions DUPLICATA et FORMATION', () => {
    const ticket: TicketVue = {
      numero: 'E001-F01-000001',
      nature: 'vente',
      horodatage: '2026-12-19T10:00:00Z',
      operateur: 'Camille',
      lignes: [],
      remiseTicketCentimes: 0,
      totalHtCentimes: 0,
      totalTvaCentimes: 0,
      totalTtcCentimes: 1380,
      ventilationTva: [],
      reglements: [{moyen: 'especes', montantCentimes: 2000}],
      renduCentimes: 620,
      referenceOrigine: null,
      motif: null,
      mentionDuplicata: 'DUPLICATA n° 2',
      formation: true,
      empreinteCourte: null,
    };
    render(<TicketImprime ticket={ticket} etablissement="E001" />);
    expect(screen.getByText('DUPLICATA n° 2')).toBeInTheDocument();
    expect(screen.getByText('FORMATION - NE PAS ENCAISSER')).toBeInTheDocument();
    expect(screen.getByText(/Rendu : 6,20/)).toBeInTheDocument();
  });
});
