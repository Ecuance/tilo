import {Banner, Heading, Text} from '@astryxdesign/core';

import {Gabarit} from '../../composants/Gabarit';
import {TableauJet, TableauSources} from '../../composants/Registre';
import type {VueLigneJet, VueSource} from '../../types';

/** État de synchronisation des postes (F-ADM-07) et rapport « trous et anomalies » (F-BO-07). */
export default function Index({
  sources,
  anomalies,
  total_anomalies,
  en_retard,
  seuil_heures,
}: {
  sources: VueSource[];
  anomalies: VueLigneJet[];
  total_anomalies: number;
  en_retard: number;
  seuil_heures: number;
}) {
  return (
    <Gabarit titre="Synchronisation">
      <Heading level={1}>Synchronisation des postes</Heading>
      {en_retard > 0 ? (
        <Banner status="warning" title={`${en_retard} source(s) bloquée(s) ou sans réception depuis plus de ${seuil_heures} h`} />
      ) : (
        <Banner status="success" title={`Aucune source en retard (seuil : ${seuil_heures} h)`} />
      )}
      <TableauSources sources={sources} />
      <Heading level={2}>Trous et anomalies</Heading>
      <Text>Événements JET de synchronisation et d'intégrité (trou, fork, rollback, blocage, horloge…), du plus récent au plus ancien.</Text>
      {total_anomalies > anomalies.length && (
        <Text>
          Les {anomalies.length} plus récentes sur {total_anomalies}. Les autres se retrouvent au journal, par code.
        </Text>
      )}
      <TableauJet elements={anomalies} libelle="anomalie" />
    </Gabarit>
  );
}
