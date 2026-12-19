import {Banner} from '@astryxdesign/core';

import {titreErreur, type ErreurIpc} from '../ipc/contrat';

/** Affiche une erreur typée renvoyée par Rust : titre selon le code stable, message en français. */
export function Erreur({erreur, onFermer}: {erreur: ErreurIpc | null; onFermer?: () => void}) {
  if (!erreur) return null;
  return (
    <Banner
      status="error"
      title={titreErreur(erreur.code)}
      description={erreur.message}
      isDismissable={onFermer !== undefined}
      onDismiss={onFermer}
      dismissLabel="Fermer"
    />
  );
}
