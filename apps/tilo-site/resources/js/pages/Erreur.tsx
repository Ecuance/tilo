import {Link} from '@inertiajs/react';
import {Button} from '@astryxdesign/core';

import {Gabarit} from '../composants/Gabarit';

const MESSAGES: Record<number, string> = {
  403: 'Cette page a expiré. Rechargez-la, puis recommencez.',
  404: "Cette page n'existe pas.",
  429: 'Trop de demandes sont arrivées de votre connexion. Patientez une minute, puis recommencez. Votre panier est conservé.',
};

/** Page d'erreur. */
export default function Erreur({error}: {error: {status: number; message: string}}) {
  return (
    <Gabarit titre={error.status === 404 ? 'Page introuvable' : 'Une erreur est survenue'}>
      <p>{MESSAGES[error.status] ?? 'Réessayez dans quelques minutes. Votre panier est conservé.'}</p>
      <div className="actions">
        <Button label="Voir la carte" variant="primary" href="/" as={Link} />
      </div>
    </Gabarit>
  );
}
