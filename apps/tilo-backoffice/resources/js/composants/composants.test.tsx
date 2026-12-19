import {render, screen, within} from '@testing-library/react';
import {describe, expect, it} from 'vitest';
import {Theme} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';
import type {ReactNode} from 'react';

import {TableauJours} from './TableauJours';
import {TableauTaux} from './TableauTaux';

function avecTheme(enfant: ReactNode) {
  return render(
    <Theme theme={neutralTheme} mode="light">
      {enfant}
    </Theme>,
  );
}

const taux20 = {taux_bp: 2000, taux: '20 %', base_ht: '10,00 €', tva: '2,00 €', ttc: '12,00 €'};

describe('TableauTaux', () => {
  it('affiche les montants formatés par Rust sans les recalculer', () => {
    avecTheme(<TableauTaux ventilation={[taux20]} />);
    const ligne = screen.getByRole('row', {name: /20 %/});
    expect(within(ligne).getByText('10,00 €')).toBeInTheDocument();
    expect(within(ligne).getByText('12,00 €')).toBeInTheDocument();
  });

  it("n'affiche rien sans ventilation", () => {
    const {container} = avecTheme(<TableauTaux ventilation={[]} />);
    expect(container.querySelector('table')).toBeNull();
  });
});

describe('TableauJours', () => {
  it('liste chaque journée avec sa ventilation par taux', () => {
    avecTheme(
      <TableauJours
        jours={[{date: '2026-12-18', nb_tickets: 3, ht: '10,00 €', tva: '2,00 €', ttc: '12,00 €', ttc_centimes: 1200, taux: [taux20]}]}
      />,
    );
    expect(screen.getByText('2026-12-18')).toBeInTheDocument();
    expect(screen.getByText('20 % : 12,00 €')).toBeInTheDocument();
  });
});
