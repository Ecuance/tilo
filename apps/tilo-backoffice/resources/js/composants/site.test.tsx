import {fireEvent, render, screen, waitFor, within} from '@testing-library/react';
import {beforeEach, describe, expect, it, vi} from 'vitest';

const {post, get} = vi.hoisted(() => ({post: vi.fn(), get: vi.fn()}));
vi.mock('@inertiajs/react', async (original) => {
  const reel = await original<typeof import('@inertiajs/react')>();
  return {
    ...reel,
    Head: () => null,
    Link: ({href, children}: {href: string; children?: React.ReactNode}) => <a href={href}>{children}</a>,
    router: {post, get},
    usePage: () => ({
      url: '/site/commandes',
      flash: {},
      props: {auth: {compte: null, peut_gerer_catalogue: true, second_facteur: true, droits: ['LECTURE_FISCALE', 'CATALOGUE_GERER']}},
    }),
  };
});

import Commande, {type DetailCommande} from '../pages/Site/Commande';
import Commandes, {type Alerte, type PropsCommandes} from '../pages/Site/Commandes';
import Reglages, {type ReglagesSite} from '../pages/Site/Reglages';

const detail: DetailCommande = {
  id: 'c1',
  numero: 7,
  recue_le: '04/01/2027 09:00',
  creneau: '04/01/2027 12:00-12:15',
  mode: 'Au retrait',
  etat: 'À payer au retrait',
  total: '1,80 €',
  annulation: null,
  lignes: [['Café', '1', '1,80 €']],
  client: null,
  ticket: null,
  ticket_annulation: null,
  historique: [],
  paiements: [],
  reservee_par: null,
  annulable: true,
  remboursement: false,
};

const alerte: Alerte = {
  id: 3,
  commande_id: 'c1',
  libelle: 'Commande encaissée par deux postes',
  conseil: 'Annuler le ticket cité.',
  reference: 'E01-P02-00000009',
  attendu: '1,80 €',
  recu: '1,80 €',
  suites: [],
  traitable: true,
};

const reglages: ReglagesSite = {
  site: 'SHOP1',
  etablissement: 'E01',
  libelle: 'Commande en ligne',
  actif: true,
  ouvert: false,
  version: 2,
  creneaux: [{jour: 1, debut: '12:00', fin: '14:00', duree: '15', capacite: '5', delai: '30'}],
  version_textes: 0,
  mentions_legales: '',
  conditions_vente: '',
  information_allergenes: '',
};

beforeEach(() => {
  post.mockReset();
  get.mockReset();
});

const saisir = (champ: string | RegExp, valeur: string) => fireEvent.change(screen.getByLabelText(champ), {target: {value: valeur}});

describe('commandes du site', () => {
  const liste = (props: Partial<PropsCommandes> = {}) =>
    render(
      <Commandes sites={['SHOP1']} site="SHOP1" filtre="EN_COURS" page={1} suite={false} commandes={[detail]} alertes={[alerte]} refusees={[]} anciennes={[]} anciennes_tronquees={false} peut_traiter {...props} />,
    );

  it('traite une alerte avec ce qui a été fait', async () => {
    liste();
    const fiche = screen.getByRole('listitem', {name: /encaissée par deux postes/});
    const bouton = within(fiche).getByRole('button', {name: 'Marquer traitée'});
    fireEvent.click(bouton);
    expect(post).not.toHaveBeenCalled();
    saisir('Ce qui a été fait', 'Ticket annulé');
    fireEvent.click(within(fiche).getByRole('button', {name: 'Marquer traitée'}));
    await waitFor(() => expect(post).toHaveBeenCalledTimes(1));
    expect(post.mock.calls[0]?.slice(0, 2)).toEqual(['/site/alertes/3/traitement', {site: 'SHOP1', detail: 'Ticket annulé'}]);
  });

  it("ne propose pas de traiter une alerte en remboursement, ni sans le droit", () => {
    const {unmount} = liste({alertes: [{...alerte, traitable: false}]});
    expect(screen.queryByRole('button', {name: 'Marquer traitée'})).toBeNull();
    unmount();
    liste({peut_traiter: false});
    expect(screen.queryByRole('button', {name: 'Marquer traitée'})).toBeNull();
  });

  it('montre à part les commandes payées et jamais retirées', () => {
    liste({commandes: [], anciennes: [{...detail, numero: 3, etat: 'Payée'}], anciennes_tronquees: true});
    const partie = screen.getByRole('region', {name: 'Payées et non retirées'});
    expect(within(partie).getByText('n° 3')).toBeTruthy();
    expect(within(partie).getByText('Seules les plus anciennes sont affichées.')).toBeTruthy();
  });

  it('signale un remboursement refusé', () => {
    liste({refusees: [['c1', 7]]});
    expect(screen.getByText('Commande n° 7 : remboursement refusé')).toBeTruthy();
  });
});

describe("détail d'une commande", () => {
  const fiche = (c: Partial<DetailCommande> = {}, droits = true) =>
    render(<Commande site="SHOP1" commande={{...detail, ...c}} peut_annuler={droits} peut_liberer={droits} />);

  it('annule avec un motif obligatoire', async () => {
    fiche({remboursement: true});
    const bouton = () => screen.getByRole('button', {name: 'Rembourser et annuler'});
    fireEvent.click(bouton());
    expect(post).not.toHaveBeenCalled();
    saisir('Motif', 'ANNULATION_CLIENT');
    saisir('Précision', 'Appel du client');
    fireEvent.click(bouton());
    await waitFor(() => expect(post).toHaveBeenCalledTimes(1));
    expect(post.mock.calls[0]?.slice(0, 2)).toEqual([
      '/site/commandes/c1/annulation',
      {site: 'SHOP1', motif_code: 'ANNULATION_CLIENT', motif: 'Appel du client'},
    ]);
  });

  it("n'offre ni annulation ni levée sans les droits", () => {
    fiche({reservee_par: 'P-E01-P01'}, false);
    expect(screen.queryByRole('button', {name: 'Annuler la commande'})).toBeNull();
    expect(screen.queryByRole('button', {name: 'Lever la réservation'})).toBeNull();
  });

  it('avertit du double encaissement avant de lever une réservation', async () => {
    fiche({reservee_par: 'P-E01-P01', annulable: false});
    expect(screen.getByText('Risque de double encaissement')).toBeTruthy();
    const bouton = () => screen.getByRole('button', {name: 'Lever la réservation'});
    fireEvent.click(bouton());
    expect(post).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('checkbox'));
    fireEvent.click(bouton());
    await waitFor(() => expect(post).toHaveBeenCalledTimes(1));
    expect(post.mock.calls[0]?.slice(0, 2)).toEqual([
      '/site/commandes/c1/liberation',
      {site: 'SHOP1', poste: 'P-E01-P01', risque_accepte: true},
    ]);
  });
});

describe('réglages du site', () => {
  it('dit pourquoi le site est fermé et ne propose aucun texte', () => {
    render(<Reglages sites={['SHOP1']} reglages={reglages} etablissements={['E01']} ecriture_possible />);
    expect(screen.getByText('Les textes obligatoires manquent.')).toBeTruthy();
    for (const champ of ['Mentions légales', 'Conditions de vente', 'Information sur les allergènes']) {
      expect((screen.getByLabelText(champ) as HTMLTextAreaElement).value).toBe('');
    }
    fireEvent.click(screen.getByRole('button', {name: 'Enregistrer les textes'}));
    expect(post).not.toHaveBeenCalled();
  });

  it('envoie les créneaux saisis et la version vue', async () => {
    render(<Reglages sites={['SHOP1']} reglages={reglages} etablissements={['E01']} ecriture_possible />);
    saisir('Commandes par créneau, ligne 1', '8');
    fireEvent.click(screen.getByRole('button', {name: 'Enregistrer le site'}));
    await waitFor(() => expect(post).toHaveBeenCalledTimes(1));
    expect(post.mock.calls[0]?.slice(0, 2)).toEqual([
      '/site/reglages',
      {
        site: 'SHOP1',
        etablissement: 'E01',
        libelle: 'Commande en ligne',
        actif: true,
        version: 2,
        creneaux: [{...reglages.creneaux[0], capacite: '8'}],
      },
    ]);
  });
});
