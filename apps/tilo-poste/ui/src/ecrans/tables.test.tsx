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
      // Déjà prise par ce poste : la reprise reste possible.
      prise_par: 'P-E01-P01',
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
  reprise_non_confirmee: false,
  avis: [],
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
          <Tables source="P-E01-P01" onPanier={onPanier} onEncaisser={onEncaisser} />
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

  it("refuse la reprise d'une commande prise par un autre poste et signale les doubles encaissements", async () => {
    const prise: VueCommandesTable = {
      ...file,
      commandes: [{...file.commandes[0]!, etat: 'PRISE_EN_CHARGE', prise_par: 'P-E01-P02'}],
      reprise_non_confirmee: true,
      avis: ['Commande n° 6 prise par le poste P-E01-P02.'],
    };
    const {client, tilo} = transportFactice({
      tilo: (r) => {
        if (r.type === 'COMMANDES_TABLE') return {type: 'COMMANDES_TABLE', donnees: prise};
        if (r.type === 'MASQUER_AVIS_TABLES') return {type: 'COMMANDES_TABLE', donnees: {...prise, avis: []}};
        return undefined;
      },
    });
    render(
      <ClientContext.Provider value={client}>
        <Theme theme={neutralTheme} mode="light">
          <Tables source="P-E01-P01" onPanier={() => {}} onEncaisser={() => {}} />
        </Theme>
      </ClientContext.Provider>,
    );
    expect(await screen.findByText('Prise par P-E01-P02')).toBeInTheDocument();
    expect(screen.getByText('Prise en charge non confirmée par le serveur')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', {name: 'Reprendre et encaisser'}));
    expect(tilo).not.toHaveBeenCalledWith(expect.objectContaining({type: 'REPRENDRE_COMMANDE_TABLE'}));
    await userEvent.click(screen.getByRole('button', {name: "J'ai vérifié"}));
    await waitFor(() => expect(screen.queryByText(/Commande n° 6/)).not.toBeInTheDocument());
  });
});
