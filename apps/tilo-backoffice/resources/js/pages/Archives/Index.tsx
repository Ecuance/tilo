import {Badge, Card, Heading, HStack, Text, VStack} from '@astryxdesign/core';

import {Gabarit} from '../../composants/Gabarit';
import {TableauJet} from '../../composants/Registre';
import type {VueArchive, VueLigneJet} from '../../types';

const STATUTS: Record<string, {libelle: string; variant?: 'success' | 'warning' | 'error'}> = {
  INSCRITE: {libelle: 'Inscrite'},
  DEPOSEE: {libelle: 'Déposée', variant: 'warning'},
  VERIFIEE: {libelle: 'Vérifiée', variant: 'success'},
  NON_CONFORME: {libelle: 'Non conforme', variant: 'error'},
  ECHEC: {libelle: 'Échec', variant: 'error'},
};

/** État des archives fiscales scellées (F-FIS-08) et procédure d'archivage au JET (lecture seule). */
export default function Index({
  archives,
  evenements,
  total_evenements,
  tronque,
}: {
  archives: VueArchive[];
  evenements: VueLigneJet[];
  total_evenements: number;
  tronque: boolean;
}) {
  return (
    <Gabarit titre="Archives fiscales">
      <Heading level={1}>Archives fiscales</Heading>
      {archives.length === 0 ? (
        <Text>Aucune archive inscrite dans la chaîne d'archivage.</Text>
      ) : (
        archives.map((a) => {
          const statut = STATUTS[a.statut] ?? {libelle: a.statut};
          return (
            <Card key={`${a.source_id}-${a.seq}`} padding={4}>
              <VStack gap={1}>
                <HStack gap={2} wrap="wrap">
                  <Heading level={2}>{a.nom}</Heading>
                  <Badge label={statut.libelle} variant={statut.variant} />
                  {a.mode === 'FORMATION' && <Badge label="FORMATION" variant="error" />}
                </HStack>
                <Text>
                  {a.nature} — exercice {a.exercice}, période {a.periode} — émise le {a.horodatage}
                </Text>
                <Text>
                  {a.zip_taille} octets, {a.jetons_tsa} jeton(s) d'horodatage, rétention jusqu'au {a.retain_until}
                  {a.destinations.length > 0 ? ` — destinations : ${a.destinations.join(', ')}` : ''}
                </Text>
                <Text size="sm">Couverture : {a.couverture.join(' ; ') || '—'}</Text>
                <Text size="sm" className="empreinte">
                  SHA-512 : {a.zip_sha512}
                </Text>
              </VStack>
            </Card>
          );
        })
      )}
      <Heading level={2}>Procédure d'archivage (JET)</Heading>
      {tronque && (
        <Text>
          Les {evenements.length} plus récents sur {total_evenements}. Les autres se retrouvent au journal, par code.
        </Text>
      )}
      <TableauJet elements={evenements} libelle="événement d'archivage" />
    </Gabarit>
  );
}
