import {Banner, Theme, VStack} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';

const MESSAGES: Record<number, string> = {
  403: 'Action réservée aux gestionnaires du catalogue.',
  404: 'Page ou enregistrement introuvable.',
  503: 'Registre fiscal indisponible ou non configuré.',
};

/** Page d'erreur. */
export default function Erreur({error}: {error: {status: number; message: string}}) {
  return (
    <Theme theme={neutralTheme} mode="light">
      <VStack padding={8}>
        <Banner status="error" title={`Erreur ${error.status}`} description={MESSAGES[error.status] ?? error.message} />
      </VStack>
    </Theme>
  );
}
