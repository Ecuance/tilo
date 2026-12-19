import {useState} from 'react';
import {Button, Card, Heading, Text, TextInput, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {PaveNumerique} from '../composants/PaveNumerique';
import {useClient} from '../ipc/ClientContext';
import {messageErreur} from '../ipc/contrat';

/** Connexion de l'opérateur par code PIN (la vérification est faite par Rust, JET : connexion). */
export function Connexion({onConnecte}: {onConnecte: () => void}) {
  const client = useClient();
  const [pin, setPin] = useState('');
  const [erreur, setErreur] = useState<string | null>(null);
  const [enCours, setEnCours] = useState(false);

  const valider = async () => {
    setEnCours(true);
    setErreur(null);
    try {
      await client.connexion(pin);
      setPin('');
      onConnecte();
    } catch (e) {
      setPin('');
      setErreur(messageErreur(e));
    } finally {
      setEnCours(false);
    }
  };

  return (
    <VStack align="center" padding={6}>
      <Card padding={6} maxWidth={420}>
        <VStack gap={4} align="center">
          <Heading level={1}>Connexion</Heading>
          <Text color="secondary">Saisissez votre code PIN personnel.</Text>
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void valider();
            }}>
            <VStack gap={4} align="center">
              <TextInput
                label="Code PIN"
                type="password"
                inputMode="numeric"
                autoComplete="off"
                value={pin}
                onChange={(v) => setPin(v.replace(/\D/g, '').slice(0, 8))}
                hasAutoFocus
              />
              <PaveNumerique libelle="Pavé du code PIN" valeur={pin} onChange={setPin} longueurMax={8} />
              <Button
                type="submit"
                label="Valider"
                variant="primary"
                size="lg"
                className="tactile"
                width="100%"
                isDisabled={pin.length < 4}
                isLoading={enCours}
              />
            </VStack>
          </form>
          <Erreur message={erreur} />
        </VStack>
      </Card>
    </VStack>
  );
}
