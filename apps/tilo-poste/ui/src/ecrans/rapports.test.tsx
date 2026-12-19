import {render, screen, waitFor} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import {describe, expect, it} from 'vitest';
import {Theme} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';
import type {ReactNode} from 'react';

import {ClientContext} from '../ipc/ClientContext';
import type {ClientPoste} from '../ipc/client';
import type {VueCloture, VueImpression, VuePanier, VueRapportX, VueTicket} from '../ipc/contrat';
import {grille, panierVide, transportFactice} from '../test/clientFactice';
import {Rapports} from './Rapports';
import {TicketRemis} from './TicketRemis';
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

const moyens = [{code: 'CB', libelle: 'Carte bancaire', rendu_autorise: false}];

const ticket: VueTicket = {
  numero: 'E01-P01-00000007',
  source_id: 'P-E01-P01',
  seq: 9,
  hash: 'ab'.repeat(64),
  nature: 'VENTE',
  mode: 'REEL',
  marquages: [],
  date_metier: '2027-01-04',
  horodatage: '2027-01-04T10:00:00.000Z',
  operateur: 'Camille',
  origine: null,
  lignes: [],
  tva: [],
  totaux: {ht: 164, tva: 16, ttc: 180},
  reglements: [{moyen: 'CB', montant: 180, rendu: 0}],
  hors_ligne: false,
};

const impression = (nature: string, rang: number | null): VueImpression => ({
  identifiant: 'P-E01-P01-I00000003',
  document: ticket.numero,
  nature,
  rang,
  imprime: true,
  erreur: null,
  apercu: ['T I C K E T   Z', 'E01-P01-Z00000001'],
});

describe('Grille de vente', () => {
  it('délègue la recherche, la catégorie et le régime du ticket à Rust', async () => {
    const panier: VuePanier = {...panierVide, regime: 'SUR_PLACE', regimes: ['SUR_PLACE', 'A_EMPORTER']};
    const {client, tilo} = transportFactice({
      tilo: (r) => (r.type === 'CHOISIR_REGIME' ? {type: 'PANIER', donnees: {...panier, regime: r.regime}} : undefined),
    });
    avec(client, <Vente panier={panier} onPanier={() => {}} onAbandon={() => {}} onEncaisser={() => {}} />);
    expect(await screen.findByRole('button', {name: /Ajouter Mug Tilo/})).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', {name: 'BOUTIQUE'}));
    expect(tilo).toHaveBeenCalledWith({type: 'ARTICLES', categorie: 'BOUTIQUE', recherche: null});
    await userEvent.type(screen.getByLabelText('Rechercher un article'), 'mu');
    await waitFor(() => expect(tilo).toHaveBeenCalledWith({type: 'ARTICLES', categorie: 'BOUTIQUE', recherche: 'mu'}));
    expect(screen.getByRole('button', {name: 'Sur place'})).toHaveAttribute('aria-pressed', 'true');
    await userEvent.click(screen.getByRole('button', {name: 'À emporter'}));
    expect(tilo).toHaveBeenCalledWith({type: 'CHOISIR_REGIME', regime: 'A_EMPORTER'});
  });

  it('bloque le changement de régime dès la première ligne', async () => {
    const panier: VuePanier = {
      ...panierVide,
      regime: 'SUR_PLACE',
      regimes: ['SUR_PLACE', 'A_EMPORTER'],
      lignes: [
        {
          num: 1,
          code_article: 'CAFE',
          libelle: 'Café',
          quantite_milli: 1000,
          pu: 180,
          brut: 180,
          taux_bp: 1000,
          remises: [],
          remise_manuelle: null,
          prix_reference: null,
        },
      ],
    };
    const {client} = transportFactice({});
    avec(client, <Vente panier={panier} onPanier={() => {}} onAbandon={() => {}} onEncaisser={() => {}} />);
    expect(await screen.findByRole('button', {name: 'À emporter'})).toHaveAttribute('aria-disabled', 'true');
  });

  it("n'affiche aucun choix de régime sans régimes proposés", async () => {
    const {client} = transportFactice({});
    avec(client, <Vente panier={panierVide} onPanier={() => {}} onAbandon={() => {}} onEncaisser={() => {}} />);
    expect(await screen.findByRole('button', {name: /Ajouter Café/})).toBeInTheDocument();
    expect(screen.queryByRole('group', {name: 'Régime de consommation'})).not.toBeInTheDocument();
    expect(grille.total).toBe(2);
  });
});

describe('Ticket remis', () => {
  it("imprime l'original puis demande un responsable au 2e duplicata (D-INA-06)", async () => {
    let duplicatas = 0;
    const {client, tilo} = transportFactice({
      tilo: (r) => {
        if (r.type === 'IMPRIMER') return {type: 'IMPRESSION', donnees: impression('ORIGINAL', null)};
        if (r.type !== 'DUPLICATA') return undefined;
        if (r.responsable === null) {
          duplicatas += 1;
          if (duplicatas > 1) throw {code: 'HABILITATION', message: "l'accord d'un responsable est exigé"};
        }
        return {type: 'TICKET', donnees: {...ticket, marquages: [`DUPLICATA ${duplicatas}`]}};
      },
    });
    let affiche = ticket;
    avec(
      client,
      <TicketRemis
        ticket={ticket}
        etablissement="Tilo"
        moyens={moyens}
        onTicket={(t) => (affiche = t)}
        onNouvelleVente={() => {}}
      />,
    );
    await userEvent.click(screen.getByRole('button', {name: 'Imprimer le ticket'}));
    expect(tilo).toHaveBeenCalledWith({type: 'IMPRIMER', numero: ticket.numero});
    expect(await screen.findByText(/Original imprimé/)).toBeInTheDocument();

    await userEvent.click(screen.getByRole('button', {name: 'Duplicata'}));
    expect(affiche.marquages).toEqual(['DUPLICATA 1']);
    await userEvent.click(screen.getByRole('button', {name: 'Duplicata'}));
    await userEvent.type(await screen.findByLabelText('Identifiant du responsable'), 'RESP-1');
    await userEvent.type(screen.getByLabelText('PIN du responsable'), '9876');
    await userEvent.click(screen.getByRole('button', {name: 'Imprimer le duplicata'}));
    expect(tilo).toHaveBeenLastCalledWith({
      type: 'DUPLICATA',
      numero: ticket.numero,
      motif: 'DEMANDE_CLIENT',
      responsable: {responsable_id: 'RESP-1', pin: '9876'},
    });
  });
});

describe('Rapports', () => {
  const x = (modif: Partial<VueRapportX> = {}): VueRapportX => ({
    mode: 'REEL',
    marquages: [],
    horodatage: '2027-01-04T15:00:00.000Z',
    date_metier: '2027-01-04',
    seq_debut: 3,
    seq_fin_couvert: 12,
    nb_enregistrements: 10,
    // Valeurs volontairement arbitraires : le front affiche ce que Rust renvoie.
    ca: {ht: 1000, tva: 111, ttc: 1234},
    tva: [],
    natures: [{nature: 'VENTE', nb: 2, ttc: 1234}],
    moyens: [{moyen: 'CB', nb: 2, encaisse: 1234, rendu: 0, net: 1234}],
    remises_lignes: 0,
    remises_ticket: 0,
    tickets_hors_ligne: 2,
    especes: null,
    sha512_contenu: 'cd'.repeat(64),
    jet_seq: 13,
    imprime: false,
    erreur_impression: null,
    apercu: [],
    ...modif,
  });
  const z = (remise: boolean): VueCloture => ({
    niveau: 'J',
    numero_niveau: 1,
    date_debut: '2027-01-04',
    date_fin: '2027-01-04',
    ca: {ht: 1000, tva: 111, ttc: 1234},
    perpetuel_ttc: 1234,
    perpetuel_abs_ttc: 1234,
    especes_attendu: null,
    seq: 14,
    hash: 'ef'.repeat(64),
    remise,
  });

  it('affiche le X de Rust et signale une imprimante en erreur sans bloquer', async () => {
    const {client, tilo} = transportFactice({
      tilo: (r) =>
        r.type === 'RAPPORT_X'
          ? {
              type: 'RAPPORT_X',
              donnees: r.imprimer ? x({erreur_impression: 'papier épuisé'}) : x(),
            }
          : undefined,
    });
    avec(client, <Rapports moyens={moyens} />);
    expect(await screen.findByLabelText("Chiffre d'affaires TTC du rapport X")).toHaveTextContent('12,34');
    expect(tilo).toHaveBeenCalledWith({type: 'RAPPORT_X', imprimer: false});
    expect(screen.getByText(/Carte bancaire \(2\)/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', {name: 'Imprimer le X'}));
    expect(tilo).toHaveBeenCalledWith({type: 'RAPPORT_X', imprimer: true});
    expect(await screen.findByText('Imprimante en erreur')).toBeInTheDocument();
    expect(screen.getByText(/papier épuisé/)).toBeInTheDocument();
  });

  it("imprime l'original d'une clôture puis ses duplicatas avec accord d'un responsable", async () => {
    let remise = false;
    let duplicatas = 0;
    const {client, tilo} = transportFactice({
      tilo: (r) => {
        if (r.type === 'RAPPORT_X') return {type: 'RAPPORT_X', donnees: x()};
        if (r.type === 'LISTE_CLOTURES') return {type: 'CLOTURES', donnees: [z(remise)]};
        if (r.type !== 'IMPRIMER_CLOTURE') return undefined;
        if (!remise) {
          remise = true;
          return {type: 'IMPRESSION', donnees: impression('ORIGINAL', null)};
        }
        if (r.responsable === null) {
          duplicatas += 1;
          if (duplicatas > 1) throw {code: 'HABILITATION', message: 'responsable exigé'};
        }
        return {type: 'IMPRESSION', donnees: impression('DUPLICATA', duplicatas)};
      },
    });
    avec(client, <Rapports moyens={moyens} />);
    await userEvent.click(await screen.findByRole('button', {name: 'Imprimer la clôture J n° 1'}));
    expect(tilo).toHaveBeenCalledWith({type: 'IMPRIMER_CLOTURE', seq: 14, motif: null, responsable: null});
    expect(await screen.findByLabelText('Aperçu de la clôture')).toHaveTextContent('E01-P01-Z00000001');

    await userEvent.click(await screen.findByRole('button', {name: 'Duplicata de la clôture J n° 1'}));
    expect(tilo).toHaveBeenCalledWith({type: 'IMPRIMER_CLOTURE', seq: 14, motif: 'CONTROLE', responsable: null});
    await userEvent.click(screen.getByRole('button', {name: 'Duplicata de la clôture J n° 1'}));
    await userEvent.type(await screen.findByLabelText('Identifiant du responsable'), 'RESP-1');
    await userEvent.type(screen.getByLabelText('PIN du responsable'), '9876');
    await userEvent.click(screen.getByRole('button', {name: 'Imprimer le duplicata'}));
    expect(tilo).toHaveBeenCalledWith({
      type: 'IMPRIMER_CLOTURE',
      seq: 14,
      motif: 'CONTROLE',
      responsable: {responsable_id: 'RESP-1', pin: '9876'},
    });
  });
});
