import {describe, expect, it} from 'vitest';

import {
  analyserCentiemes,
  analyserMilliemes,
  formaterCentimes,
  formaterDateMetier,
  formaterQuantite,
  formaterTaux,
} from './montant';

const fine = String.fromCodePoint(0x202f);
const insec = String.fromCodePoint(0xa0);

describe('formaterCentimes', () => {
  it('formate les centimes en euros, sans calcul flottant', () => {
    expect(formaterCentimes(0)).toBe(`0,00${insec}€`);
    expect(formaterCentimes(5)).toBe(`0,05${insec}€`);
    expect(formaterCentimes(180)).toBe(`1,80${insec}€`);
    expect(formaterCentimes(123456)).toBe(`1${fine}234,56${insec}€`);
    expect(formaterCentimes(-1200)).toBe(`-12,00${insec}€`);
  });

  it('reste exact à la borne des entiers sûrs (2^53 - 1)', () => {
    expect(formaterCentimes(Number.MAX_SAFE_INTEGER)).toBe(
      `90${fine}071${fine}992${fine}547${fine}409,91${insec}€`,
    );
  });

  it('refuse un nombre non entier ou non sûr', () => {
    expect(() => formaterCentimes(1.5)).toThrow(RangeError);
    expect(() => formaterCentimes(Number.MAX_SAFE_INTEGER + 1)).toThrow(RangeError);
    expect(() => formaterCentimes(Number.NaN)).toThrow(RangeError);
  });
});

describe('formaterTaux et formaterQuantite', () => {
  it('formate les points de base', () => {
    expect(formaterTaux(550)).toBe(`5,5${insec}%`);
    expect(formaterTaux(2000)).toBe(`20${insec}%`);
    expect(formaterTaux(1000)).toBe(`10${insec}%`);
    expect(formaterTaux(210)).toBe(`2,1${insec}%`);
  });

  it('formate les millièmes', () => {
    expect(formaterQuantite(1000)).toBe('1');
    expect(formaterQuantite(1500)).toBe('1,5');
    expect(formaterQuantite(250)).toBe('0,25');
    expect(formaterQuantite(-2000)).toBe('-2');
  });
});

describe('analyserCentiemes', () => {
  it('convertit la saisie en entier de centièmes', () => {
    expect(analyserCentiemes('12')).toBe(1200);
    expect(analyserCentiemes('12,5')).toBe(1250);
    expect(analyserCentiemes('12.05')).toBe(1205);
    expect(analyserCentiemes('0,1')).toBe(10);
    expect(analyserCentiemes(`1${fine}234,56${insec}€`)).toBe(123456);
  });

  it('refuse les saisies invalides', () => {
    expect(analyserCentiemes('')).toBeNull();
    expect(analyserCentiemes('abc')).toBeNull();
    expect(analyserCentiemes('1,234')).toBeNull();
    expect(analyserCentiemes('-5')).toBeNull();
    expect(analyserCentiemes('1e3')).toBeNull();
  });
});

describe('analyserMilliemes', () => {
  it('convertit une quantité saisie en millièmes, sans flottant', () => {
    expect(analyserMilliemes('1')).toBe(1000);
    expect(analyserMilliemes('1,5')).toBe(1500);
    expect(analyserMilliemes('0.25')).toBe(250);
    expect(analyserMilliemes('2,125')).toBe(2125);
  });
  it('refuse les saisies invalides', () => {
    expect(analyserMilliemes('')).toBeNull();
    expect(analyserMilliemes('1,2345')).toBeNull();
    expect(analyserMilliemes('-1')).toBeNull();
    expect(analyserMilliemes('abc')).toBeNull();
  });
});

describe('formaterDateMetier', () => {
  it('formate une journée commerciale en JJ/MM/AAAA', () => {
    expect(formaterDateMetier('2026-12-18')).toBe('18/12/2026');
    expect(formaterDateMetier('invalide')).toBe('invalide');
  });
});
