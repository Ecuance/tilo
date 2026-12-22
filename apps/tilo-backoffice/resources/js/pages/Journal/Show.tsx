import {Badge, Card, Heading, HStack, Text, VStack} from '@astryxdesign/core';

import {Gabarit} from '../../composants/Gabarit';
import {Preuves} from '../../composants/Preuves';
import type {VueEnregistrement, VueJet} from '../../types';
import {Grille} from '../../composants/Grille';

/** Détail d'un événement du JET. */
export default function Show({detail, enregistrement}: {detail: VueJet; enregistrement: VueEnregistrement}) {
  return (
    <Gabarit titre={`JET ${detail.code}`}>
      <HStack gap={3} wrap="wrap">
        <Heading level={1}>{detail.code}</Heading>
        <Badge label={detail.gravite} />
        {detail.mode === 'FORMATION' && <Badge label="FORMATION" variant="error" />}
      </HStack>
      <Card padding={4}>
        <VStack gap={1}>
          <Text>Source : {detail.source}</Text>
          <Text>
            Journée {detail.date_metier} — {detail.horodatage}
          </Text>
          {detail.operateur && <Text>Opérateur : {detail.operateur}</Text>}
          <Text size="sm" color="secondary">
            Version logicielle : {detail.version_logicielle}
          </Text>
        </VStack>
      </Card>
      <Grille legende="Détails">
        <tbody>
          {Object.entries(detail.details).map(([cle, valeur]) => (
            <tr key={cle}>
              <th scope="row">{cle}</th>
              <td className="empreinte">{typeof valeur === 'string' ? valeur : JSON.stringify(valeur)}</td>
            </tr>
          ))}
        </tbody>
      </Grille>
      <Preuves enregistrement={enregistrement} />
    </Gabarit>
  );
}
