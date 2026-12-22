import {render, screen, waitFor} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import {describe, expect, it, vi} from 'vitest';
import {Theme} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';

import {ClientContext} from '../ipc/ClientContext';
import type {VuePlanSalle, VueTable} from '../ipc/contrat';
import {demarrage, panierVide, transportFactice} from '../test/clientFactice';
import {Salle} from './Salle';

const plan: VuePlanSalle = {
  version: 3,
  zones: [
    {
      code: 'SALLE',
      libelle: 'Salle',
      tables: [
        {code: 'T1', zone: 'SALLE', couverts_max: 4, x: 20, y: 20, forme: 'CARREE', ouverte: null},
        {
          code: 'T2',
          zone: 'SALLE',
          couverts_max: 2,
          x: 180,
          y: 20,
          forme: 'RONDE',
          ouverte: {
            commande: 'P-E01-P01-TABLE-1-1',
            couverts: 2,
            ouverte_le: '2027-01-04T11:00:00.000Z',
            serveur: 'RESP-1',
            nb_lignes: 2,
            ttc: 860,
            a_envoyer: true,
            active: false,
          },
        },
      ],
    },
  ],
  hors_plan: [],
  active: null,
  bons_en_attente: 0,
  journal: [],
};

const table: VueTable = {
  table: 'T2',
  commande: 'P-E01-P01-TABLE-1-1',
  couverts: 2,
  ouverte_le: '2027-01-04T11:00:00.000Z',
  serveur: 'RESP-1',
  panier: {
    ...panierVide,
    commande: 'P-E01-P01-TABLE-1-1',
    totaux: {ht: 760, tva: 100, ttc: 860},
    lignes: [
      {num: 1, code_article: 'CAFE', libelle: 'Café', quantite_milli: 2000, pu: 180, brut: 360, taux_bp: 1000, remises: [], remise_manuelle: null, prix_reference: null},
      {num: 2, code_article: 'BIERE', libelle: 'Bière', quantite_milli: 1000, pu: 500, brut: 500, taux_bp: 2000, remises: [], remise_manuelle: null, prix_reference: null},
    ],
  },
  couverts_lignes: [],
  non_envoyees: [1, 2],
  rang_bons: 0,
  partage_en_cours: false,
};

describe('Service à table (F-RES-01 à F-RES-05)', () => {
  it('ouvre une table, envoie en cuisine et encaisse en parts égales calculées par Rust', async () => {
    const {client, tilo} = transportFactice({
      tilo: (r) => {
        if (r.type === 'PLAN_SALLE') return {type: 'PLAN_SALLE', donnees: plan};
        if (r.type === 'OUVRIR_TABLE') return {type: 'TABLE', donnees: table};
        if (r.type === 'ENVOYER_PREPARATION')
          return {
            type: 'ENVOI',
            donnees: {
              table: 'T2',
              bons_en_attente: 1,
              bons: [
                {
                  bon_id: 'P-E01-P01:P-E01-P01-TABLE-1-1:1:CUISINE',
                  poste: 'CUISINE',
                  libelle_poste: 'Cuisine',
                  nature: 'ENVOI',
                  rang: 1,
                  sortie: 'ECRAN',
                  imprime: false,
                  erreur_impression: null,
                  lignes: [{num: 1, libelle: 'Café', quantite_milli: 2000}],
                },
              ],
            },
          };
        if (r.type === 'CALCULER_PARTAGE')
          return {type: 'PARTAGE', donnees: {mode: 'PARTS_EGALES', total: 860, parts: [430, 430]}};
        return undefined;
      },
    });
    const onTicket = vi.fn();
    const moyens = demarrage().infos?.moyens ?? [];
    render(
      <ClientContext.Provider value={client}>
        <Theme theme={neutralTheme} mode="light">
          <Salle moyens={moyens} onPanier={vi.fn()} onAjouter={vi.fn()} onEncaisser={vi.fn()} onTicket={onTicket} />
        </Theme>
      </ClientContext.Provider>,
    );
    await userEvent.click(await screen.findByRole('button', {name: /T2 · 2 couv/}));
    expect(await screen.findByText(/Table T2 — 2 couverts/)).toBeInTheDocument();
    expect(tilo).toHaveBeenCalledWith({type: 'OUVRIR_TABLE', table: 'T2', couverts: null});

    await userEvent.click(screen.getByRole('button', {name: 'Envoyer en cuisine'}));
    expect(await screen.findByText(/Cuisine — bon n° 1/)).toBeInTheDocument();

    await userEvent.click(screen.getByRole('button', {name: 'Parts égales'}));
    expect(await screen.findByText(/Part 2 :/)).toBeInTheDocument();
    expect(tilo).toHaveBeenCalledWith({type: 'CALCULER_PARTAGE', partage: {type: 'PARTS_EGALES', parts: 2}});
    await userEvent.click(screen.getByRole('button', {name: 'Encaisser en 2 règlements'}));
    await waitFor(() =>
      expect(tilo).toHaveBeenCalledWith({
        type: 'VALIDER',
        reglements: [
          {moyen: 'ESPECES', montant: 430, ref_externe: null},
          {moyen: 'ESPECES', montant: 430, ref_externe: null},
        ],
        commande: 'P-E01-P01-TABLE-1-1',
      }),
    );
  });

  it('TPE intégré : chaque part par carte passe par le terminal, un refus ne perd pas les parts payées (F-PAI-04)', async () => {
    const terminal = {integre: true, code: 'TPE-1', protocole: 'SIMULE', mode_test: true};
    let envois = 0;
    const {client, tilo} = transportFactice({
      tilo: (r) => {
        if (r.type === 'PLAN_SALLE') return {type: 'PLAN_SALLE', donnees: plan};
        if (r.type === 'OUVRIR_TABLE') return {type: 'TABLE', donnees: table};
        if (r.type === 'CALCULER_PARTAGE')
          return {type: 'PARTAGE', donnees: {mode: 'PARTS_EGALES', total: 860, parts: [430, 430]}};
        if (r.type !== 'TPE') return undefined;
        if (r.action.action !== 'PAYER')
          return {type: 'TPE', donnees: {terminal, paiement: null, reconciliations: [], tentatives: []}};
        envois += 1;
        const accepte = envois !== 2;
        return {
          type: 'TPE',
          donnees: {
            terminal,
            reconciliations: [],
            tentatives: [],
            paiement: {
              statut: accepte ? 'ACCEPTE' : 'REFUSE',
              transaction_id: `TX${envois}`,
              tentative: `T${envois}`,
              montant: 430,
              moyen: 'CB',
              autorisation: accepte ? `S${envois}` : null,
              reference_reglement: accepte ? `AUT:S${envois} TENT:T${envois}` : null,
              message: accepte ? 'Paiement accepté' : 'Paiement refusé : provision',
              ticket_cb: [],
            },
          },
        };
      },
    });
    render(
      <ClientContext.Provider value={client}>
        <Theme theme={neutralTheme} mode="light">
          <Salle
            moyens={[{code: 'CB', libelle: 'Carte bancaire', rendu_autorise: false}]}
            onPanier={vi.fn()}
            onAjouter={vi.fn()}
            onEncaisser={vi.fn()}
            onTicket={vi.fn()}
          />
        </Theme>
      </ClientContext.Provider>,
    );
    await userEvent.click(await screen.findByRole('button', {name: /T2 · 2 couv/}));
    await userEvent.click(await screen.findByRole('button', {name: 'Parts égales'}));
    const encaisser = await screen.findByRole('button', {name: 'Encaisser en 2 règlements'});
    await userEvent.click(encaisser);
    expect(await screen.findByText('Part 2 : Paiement refusé : provision')).toBeInTheDocument();
    expect(tilo.mock.calls.some(([r]) => r.type === 'VALIDER')).toBe(false);
    expect(screen.getByText('Payée par carte')).toBeInTheDocument();

    await userEvent.click(screen.getByRole('button', {name: 'Encaisser en 2 règlements'}));
    await waitFor(() =>
      expect(tilo).toHaveBeenCalledWith({
        type: 'VALIDER',
        reglements: [
          {moyen: 'CB', montant: 430, ref_externe: 'AUT:S1 TENT:T1'},
          {moyen: 'CB', montant: 430, ref_externe: 'AUT:S3 TENT:T3'},
        ],
        commande: 'P-E01-P01-TABLE-1-1',
      }),
    );
    expect(envois).toBe(3);
  });

  it('ouvre une table libre avec ses couverts', async () => {
    const {client, tilo} = transportFactice({
      tilo: (r) => {
        if (r.type === 'PLAN_SALLE') return {type: 'PLAN_SALLE', donnees: plan};
        if (r.type === 'OUVRIR_TABLE') return {type: 'TABLE', donnees: {...table, table: 'T1', couverts: 3}};
        return undefined;
      },
    });
    render(
      <ClientContext.Provider value={client}>
        <Theme theme={neutralTheme} mode="light">
          <Salle moyens={[]} onPanier={vi.fn()} onAjouter={vi.fn()} onEncaisser={vi.fn()} onTicket={vi.fn()} />
        </Theme>
      </ClientContext.Provider>,
    );
    await userEvent.click(await screen.findByRole('button', {name: 'T1 · libre'}));
    const champ = await screen.findByLabelText('Couverts de la table T1');
    await userEvent.clear(champ);
    await userEvent.type(champ, '3');
    await userEvent.click(await screen.findByRole('button', {name: 'Ouvrir la table'}));
    await waitFor(() => expect(tilo).toHaveBeenCalledWith({type: 'OUVRIR_TABLE', table: 'T1', couverts: 3}));
  });
});
