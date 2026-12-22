import {useState} from 'react';
import {router} from '@inertiajs/react';

/** Envoi vers Rust : une requête à la fois, motif du refus affiché près du formulaire. */
export function useEnvoi() {
  const [enCours, setEnCours] = useState(false);
  const [erreur, setErreur] = useState<string | null>(null);
  const envoyer = (route: string, corps: Record<string, unknown>, onSuccess?: () => void) => {
    if (enCours) return;
    setEnCours(true);
    setErreur(null);
    router.post(route, corps as Parameters<typeof router.post>[1], {
      preserveScroll: true,
      onError: (e) => setErreur(Object.values(e)[0] ?? 'Saisie refusée'),
      onFinish: () => setEnCours(false),
      ...(onSuccess && {onSuccess}),
    });
  };
  return {enCours, erreur, envoyer};
}
