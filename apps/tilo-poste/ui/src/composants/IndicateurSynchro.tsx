import {HStack, StatusDot, Text} from '@astryxdesign/core';

import type {SynchroVue} from '../ipc/contrat';

const LIBELLES: Record<SynchroVue['etat'], string> = {
  en_ligne: 'En ligne',
  synchronisation: 'Synchronisation…',
  hors_ligne: 'Hors ligne',
  erreur: 'Erreur de synchronisation',
};

const VARIANTES = {
  en_ligne: 'success',
  synchronisation: 'accent',
  hors_ligne: 'warning',
  erreur: 'error',
} as const;

/**
 * Indicateur hors ligne / synchronisation : état et nombre d'enregistrements en attente,
 * en texte visible (l'information ne repose pas sur la seule couleur).
 */
export function IndicateurSynchro({synchro}: {synchro: SynchroVue}) {
  const libelle = `${LIBELLES[synchro.etat]} (${String(synchro.enAttente)} en attente)`;
  return (
    <HStack gap={1} align="center">
      <StatusDot
        variant={VARIANTES[synchro.etat]}
        label={LIBELLES[synchro.etat]}
        tooltip={synchro.message}
        isPulsing={synchro.etat === 'synchronisation'}
      />
      <Text size="sm">{libelle}</Text>
    </HStack>
  );
}
