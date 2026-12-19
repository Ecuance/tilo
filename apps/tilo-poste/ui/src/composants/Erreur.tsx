import {Banner} from '@astryxdesign/core';

/** Affiche le message d'erreur renvoyé par Rust. */
export function Erreur({message, onFermer}: {message: string | null; onFermer?: () => void}) {
  if (!message) return null;
  return (
    <Banner
      status="error"
      title="Opération refusée"
      description={message}
      isDismissable={onFermer !== undefined}
      onDismiss={onFermer}
      dismissLabel="Fermer"
    />
  );
}
