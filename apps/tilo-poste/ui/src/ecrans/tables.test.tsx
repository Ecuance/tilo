import {render, screen, waitFor} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import {describe, expect, it, vi} from 'vitest';
import {Theme} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';

import {ClientContext} from '../ipc/ClientContext';
import type {VueCommandesTable, VuePanier} from '../ipc/contrat';
import {panierVide, transportFactice} from '../test/clientFactice';
import {Tables} from './Tables';

const file: VueCommandesTable = {
  commandes: [
    {
      commande_id: '0b9f6c1e-1111-4222-8333-444455556666',
      numero: 7,
      table: 'T12',
      etat: 'RECUE',
      recue_le: '2027-01-04T11:00:00.000Z',
      total_ttc: 860,
      lignes: [
        {code_article: 'CAFE', libelle: 'Café', quantite_milli: 2000, total_ttc: 360},
        {code_article: 'BIERE', libelle: 'Bière', quantite_milli: 1000, total_ttc: 500},
      ],
    },
  ],
  demandes: [{demande_id: 3, table: 'T12', nature: 'ADDITION', emise_le: '2027-01-04T11:05:00.000Z'}],
  en_attente_envoi: 0,
  lue_le: '2027-01-04T11:06:00.000Z',
  erreur: null,
  reprise: null,
};

describe('Commandes à table (F-RES-12)', () => {
  it('affiche la file calculée par Rust et reprend une commande dans le panier', async () => {
    const repris: VuePanier = {...panierVide, totaux: {ht: 760, tva: 100, ttc: 860}, commande: 'P-E01-P01-PANIER-1-1'};
    const {client, tilo} = transportFactice({
      tilo: (r) => {
        if (r.type === 'COMMANDES_TABLE') return {type: 'COMMANDES_TABLE', donnees: file};
        if (r.type === 'REPRENDRE_COMMANDE_TABLE') return {type: 'PANIER', donnees: repris};
        if (r.type === 'TRAITER_DEMANDE_TABLE')
          return {type: 'COMMANDES_TABLE', donnees: {...file, demandes: []}};
        return undefined;
      },
    });
    const onPanier = vi.fn();
    const onEncaisser = vi.fn();
    render(
      <ClientContext.Provider value={client}>
        <Theme theme={neutralTheme} mode="light">
          <Tables onPanier={onPanier} onEncaisser={onEncaisser} />
        </Theme>
      </ClientContext.Provider>,
    );
    expect(await screen.findByText(/Table T12 — commande n° 7/)).toBeInTheDocument();
    expect(screen.getByText("Demande d'addition")).toBeInTheDocument();
    expect(screen.getByText(/2 × Café/)).toBeInTheDocument();

    await userEvent.click(screen.getByRole('button', {name: 'Traitée'}));
    await waitFor(() => expect(screen.queryByText("Demande d'addition")).not.toBeInTheDocument());
    expect(tilo).toHaveBeenCalledWith({type: 'TRAITER_DEMANDE_TABLE', demande_id: 3});

    await userEvent.click(screen.getByRole('button', {name: 'Reprendre et encaisser'}));
    await waitFor(() => expect(onPanier).toHaveBeenCalledWith(repris));
    expect(onEncaisser).toHaveBeenCalled();
    expect(tilo).toHaveBeenCalledWith({
      type: 'REPRENDRE_COMMANDE_TABLE',
      commande_id: '0b9f6c1e-1111-4222-8333-444455556666',
    });
  });
});
