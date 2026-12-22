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
      url: '/cuisine',
      flash: {},
      props: {auth: {compte: null, peut_gerer_catalogue: true, second_facteur: true, droits: ['CATALOGUE_GERER']}},
    }),
  };
});

import Index, {type Cuisine} from '../pages/Cuisine/Index';

const cuisine: Cuisine = {
  etablissement: 'E01',
  version: 3,
  delai: '15',
  postes: [
    {code: 'CUISINE', libelle: 'Cuisine', capacite: '2', fixe: '5', par_unite: '0:30', parametre: true},
    {code: 'BAR', libelle: 'Bar', capacite: '1', fixe: '5', par_unite: '0', parametre: false},
  ],
  articles: [{code: 'CAFE', libelle: 'Café', fixe: '0:45', par_unite: '0'}],
  choix_articles: [
    {valeur: 'CAFE', libelle: 'Café'},
    {valeur: 'THE', libelle: 'Thé'},
  ],
  preparateurs: [{id: 'p1', nom: 'Zoé', actif: true}],
  taches: [{id: 't1', libelle: 'Éplucher', quantite: '1,5', poste: 'CUISINE', echeance: '11:15', jours: 'lundi, mardi'}],
};

const afficher = (ecriture = true) =>
  render(<Index etablissements={['E01', 'E02']} cuisine={cuisine} ecriture_possible={ecriture} />);

beforeEach(() => {
  post.mockReset();
  get.mockReset();
});

describe('Cuisine', () => {
  it('envoie les temps saisis tels quels, avec la version affichée', async () => {
    afficher();
    fireEvent.change(screen.getByLabelText('Tâches de front, Cuisine'), {target: {value: '4'}});
    fireEvent.change(screen.getByLabelText('Ajouter un article'), {target: {value: 'THE'}});
    fireEvent.change(await screen.findByLabelText('Durée fixe, Thé'), {target: {value: '3:30'}});
    fireEvent.click(screen.getByRole('button', {name: 'Enregistrer les temps'}));
    await waitFor(() => expect(post).toHaveBeenCalledTimes(1));
    const [route, corps] = post.mock.calls[0]!;
    expect(route).toBe('/cuisine/temps');
    expect(corps).toEqual({
      etablissement: 'E01',
      version: 3,
      delai: '15',
      postes: [
        {code: 'CUISINE', capacite: '4', fixe: '5', par_unite: '0:30'},
        {code: 'BAR', capacite: '1', fixe: '5', par_unite: '0'},
      ],
      articles: [
        {code: 'CAFE', fixe: '0:45', par_unite: '0'},
        {code: 'THE', fixe: '3:30', par_unite: ''},
      ],
    });
  });

  it("n'efface un préparateur qu'après confirmation", async () => {
    afficher();
    const ligne = screen.getByRole('listitem', {name: 'Zoé'});
    fireEvent.click(within(ligne).getByRole('button', {name: 'Effacer Zoé'}));
    const oui = await within(ligne).findByRole('button', {name: 'Effacer définitivement Zoé'});
    expect(post).not.toHaveBeenCalled();
    fireEvent.click(oui);
    await waitFor(() => expect(post).toHaveBeenCalledTimes(1));
    expect(post.mock.calls[0]!.slice(0, 2)).toEqual(['/cuisine/preparateurs/p1/effacement', {etablissement: 'E01'}]);
  });

  it('affiche le refus de Rust', async () => {
    post.mockImplementation((_r: string, _c: unknown, o: {onError: (e: object) => void; onFinish: () => void}) => {
      o.onError({formulaire: 'article inconnu'});
      o.onFinish();
    });
    afficher();
    fireEvent.click(screen.getByRole('button', {name: 'Enregistrer les temps'}));
    expect(await screen.findByText('article inconnu')).toBeInTheDocument();
  });

  it('change d’établissement et montre les tâches d’avance', () => {
    afficher();
    expect(screen.getByText('Éplucher')).toBeInTheDocument();
    expect(screen.getByText('11:15')).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('Établissement'), {target: {value: 'E02'}});
    expect(get).toHaveBeenCalledWith('/cuisine', {etablissement: 'E02'});
  });

  it('reste en lecture seule sans chaîne serveur', () => {
    afficher(false);
    expect(screen.getByText('Lecture seule')).toBeInTheDocument();
    expect(screen.queryByRole('button', {name: 'Enregistrer les temps'})).toBeNull();
    expect(screen.queryByRole('button', {name: 'Effacer Zoé'})).toBeNull();
  });
});
