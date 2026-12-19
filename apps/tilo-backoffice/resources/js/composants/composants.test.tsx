import {render, screen, within} from '@testing-library/react';
import {describe, expect, it} from 'vitest';
import {Theme} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';
import type {ReactNode} from 'react';

import {ListeEnregistrements} from './ListeEnregistrements';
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

describe('ListeEnregistrements', () => {
  it('propose un état vide explicite', () => {
    avecTheme(<ListeEnregistrements elements={[]} base="/tickets" libelle="ticket" />);
    expect(screen.getByText('Aucun ticket synchronisé')).toBeInTheDocument();
  });

  it("n'offre aucune action de modification ni de suppression", () => {
    avecTheme(
      <ListeEnregistrements
        elements={[
          {
            source_id: 'P-E01-P03',
            seq: 12,
            numero: 'E01-P03-00000012',
            date_metier: '2026-12-18',
            horodatage: '2026-12-18T10:00:00.000Z',
            empreinte: '0123456789abcdef',
          },
        ]}
        base="/tickets"
        libelle="ticket"
      />,
    );
    expect(screen.getByRole('link', {name: 'E01-P03-00000012'})).toHaveAttribute('href', '/tickets/P-E01-P03/12');
    expect(screen.queryByRole('button')).toBeNull();
  });
});
