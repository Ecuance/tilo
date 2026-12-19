import {useState} from 'react';
import {Button, Dialog, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {versErreur, type AutorisationDto, type ErreurIpc} from '../ipc/contrat';
import {Erreur} from './Erreur';

interface Props {
  titre: string;
  description: string;
  libelleAction: string;
  onFermer: () => void;
  /** Rejoue l'opération avec l'accord saisi ; Rust vérifie le PIN et le rôle (D-INA-06). */
  onAccord: (autorisation: AutorisationDto) => Promise<void>;
}

/**
 * Accord d'un responsable (identifiant + PIN), demandé quand Rust répond HABILITATION. Rien n'est
 * vérifié ici : le noyau authentifie le responsable et trace son accord au JET.
 */
export function AccordResponsable({titre, description, libelleAction, onFermer, onAccord}: Props) {
  const [responsableId, setResponsableId] = useState('');
  const [pin, setPin] = useState('');
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);

  const valider = async () => {
    setErreur(null);
    try {
      await onAccord({responsable_id: responsableId.trim(), pin});
    } catch (e) {
      setPin('');
      setErreur(versErreur(e));
    }
  };

  return (
    <Dialog isOpen onOpenChange={(ouvert) => !ouvert && onFermer()} purpose="form" width={440}>
      <VStack gap={3}>
        <Heading level={2}>{titre}</Heading>
        <Text color="secondary">{description}</Text>
        <TextInput label="Identifiant du responsable" value={responsableId} onChange={setResponsableId} hasAutoFocus />
        <TextInput
          label="PIN du responsable"
          type="password"
          inputMode="numeric"
          autoComplete="off"
          value={pin}
          onChange={(v) => setPin(v.replace(/\D/g, '').slice(0, 8))}
        />
        <Erreur erreur={erreur} />
        <HStack gap={2} justify="end">
          <Button label="Annuler" variant="secondary" onClick={onFermer} />
          <Button
            label={libelleAction}
            variant="primary"
            isDisabled={responsableId.trim() === '' || pin.length < 4}
            clickAction={valider}
          />
        </HStack>
      </VStack>
    </Dialog>
  );
}
