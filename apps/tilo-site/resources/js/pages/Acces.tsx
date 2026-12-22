import {useEffect, useRef, useState} from 'react';
import {Link, router} from '@inertiajs/react';
import {Button} from '@astryxdesign/core';

import {Gabarit} from '../composants/Gabarit';

/**
 * Commande que ce navigateur n'ouvre pas encore. Le secret est lu dans le fragment du lien, que le
 * navigateur n'envoie jamais de lui-même, puis posté une seule fois.
 */
export default function Acces({commande, refuse}: {commande: string | null; refuse: boolean}) {
  const lu = useRef(false);
  const [ouverture, setOuverture] = useState(false);
  useEffect(() => {
    const secret = window.location.hash.slice(1);
    if (lu.current || refuse || !commande || !secret) return;
    lu.current = true;
    setOuverture(true);
    router.post(`/commandes/${commande}/acces`, {secret}, {replace: true, onFinish: () => setOuverture(false)});
  }, [commande, refuse]);
  if (ouverture) {
    return (
      <Gabarit titre="Votre commande">
        <p role="status">Ouverture du suivi…</p>
      </Gabarit>
    );
  }
  return (
    <Gabarit titre="Commande introuvable">
      <p>
        Vérifiez que vous avez ouvert le lien de suivi en entier. Si le problème persiste, contactez l'établissement avec
        votre numéro de commande.
      </p>
      <div className="actions">
        <Button label="Voir la carte" variant="secondary" href="/" as={Link} />
      </div>
    </Gabarit>
  );
}
