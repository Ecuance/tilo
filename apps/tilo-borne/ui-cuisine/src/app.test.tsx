import {act, render, screen, waitFor, within} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import {beforeEach, describe, expect, it, vi} from 'vitest';

import {App} from './App';
import {CLE_JETON, creerClient, lireJeton} from './api/client';
import type {Planning, Tache} from './api/types';

function tache(t: Partial<Tache>): Tache {
  return {
    id: 'BON:b:1',
    rang: 0,
    groupe: 'MAINTENANT',
    poste: 'FOUR',
    libelle_poste: 'Four',
    quantite: '3',
    libelle: 'Pizza reine',
    origine: 'Site n° 41',
    promesse: 'pour 12:15',
    debut: null,
    etat: 'A_FAIRE',
    preparateur: null,
    preparateur_id: null,
    retard: null,
    signal: null,
    actions: ['PRENDRE'],
    ...t,
  };
}

function planning(p: Partial<Planning> = {}): Planning {
  return {
    heure: '12:04',
    titre: 'Four',
    ecran: 'Écran du four',
    role: 'PREPARATEUR',
    en_retard: 0,
    retards_prevus: 0,
    taches: [tache({})],
    preparateurs: [
      {id: 'p-sam', nom: 'Sam'},
      {id: 'p-lea', nom: 'Léa'},
    ],
    alertes: [],
    pilotage: null,
    ...p,
  };
}

const prise = () =>
  planning({
    taches: [tache({etat: 'EN_COURS', rang: 1, preparateur: 'Sam', preparateur_id: 'p-sam', actions: ['TERMINER', 'RENDRE']})],
  });

const pilotage = (): Partial<Planning> => ({
  role: 'RESPONSABLE',
  pilotage: {
    quarts: ['12:00', '12:15'],
    charge: [
      {
        poste: 'FOUR',
        libelle: 'Four',
        capacite: 2,
        quarts: [
          {taches: 3, pourcent: 100},
          {taches: 1, pourcent: 40},
        ],
      },
    ],
    taches_avance: [
      {id: 'a-1', libelle: 'Pâtons', quantite: '20', libelle_poste: 'Four', echeance: 'avant 17:00', jours: 'lun dès le 04/01'},
    ],
    postes: [{code: 'FOUR', libelle: 'Four'}],
  },
});

const reponse = (statut: number, corps: unknown) => new Response(JSON.stringify(corps), {status: statut});

/** Serveur simulé : `lecture` et `action` se règlent pendant le test. */
function serveur(vue: Planning) {
  const s = {
    lecture: (): Response => reponse(200, vue),
    action: (): Response => reponse(200, vue),
    envois: [] as {chemin: string; corps: Record<string, unknown> | undefined}[],
  };
  const transport = vi.fn(async (chemin: string | URL | Request, init?: RequestInit) => {
    if (init?.method !== 'POST') return s.lecture();
    s.envois.push({chemin: String(chemin), corps: init.body ? JSON.parse(String(init.body)) : undefined});
    return s.action();
  });
  return {s, client: creerClient('tilo_kds_x', transport as unknown as typeof fetch), transport};
}

const panne = (): Response => {
  throw new TypeError('réseau');
};

// L'action d'un bouton Astryx part dans une transition : son effet s'attend, il ne se lit pas aussitôt.
const attendre = (ms: number) => act(() => new Promise((r) => setTimeout(r, ms)));

beforeEach(() => {
  window.sessionStorage.clear();
  window.localStorage.clear();
});

describe('jeton de l’écran', () => {
  it('lit le fragment, l’efface et l’envoie en Bearer', async () => {
    window.history.replaceState(null, '', '/cuisine/planning#jeton=tilo_kds_abc');
    expect(lireJeton()).toBe('tilo_kds_abc');
    expect(window.location.hash).toBe('');
    expect(window.sessionStorage.getItem(CLE_JETON)).toBe('tilo_kds_abc');
    const {client, transport} = serveur(planning());
    await client.lire();
    expect((transport.mock.calls[0]?.[1]?.headers as Record<string, string>).Authorization).toBe('Bearer tilo_kds_x');
  });
});

describe('tablette redémarrée en plein service', () => {
  it('retrouve son écran ; un autre onglet garde le sien', () => {
    window.history.replaceState(null, '', '/cuisine/planning#jeton=tilo_kds_abc');
    lireJeton();
    window.sessionStorage.clear();
    expect(lireJeton()).toBe('tilo_kds_abc');
    window.sessionStorage.setItem(CLE_JETON, 'tilo_kds_bar');
    expect(lireJeton()).toBe('tilo_kds_bar');
  });

  it('renvoie l’action restée sans réponse, sous le même écran seulement', async () => {
    const {client, s} = serveur(planning());
    const {unmount} = render(<App client={client} />);
    const prendre = await screen.findByRole('button', {name: 'Prendre 3 × Pizza reine'});
    s.lecture = panne;
    s.action = panne;
    await userEvent.click(prendre);
    expect(await screen.findByText(/En attente d’envoi/)).toBeInTheDocument();
    unmount();
    window.sessionStorage.clear();
    const perdue = s.envois[0];

    const autre = serveur(planning());
    const bar = render(<App client={{...autre.client, ecran: 'tilo_kds_bar'}} />);
    await screen.findByRole('button', {name: 'Prendre 3 × Pizza reine'});
    expect(autre.s.envois).toEqual([]);
    bar.unmount();

    const apres = serveur(planning());
    apres.s.action = () => reponse(200, prise());
    apres.s.lecture = apres.s.action;
    render(<App client={apres.client} />);
    await screen.findByRole('button', {name: 'Terminer 3 × Pizza reine'});
    expect(apres.s.envois).toEqual([perdue]);
  });
});

describe('écran du préparateur (F-RES-07)', () => {
  it('range les tâches et dit le retard par un mot', async () => {
    const {client} = serveur(
      planning({
        en_retard: 2,
        taches: [
          tache({retard: 'En retard de 6 min'}),
          tache({id: 'b', groupe: 'ENSUITE', debut: '12:08', libelle: 'Lasagnes', origine: 'Table 4', promesse: null}),
          tache({id: 'c', groupe: 'AVANCE', libelle: 'Pâtons', quantite: '20', promesse: 'avant 17:00'}),
        ],
      }),
    );
    render(<App client={client} />);
    const maintenant = await screen.findByRole('region', {name: 'Maintenant'});
    expect(maintenant).toHaveTextContent('3 × Pizza reine');
    expect(maintenant).toHaveTextContent('En retard de 6 min');
    expect(screen.getByText('2 en retard')).toBeInTheDocument();
    expect(screen.getByRole('region', {name: 'Ensuite'})).toHaveTextContent('Commencer à 12:08');
    expect(screen.getByRole('region', {name: "Tâches d'avance"})).toHaveTextContent('avant 17:00');
    expect(screen.queryByRole('button', {name: 'Pilotage'})).not.toBeInTheDocument();
  });

  it('prend au clavier avec le prénom choisi, puis n’enchaîne pas sur « Terminer »', async () => {
    const {client, s} = serveur(planning());
    render(<App client={client} />);
    await userEvent.click(await screen.findByRole('radio', {name: 'Sam'}));
    s.action = () => reponse(200, prise());
    s.lecture = s.action;
    screen.getByRole('button', {name: 'Prendre 3 × Pizza reine'}).focus();
    await userEvent.keyboard('{Enter}');
    await waitFor(() =>
      expect(s.envois).toEqual([
        {chemin: '/api/cuisine/taches/BON%3Ab%3A1', corps: {action: 'PRENDRE', rang: 0, preparateur: 'p-sam'}},
      ]),
    );
    // Second appui aussitôt : sans effet ; le focus reste sur la tâche.
    expect(await screen.findByText('En cours : Sam')).toBeInTheDocument();
    await userEvent.keyboard('{Enter}');
    expect(s.envois).toHaveLength(1);
    expect(screen.getByRole('region', {name: 'Maintenant'})).toContainElement(document.activeElement as HTMLElement);
    await attendre(1000);
    await userEvent.tab();
    await userEvent.keyboard('{Enter}');
    await waitFor(() => expect(s.envois[1]?.corps).toEqual({action: 'TERMINER', rang: 1, preparateur: null}));
  });

  it('signale une tâche annulée en cours et la retire', async () => {
    const {client, s} = serveur(
      planning({
        taches: [
          tache({etat: 'EN_COURS', rang: 1, actions: ['RETIRER'], signal: {nature: 'ANNULEE', texte: 'Annulée : arrêter la préparation'}}),
        ],
      }),
    );
    render(<App client={client} />);
    expect(await screen.findByText('Annulée : arrêter la préparation')).toBeInTheDocument();
    s.action = () => reponse(200, planning({taches: []}));
    s.lecture = s.action;
    await userEvent.click(screen.getByRole('button', {name: 'Retirer 3 × Pizza reine'}));
    await waitFor(() => expect(s.envois[0]?.corps).toEqual({action: 'RETIRER', rang: 1, preparateur: null}));
    expect(await screen.findByText('Rien à préparer pour le moment.')).toBeInTheDocument();
  });

  it('tâche terminée au clavier : le focus passe à la suivante', async () => {
    const suivante = tache({id: 'b', libelle: 'Lasagnes'});
    const {client, s} = serveur(planning({taches: [...prise().taches, suivante]}));
    render(<App client={client} />);
    (await screen.findByRole('button', {name: 'Terminer 3 × Pizza reine'})).focus();
    s.action = () => reponse(200, planning({taches: [suivante]}));
    s.lecture = s.action;
    await userEvent.keyboard('{Enter}');
    await waitFor(() => expect(screen.queryByText('3 × Pizza reine')).not.toBeInTheDocument());
    await waitFor(() => expect(screen.getByRole('listitem')).toHaveFocus());
  });

  it('garde l’écran et renvoie l’action après une perte du serveur', async () => {
    const {client, s} = serveur(planning());
    render(<App client={client} />);
    const prendre = await screen.findByRole('button', {name: 'Prendre 3 × Pizza reine'});
    s.lecture = panne;
    s.action = panne;
    await userEvent.click(prendre);
    expect(await screen.findByText(/Serveur injoignable/)).toBeInTheDocument();
    expect(screen.getByText('3 × Pizza reine')).toBeInTheDocument();
    expect(screen.getByText(/En attente d’envoi/)).toBeInTheDocument();
    s.action = () => reponse(200, prise());
    s.lecture = s.action;
    expect(await screen.findByRole('button', {name: 'Terminer 3 × Pizza reine'}, {timeout: 5000})).toBeInTheDocument();
    // Même demande, renvoyée à l'identique.
    expect(s.envois.length).toBeGreaterThan(1);
    expect(new Set(s.envois.map((e) => JSON.stringify(e))).size).toBe(1);
    expect(screen.queryByText(/Serveur injoignable/)).not.toBeInTheDocument();
    expect(screen.queryByText(/En attente d’envoi/)).not.toBeInTheDocument();
  }, 10_000);

  it('dit pourquoi une action est refusée, jusqu’à ce qu’on l’ait lu', async () => {
    const {client, s} = serveur(planning());
    render(<App client={client} />);
    s.action = () => reponse(409, {code: 'TACHE', message: 'tâche déjà prise par Léa'});
    await userEvent.click(await screen.findByRole('button', {name: 'Prendre 3 × Pizza reine'}));
    const alerte = await screen.findByRole('alert');
    expect(alerte).toHaveTextContent('Prendre 3 × Pizza reine');
    expect(alerte).toHaveTextContent('tâche déjà prise par Léa');
    await attendre(2500);
    expect(screen.getByRole('alert')).toBeInTheDocument();
    await userEvent.click(within(alerte).getByRole('button', {name: 'Compris'}));
    await waitFor(() => expect(screen.queryByRole('alert')).not.toBeInTheDocument());
  }, 10_000);

  it('écran révoqué : le dit et n’affiche plus rien', async () => {
    const {client, s} = serveur(planning());
    s.lecture = () => reponse(401, {code: 'JETON', message: 'écran de cuisine non reconnu ou révoqué'});
    render(<App client={client} />);
    expect(await screen.findByText(/non reconnu ou révoqué/)).toBeInTheDocument();
  });
});

describe('écran du responsable', () => {
  it('montre la charge, réaffecte et retire une tâche d’avance', async () => {
    const vue = {...prise(), ...pilotage()};
    vue.taches = vue.taches.map((t) => ({...t, actions: ['TERMINER', 'RENDRE', 'REAFFECTER']}));
    const {client, s} = serveur(vue);
    render(<App client={client} />);
    await userEvent.click(await screen.findByRole('button', {name: 'Pilotage'}));
    expect(await screen.findByRole('row', {name: /Four/})).toHaveTextContent('Plein');
    await userEvent.selectOptions(screen.getByLabelText('Confier 3 × Pizza reine à'), 'Léa');
    await userEvent.click(screen.getByRole('button', {name: 'Réaffecter 3 × Pizza reine'}));
    await waitFor(() => expect(s.envois[0]?.corps).toEqual({action: 'REAFFECTER', rang: 1, preparateur: 'p-lea'}));
    await userEvent.click(screen.getByRole('button', {name: 'Retirer 20 × Pâtons'}));
    await waitFor(() => expect(s.envois[1]?.chemin).toBe('/api/cuisine/taches-avance/a-1/retrait'));
  });

  it('garde la saisie d’une tâche d’avance en cas de panne, et la renvoie sous le même identifiant', async () => {
    const {client, s} = serveur({...planning(), ...pilotage()});
    render(<App client={client} />);
    await userEvent.click(await screen.findByRole('button', {name: 'Pilotage'}));
    await userEvent.type(await screen.findByLabelText('Tâche'), 'Sauce tomate');
    await userEvent.type(screen.getByLabelText('Quantité'), '1,5');
    await userEvent.type(screen.getByLabelText('À finir avant'), '17:00');
    await userEvent.click(screen.getByLabelText('lun'));
    s.action = panne;
    await userEvent.click(screen.getByRole('button', {name: "Ajouter la tâche d'avance"}));
    expect(await screen.findByRole('alert')).toHaveTextContent('Serveur injoignable');
    expect(screen.getByLabelText('Tâche')).toHaveValue('Sauce tomate');
    s.action = () => reponse(200, {...planning(), ...pilotage()});
    await userEvent.click(screen.getByRole('button', {name: "Ajouter la tâche d'avance"}));
    expect(await screen.findByText('Tâche d’avance ajoutée.')).toBeInTheDocument();
    await waitFor(() => expect(screen.getByLabelText('Tâche')).toHaveValue(''));
    expect(s.envois).toHaveLength(2);
    expect(s.envois[0]).toEqual(s.envois[1]);
    await waitFor(() => expect(s.envois[0]?.corps).toMatchObject({libelle: 'Sauce tomate', quantite: '1,5', poste: 'FOUR', echeance: '17:00', jours: [1]}));
  });
});
