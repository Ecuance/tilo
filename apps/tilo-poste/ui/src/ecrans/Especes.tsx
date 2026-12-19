import {useState} from 'react';
import {Button, Card, Heading, Text, TextInput, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {analyserCentiemes, formaterCentimes, formaterHorodatage} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {messageErreur, type MouvementVue, type NatureMouvement} from '../ipc/contrat';

const NATURES: {nature: NatureMouvement; libelle: string}[] = [
  {nature: 'apport', libelle: 'Apport'},
  {nature: 'retrait', libelle: 'Retrait'},
  {nature: 'ouverture_tiroir', libelle: 'Ouverture du tiroir sans vente'},
];

/** Mouvements d'espèces hors vente (l'ouverture du tiroir sans vente est tracée au JET). */
export function Especes() {
  const client = useClient();
  const [nature, setNature] = useState<NatureMouvement>('apport');
  const [montant, setMontant] = useState('');
  const [motif, setMotif] = useState('');
  const [mouvements, setMouvements] = useState<MouvementVue[]>([]);
  const [erreur, setErreur] = useState<string | null>(null);
  const sansMontant = nature === 'ouverture_tiroir';
  const centimes = sansMontant ? 0 : analyserCentiemes(montant);

  const enregistrer = async () => {
    if (centimes === null) return;
    setErreur(null);
    try {
      const m = await client.mouvementEspeces({nature, montantCentimes: centimes, motif});
      setMouvements((ms) => [m, ...ms]);
      setMontant('');
      setMotif('');
    } catch (e) {
      setErreur(messageErreur(e));
    }
  };

  return (
    <VStack gap={4} maxWidth={720}>
      <Heading level={1}>Mouvements d'espèces</Heading>
      <Card padding={4}>
        <VStack gap={3}>
          <div className="liste-boutons" role="group" aria-label="Nature du mouvement">
            {NATURES.map((n) => (
              <Button
                key={n.nature}
                label={n.libelle}
                className="tactile"
                variant={nature === n.nature ? 'primary' : 'secondary'}
                aria-pressed={nature === n.nature}
                onClick={() => setNature(n.nature)}
              />
            ))}
          </div>
          {!sansMontant && (
            <TextInput label="Montant (€)" inputMode="decimal" value={montant} onChange={setMontant} />
          )}
          <TextInput label="Motif (obligatoire)" value={motif} onChange={setMotif} />
          <Button
            label="Enregistrer"
            className="tactile"
            variant="primary"
            isDisabled={centimes === null || motif.trim() === ''}
            clickAction={enregistrer}
          />
          <Erreur message={erreur} onFermer={() => setErreur(null)} />
        </VStack>
      </Card>
      {mouvements.length > 0 && (
        <Card padding={4}>
          <VStack gap={1}>
            <Heading level={2}>Enregistrés</Heading>
            {mouvements.map((m) => (
              <Text key={m.id}>
                {formaterHorodatage(m.horodatage)} - {NATURES.find((n) => n.nature === m.nature)?.libelle} -{' '}
                {formaterCentimes(m.montantCentimes)} - {m.motif}
              </Text>
            ))}
          </VStack>
        </Card>
      )}
    </VStack>
  );
}
