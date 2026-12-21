import {Banner, Card, Heading, Text, VStack} from '@astryxdesign/core';

import {titreErreur, type ErreurIpc} from '../ipc/contrat';

/**
 * Refus de démarrer (base fiscale altérée, configuration ou clés illisibles) : le poste reste
 * bloqué, aucune opération n'est possible et aucun contournement n'est proposé (LEG-INALT-01,
 * INA § 3.13).
 */
export function RefusDemarrage({refus, repertoire}: {refus: ErreurIpc; repertoire: string}) {
  const altere = refus.code === 'BASE_ALTEREE';
  // INV-INALT-09, TECH-HORO-01 : aucune écriture antérieure au dernier enregistrement fiscal.
  const horlogeReculee = refus.code === 'HORLOGE_RECULEE';
  return (
    <VStack align="center" padding={6}>
      <Card padding={6} maxWidth={720}>
        <VStack gap={4}>
          <Heading level={1}>Démarrage refusé</Heading>
          <Banner status="error" title={titreErreur(refus.code)} description={refus.message} />
          {altere ? (
            <Text>
              Les données fiscales de ce poste ont été modifiées en dehors de Tilo : leur intégrité
              (chaînage SHA-512 et signatures) n'est plus vérifiée. Le poste refuse de fonctionner.
              Ne supprimez ni ne déplacez aucun fichier et contactez le support : les données
              restent conservées pour le contrôle.
            </Text>
          ) : horlogeReculee ? (
            <Text>
              L'horloge de ce poste indique une heure antérieure au dernier enregistrement fiscal.
              Aucune date n'est corrigée automatiquement : remettez le poste à l'heure (heure
              réseau) puis relancez l'application. L'anomalie est inscrite au journal des
              événements.
            </Text>
          ) : (
            <Text>
              Le poste ne peut pas démarrer. Corrigez la cause indiquée puis relancez l'application.
            </Text>
          )}
          <Text size="sm" color="secondary">
            Code : {refus.code} - Répertoire de données : {repertoire}
          </Text>
        </VStack>
      </Card>
    </VStack>
  );
}
