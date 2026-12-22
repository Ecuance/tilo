// Écran des bons (`/cuisine`) : page et script sans framework, servis par tilo-borne.
import {afterEach, beforeEach, describe, expect, it, vi} from 'vitest';

import html from '../../src/cuisine.html?raw';
import script from '../../src/cuisine.js?raw';

const bon = (o: object = {}) => ({
  bon_id: 'P:1',
  origine: 'POSTE',
  source: 'P-E01-P01',
  table: 'T1',
  couverts: 2,
  poste_preparation: 'CUISINE',
  libelle_poste: 'Cuisine',
  nature: 'ENVOI',
  rang: 1,
  lignes: [{num: 1, code_article: 'PIZZA', libelle: 'Pizza', quantite_milli: 2000}],
  emis_le: '2027-01-04T11:00:00.000Z',
  etat: 'RECU',
  pour: null,
  ...o,
});

const vue = (...bons: object[]) =>
  new Response(JSON.stringify({libelle: 'Écran', poste_preparation: null, bons, avertissement: null}));

let lecture: () => Promise<Response> | Response;
let action: () => Promise<Response> | Response;
let appels: {chemin: string; init: RequestInit}[];

const texte = (id: string) => document.getElementById(id)?.textContent;
const bouton = () => document.querySelector('button') as HTMLButtonElement;
const actions = () => appels.filter((a) => a.init.method === 'POST');
const avancer = (ms: number) => vi.advanceTimersByTimeAsync(ms);

async function ouvrir() {
  document.body.innerHTML = /<body>([\s\S]*)<script/.exec(html)?.[1] ?? '';
  new Function(script)();
  await avancer(0);
}

beforeEach(() => {
  vi.useFakeTimers({now: new Date('2027-01-04T11:05:00Z')});
  window.localStorage.clear();
  window.sessionStorage.clear();
  window.localStorage.setItem('tilo-kds-jeton', 'tilo_kds_x');
  appels = [];
  lecture = () => vue(bon());
  action = () => new Response(null, {status: 204});
  vi.stubGlobal('fetch', (chemin: string, init: RequestInit) => {
    appels.push({chemin, init});
    return Promise.resolve().then(init.method === 'POST' ? action : lecture);
  });
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('écran des bons (F-RES-07)', () => {
  it('retrouve son jeton après un redémarrage et affiche les bons', async () => {
    await ouvrir();
    expect((appels[0]?.init.headers as Record<string, string>).Authorization).toBe('Bearer tilo_kds_x');
    expect(appels[0]?.init.signal).toBeInstanceOf(AbortSignal);
    expect(texte('bons')).toContain('Table T1 · 2 couv.');
    expect(texte('bons')).toContain('2 × Pizza');
    expect(texte('actualise')).toMatch(/^Actualisé à \d{2}:05:00$/);
  });

  it('serveur perdu : bandeau, et heure du dernier relevé qui n’avance plus', async () => {
    await ouvrir();
    lecture = () => Promise.reject(new TypeError('réseau'));
    await avancer(60_000);
    expect(document.getElementById('coupure')?.hidden).toBe(false);
    expect(texte('coupure')).toMatch(/Serveur injoignable.*:05:00, peut-être dépassés/);
    expect(texte('actualise')).toMatch(/:05:00$/);
    expect(texte('bons')).toContain('Pizza');
    lecture = () => vue();
    await avancer(2_000);
    expect(document.getElementById('coupure')?.hidden).toBe(true);
    expect(texte('message')).toBe('Aucun bon en cours.');
  });

  it('une seule lecture à la fois quand le serveur est lent', async () => {
    lecture = () => new Promise(() => {});
    await ouvrir();
    await avancer(9_000);
    expect(appels).toHaveLength(1);
  });

  it('double appui sur « Prêt » : le bon n’est pas servi', async () => {
    await ouvrir();
    lecture = () => vue(bon({etat: 'PRET'}));
    bouton().click();
    bouton().click();
    await avancer(300);
    expect(bouton().textContent).toBe('Servi');
    bouton().click();
    await avancer(100);
    expect(actions().map((a) => a.init.body)).toEqual(['{"etat":"PRET"}']);
    await avancer(2_000);
    bouton().click();
    await avancer(100);
    expect(actions().map((a) => a.init.body)).toEqual(['{"etat":"PRET"}', '{"etat":"SERVI"}']);
  });

  it('garde le motif d’un refus à l’écran après la lecture suivante', async () => {
    await ouvrir();
    action = () => new Response(JSON.stringify({code: 'SAISIE', message: 'bon déjà SERVI'}), {status: 409});
    bouton().click();
    await avancer(5_000);
    expect(texte('refus')).toBe('Refusé : bon déjà SERVI.');
  });

  it('commande du site : heure promise, sans bouton', async () => {
    lecture = () => vue(bon({bon_id: 'WEB:1:CUISINE', origine: 'SITE', source: 'Site n° 41', table: null, couverts: null, pour: '12:15'}));
    await ouvrir();
    expect(texte('bons')).toContain('Site n° 41 · pour 12:15');
    expect(texte('bons')).toContain('suivi au planning');
    expect(bouton()).toBeNull();
  });

  it('écran révoqué : le dit, retire les bons et cesse d’appeler', async () => {
    await ouvrir();
    lecture = () => new Response('{}', {status: 401});
    await avancer(2_000);
    expect(texte('coupure')).toContain('révoqué');
    expect(texte('bons')).toBe('');
    const n = appels.length;
    await avancer(10_000);
    expect(appels).toHaveLength(n);
  });
});
