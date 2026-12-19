import {useState} from 'react';
import {Button, Card, Heading, Text, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {TableauTva} from '../composants/TableauTva';
import {formaterCentimes, formaterHorodatage} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {LIBELLES_MOYENS, messageErreur, type ClotureZVue} from '../ipc/contrat';

/** Clôture journalière Z (responsable, session fermée) : totaux et grand total perpétuel. */
export function ClotureZ() {
  const client = useClient();
  const [z, setZ] = useState<ClotureZVue | null>(null);
  const [erreur, setErreur] = useState<string | null>(null);

  const cloturer = async () => {
    setErreur(null);
    try {
      setZ(await client.clotureZ());
    } catch (e) {
      setErreur(messageErreur(e));
    }
  };

  return (
    <VStack gap={3} maxWidth={640}>
      <Heading level={1}>Clôture Z</Heading>
      {!z && (
        <>
          <Text color="secondary">
            La clôture est définitive : elle arrête les totaux de la période et cumule le grand
            total perpétuel. Toutes les sessions doivent être fermées.
          </Text>
          <Button label="Effectuer la clôture Z" className="tactile" variant="primary" clickAction={cloturer} />
        </>
      )}
      <Erreur message={erreur} onFermer={() => setErreur(null)} />
      {z && (
        <Card padding={4}>
          <VStack gap={2}>
            <Heading level={2}>
              Z n° {z.numero}
              {z.formation ? ' - FORMATION' : ''}
            </Heading>
            <Text>{formaterHorodatage(z.horodatage)}</Text>
            <Text>
              {z.nbVentes} vente(s), {z.nbCorrections} annulation(s) ou retour(s)
            </Text>
            <Text>Total HT : {formaterCentimes(z.totalHtCentimes)}</Text>
            <Text>Total TVA : {formaterCentimes(z.totalTvaCentimes)}</Text>
            <Text weight="bold">Total TTC : {formaterCentimes(z.totalTtcCentimes)}</Text>
            <TableauTva ventilation={z.ventilationTva} />
            {z.parMoyen.map((m) => (
              <Text key={m.moyen}>
                {LIBELLES_MOYENS[m.moyen]} : {formaterCentimes(m.montantCentimes)}
              </Text>
            ))}
            <Text weight="bold">
              Grand total perpétuel : {formaterCentimes(z.grandTotalPerpetuelCentimes)}
            </Text>
            <Text color="secondary">
              {z.empreinteCourte ? `Empreinte : ${z.empreinteCourte}` : 'PROVISOIRE - clôture non scellée'}
            </Text>
          </VStack>
        </Card>
      )}
    </VStack>
  );
}
