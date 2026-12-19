import {Banner, Heading} from '@astryxdesign/core';

import {Gabarit, PaginationListe} from '../../composants/Gabarit';
import {FiltresRegistre, TableauJet, basePagination} from '../../composants/Registre';
import type {PageListe, VueLigneJet} from '../../types';

/** Journal des événements techniques (JET), filtrable (F-FIS-04) ; lecture seule. */
export default function Index({
  elements,
  total,
  page,
  par_page,
  filtres,
  tronque,
  codes,
  gravites,
}: PageListe<VueLigneJet> & {codes: string[]; gravites: string[]}) {
  return (
    <Gabarit titre="Journal des événements techniques (JET)">
      <Heading level={1}>Journal des événements techniques (JET)</Heading>
      <FiltresRegistre
        chemin="/journal"
        filtres={filtres}
        champs={['source', 'code', 'gravite', 'du', 'au']}
        options={{
          code: codes.map((c) => ({valeur: c, libelle: c})),
          gravite: gravites.map((g) => ({valeur: g, libelle: g})),
        }}
      />
      {tronque && <Banner status="warning" title="Recherche limitée aux 5 000 événements les plus récents : précisez la période." />}
      <TableauJet elements={elements} />
      <PaginationListe page={page} total={total} parPage={par_page} base={basePagination('/journal', filtres)} />
    </Gabarit>
  );
}
