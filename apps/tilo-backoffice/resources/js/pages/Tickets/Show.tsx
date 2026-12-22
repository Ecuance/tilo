import {Badge, Card, Heading, HStack, Text, VStack} from '@astryxdesign/core';

import {Gabarit} from '../../composants/Gabarit';
import {Preuves} from '../../composants/Preuves';
import {TableauTaux} from '../../composants/TableauTaux';
import type {VueEnregistrement, VueTicket} from '../../types';
import {Grille} from '../../composants/Grille';

/** Détail d'un ticket scellé (lecture seule). */
export default function Show({detail, enregistrement}: {detail: VueTicket; enregistrement: VueEnregistrement}) {
  return (
    <Gabarit titre={`Ticket ${enregistrement.numero}`}>
      <HStack gap={3} wrap="wrap">
        <Heading level={1}>Ticket {enregistrement.numero}</Heading>
        <Badge label={detail.nature} />
        {detail.mode === 'FORMATION' && <Badge label="FORMATION" variant="error" />}
        {detail.hors_ligne && <Badge label="Hors ligne" />}
      </HStack>
      <Card padding={4}>
        <VStack gap={1}>
          <Text>{detail.etablissement}</Text>
          <Text>Poste : {detail.poste}</Text>
          {detail.operateur && <Text>Opérateur : {detail.operateur}</Text>}
          <Text>
            Journée {detail.date_metier} — émis le {detail.horodatage}
          </Text>
          {detail.correction && <Text>Correction : {detail.correction}</Text>}
        </VStack>
      </Card>
      <Grille legende="Lignes">
        <thead>
          <tr>
            <th scope="col">Article</th>
            <th scope="col" className="nombre">Quantité</th>
            <th scope="col" className="nombre">PU</th>
            <th scope="col" className="nombre">Remise</th>
            <th scope="col" className="nombre">Taux</th>
            <th scope="col" className="nombre">Net TTC</th>
          </tr>
        </thead>
        <tbody>
          {detail.lignes.map((l) => (
            <tr key={l.num}>
              <td>
                {l.libelle} <span className="empreinte">{l.code}</span>
              </td>
              <td className="nombre">{l.quantite}</td>
              <td className="nombre">{l.pu}</td>
              <td className="nombre">{l.remise ?? ''}</td>
              <td className="nombre">{l.taux ?? ''}</td>
              <td className="nombre">{l.net_ttc}</td>
            </tr>
          ))}
        </tbody>
      </Grille>
      <TableauTaux ventilation={detail.tva} />
      <Text weight="bold">
        Total TTC {detail.totaux.ttc} (HT {detail.totaux.ht}, TVA {detail.totaux.tva})
      </Text>
      <Text>
        Règlements : {detail.reglements.map((r) => `${r.moyen} ${r.montant}${r.rendu ? ` (rendu ${r.rendu})` : ''}`).join(', ')}
      </Text>
      <Text size="sm" color="secondary">
        Version logicielle : {detail.version_logicielle}
      </Text>
      <Preuves enregistrement={enregistrement} />
    </Gabarit>
  );
}
