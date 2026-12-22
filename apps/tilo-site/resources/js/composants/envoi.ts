import {useRef, useState} from 'react';
import {router} from '@inertiajs/react';

type Corps = Record<string, string>;

/**
 * Envoi d'un formulaire sans doublon : un second clic pendant l'envoi est ignoré. Le bouton n'est
 * pas désactivé, pour que le focus du clavier y reste.
 */
export function useEnvoi(): {enCours: boolean; envoyer: (url: string, corps?: Corps) => void} {
  const verrou = useRef(false);
  const [enCours, setEnCours] = useState(false);
  const envoyer = (url: string, corps: Corps = {}) => {
    if (verrou.current) return;
    verrou.current = true;
    setEnCours(true);
    router.post(url, corps, {
      preserveScroll: true,
      onFinish: () => {
        verrou.current = false;
        setEnCours(false);
      },
    });
  };
  return {enCours, envoyer};
}
