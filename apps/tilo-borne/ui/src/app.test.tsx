import {act, render, screen, waitFor} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import {afterEach, beforeEach, describe, expect, it, vi} from 'vitest';

import {App} from './App';
import {CLE_JETON, creerClient, lireJeton} from './api/client';
import type {Carte, Commande, LigneDemandee, PanierCalcule, VueBorne} from './api/types';

const MENTION = 'Récapitulatif de commande : NOTE NON VALANT TICKET (le justificatif est remis par la caisse)';

const borne: VueBorne = {
  borne_id: 'b-1',
  etablissement: 'E01',
  table: 'T12',
  libelle: 'Terrasse',
  mention: MENTION,
  mention_allergenes: 'Allergènes : information disponible sur demande auprès du personnel.',
};

const carte: Carte = {
  jeu_hash: 'ab',
  categories: [
    {code: 'BOISSONS', libelle: 'Boissons', ordre: 1},
    {code: 'PLATS', libelle: 'Plats', ordre: 2},
  ],
  articles: [
    {code: 'CAFE', libelle: 'Café', categorie: 'BOISSONS', pu_ttc: 180, prix_barre: null, taux_bp: 1000},
    {code: 'PIZZA', libelle: 'Pizza', categorie: 'PLATS', pu_ttc: 1250, prix_par_quantite: [{quantite_min_milli: 3000, total_ttc: 3300}], prix_barre: null, taux_bp: 1000},
  ],
  mention_allergenes: borne.mention_allergenes,
};

// Total volontairement différent d'une multiplication naïve : la PWA doit afficher la valeur de Rust.
const panier: PanierCalcule = {
  lignes: [{code_article: 'CAFE', libelle: 'Café', quantite_milli: 2000, pu_ttc: 180, total_ttc: 359, taux_bp: 1000}],
  total_ht: 326,
  total_tva: 33,
  total_ttc: 359,
  jeu_hash: 'ab',
  mention: MENTION,
};

const commande: Commande = {
  commande_id: 'c-1',
  numero: 42,
  etablissement: 'E01',
  table: 'T12',
  borne_id: 'b-1',
  lignes: panier.lignes,
  total_ttc: 359,
  jeu_hash: 'ab',
  recue_le: '2027-01-04T11:00:00Z',
  etat: 'RECUE',
  ticket: null,
};

function reponse(statut: number, corps: unknown): Response {
  return new Response(JSON.stringify(corps), {status: statut, headers: {'Content-Type': 'application/json'}});
}

/** Serveur dont chaque route se remplace en cours de test. */
function serveur() {
  const routes: Record<string, (corps: Record<string, unknown>) => Response | Promise<Response>> = {
    'GET /api/borne': () => reponse(200, borne),
    'GET /api/carte': () => reponse(200, carte),
    'POST /api/panier': (c) => reponse(200, calcule(c.lignes as LigneDemandee[], 180)),
    'GET /api/commandes': () => reponse(200, []),
    'POST /api/commandes': () => reponse(201, commande),
  };
  const appels: {route: string; corps: Record<string, unknown>}[] = [];
  const f = async (chemin: string | URL | Request, init?: RequestInit) => {
    const route = `${init?.method ?? 'GET'} ${String(chemin)}`;
    const corps = init?.body ? (JSON.parse(String(init.body)) as Record<string, unknown>) : {};
    appels.push({route, corps});
    return routes[route]!(corps);
  };
  const de = (route: string) => appels.filter((a) => a.route === route);
  return {routes, client: creerClient('tilo_borne_abc', f as typeof fetch), de, envois: () => de('POST /api/commandes').map((a) => a.corps)};
}

function calcule(lignes: LigneDemandee[], pu: number): PanierCalcule {
  const milli = lignes[0]?.quantite_milli ?? 0;
  return {...panier, total_ttc: (pu * milli) / 1000, lignes: [{...panier.lignes[0]!, quantite_milli: milli}]};
}

const coupure = (): Response => {
  throw new TypeError('réseau');
};
const envoyer = () => screen.getByRole('button', {name: 'Envoyer la commande'});
// Un bouton Astryx inactif garde le focus : `aria-disabled`, pas `disabled`.
const pretAEnvoyer = () => waitFor(() => expect(envoyer()).not.toHaveAttribute('aria-disabled'));
const ajouter = async () => userEvent.click(await screen.findByRole('button', {name: 'Ajouter Café'}));
const passer = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));

beforeEach(() => window.localStorage.clear());
afterEach(() => vi.useRealTimers());

function transport() {
  const envoyees: Commande[] = [];
  const f = vi.fn(async (chemin: string | URL | Request, init?: RequestInit) => {
    const url = String(chemin);
    const corps = init?.body ? (JSON.parse(String(init.body)) as unknown) : undefined;
    if (url === '/api/borne') return reponse(200, borne);
    if (url === '/api/carte') return reponse(200, carte);
    if (url === '/api/panier') return reponse(200, panier);
    if (url === '/api/commandes' && init?.method === 'POST') {
      envoyees.push(commande);
      return reponse(201, commande);
    }
    if (url === '/api/commandes') return reponse(200, envoyees);
    if (url === '/api/demandes') {
      return reponse(201, {demande_id: 1, etablissement: 'E01', table: 'T12', nature: (corps as {nature: string}).nature, emise_le: 'x'});
    }
    return reponse(404, {code: 'INCONNU', message: 'inconnu'});
  });
  return f;
}

describe('jeton de la borne', () => {
  it('lit le fragment #jeton=, le conserve et efface la barre d’adresse', () => {
    window.localStorage.clear();
    window.history.replaceState(null, '', '/#jeton=tilo_borne_abc');
    expect(lireJeton()).toBe('tilo_borne_abc');
    expect(window.location.hash).toBe('');
    expect(window.localStorage.getItem(CLE_JETON)).toBe('tilo_borne_abc');
    expect(lireJeton()).toBe('tilo_borne_abc');
  });
});

describe('borne de commande à table (F-RES-12)', () => {
  it('affiche la carte, le total calculé par Rust et envoie la commande', async () => {
    const f = transport();
    render(<App client={creerClient('tilo_borne_abc', f)} />);
    expect(await screen.findByText('Table T12')).toBeInTheDocument();
    expect(screen.getByText('Café')).toBeInTheDocument();
    expect(screen.queryByText('Pizza')).not.toBeInTheDocument();
    expect(screen.getByText(MENTION)).toBeInTheDocument();

    await userEvent.click(await screen.findByRole('button', {name: 'Ajouter Café'}));
    await userEvent.click(await screen.findByRole('button', {name: 'Ajouter Café'}));
    expect(await screen.findByText(/Total TTC : 3,59/)).toBeInTheDocument();
    // Le total simulé ne dépend pas de la quantité : attendre explicitement le recalcul après le second ajout.
    await waitFor(() => {
      const dernier = f.mock.calls.filter(([u]) => u === '/api/panier').at(-1);
      expect(JSON.parse(String(dernier?.[1]?.body))).toEqual({lignes: [{code_article: 'CAFE', quantite_milli: 2000}]});
    });
    const appelPanier = f.mock.calls.filter(([u]) => u === '/api/panier').at(-1);
    expect((appelPanier?.[1]?.headers as Record<string, string>).Authorization).toBe('Bearer tilo_borne_abc');

    await userEvent.click(screen.getByRole('button', {name: 'Envoyer la commande'}));
    expect(await screen.findByText(/Commande n° 42 envoyée/)).toBeInTheDocument();
    await waitFor(() => expect(screen.getByText('Reçue')).toBeInTheDocument());
    expect(screen.queryByText(/Total TTC/)).not.toBeInTheDocument();

    await userEvent.click(screen.getByRole('button', {name: "Demander l'addition"}));
    expect(await screen.findByText(/L'addition est demandée/)).toBeInTheDocument();

    await userEvent.click(screen.getByRole('button', {name: 'Plats'}));
    expect(await screen.findByText('Pizza')).toBeInTheDocument();
    expect(screen.getByText(/^3 pour 33,00/)).toBeInTheDocument();
  });

  it('renvoie la même clé tant que la réponse manque, une nouvelle après un changement de panier', async () => {
    const base = transport();
    let coupures = 1;
    const cles: unknown[] = [];
    const f = vi.fn(async (chemin: string | URL | Request, init?: RequestInit) => {
      if (String(chemin) === '/api/commandes' && init?.method === 'POST') {
        cles.push((JSON.parse(String(init.body)) as {cle: unknown}).cle);
        if (coupures-- > 0) throw new TypeError('réseau coupé');
      }
      return base(chemin, init);
    });
    render(<App client={creerClient('tilo_borne_abc', f)} />);
    await userEvent.click(await screen.findByRole('button', {name: 'Ajouter Café'}));
    await userEvent.click(await screen.findByRole('button', {name: 'Envoyer la commande'}));
    expect(await screen.findByText(/Connexion perdue/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', {name: 'Envoyer la commande'}));
    expect(await screen.findByText(/Commande n° 42 envoyée/)).toBeInTheDocument();
    expect(cles[0]).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
    expect(cles[1]).toBe(cles[0]);

    await userEvent.click(screen.getByRole('button', {name: 'Ajouter Café'}));
    await userEvent.click(await screen.findByRole('button', {name: 'Envoyer la commande'}));
    await waitFor(() => expect(cles).toHaveLength(3));
    expect(cles[2]).not.toBe(cles[0]);
  });

  it('affiche le refus d’une borne révoquée', async () => {
    const f = vi.fn(async () =>
      reponse(401, {code: 'JETON', message: 'borne non reconnue ou révoquée : scannez à nouveau le QR code de la table'}),
    );
    render(<App client={creerClient('tilo_borne_revoque', f)} />);
    expect(await screen.findByText(/borne non reconnue ou révoquée/)).toBeInTheDocument();
  });

  it('refuse sans jeton, sans appel réseau', async () => {
    const f = vi.fn();
    render(<App client={creerClient(null, f)} />);
    expect(await screen.findByText(/scannez le QR code/)).toBeInTheDocument();
    expect(f).not.toHaveBeenCalled();
  });
});

describe('prix et panier affichés (SB-01, SB-10)', () => {
  it('total changé à l’envoi : ancien et nouveau total, puis confirmation', async () => {
    const s = serveur();
    render(<App client={s.client} />);
    await ajouter();
    await ajouter();
    expect(await screen.findByText(/Total TTC : 3,60/)).toBeInTheDocument();
    s.routes['POST /api/commandes'] = () => reponse(409, {code: 'CARTE_CHANGEE', message: 'un prix a changé'});
    s.routes['POST /api/panier'] = (c) => reponse(200, calcule(c.lignes as LigneDemandee[], 680));
    await userEvent.click(envoyer());
    const alerte = await screen.findByRole('alert');
    expect(alerte).toHaveTextContent(/Ancien total : 3,60\s*€\s*Nouveau total : 13,60\s*€/);
    expect(s.envois()[0]).toMatchObject({total_affiche: 360});
    s.routes['POST /api/commandes'] = () => reponse(201, commande);
    await pretAEnvoyer();
    await userEvent.click(envoyer());
    expect(await screen.findByText(/Commande n° 42 envoyée/)).toBeInTheDocument();
    expect(s.envois()[1]).toMatchObject({total_affiche: 1360});
  });

  it('bouton inactif tant que le total affiché n’est pas celui des lignes', async () => {
    const s = serveur();
    render(<App client={s.client} />);
    await ajouter();
    await pretAEnvoyer();
    let rendre: (r: Response) => void = () => {};
    s.routes['POST /api/panier'] = () => new Promise<Response>((r) => (rendre = r));
    await ajouter();
    await waitFor(() => expect(envoyer()).toHaveAttribute('aria-disabled', 'true'));
    expect(screen.queryByText(/Total TTC/)).not.toBeInTheDocument();
    await userEvent.click(envoyer());
    expect(s.envois()).toEqual([]);
    await act(async () => rendre(reponse(200, calcule([{code_article: 'CAFE', quantite_milli: 2000}], 180))));
    expect(await screen.findByText(/Total TTC : 3,60/)).toBeInTheDocument();
    await pretAEnvoyer();
  });

  it('envoi sans réponse puis panier changé : même clé, et pas de seconde commande', async () => {
    const s = serveur();
    render(<App client={s.client} />);
    await ajouter();
    await pretAEnvoyer();
    s.routes['POST /api/commandes'] = coupure;
    await userEvent.click(envoyer());
    expect(await screen.findByText(/L’envoi n’est pas confirmé/)).toBeInTheDocument();
    s.routes['POST /api/commandes'] = () => reponse(409, {code: 'CLE_REUTILISEE', message: 'déjà envoyée'});
    s.routes['GET /api/commandes'] = () => reponse(200, [commande]);
    await ajouter();
    await pretAEnvoyer();
    await userEvent.click(envoyer());
    expect(await screen.findByText(/envoi précédent avait bien été reçu/)).toBeInTheDocument();
    expect(await screen.findByText('Commande n° 42')).toBeInTheDocument();
    const [a, b] = s.envois();
    expect(b?.cle).toBe(a?.cle);
    // Une commande de plus, voulue : nouvelle clé.
    s.routes['POST /api/commandes'] = () => reponse(201, commande);
    await userEvent.click(envoyer());
    await waitFor(() => expect(s.envois()).toHaveLength(3));
    expect(s.envois()[2]?.cle).not.toBe(a?.cle);
  });

  it('page rechargée après un envoi sans réponse : panier et clé retrouvés', async () => {
    const s = serveur();
    s.routes['POST /api/commandes'] = coupure;
    const {unmount} = render(<App client={s.client} />);
    await ajouter();
    await pretAEnvoyer();
    await userEvent.click(envoyer());
    await screen.findByText(/L’envoi n’est pas confirmé/);
    unmount();
    s.routes['POST /api/commandes'] = () => reponse(200, commande);
    render(<App client={s.client} />);
    expect(await screen.findByText(/L’envoi n’est pas confirmé/)).toBeInTheDocument();
    await pretAEnvoyer();
    await userEvent.click(envoyer());
    expect(await screen.findByText(/Commande n° 42 envoyée/)).toBeInTheDocument();
    expect(s.envois()[1]).toEqual(s.envois()[0]);
    expect(window.localStorage.getItem('tilo-borne-envoi')).toBeNull();
  });
});

describe('tablette ouverte pendant des jours (SB-09)', () => {
  it('nouvel essai au démarrage, puis carte et prix relus', async () => {
    vi.useFakeTimers();
    const s = serveur();
    s.routes['GET /api/carte'] = coupure;
    render(<App client={s.client} />);
    await passer(0);
    expect(screen.getByText(/Nouvel essai automatique/)).toBeInTheDocument();
    s.routes['GET /api/carte'] = () => reponse(200, carte);
    await passer(5_000);
    expect(screen.getByText('Café')).toBeInTheDocument();
    const [cafe, pizza] = carte.articles;
    s.routes['GET /api/carte'] = () => reponse(200, {...carte, articles: [{...cafe!, pu_ttc: 680}, pizza]});
    await passer(60_000);
    expect(screen.getByText(/6,80/)).toBeInTheDocument();
  });

  it('jeu du panier différent : carte relue sans attendre ; article retiré enlevé du panier', async () => {
    const s = serveur();
    render(<App client={s.client} />);
    await screen.findByText('Café');
    s.routes['POST /api/panier'] = () => reponse(200, {...panier, jeu_hash: 'cd'});
    s.routes['GET /api/carte'] = () => reponse(200, {...carte, jeu_hash: 'cd', articles: [{...carte.articles[1], categorie: 'BOISSONS'}]});
    await ajouter();
    expect(await screen.findByText(/n’est plus proposé/)).toBeInTheDocument();
    expect(screen.queryByText(/Total TTC/)).not.toBeInTheDocument();
    expect(s.de('GET /api/carte')).toHaveLength(2);
  });

  it('suivi coupé : le dit ; borne révoquée : n’affiche plus rien', async () => {
    vi.useFakeTimers();
    const s = serveur();
    s.routes['GET /api/commandes'] = () => reponse(200, [commande]);
    render(<App client={s.client} />);
    await passer(0);
    expect(screen.getByText('Commande n° 42')).toBeInTheDocument();
    s.routes['GET /api/commandes'] = coupure;
    await passer(10_000);
    expect(screen.getByText(/Suivi non actualisé depuis/)).toBeInTheDocument();
    s.routes['GET /api/commandes'] = () => reponse(401, {code: 'JETON', message: 'borne révoquée'});
    await passer(10_000);
    expect(screen.getByText('borne révoquée')).toBeInTheDocument();
    expect(screen.queryByText('Commande n° 42')).not.toBeInTheDocument();
  });
});
