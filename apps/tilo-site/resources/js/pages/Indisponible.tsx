import {router} from '@inertiajs/react';
import {Banner, Button} from '@astryxdesign/core';

import {Gabarit} from '../composants/Gabarit';

/** Serveur injoignable ou site fermé : le panier reste dans la session. */
export default function Indisponible({message}: {message: string}) {
  return (
    <Gabarit titre="Service indisponible">
      <Banner status="error" title={message} />
      <div className="actions">
        <Button label="Réessayer" variant="primary" onClick={() => router.reload()} />
      </div>
    </Gabarit>
  );
}
