import {Heading} from '@astryxdesign/core';

import {Gabarit, PaginationListe} from '../../composants/Gabarit';
import {ListeEnregistrements} from '../../composants/ListeEnregistrements';
import type {ListeProps} from '../../types';

/** Journal des événements techniques (JET) synchronisés sur le serveur (lecture seule). */
export default function Index({elements, total, page, par_page, source}: ListeProps) {
  const base = source ? `/journal?source=${encodeURIComponent(source)}&` : '/journal?';
  return (
    <Gabarit titre="Journal des événements techniques (JET)">
      <Heading level={1}>Journal des événements techniques (JET)</Heading>
      <ListeEnregistrements elements={elements} base="/journal" libelle="événement" />
      <PaginationListe page={page} total={total} parPage={par_page} base={base} />
    </Gabarit>
  );
}
