import {useState} from 'react';
import {Button, HStack, Text} from '@astryxdesign/core';

/** Action définitive : un premier clic dit ce qui va se passer, un second la lance. */
export function BoutonConfirme({
  label,
  question,
  confirmer,
  onConfirme,
  enCours = false,
  desactive = false,
  variant = 'primary',
  court,
}: {
  label: string;
  question: string;
  confirmer: string;
  onConfirme: () => void;
  enCours?: boolean;
  desactive?: boolean;
  variant?: 'primary' | 'secondary' | 'destructive';
  /** Texte visible quand le contexte (ligne d'un tableau) dit déjà de quoi il s'agit. */
  court?: string;
}) {
  const [demande, setDemande] = useState(false);
  if (!demande || desactive) {
    return (
      <Button label={label} variant={variant} isLoading={enCours} isDisabled={desactive} onClick={() => setDemande(true)} {...(court && {size: 'sm' as const})}>
        {court ?? label}
      </Button>
    );
  }
  return (
    <div role="group" aria-label={label}>
      <HStack gap={2} vAlign="center" wrap="wrap">
        <Text>{question}</Text>
        <Button
          label={confirmer}
          variant={variant}
          isLoading={enCours}
          onClick={() => {
            setDemande(false);
            onConfirme();
          }}
        />
        <Button label="Annuler" variant="secondary" onClick={() => setDemande(false)} />
      </HStack>
    </div>
  );
}
