import {Heading} from '@astryxdesign/core';

import {Gabarit, PaginationListe} from '../../composants/Gabarit';
import {ListeEnregistrements} from '../../composants/ListeEnregistrements';
import type {ListeProps} from '../../types';

/** Tickets synchronisés sur le serveur (lecture seule). */
export default function Index({elements, total, page, par_page, source}: ListeProps) {
  const base = source ? `/tickets?source=${encodeURIComponent(source)}&` : '/tickets?';
  return (
    <Gabarit titre="Tickets">
      <Heading level={1}>Tickets</Heading>
      <ListeEnregistrements elements={elements} base="/tickets" libelle="ticket" />
      <PaginationListe page={page} total={total} parPage={par_page} base={base} />
    </Gabarit>
  );
}
