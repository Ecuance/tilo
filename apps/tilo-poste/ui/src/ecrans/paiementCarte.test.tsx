import {render, screen} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import {describe, expect, it} from 'vitest';
import {Theme} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';
import type {ReactNode} from 'react';

import {ClientContext} from '../ipc/ClientContext';
import type {ClientPoste} from '../ipc/client';
import type {ReglementDto, VuePaiementCarte, VueTpe} from '../ipc/contrat';
import {transportFactice} from '../test/clientFactice';
import {PaiementCarte} from './PaiementCarte';

function avec(client: ClientPoste, enfant: ReactNode) {
  return render(
    <ClientContext.Provider value={client}>
      <Theme theme={neutralTheme} mode="light">
        {enfant}
      </Theme>
    </ClientContext.Provider>,
  );
}

const terminal = {integre: true, code: 'TPE-1', protocole: 'SIMULE', mode_test: true};

function vue(modif: Partial<VueTpe> = {}): VueTpe {
  return {terminal, paiement: null, reconciliations: [], tentatives: [], ...modif};
}

const accepte: VuePaiementCarte = {
  statut: 'ACCEPTE',
  transaction_id: 'P-E01-P01-TX000001',
  tentative: 'P-E01-P01-T00000001',
  montant: 500,
  moyen: 'CB',
  autorisation: 'S00001',
  reference_reglement: 'AUT:S00001 TENT:P-E01-P01-T00000001',
  message: 'Paiement accepté, autorisation S00001',
  ticket_cb: ['CARTE BANCAIRE', '**** **** **** 4242'],
};

describe('PaiementCarte (F-PAI-04)', () => {
  it("transmet le montant au TPE et ajoute le règlement accepté avec sa référence renvoyée par Rust", async () => {
    const {client, tilo} = transportFactice({
      tilo: (r) => {
        if (r.type !== 'TPE') return undefined;
        return {type: 'TPE', donnees: r.action.action === 'PAYER' ? vue({paiement: accepte}) : vue()};
      },
    });
    const ajoutes: ReglementDto[] = [];
    avec(client, <PaiementCarte montant={500} onAccepte={(r) => ajoutes.push(r)} />);
    await userEvent.click(await screen.findByRole('button', {name: /par carte/}));
    expect(tilo).toHaveBeenCalledWith({
      type: 'TPE',
      action: {action: 'PAYER', montant: 500, moyen: null, remboursement: false},
    });
    expect(ajoutes).toEqual([{moyen: 'CB', montant: 500, ref_externe: accepte.reference_reglement}]);
    expect(await screen.findByText('Paiement accepté, autorisation S00001')).toBeTruthy();
  });

  it('après une coupure, bloque un nouvel essai et propose la reprise (interrogation du TPE)', async () => {
    const suspens = {
      transaction_id: 'P-E01-P01-TX000002',
      tentative: 'P-E01-P01-T00000003',
      phase: 'INITIEE',
      montant: 500,
      moyen: 'CB',
      sens: 'DEBIT',
      commande: 'C1',
      autorisation: null,
      reference_reglement: null,
    };
    const {client, tilo} = transportFactice({
      tilo: (r) => (r.type === 'TPE' ? {type: 'TPE', donnees: vue({tentatives: [suspens]})} : undefined),
    });
    avec(client, <PaiementCarte montant={500} onAccepte={() => {}} />);
    const payer = await screen.findByRole('button', {name: /par carte/});
    expect(payer.hasAttribute('disabled') || payer.getAttribute('aria-disabled') === 'true').toBe(true);
    await userEvent.click(screen.getByRole('button', {name: 'Reprendre (interroger le TPE)'}));
    expect(tilo).toHaveBeenCalledWith({type: 'TPE', action: {action: 'RECONCILIER'}});
  });

  it("ne s'affiche pas sans TPE intégré (TPE autonome, D-TPE-01)", async () => {
    const {client, tilo} = transportFactice({});
    const {container} = avec(client, <PaiementCarte montant={500} onAccepte={() => {}} />);
    await screen.findByText(() => true).catch(() => null);
    expect(tilo).toHaveBeenCalledWith({type: 'TPE', action: {action: 'ETAT'}});
    expect(container.textContent).not.toContain('par carte');
  });
});
