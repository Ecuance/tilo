import {Badge, Card, Heading, HStack, Text, VStack} from '@astryxdesign/core';

import {Gabarit} from '../../composants/Gabarit';
import {Preuves} from '../../composants/Preuves';
import {TableauTaux} from '../../composants/TableauTaux';
import type {VueCloture, VueEnregistrement} from '../../types';

const NIVEAUX: Record<string, string> = {J: 'Z journalier', M: 'Clôture mensuelle', A: "Clôture d'exercice"};

/** Détail d'une clôture signée (grand total perpétuel compris). */
export default function Show({detail, enregistrement}: {detail: VueCloture; enregistrement: VueEnregistrement}) {
  return (
    <Gabarit titre={`Clôture ${enregistrement.numero}`}>
      <HStack gap={3} wrap="wrap">
        <Heading level={1}>
          {NIVEAUX[detail.niveau] ?? detail.niveau} n° {detail.numero_niveau}
        </Heading>
        <Badge label={detail.perimetre} />
        {detail.mode === 'FORMATION' && <Badge label="FORMATION" variant="error" />}
      </HStack>
      <Card padding={4}>
        <VStack gap={1}>
          <Text>
            Du {detail.date_debut} au {detail.date_fin} — émise le {detail.horodatage}
          </Text>
          {detail.nb_tickets !== null && <Text>{detail.nb_tickets} ticket(s)</Text>}
          <Text weight="bold">
            CA TTC {detail.ca.ttc} (HT {detail.ca.ht}, TVA {detail.ca.tva})
          </Text>
          <Text>Grand total de la période : {detail.gt_periode.ttc} TTC</Text>
          <Text>
            Grand total perpétuel : {detail.perpetuel.ttc} TTC (HT {detail.perpetuel.ht}, TVA {detail.perpetuel.tva})
          </Text>
        </VStack>
      </Card>
      <TableauTaux ventilation={detail.tva} />
      <Text size="sm" color="secondary">
        Version logicielle : {detail.version_logicielle}
      </Text>
      <Preuves enregistrement={enregistrement} />
    </Gabarit>
  );
}
