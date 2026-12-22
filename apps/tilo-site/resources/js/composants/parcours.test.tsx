import {act, fireEvent, render, screen} from '@testing-library/react';
import {beforeEach, describe, expect, it, vi} from 'vitest';

type Options = {onFinish?: () => void};

const {post, reload, start, page} = vi.hoisted(() => ({
  post: vi.fn<(url: string, corps: unknown, options?: Options) => void>(),
  reload: vi.fn(),
  start: vi.fn(),
  page: {
    flash: {} as Record<string, unknown>,
    props: {nom: 'Épicerie du Port', simulation: false, commandes: [] as string[]},
  },
}));
vi.mock('@inertiajs/react', async (original) => {
  const {useState} = await import('react');
  return {
    ...(await original<typeof import('@inertiajs/react')>()),
    Head: () => null,
    Link: ({href, children, ...reste}: {href: string; children?: React.ReactNode}) => (
      <a href={href} aria-current={(reste as {'aria-current'?: 'date'})['aria-current']}>
        {children}
      </a>
    ),
    router: {post, reload, on: () => () => {}},
    usePage: () => page,
    usePoll: () => ({start, stop: () => {}}),
    useForm: (initial: Record<string, string>) => {
      const [data, setTout] = useState(initial);
      let transforme = (d: Record<string, string>): unknown => d;
      return {
        data,
        setData: (c: string, v: string) => setTout((d) => ({...d, [c]: v})),
        transform: (f: typeof transforme) => {
          transforme = f;
        },
        post: (url: string, options?: Options) => post(url, transforme(data), options),
        clearErrors: () => {},
        processing: false,
        errors: {},
      };
    },
  };
});

import Acces from '../pages/Acces';
import Carte from '../pages/Carte';
import Coordonnees from '../pages/Coordonnees';
import Panier from '../pages/Panier';
import PaiementSimule from '../pages/PaiementSimule';
import Suivi, {type Commande} from '../pages/Suivi';
import Ticket from '../pages/Ticket';
import type {VuePanier} from '../types';

const ID = '11111111-2222-4333-8444-555555555555';
const panier: VuePanier = {
  lignes: [{code: 'CAFE', libelle: 'Café', quantite: '2', prix: '1,80 €', total: '3,40 €', promotion: true}],
  nombre: '2',
  total: '3,40 €',
  tva: '0,18 €',
  jeu_hash: 'ab',
  total_affiche: 340,
  mention: 'NOTE NON VALANT TICKET',
};
const commande: Commande = {
  id: ID,
  numero: 12,
  etat: 'PAYEE',
  libelle: 'Payée',
  explication: 'Votre paiement est confirmé.',
  creneau: 'mercredi 23 décembre, 08:00 – 08:30',
  lignes: panier.lignes,
  total: '3,40 €',
  mention: panier.mention,
  payable: false,
  ticket_disponible: true,
  actualiser: true,
};

const bouton = (nom: string | RegExp) => screen.getByRole('button', {name: nom});

beforeEach(() => {
  vi.clearAllMocks();
  page.flash = {};
  page.props.simulation = false;
  window.location.hash = '';
});

describe('Carte', () => {
  const carte = (
    <Carte
      libelle="Commande en ligne"
      categories={[
        {code: 'B', libelle: 'Boissons', articles: [{code: 'CAFE', libelle: 'Café', prix: '1,80 €', prix_barre: null, prix_par_quantite: ['3 pour 5,00 €'], quantite: '2'}]},
      ]}
      mention_allergenes="Allergènes."
      panier={panier}
      avis={null}
    />
  );

  it('poste le geste sans prix ni total, une seule fois au double clic', () => {
    render(carte);
    fireEvent.click(bouton('Ajouter Café'));
    fireEvent.click(bouton('Ajouter Café'));
    expect(post).toHaveBeenCalledTimes(1);
    expect(post.mock.calls[0]?.slice(0, 2)).toEqual(['/panier', {article: 'CAFE', action: 'AJOUTER', retour: 'CARTE'}]);
    act(() => post.mock.calls[0]?.[2]?.onFinish?.());
    fireEvent.click(bouton('Retirer un Café'));
    expect(post).toHaveBeenCalledTimes(2);
  });

  it('donne accès aux textes obligatoires et annonce le message du serveur', () => {
    page.flash = {message: 'La carte vient de changer.'};
    render(carte);
    for (const nom of ['Mentions légales', 'Conditions de vente', 'Allergènes']) {
      expect(screen.getByRole('link', {name: nom})).toBeInTheDocument();
    }
    expect(screen.getByText('La carte vient de changer.')).toBeInTheDocument();
    expect(screen.queryByText(/aucun paiement réel/)).toBeNull();
  });
});

describe('Coordonnées', () => {
  // LEG-WEB-01 : bouton « Commander avec obligation de paiement ».
  it('commande une seule fois au double clic, avec la clé et la carte affichée', () => {
    render(
      <Coordonnees
        changement={null}
        panier={panier}
        creneau="demain"
        modes={[
          {code: 'EN_LIGNE', libelle: 'Payer en ligne'},
          {code: 'AU_RETRAIT', libelle: 'Payer au retrait'},
        ]}
        information_allergenes="Café : aucun."
        cle="cle-1"
      />,
    );
    fireEvent.change(screen.getByLabelText(/Nom pour le retrait/), {target: {value: 'Camille'}});
    fireEvent.change(screen.getByLabelText(/Téléphone/), {target: {value: '0601020304'}});
    fireEvent.click(screen.getByRole('radio', {name: 'Payer au retrait'}));
    const envoi = bouton('Commander avec obligation de paiement');
    fireEvent.click(envoi);
    fireEvent.click(envoi);
    expect(post).toHaveBeenCalledTimes(1);
    expect(post.mock.calls[0]?.slice(0, 2)).toEqual([
      '/commandes',
      {nom: 'Camille', telephone: '0601020304', mode: 'AU_RETRAIT', cle: 'cle-1', jeu_hash: 'ab', total_affiche: 340},
    ]);
    expect(screen.getByText('Café : aucun.')).toBeInTheDocument();
    expect(screen.getByText('(promotion déduite)')).toBeInTheDocument();
  });
});

describe('Total changé', () => {
  it("montre l'ancien et le nouveau total sur les deux pages, et rien sinon", () => {
    const changement = {ancien: '12,00 €', nouveau: '15,00 €'};
    const coordonnees = {panier, creneau: 'demain', modes: [], information_allergenes: '', cle: 'c'};
    for (const page of [
      <Panier changement={changement} panier={panier} avis={null} />,
      <Coordonnees {...coordonnees} changement={changement} />,
    ]) {
      const {unmount} = render(page);
      const bloc = screen.getByRole('region', {name: 'Le total a changé'});
      expect(bloc).toHaveTextContent(/Ancien total\s*12,00 €\s*Nouveau total\s*15,00 €/);
      unmount();
    }
    render(<Coordonnees {...coordonnees} changement={null} />);
    expect(screen.queryByText('Le total a changé')).toBeNull();
  });
});

describe('Suivi', () => {
  it('demande de garder le lien, avant le détail de la commande, et dit si la copie échoue', async () => {
    const writeText = vi.fn<(t: string) => Promise<void>>().mockResolvedValueOnce().mockRejectedValueOnce(new Error('refus'));
    vi.stubGlobal('navigator', {...navigator, clipboard: {writeText}});
    render(<Suivi commande={commande} lien="https://site/c#s" />);
    const titre = screen.getByRole('heading', {name: 'Gardez le lien de cette commande'});
    expect(titre.compareDocumentPosition(screen.getByText('Articles commandés'))).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    fireEvent.click(bouton('Copier le lien'));
    expect(await screen.findByText('Lien copié.')).toBeInTheDocument();
    fireEvent.click(bouton('Copier le lien'));
    expect(await screen.findByText(/Copie impossible/)).toBeInTheDocument();
    vi.unstubAllGlobals();
  });

  it('ne demande le ticket que sur clic, une seule fois', () => {
    render(<Suivi commande={commande} lien={null} />);
    expect(post).not.toHaveBeenCalled();
    expect(start).toHaveBeenCalled();
    fireEvent.click(bouton('Obtenir mon ticket'));
    fireEvent.click(bouton('Obtenir mon ticket'));
    expect(post).toHaveBeenCalledTimes(1);
    expect(post.mock.calls[0]?.[0]).toBe(`/commandes/${ID}/ticket`);
  });

  it("n'actualise plus une commande finie et ne propose que ce que le serveur permet", () => {
    render(<Suivi commande={{...commande, etat: 'EXPIREE', ticket_disponible: false, actualiser: false}} lien={null} />);
    expect(start).not.toHaveBeenCalled();
    expect(screen.queryByRole('button', {name: /ticket|Payer|Actualiser/})).toBeNull();
  });
});

describe('Accès par le lien de suivi', () => {
  it('poste le secret du fragment, jamais dans une URL', () => {
    window.location.hash = '#secret-de-suivi';
    render(<Acces commande={ID} refuse={false} />);
    expect(post).toHaveBeenCalledTimes(1);
    expect(post.mock.calls[0]?.slice(0, 2)).toEqual([`/commandes/${ID}/acces`, {secret: 'secret-de-suivi'}]);
  });

  it('secret refusé ou absent : aucune nouvelle demande', () => {
    window.location.hash = '#secret-de-suivi';
    render(<Acces commande={ID} refuse />);
    expect(post).not.toHaveBeenCalled();
    expect(screen.getByRole('heading', {name: 'Commande introuvable'})).toBeInTheDocument();
  });
});

describe('Ticket et simulation', () => {
  it('affiche le ticket au caractère près', () => {
    const texte = '  TICKET DE CAISSE\nCafé            1,80\n';
    render(<Ticket commande={ID} numero="WSHOP1-1" texte={texte} duplicata={1} />);
    expect(screen.getByLabelText('Texte du ticket').textContent).toBe(texte);
    expect(screen.getByRole('heading', {name: /duplicata/})).toBeInTheDocument();
  });

  it('marque la page du prestataire simulé', () => {
    page.props.simulation = true;
    render(<PaiementSimule transaction="T-P1" commande={ID} numero={12} total="3,40 €" />);
    expect(screen.getByText('SIMULATION')).toBeInTheDocument();
    expect(screen.getByText(/aucun paiement réel/)).toBeInTheDocument();
    fireEvent.click(bouton('Refuser la carte'));
    expect(post.mock.calls[0]?.slice(0, 2)).toEqual(['/paiement-simule/T-P1', {issue: 'REFUSER'}]);
  });
});
