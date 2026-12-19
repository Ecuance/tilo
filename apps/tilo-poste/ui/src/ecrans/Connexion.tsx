import {useState} from 'react';
import {Button, Card, Heading, Text, TextInput, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {PaveNumerique} from '../composants/PaveNumerique';
import {useClient} from '../ipc/ClientContext';
import {versErreur, type ErreurIpc, type VueOperateurConnu} from '../ipc/contrat';

/** Connexion d'un opérateur par code PIN : vérification par Rust (JET CONNEXION / ECHEC_CONNEXION). */
export function Connexion({operateurs, onConnecte}: {operateurs: VueOperateurConnu[]; onConnecte: () => void}) {
  const client = useClient();
  const [operateur, setOperateur] = useState<string | null>(operateurs[0]?.id ?? null);
  const [pin, setPin] = useState('');
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);
  const [enCours, setEnCours] = useState(false);

  const valider = async () => {
    if (!operateur) return;
    setEnCours(true);
    setErreur(null);
    try {
      await client.connexion(operateur, pin);
      setPin('');
      onConnecte();
    } catch (e) {
      setPin('');
      setErreur(versErreur(e));
    } finally {
      setEnCours(false);
    }
  };

  return (
    <VStack align="center" padding={6}>
      <Card padding={6} maxWidth={460}>
        <VStack gap={4} align="center">
          <Heading level={1}>Connexion</Heading>
          <div className="liste-boutons" role="group" aria-label="Opérateur">
            {operateurs.map((o) => (
              <Button
                key={o.id}
                label={o.nom_affiche}
                className="tactile"
                variant={operateur === o.id ? 'primary' : 'secondary'}
                aria-pressed={operateur === o.id}
                onClick={() => setOperateur(o.id)}
              />
            ))}
          </div>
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
                isDisabled={pin.length < 4 || operateur === null}
                isLoading={enCours}
              />
            </VStack>
          </form>
          <Erreur erreur={erreur} />
        </VStack>
      </Card>
    </VStack>
  );
}
