import {Banner, Card, Heading, Text, VStack} from '@astryxdesign/core';

import {Gabarit, PaginationListe} from '../../composants/Gabarit';
import {FiltresRegistre, TableauClotures, basePagination} from '../../composants/Registre';
import type {PageListe, VueLigneCloture, VuePerpetuel} from '../../types';

const NIVEAUX = [
  {valeur: 'J', libelle: 'Z journalier'},
  {valeur: 'M', libelle: 'Mensuelle'},
  {valeur: 'A', libelle: 'Exercice'},
];

/** Clôtures Z, mensuelles et d'exercice, et derniers grands totaux perpétuels (lecture seule, F-BO-03). */
export default function Index({
  elements,
  total,
  page,
  par_page,
  filtres,
  tronque,
  perpetuels,
}: PageListe<VueLigneCloture> & {perpetuels: VuePerpetuel[]}) {
  return (
    <Gabarit titre="Clôtures Z, M et A">
      <Heading level={1}>Clôtures Z, M et A</Heading>
      {perpetuels.length > 0 && (
        <Card padding={4}>
          <VStack gap={2}>
            <Heading level={2}>Grand total perpétuel</Heading>
            <ul aria-label="Grands totaux perpétuels">
              {perpetuels.map((p) => (
                <li key={`${p.source_id}-${p.mode}`}>
                  <Text>
                    {p.source_id}
                    {p.mode === 'FORMATION' ? ' (FORMATION)' : ''} : {p.ttc} TTC (HT {p.ht}, TVA {p.tva}) — clôture {p.numero} au {p.date_fin}
                  </Text>
                </li>
              ))}
            </ul>
          </VStack>
        </Card>
      )}
      <FiltresRegistre chemin="/clotures" filtres={filtres} champs={['source', 'niveau', 'du', 'au']} options={{niveau: NIVEAUX}} />
      {tronque && <Banner status="warning" title="Liste limitée aux 5 000 clôtures les plus récentes : précisez la période." />}
      <TableauClotures elements={elements} />
      <PaginationListe
        page={page}
        total={total}
        parPage={par_page}
        base={basePagination('/clotures', {source: filtres.source, niveau: filtres.niveau, du: filtres.du, au: filtres.au})}
      />
    </Gabarit>
  );
}
