import {useState} from 'react';
import {Button, Card, Heading, Text, TextInput, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {analyserCentiemes, formaterCentimes} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {versErreur, type ErreurIpc, type NatureMouvementDto, type VueSession} from '../ipc/contrat';

const NATURES: {nature: NatureMouvementDto; libelle: string; code: string}[] = [
  {nature: 'APPORT', libelle: 'Apport', code: 'APPORT_FOND'},
  {nature: 'PRELEVEMENT', libelle: 'Prélèvement (coffre)', code: 'PRELEVEMENT_COFFRE'},
  {nature: 'DEPENSE', libelle: 'Dépense en espèces', code: 'DEPENSE'},
];

/** Mouvements d'espèces de la session ouverte (enregistrement MOUVEMENT_ESPECES scellé). */
export function Especes() {
  const client = useClient();
  const [nature, setNature] = useState<NatureMouvementDto>('APPORT');
  const [montant, setMontant] = useState('');
  const [motif, setMotif] = useState('');
  const [justificatif, setJustificatif] = useState('');
  const [session, setSession] = useState<VueSession | null>(null);
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);
  const centimes = analyserCentiemes(montant);
  const choisie = NATURES.find((n) => n.nature === nature);

  const enregistrer = async () => {
    if (centimes === null || !choisie) return;
    setErreur(null);
    try {
      setSession(
        await client.mouvementEspeces(
          nature,
          centimes,
          choisie.code,
          motif.trim() || null,
          justificatif.trim() || null,
        ),
      );
      setMontant('');
      setMotif('');
      setJustificatif('');
    } catch (e) {
      setErreur(versErreur(e));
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
          <TextInput label="Montant (€)" inputMode="decimal" value={montant} onChange={setMontant} />
          <TextInput label="Motif" value={motif} onChange={setMotif} />
          {nature === 'DEPENSE' && (
            <TextInput label="Référence du justificatif" value={justificatif} onChange={setJustificatif} />
          )}
          <Button
            label="Enregistrer"
            className="tactile"
            variant="primary"
            isDisabled={centimes === null || centimes === 0}
            clickAction={enregistrer}
          />
          <Erreur erreur={erreur} onFermer={() => setErreur(null)} />
        </VStack>
      </Card>
      {session && (
        <Card padding={4}>
          <Text>
            Mouvement enregistré. Espèces attendues dans le tiroir : {formaterCentimes(session.attendu_especes)}
          </Text>
        </Card>
      )}
    </VStack>
  );
}
