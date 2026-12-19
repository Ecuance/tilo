import {useState} from 'react';
import {Button, Card, Heading, Text, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {SaisieComptage} from '../composants/SaisieComptage';
import {useClient} from '../ipc/ClientContext';
import {versErreur, type ComptageDto, type ErreurIpc} from '../ipc/contrat';

/** Ouverture de session : comptage du fond de caisse par coupure (enregistrement SESSION_OUVERTURE scellé). */
export function OuvertureSession({onOuverte}: {onOuverte: () => void}) {
  const client = useClient();
  const [fond, setFond] = useState<ComptageDto>({coupures: [], autres: {}});
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);

  const ouvrir = async () => {
    setErreur(null);
    try {
      await client.ouvrirSession(fond);
      onOuverte();
    } catch (e) {
      setErreur(versErreur(e));
    }
  };

  return (
    <VStack gap={3} maxWidth={720}>
      <Heading level={1}>Ouverture de session</Heading>
      <Text color="secondary">Comptez le fond de caisse présent dans le tiroir.</Text>
      <Card padding={4}>
        <SaisieComptage onChange={setFond} onErreur={setErreur} />
      </Card>
      <Erreur erreur={erreur} onFermer={() => setErreur(null)} />
      <Button label="Ouvrir la session" variant="primary" size="lg" className="tactile" clickAction={ouvrir} />
    </VStack>
  );
}
