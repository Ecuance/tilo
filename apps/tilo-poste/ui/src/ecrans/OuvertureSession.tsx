import {useState} from 'react';
import {Button, Card, Heading, Text, TextInput, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {PaveNumerique} from '../composants/PaveNumerique';
import {analyserCentiemes} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {messageErreur} from '../ipc/contrat';

/** Ouverture de session : déclaration du fond de caisse (JET : ouverture). */
export function OuvertureSession({onOuverte}: {onOuverte: () => void}) {
  const client = useClient();
  const [fond, setFond] = useState('');
  const [erreur, setErreur] = useState<string | null>(null);
  const centimes = analyserCentiemes(fond === '' ? '0' : fond);

  const ouvrir = async () => {
    if (centimes === null) return;
    setErreur(null);
    try {
      await client.ouvrirSession(centimes);
      onOuverte();
    } catch (e) {
      setErreur(messageErreur(e));
    }
  };

  return (
    <VStack align="center" padding={6}>
      <Card padding={6} maxWidth={460}>
        <VStack gap={4} align="center">
          <Heading level={1}>Ouverture de session</Heading>
          <Text color="secondary">Comptez le fond de caisse présent dans le tiroir.</Text>
          <TextInput
            label="Fond de caisse (€)"
            inputMode="decimal"
            value={fond}
            onChange={setFond}
            status={centimes === null ? {type: 'error', message: 'Montant invalide'} : undefined}
          />
          <PaveNumerique libelle="Pavé du fond de caisse" valeur={fond} onChange={setFond} avecVirgule />
          <Button
            label="Ouvrir la session"
            variant="primary"
            size="lg"
            className="tactile"
            width="100%"
            isDisabled={centimes === null}
            clickAction={ouvrir}
          />
          <Erreur message={erreur} />
        </VStack>
      </Card>
    </VStack>
  );
}
