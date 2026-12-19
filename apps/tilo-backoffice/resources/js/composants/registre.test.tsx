import {render, screen, within} from '@testing-library/react';
import {describe, expect, it} from 'vitest';
import {Theme} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';
import type {ReactNode} from 'react';

import {FiltresRegistre, TableauClotures, TableauJet, TableauSources, TableauTickets, basePagination} from './Registre';
import type {Filtres} from '../types';

function avecTheme(enfant: ReactNode) {
  return render(
    <Theme theme={neutralTheme} mode="light">
      {enfant}
    </Theme>,
  );
}

const sansFiltre: Filtres = {source: null, du: null, au: null, code: null, gravite: null, niveau: null};

describe('basePagination', () => {
  it('conserve les filtres renseignés seulement', () => {
    expect(basePagination('/journal', sansFiltre)).toBe('/journal?');
    expect(basePagination('/journal', {...sansFiltre, code: 'TROU_DETECTE', du: '2026-12-01'})).toBe('/journal?du=2026-12-01&code=TROU_DETECTE&');
  });
});

describe('TableauTickets', () => {
  it('propose un état vide explicite', () => {
    avecTheme(<TableauTickets elements={[]} />);
    expect(screen.getByText('Aucun ticket pour ces critères')).toBeInTheDocument();
  });

  it("affiche le total formaté par Rust et n'offre aucune action de modification", () => {
    avecTheme(
      <TableauTickets
        elements={[
          {
            source_id: 'P-E01-P03',
            seq: 12,
            numero: 'E01-P03-00000012',
            date_metier: '2026-12-18',
            horodatage: '2026-12-18T10:00:00.000Z',
            nature: 'VENTE',
            mode: 'FORMATION',
            ttc: '12,00 €',
            empreinte: '0123456789abcdef',
          },
        ]}
      />,
    );
    expect(screen.getByRole('link', {name: 'E01-P03-00000012'})).toHaveAttribute('href', '/tickets/P-E01-P03/12');
    expect(screen.getByText('12,00 €')).toBeInTheDocument();
    expect(screen.getByText('FORMATION')).toBeInTheDocument();
    expect(screen.queryByRole('button')).toBeNull();
  });
});

describe('TableauClotures', () => {
  it('affiche le niveau et le grand total perpétuel lus dans la clôture', () => {
    avecTheme(
      <TableauClotures
        elements={[
          {
            source_id: 'P-E01-P03',
            seq: 40,
            numero: 'E01-P03-00000002',
            niveau: 'M',
            perimetre: 'POSTE',
            mode: 'REEL',
            date_debut: '2026-11-01',
            date_fin: '2026-11-30',
            ca_ttc: '1 200,00 €',
            perpetuel_ttc: '15 000,00 €',
            empreinte: 'abcdef0123456789',
          },
        ]}
      />,
    );
    const ligne = screen.getByRole('row', {name: /E01-P03-00000002/});
    expect(within(ligne).getByText('Mensuelle')).toBeInTheDocument();
    expect(within(ligne).getByText('15 000,00 €')).toBeInTheDocument();
  });
});

describe('TableauJet', () => {
  it("renvoie chaque anomalie à son événement JET", () => {
    avecTheme(
      <TableauJet
        libelle="anomalie"
        elements={[
          {
            source_id: 'SRV-E01',
            seq: 7,
            numero: 'E01-SRV-00000007',
            date_metier: '2026-12-18',
            horodatage: '2026-12-18T10:00:00.000Z',
            code: 'TROU_DETECTE',
            libelle: 'lot avec de_seq supérieur à dernier_seq + 1',
            gravite: 'ALERTE',
            operateur: null,
            resume_details: 'source : P-E01-P03',
            empreinte: '0123456789abcdef',
          },
        ]}
      />,
    );
    expect(screen.getByRole('link', {name: 'E01-SRV-00000007'})).toHaveAttribute('href', '/journal/SRV-E01/7');
    expect(screen.getByText('TROU_DETECTE')).toBeInTheDocument();
    expect(screen.getByText('source : P-E01-P03')).toBeInTheDocument();
  });

  it('propose un état vide avec le libellé demandé', () => {
    avecTheme(<TableauJet elements={[]} libelle="anomalie" />);
    expect(screen.getByText('Aucun anomalie pour ces critères')).toBeInTheDocument();
  });
});

describe('TableauSources', () => {
  it("signale une source en retard et le motif d'un blocage", () => {
    const base = {
      nature: 'POSTE',
      libelle: 'Caisse',
      enrole_le: '2026-12-01T00:00:00.000Z',
      dernier_seq: 10,
      dernier_recu_le: '2026-12-17T10:00:00.000Z',
      dernier_horodatage: null,
      motif_blocage: null,
      quarantaines: 0,
    };
    avecTheme(
      <TableauSources
        sources={[
          {...base, source_id: 'P-E01-P01', retard_heures: 30, statut: 'EN_RETARD'},
          {...base, source_id: 'P-E01-P02', retard_heures: 1, statut: 'BLOQUEE', motif_blocage: 'FORK', quarantaines: 1},
        ]}
      />,
    );
    expect(within(screen.getByRole('row', {name: /P-E01-P01/})).getByText('En retard')).toBeInTheDocument();
    expect(within(screen.getByRole('row', {name: /P-E01-P02/})).getByText(/FORK/)).toBeInTheDocument();
  });
});

describe('FiltresRegistre', () => {
  it('propose les codes du catalogue transmis par Rust', () => {
    avecTheme(
      <FiltresRegistre
        chemin="/journal"
        filtres={{...sansFiltre, code: 'TROU_DETECTE'}}
        champs={['code', 'du']}
        options={{code: [{valeur: 'TROU_DETECTE', libelle: 'TROU_DETECTE'}, {valeur: 'FORK_DETECTE', libelle: 'FORK_DETECTE'}]}}
      />,
    );
    const liste = screen.getByRole('combobox');
    expect(liste).toHaveValue('TROU_DETECTE');
    expect(within(liste).getAllByRole('option')).toHaveLength(3);
    expect(screen.getByRole('button', {name: 'Filtrer'})).toBeInTheDocument();
  });
});
