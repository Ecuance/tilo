import {Link} from '@inertiajs/react';
import {Button, Heading, HStack, Text, Theme, VStack} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';

const MESSAGES: Record<number, string> = {
  403: "Votre compte n'a pas le droit d'ouvrir cette page ou de faire cette action. Un administrateur peut changer son rôle.",
  404: 'Page ou enregistrement introuvable.',
  419: 'La session a expiré. Revenez en arrière et recommencez.',
  429: 'Trop de tentatives. Attendez une minute, puis recommencez.',
  503: 'Registre fiscal indisponible ou non configuré.',
};

/** Page d'erreur : ce qui s'est passé, et comment repartir. */
export default function Erreur({error}: {error: {status: number; message: string}}) {
  return (
    <Theme theme={neutralTheme} mode="light">
      <main className="contenu">
        <VStack gap={4}>
          <Heading level={1}>Erreur {error.status}</Heading>
          <Text>{MESSAGES[error.status] ?? error.message}</Text>
          <HStack gap={2} wrap="wrap">
            <Button label="Revenir en arrière" variant="primary" onClick={() => window.history.back()} />
            <Button label="Accueil" variant="secondary" href="/catalogue" as={Link} />
          </HStack>
        </VStack>
      </main>
    </Theme>
  );
}
