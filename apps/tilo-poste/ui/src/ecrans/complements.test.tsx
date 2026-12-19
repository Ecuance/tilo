import {render, screen, waitFor} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import {describe, expect, it} from 'vitest';
import {Theme} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';
import type {ReactNode} from 'react';

import {ClientContext} from '../ipc/ClientContext';
import type {ClientPoste} from '../ipc/client';
import type {VuePanier, VueResumeTicket, VueTicket} from '../ipc/contrat';
import {panierVide, transportFactice} from '../test/clientFactice';
import {Tickets} from './Tickets';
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

const moyens = [{code: 'ESPECES', libelle: 'Espèces', rendu_autorise: true}];

const resume = (seq: number): VueResumeTicket => ({
  numero: `P-E01-P01-${String(seq).padStart(6, '0')}`,
  seq,
  nature: 'VENTE',
  date_metier: '2026-12-19',
  horodatage: '2026-12-19T10:00:00.000Z',
  ttc: 360,
  operateur: 'Camille',
  session_seq: 2,
  origine: null,
  corrige: false,
  hors_ligne: false,
});

const ticket: VueTicket = {
  numero: 'P-E01-P01-000012',
  source_id: 'P-E01-P01',
  seq: 12,
  hash: 'ab'.repeat(64),
  nature: 'VENTE',
  mode: 'REEL',
  marquages: [],
  date_metier: '2026-12-19',
  horodatage: '2026-12-19T10:00:00.000Z',
  operateur: 'Camille',
  origine: null,
  lignes: [],
  tva: [],
  totaux: {ht: 327, tva: 33, ttc: 360},
  reglements: [{moyen: 'ESPECES', montant: 360, rendu: 0}],
  hors_ligne: false,
};

describe('Tickets (consultation persistante)', () => {
  it('pagine les tickets scellés relus par Rust et filtre sur la session en cours', async () => {
    const {client, tilo} = transportFactice({
      tilo: (r) => {
        if (r.type !== 'TICKETS') return undefined;
        const avant = r.filtre.avant_seq;
        return {
          type: 'TICKETS',
          donnees:
            avant === null
              ? {mode: 'REEL', marquages: [], tickets: [resume(12), resume(11)], suivant: 11}
              : {mode: 'REEL', marquages: [], tickets: [resume(10)], suivant: null},
        };
      },
    });
    avec(client, <Tickets etablissement="Tilo" moyens={moyens} sessionSeq={2} />);
    expect(await screen.findByRole('button', {name: 'Consulter le ticket P-E01-P01-000012'})).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', {name: 'Plus anciens'}));
    expect(await screen.findByRole('button', {name: 'Consulter le ticket P-E01-P01-000010'})).toBeInTheDocument();
    expect(screen.queryByRole('button', {name: 'Plus anciens'})).not.toBeInTheDocument();
    expect(tilo).toHaveBeenCalledWith({
      type: 'TICKETS',
      filtre: {date_du: null, date_au: null, session_seq: null, avant_seq: 11, limite: 50},
    });
    await userEvent.click(screen.getByRole('checkbox', {name: 'Session en cours'}));
    await waitFor(() =>
      expect(tilo).toHaveBeenCalledWith({
        type: 'TICKETS',
        filtre: {date_du: null, date_au: null, session_seq: 2, avant_seq: null, limite: 50},
      }),
    );
  });

  it('retour partiel : quantités saisies par ligne, remboursement calculé par Rust', async () => {
    const {client, tilo} = transportFactice({
      tilo: (r) => {
        if (r.type === 'TICKETS')
          return {type: 'TICKETS', donnees: {mode: 'REEL', marquages: [], tickets: [resume(12)], suivant: null}};
        if (r.type === 'LIRE_TICKET') return {type: 'TICKET', donnees: ticket};
        if (r.type === 'EVALUER_RETOUR')
          return {
            type: 'EVALUATION_RETOUR',
            donnees: {
              numero: r.numero,
              lignes: [
                {num: 1, code_article: 'CAFE', libelle: 'Café', quantite_vendue: 2000, deja_retournee: 0, retournable: 2000},
              ],
              montants: {ht: 0, tva: 0, ttc: 0},
              // Valeur volontairement arbitraire : le front affiche ce que Rust renvoie.
              remboursement: r.lignes.length === 0 ? 0 : -177,
            },
          };
        return undefined;
      },
    });
    avec(client, <Tickets etablissement="Tilo" moyens={moyens} />);
    await userEvent.click(await screen.findByRole('button', {name: 'Consulter le ticket P-E01-P01-000012'}));
    expect(tilo).toHaveBeenCalledWith({type: 'LIRE_TICKET', numero: 'P-E01-P01-000012'});
    await userEvent.click(await screen.findByRole('button', {name: "Retour d'articles"}));
    await userEvent.type(await screen.findByLabelText(/Café/), '1');
    expect(await screen.findByText(/À rembourser : -1,77/)).toBeInTheDocument();
    expect(tilo).toHaveBeenCalledWith({
      type: 'EVALUER_RETOUR',
      numero: 'P-E01-P01-000012',
      lignes: [{num: 1, quantite_milli: 1000}],
    });
  });
});

describe('Vente (compléments)', () => {
  const panier: VuePanier = {
    ...panierVide,
    lignes: [
      {
        num: 1,
        code_article: 'CAFE',
        libelle: 'Café',
        quantite_milli: 1000,
        pu: 180,
        brut: 180,
        taux_bp: 1000,
        remises: ['Remise 10 %'],
        remise_manuelle: 'Remise 10 %',
      },
    ],
    remises_ticket: ['Remise 1 €'],
    totaux: {ht: 70, tva: 7, ttc: 77},
  };

  const vente = (client: ClientPoste, p: VuePanier = panier) =>
    avec(
      client,
      <Vente articles={[]} panier={p} onPanier={() => {}} onAbandon={() => {}} onEncaisser={() => {}} />,
    );

  it('retire la remise manuelle d’une ligne et une remise ticket (avant validation)', async () => {
    const {client, tilo} = transportFactice({
      tilo: (r) =>
        r.type === 'RETIRER_REMISE_LIGNE' || r.type === 'RETIRER_REMISE_TICKET'
          ? {type: 'PANIER', donnees: panierVide}
          : undefined,
    });
    vente(client);
    await userEvent.click(screen.getByRole('button', {name: 'Retirer la remise sur Café'}));
    expect(tilo).toHaveBeenCalledWith({type: 'RETIRER_REMISE_LIGNE', num: 1});
    await userEvent.click(screen.getByRole('button', {name: 'Retirer la remise Remise 1 €'}));
    expect(tilo).toHaveBeenCalledWith({type: 'RETIRER_REMISE_TICKET', indice: 0});
  });

  it('ouvre le tiroir avec un motif, puis demande un responsable si Rust l’exige', async () => {
    let appels = 0;
    const {client, tilo} = transportFactice({
      tilo: (r) => {
        if (r.type !== 'OUVRIR_TIROIR') return undefined;
        appels += 1;
        if (appels === 1) throw {code: 'HABILITATION', message: 'habilitation insuffisante'};
        return {
          type: 'TIROIR',
          donnees: {
            seq: 20,
            hash: 'cd'.repeat(64),
            rang_session: 6,
            seuil_session: 5,
            alerte: true,
            commande: 'AUCUN_PILOTE',
            erreur_commande: null,
          },
        };
      },
    });
    vente(client);
    await userEvent.click(screen.getByRole('button', {name: 'Ouvrir le tiroir'}));
    await userEvent.click(screen.getByRole('button', {name: 'Contrôle du tiroir'}));
    await userEvent.click(screen.getByRole('button', {name: 'Ouvrir'}));
    expect(tilo).toHaveBeenCalledWith({type: 'OUVRIR_TIROIR', motif: 'CONTROLE', commentaire: null, responsable: null});
    await userEvent.type(await screen.findByLabelText('Identifiant du responsable'), 'RESP-1');
    await userEvent.type(screen.getByLabelText('PIN du responsable'), '9876');
    await userEvent.click(screen.getByRole('button', {name: 'Ouvrir'}));
    expect(tilo).toHaveBeenLastCalledWith({
      type: 'OUVRIR_TIROIR',
      motif: 'CONTROLE',
      commentaire: null,
      responsable: {responsable_id: 'RESP-1', pin: '9876'},
    });
    expect(await screen.findByText(/ouverture n° 6 de la session/)).toBeInTheDocument();
  });

  it('désactive le tiroir en mode formation (D-STO-12)', () => {
    const {client} = transportFactice({});
    vente(client, {...panier, mode: 'FORMATION', marquages: ['FORMATION']});
    expect(screen.getByRole('button', {name: 'Ouvrir le tiroir'})).toHaveAttribute('aria-disabled', 'true');
  });
});
