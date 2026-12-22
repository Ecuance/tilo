import {useRef, useState} from 'react';
import {router, usePage} from '@inertiajs/react';

import type {Partage} from '../types';

/** Envoi vers Rust : une requête à la fois, motif du refus affiché près du formulaire. */
export function useEnvoi() {
  // La référence bloque un second clic avant même le rendu suivant.
  const occupe = useRef(false);
  const [enCours, setEnCours] = useState(false);
  const [erreurs, setErreurs] = useState<Record<string, string>>({});
  const {verification} = usePage<Partage>().props.auth;
  const envoyer = (route: string, corps: Record<string, unknown>, onSuccess?: () => void) => {
    if (occupe.current) return;
    occupe.current = true;
    setEnCours(true);
    setErreurs({});
    router.post(route, corps as Parameters<typeof router.post>[1], {
      preserveScroll: true,
      onError: (e) => setErreurs(Object.keys(e).length > 0 ? e : {formulaire: 'Saisie refusée'}),
      onFinish: () => {
        occupe.current = false;
        setEnCours(false);
      },
      ...(onSuccess && {onSuccess}),
    });
  };
  // Clé vérifiée depuis : ce refus-là n'a plus lieu d'être affiché.
  const {second_facteur, ...autres} = erreurs;
  const erreur = Object.values(autres)[0] ?? (verification ? second_facteur : null) ?? null;
  return {enCours, erreur, envoyer};
}
