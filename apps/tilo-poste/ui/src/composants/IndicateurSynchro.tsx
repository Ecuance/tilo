import {HStack, StatusDot, Text} from '@astryxdesign/core';

import type {EtatPoste, VueInfosPoste} from '../ipc/contrat';

type Etat = 'desactivee' | 'en_ligne' | 'hors_ligne' | 'erreur';

const LIBELLES: Record<Etat, string> = {
  desactivee: 'Synchronisation désactivée',
  en_ligne: 'En ligne',
  hors_ligne: 'Hors ligne',
  erreur: 'Erreur de synchronisation',
};

const VARIANTES = {
  desactivee: 'neutral',
  en_ligne: 'success',
  hors_ligne: 'warning',
  erreur: 'error',
} as const;

/**
 * Indicateur hors ligne / synchronisation, d'après l'état renvoyé par le noyau et la
 * configuration : état et nombre d'enregistrements en attente, en texte visible.
 */
export function IndicateurSynchro({etat, infos}: {etat: EtatPoste; infos: VueInfosPoste | null}) {
  const sync = infos?.synchronisation;
  let e: Etat;
  if (!sync?.demarree) e = sync?.erreur ? 'erreur' : 'desactivee';
  else if (etat.derniere_erreur_sync) e = 'erreur';
  else e = etat.en_ligne ? 'en_ligne' : 'hors_ligne';
  const detail = sync?.erreur ?? etat.derniere_erreur_sync ?? sync?.url_serveur ?? 'Poste autonome (hors ligne)';
  return (
    <HStack gap={1} align="center">
      <StatusDot variant={VARIANTES[e]} label={LIBELLES[e]} tooltip={detail} />
      <Text size="sm">
        {LIBELLES[e]} ({String(etat.en_attente_sync)} en attente)
      </Text>
    </HStack>
  );
}
