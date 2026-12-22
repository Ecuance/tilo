import {Link} from '@inertiajs/react';
import {Button} from '@astryxdesign/core';

import {Gabarit} from '../composants/Gabarit';

export interface Props {
  commande: string;
  numero: string;
  texte: string;
  duplicata: number | null;
}

/** Ticket, affiché exactement comme le serveur le rend. */
export default function Ticket({commande, numero, texte, duplicata}: Props) {
  return (
    <Gabarit titre={duplicata === null ? `Ticket ${numero}` : `Ticket ${numero} (duplicata)`}>
      <p className="hors-impression">
        Imprimez ou enregistrez ce ticket maintenant.{' '}
        {duplicata === null
          ? 'Vous ne pourrez ensuite obtenir en ligne qu\'un seul duplicata.'
          : 'C\'est la dernière remise en ligne : un autre duplicata se demande à l\'établissement.'}
      </p>
      <pre className="ticket" tabIndex={0} aria-label="Texte du ticket">
        {texte}
      </pre>
      <div className="actions hors-impression">
        <Button label="Imprimer" variant="primary" onClick={() => window.print()} />
        <Button label="Revenir à la commande" variant="secondary" href={`/commandes/${commande}`} as={Link} />
      </div>
    </Gabarit>
  );
}
