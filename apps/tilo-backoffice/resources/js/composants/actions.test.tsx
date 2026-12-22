import {fireEvent, render, screen, waitFor, within} from '@testing-library/react';
import {beforeEach, describe, expect, it, vi} from 'vitest';

const {post, get, auth, page} = vi.hoisted(() => ({
  post: vi.fn(),
  get: vi.fn(),
  auth: {verification: null as string | null},
  page: {url: '/catalogue', errors: {} as Record<string, string>},
}));
vi.mock('@inertiajs/react', async (original) => {
  const reel = await original<typeof import('@inertiajs/react')>();
  const {useState} = await import('react');
  return {
    ...reel,
    Head: () => null,
    Link: ({href, children}: {href: string; children?: React.ReactNode}) => <a href={href}>{children}</a>,
    router: {post, get},
    // Formulaire minimal : même contrat que useForm, envoi par le router observé.
    useForm: (initial: Record<string, unknown>) => {
      const [data, setData] = useState(initial);
      let transformer = (d: Record<string, unknown>) => d;
      return {
        data,
        errors: {},
        processing: false,
        setData: (c: string, v: unknown) => setData((d) => ({...d, [c]: v})),
        transform: (f: typeof transformer) => (transformer = f),
        post: (route: string, options: unknown) => post(route, transformer(data), options),
        reset: () => setData(initial),
      };
    },
    usePage: () => ({
      url: page.url,
      flash: {},
      props: {
        errors: page.errors,
        auth: {compte: null, peut_gerer_catalogue: true, second_facteur: !auth.verification, ...auth, droits: ['CATALOGUE_GERER']},
      },
    }),
  };
});

import Article from '../pages/Catalogue/Article';
import Promotions, {type Promotion} from '../pages/Catalogue/Promotions';
import Securite from '../pages/Compte/Securite';
import Erreur from '../pages/Erreur';
import Exports from '../pages/Exports/Index';
import Reglages from '../pages/Site/Reglages';
import Tableau from '../pages/Tableau';
import {instantFr, versLocal} from '../dates';
import {versIso} from '../webauthn';

const references = {
  categories: [{valeur: 'c', libelle: 'Boissons'}],
  classes: [{valeur: 'k', libelle: 'BOISSON'}],
  listes: [{valeur: 'l', libelle: 'BASE'}],
  articles: [{valeur: 'a', libelle: 'Café'}],
  etablissements: ['E01'],
};
const clic = (nom: string) => fireEvent.click(screen.getByRole('button', {name: nom}));

beforeEach(() => {
  post.mockReset();
  get.mockReset();
  auth.verification = null;
  page.url = '/catalogue';
  page.errors = {};
});

describe('actions définitives', () => {
  it("n'envoie qu'un export, après confirmation, même en double clic", () => {
    render(<Exports exports={[]} />);
    clic('Lancer un export de contrôle');
    expect(post).not.toHaveBeenCalled();
    const bouton = screen.getByRole('button', {name: "Lancer l'export"});
    fireEvent.click(bouton);
    fireEvent.click(bouton);
    expect(post).toHaveBeenCalledTimes(1);
    expect(post.mock.calls[0]?.[0]).toBe('/exports');
  });
});

describe('second facteur', () => {
  it('prévient avant la saisie et dit pourquoi un envoi est refusé', () => {
    auth.verification = 'VERIFIER';
    const {rerender} = render(<Exports exports={[]} />);
    expect(screen.getByText('Rien ne peut être enregistré sans clé de sécurité vérifiée')).toBeInTheDocument();
    expect(screen.getByRole('button', {name: 'Vérifier ma clé'})).toBeInTheDocument();
    page.errors = {second_facteur: "Rien n'est enregistré"};
    rerender(<Exports exports={[]} />);
    expect(screen.getByText("Rien n'est enregistré")).toBeInTheDocument();
  });

  it("envoie enrôler une clé quand le compte n'en a pas", () => {
    auth.verification = 'ENROLER';
    render(<Exports exports={[]} />);
    expect(screen.queryByRole('button', {name: 'Vérifier ma clé'})).toBeNull();
    expect(screen.getByText(/pas encore de clé/)).toBeInTheDocument();
  });

  it('la page 403 ne parle plus de gestionnaire et offre un retour', () => {
    render(<Erreur error={{status: 403, message: 'Forbidden'}} />);
    expect(screen.getByRole('heading', {level: 1, name: 'Erreur 403'})).toBeInTheDocument();
    expect(screen.getByText(/n'a pas le droit/)).toBeInTheDocument();
    expect(screen.getByRole('button', {name: 'Revenir en arrière'})).toBeInTheDocument();
  });

  const cle = {nom: 'Perdue', enrolee: 'x', utilisee: 'y', uv: true, algorithme: 'ES384', retiree: null};
  const securite = (cles: (typeof cle & {id: number})[]) =>
    render(<Securite cles={cles} verifie options={null} codes_restants={8} codes={null} politique="DROITS_FISCAUX" />);

  it('retire une clé après confirmation', () => {
    page.url = '/compte/securite';
    securite([{...cle, id: 1}, {...cle, id: 2, nom: 'Neuve'}]);
    clic('Retirer Perdue');
    clic('Confirmer le retrait de Perdue');
    expect(post.mock.calls[0]?.[0]).toBe('/compte/securite/cles/1/retrait');
  });

  it('ne propose pas de retirer la dernière clé en service', () => {
    page.url = '/compte/securite';
    securite([{...cle, id: 1}]);
    expect(screen.queryByRole('button', {name: 'Retirer Perdue'})).toBeNull();
    expect(screen.getByText(/Dernière clé en service/)).toBeInTheDocument();
  });
});

describe('fiche article', () => {
  const article = {
    id: 'a1', version: 1, derniere: 2, effet: '2027-01-01', code: 'THE', libelle: 'Thé', categorie: 'c', classe_fiscale: 'k',
    nature: 'STANDARD', nature_operation: 'BIEN', unite: 'PIECE', mode_quantite: 'ENTIERE', prix_libre: false, actif: true,
  };

  it('montre les changements programmés et envoie les versions lues', () => {
    render(
      <Article
        references={references}
        article={article}
        programmes={[{version: 2, depuis: '2027-02-01', changements: [['Libellé', 'Thé', 'Thé vert']]}]}
        prix={[]}
        historique={[]}
      />,
    );
    expect(screen.getByText(/À partir du 01\/02\/2027 : Libellé « Thé » devient « Thé vert »/)).toBeInTheDocument();
    clic('Enregistrer une nouvelle version');
    expect(post.mock.calls[0]?.[0]).toBe('/catalogue/articles/a1');
    expect(post.mock.calls[0]?.[1]).toMatchObject({version: 1, derniere: 2, libelle: 'Thé'});
  });
});

describe('promotions', () => {
  const promo: Promotion = {
    id: 'p1', version: 3, etat: 'EN_COURS', code: 'PR', libelle: 'Remise', valeur: 'remise 50 %', type_valeur: 'REMISE_POURCENT', valeur_saisie: '50',
    debut: '2027-01-04T08:00:12.345Z', fin: null, etablissements: [], articles: ['a'], quantite_min: '0', cumulable: false, priorite: 4,
    annonce_reduction: false, prix_reference: [],
  };

  it('arrête une promotion en cours', () => {
    render(<Promotions references={references} promotions={[promo]} />);
    clic('Arrêter PR');
    clic("Confirmer l'arrêt");
    expect(post.mock.calls[0]?.slice(0, 2)).toEqual(['/catalogue/promotions/p1/arret', {version: 3}]);
  });

  it('corrige la fin sans toucher au reste, début exact compris', async () => {
    render(<Promotions references={references} promotions={[promo]} />);
    clic('Corriger PR');
    expect(screen.getByLabelText('Valeur (€ ou %)')).toHaveAttribute('aria-disabled', 'true');
    fireEvent.change(screen.getByLabelText('Fin (facultative)'), {target: {value: '2027-02-01T08:00'}});
    clic('Enregistrer la correction');
    await waitFor(() => expect(post).toHaveBeenCalledTimes(1));
    expect(post.mock.calls[0]?.[0]).toBe('/catalogue/promotions/p1');
    expect(post.mock.calls[0]?.[1]).toMatchObject({
      version: 3, priorite: 4, valeur: '50', debut: promo.debut, fin: versIso('2027-02-01T08:00'), articles: ['a'],
    });
  });

  it("n'offre aucune action sur une promotion terminée", () => {
    render(<Promotions references={references} promotions={[{...promo, etat: 'TERMINEE'}]} />);
    expect(within(screen.getByRole('table')).queryByRole('button')).toBeNull();
  });
});

describe('tableau de bord et réglages', () => {
  it('explique une période refusée', () => {
    render(<Tableau du="2020-01-01" au="2030-01-01" tableau={null} refus="366 jours au plus" />);
    expect(screen.getByText('366 jours au plus')).toBeInTheDocument();
  });

  const reglages = {
    site: 'SHOP1', etablissement: 'E01', libelle: 'Site', actif: true, ouvert: false, version: 1, creneaux: [],
    version_textes: 0, mentions_legales: '', conditions_vente: '', information_allergenes: '',
  };

  it("la création d'un autre site s'annule, et se referme au succès", () => {
    render(<Reglages sites={['SHOP1']} reglages={reglages} etablissements={['E01']} ecriture_possible />);
    clic('Créer un autre site');
    clic('Annuler');
    expect(screen.getByRole('heading', {name: 'Site SHOP1'})).toBeInTheDocument();
    post.mockImplementation((_r: string, _c: unknown, o: {onSuccess?: () => void}) => o.onSuccess?.());
    clic('Créer un autre site');
    clic('Créer le site');
    expect(screen.getByRole('heading', {name: 'Site SHOP1'})).toBeInTheDocument();
  });

  it('fige tout en lecture seule', () => {
    render(<Reglages sites={['SHOP1']} reglages={reglages} etablissements={['E01']} ecriture_possible={false} />);
    expect(screen.getByLabelText('Le site prend des commandes')).toBeDisabled();
  });
});

describe('instants', () => {
  it("un instant passe par le champ local et revient à la minute près", () => {
    expect(versIso(versLocal('2027-01-04T08:00:00.000Z'))).toBe('2027-01-04T08:00:00.000Z');
    expect(versLocal(null)).toBe('');
    expect(instantFr('illisible')).toBe('illisible');
  });
});
