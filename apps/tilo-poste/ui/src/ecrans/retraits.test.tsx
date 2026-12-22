import {render, screen, waitFor} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import {describe, expect, it, vi} from 'vitest';
import {Theme} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';

import {ClientContext} from '../ipc/ClientContext';
import type {VueCommandeRetrait, VueCommandesRetrait, VuePanier} from '../ipc/contrat';
import {panierVide, transportFactice} from '../test/clientFactice';
import {Retraits} from './Retraits';

const commande: VueCommandeRetrait = {
  commande_id: '0b9f6c1e-1111-4222-8333-444455556666',
  numero: 7,
  etat: 'PAYEE_A_RETIRER',
  mode: 'AU_RETRAIT',
  nom: 'Camille Durand',
  creneau_debut: '2027-01-04T11:00:00.000Z',
  creneau_fin: '2027-01-04T11:15:00.000Z',
  total_ttc: 360,
  lignes: [{code_article: 'CAFE', libelle: 'Café', quantite_milli: 2000, total_ttc: 360}],
  reservee_par: null,
  reservee_ici: false,
  reservation_demandee: false,
};

function file(commandes: VueCommandeRetrait[], reste: Partial<VueCommandesRetrait> = {}): VueCommandesRetrait {
  return {
    commandes,
    en_attente_envoi: 0,
    lue_le: '2027-01-04T10:50:00.000Z',
    erreur: null,
    avis: null,
    reprise: null,
    ecart: null,
    ...reste,
  };
}

function afficher(initiale: VueCommandesRetrait, apres: VueCommandesRetrait = initiale) {
  const repris: VuePanier = {...panierVide, totaux: {ht: 341, tva: 19, ttc: 360}, commande: 'P-E01-P01-PANIER-1-1'};
  let vue = initiale;
  const {client, tilo} = transportFactice({
    tilo: (r) => {
      if (r.type === 'COMMANDES_RETRAIT') return {type: 'COMMANDES_RETRAIT', donnees: vue};
      if (r.type === 'ENCAISSER_RETRAIT') {
        vue = apres;
        return {type: 'PANIER', donnees: repris};
      }
      if (r.type === 'RESERVER_RETRAIT' || r.type === 'LIBERER_RETRAIT' || r.type === 'REMETTRE_RETRAIT') {
        vue = apres;
        return {type: 'COMMANDES_RETRAIT', donnees: vue};
      }
      return undefined;
    },
  });
  const onPanier = vi.fn();
  const onEncaisser = vi.fn();
  render(
    <ClientContext.Provider value={client}>
      <Theme theme={neutralTheme} mode="light">
        <Retraits onPanier={onPanier} onEncaisser={onEncaisser} />
      </Theme>
    </ClientContext.Provider>,
  );
  return {tilo, onPanier, onEncaisser, repris};
}

const bouton = (name: string) => screen.queryByRole('button', {name});

describe('Commandes du site à remettre (F-WEB-03)', () => {
  it("n'encaisse qu'après la réservation accordée par le serveur", async () => {
    const {tilo} = afficher(file([commande]), file([{...commande, reservation_demandee: true}], {en_attente_envoi: 1}));
    expect(await screen.findByText(/Commande n° 7/)).toBeInTheDocument();
    expect(screen.getByText(/Camille Durand/)).toBeInTheDocument();
    expect(bouton('Encaisser')).toBeNull();
    await userEvent.click(screen.getByRole('button', {name: 'Réserver pour encaisser'}));
    expect(tilo).toHaveBeenCalledWith({type: 'RESERVER_RETRAIT', commande_id: commande.commande_id});
    expect(await screen.findByText(/Réservation demandée au serveur/)).toBeInTheDocument();
    expect(bouton('Encaisser')).toBeNull();
    expect(bouton('Réserver pour encaisser')).toBeNull();
  });

  it('encaisse une commande réservée ici', async () => {
    const reservee = {...commande, reservee_par: 'P-E01-P01', reservee_ici: true};
    const {tilo, onPanier, onEncaisser, repris} = afficher(
      file([reservee]),
      file([reservee], {reprise: reservee.commande_id, ecart: 0}),
    );
    await userEvent.click(await screen.findByRole('button', {name: 'Encaisser'}));
    await waitFor(() => expect(onEncaisser).toHaveBeenCalled());
    expect(onPanier).toHaveBeenCalledWith(repris);
    expect(tilo).toHaveBeenCalledWith({type: 'ENCAISSER_RETRAIT', commande_id: commande.commande_id});
  });

  it('signale un total différent de celui annoncé au client avant de poursuivre', async () => {
    const reservee = {...commande, reservee_par: 'P-E01-P01', reservee_ici: true};
    const {onEncaisser} = afficher(file([reservee]), file([reservee], {reprise: reservee.commande_id, ecart: 20}));
    await userEvent.click(await screen.findByRole('button', {name: 'Encaisser'}));
    expect(await screen.findByText(/Total différent de celui annoncé au client/)).toBeInTheDocument();
    expect(onEncaisser).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole('button', {name: 'Poursuivre l’encaissement'}));
    expect(onEncaisser).toHaveBeenCalled();
  });

  it('ne propose aucun encaissement pour une commande payée ou réservée ailleurs', async () => {
    const payee: VueCommandeRetrait = {...commande, commande_id: 'a', numero: 8, etat: 'PRETE', mode: 'EN_LIGNE'};
    const ailleurs: VueCommandeRetrait = {...commande, commande_id: 'b', numero: 9, reservee_par: 'P-E01-P02'};
    const {tilo} = afficher(file([payee, ailleurs], {avis: 'commande n° 9 déjà réservée'}), file([ailleurs]));
    expect(await screen.findByText('Payée en ligne')).toBeInTheDocument();
    expect(screen.getByText(/Réservée par P-E01-P02/)).toBeInTheDocument();
    expect(screen.getByText('commande n° 9 déjà réservée')).toBeInTheDocument();
    expect(bouton('Encaisser')).toBeNull();
    expect(bouton('Réserver pour encaisser')).toBeNull();
    await userEvent.click(screen.getByRole('button', {name: 'Remettre au client'}));
    expect(tilo).toHaveBeenCalledWith({type: 'REMETTRE_RETRAIT', commande_id: 'a'});
    await waitFor(() => expect(screen.queryByText('Payée en ligne')).not.toBeInTheDocument());
  });
});
