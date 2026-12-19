import {Heading} from '@astryxdesign/core';

import {Gabarit, PaginationListe} from '../../composants/Gabarit';
import {FiltresRegistre, TableauTickets, basePagination} from '../../composants/Registre';
import type {PageListe, VueLigneTicket} from '../../types';

/** Tickets synchronisés sur le serveur (lecture seule, F-BO-01) : filtres par source et journée. */
export default function Index({elements, total, page, par_page, filtres}: PageListe<VueLigneTicket>) {
  return (
    <Gabarit titre="Tickets">
      <Heading level={1}>Tickets</Heading>
      <FiltresRegistre chemin="/tickets" filtres={filtres} champs={['source', 'du', 'au']} />
      <TableauTickets elements={elements} />
      <PaginationListe page={page} total={total} parPage={par_page} base={basePagination('/tickets', {source: filtres.source, du: filtres.du, au: filtres.au})} />
    </Gabarit>
  );
}
