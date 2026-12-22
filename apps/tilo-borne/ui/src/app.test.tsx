import {render, screen, waitFor} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import {describe, expect, it, vi} from 'vitest';

import {App} from './App';
import {CLE_JETON, creerClient, lireJeton} from './api/client';
import type {Carte, Commande, PanierCalcule, VueBorne} from './api/types';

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
