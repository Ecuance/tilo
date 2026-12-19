import {Heading} from '@astryxdesign/core';

import {Gabarit, PaginationListe} from '../../composants/Gabarit';
import {ListeEnregistrements} from '../../composants/ListeEnregistrements';
import type {ListeProps} from '../../types';

/** Clôtures Z, M et A synchronisés sur le serveur (lecture seule). */
export default function Index({elements, total, page, par_page, source}: ListeProps) {
  const base = source ? `/clotures?source=${encodeURIComponent(source)}&` : '/clotures?';
  return (
    <Gabarit titre="Clôtures Z, M et A">
      <Heading level={1}>Clôtures Z, M et A</Heading>
      <ListeEnregistrements elements={elements} base="/clotures" libelle="clôture" />
      <PaginationListe page={page} total={total} parPage={par_page} base={base} />
    </Gabarit>
  );
}
