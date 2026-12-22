import {useState} from 'react';
import {Link, router, usePage} from '@inertiajs/react';
import {Banner, Button, HStack, VStack} from '@astryxdesign/core';

import type {Partage} from '../types';
import {authentifier, webauthnDisponible} from '../webauthn';

/** Vérification de la clé dans la session ouverte, sans quitter la page ni perdre la saisie. */
export function useVerification() {
  const [enCours, setEnCours] = useState(false);
  const [erreur, setErreur] = useState<string | null>(null);
  async function verifier() {
    if (enCours) return;
    setErreur(null);
    setEnCours(true);
    try {
      const r = await fetch('/compte/securite/verification', {headers: {Accept: 'application/json'}, credentials: 'same-origin'});
      if (!r.ok) throw new Error('Vérification impossible : rechargez la page.');
      const reponse = await authentifier((await r.json()) as Record<string, unknown>);
      router.post(
        '/compte/securite/verification',
        {reponse},
        {
          preserveState: true,
          preserveScroll: true,
          onError: (e) => setErreur(e.reponse ?? 'Clé de sécurité refusée.'),
          onFinish: () => setEnCours(false),
        },
      );
    } catch (e) {
      setErreur(e instanceof Error ? e.message : 'Vérification impossible.');
      setEnCours(false);
    }
  }
  return {enCours, erreur, verifier};
}

/** Bandeau affiché avant toute saisie tant que la clé du compte n'est pas vérifiée (D-REF-06). */
export function BandeauSecondFacteur() {
  const {auth, errors} = usePage<Partage>().props;
  const {enCours, erreur, verifier} = useVerification();
  if (!auth.verification) return null;
  const refus = (errors as Record<string, string> | undefined)?.second_facteur;
  const enroler = auth.verification === 'ENROLER';
  return (
    <VStack gap={2}>
      <Banner
        status={refus || erreur ? 'error' : 'warning'}
        title={erreur ?? refus ?? 'Rien ne peut être enregistré sans clé de sécurité vérifiée'}
        description={
          enroler
            ? "Votre compte n'a pas encore de clé de sécurité : enrôlez-en une avant de commencer une saisie."
            : 'Vérifiez votre clé ici : la saisie en cours reste à l’écran.'
        }
      />
      <HStack gap={2} wrap="wrap">
        {!enroler && (
          <Button label="Vérifier ma clé" variant="primary" isLoading={enCours} isDisabled={!webauthnDisponible()} onClick={() => void verifier()} />
        )}
        <Button label="Sécurité du compte" variant="secondary" href="/compte/securite" as={Link} />
      </HStack>
    </VStack>
  );
}
