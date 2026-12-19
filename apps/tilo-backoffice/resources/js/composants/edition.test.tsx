import {fireEvent, render, screen} from '@testing-library/react';
import {describe, expect, it, vi} from 'vitest';
import {Theme} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';
import type {ReactNode} from 'react';

import {ChampCase, ChampChoix, UNITES} from './Champs';
import {versIso, webauthnDisponible} from '../webauthn';

function avecTheme(enfant: ReactNode) {
  return render(
    <Theme theme={neutralTheme} mode="light">
      {enfant}
    </Theme>,
  );
}

describe('ChampChoix', () => {
  it('propose les codes du canon et remonte la valeur choisie', () => {
    const onChange = vi.fn();
    avecTheme(<ChampChoix libelle="Unité" valeur="PIECE" choix={UNITES} onChange={onChange} />);
    const liste = screen.getByLabelText('Unité');
    expect(screen.getByRole('option', {name: 'Kilogramme'})).toHaveValue('KG');
    fireEvent.change(liste, {target: {value: 'KG'}});
    expect(onChange).toHaveBeenCalledWith('KG');
  });

  it("affiche l'erreur renvoyée par Rust", () => {
    avecTheme(<ChampChoix libelle="Catégorie" valeur="" choix={[]} onChange={() => {}} erreur="catégorie inconnue" vide="—" />);
    expect(screen.getByText('catégorie inconnue')).toBeInTheDocument();
    expect(screen.getByLabelText(/^Catégorie/)).toHaveAttribute('aria-invalid', 'true');
  });
});

describe('ChampCase', () => {
  it('bascule la valeur', () => {
    const onChange = vi.fn();
    avecTheme(<ChampCase libelle="Annonce de réduction" valeur={false} onChange={onChange} />);
    fireEvent.click(screen.getByLabelText('Annonce de réduction'));
    expect(onChange).toHaveBeenCalledWith(true);
  });
});

describe('webauthn', () => {
  it('convertit un instant local en RFC 3339 UTC sans calcul métier', () => {
    expect(versIso('')).toBeNull();
    expect(versIso('pas une date')).toBeNull();
    expect(versIso('2027-01-04T08:00')).toMatch(/^2027-01-0[34]T\d{2}:00:00\.000Z$/);
  });

  it("signale l'absence de WebAuthn JSON (niveau 3)", () => {
    expect(webauthnDisponible()).toBe(false);
  });
});
