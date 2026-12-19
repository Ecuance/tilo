import {useState} from 'react';
import {Button, Card, Heading, TextInput, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {SaisieComptage} from '../composants/SaisieComptage';
import {formaterCentimes} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {versErreur, type ComptageDto, type ErreurIpc, type VueFermeture} from '../ipc/contrat';

/** Fermeture de session : comptage du tiroir ; attendu et écart calculés et scellés par Rust. */
export function Fermeture({seuilEcart, onFermee}: {seuilEcart: number; onFermee: () => void}) {
  const client = useClient();
  const [comptage, setComptage] = useState<ComptageDto>({coupures: [], autres: {}});
  const [motif, setMotif] = useState('');
  const [rapport, setRapport] = useState<VueFermeture | null>(null);
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);

  const fermer = async () => {
    setErreur(null);
    try {
      setRapport(await client.fermerSession(comptage, motif.trim() || null));
    } catch (e) {
      setErreur(versErreur(e));
    }
  };

  if (rapport) {
    return (
      <VStack gap={3} maxWidth={560}>
        <Heading level={1}>Session fermée</Heading>
        <Card padding={4}>
          <table className="tableau">
            <tbody>
              <Ligne libelle="Espèces attendues" centimes={rapport.attendu} />
              {rapport.compte !== null && <Ligne libelle="Espèces comptées" centimes={rapport.compte} />}
              {rapport.ecart !== null && <Ligne libelle="Écart" centimes={rapport.ecart} />}
              <tr>
                <th scope="row">Tickets de la session</th>
                <td className="nombre">{rapport.nb_tickets}</td>
              </tr>
            </tbody>
          </table>
        </Card>
        <Button label="Terminer" className="tactile" variant="primary" onClick={onFermee} />
      </VStack>
    );
  }

  return (
    <VStack gap={3} maxWidth={720}>
      <Heading level={1}>Fermeture et comptage</Heading>
      <Card padding={4}>
        <SaisieComptage onChange={setComptage} onErreur={setErreur} />
      </Card>
      <TextInput
        label={`Motif d'écart (exigé au-delà de ${formaterCentimes(seuilEcart)})`}
        value={motif}
        onChange={setMotif}
      />
      <Erreur erreur={erreur} onFermer={() => setErreur(null)} />
      <Button label="Fermer la session" className="tactile" variant="primary" clickAction={fermer} />
    </VStack>
  );
}

function Ligne({libelle, centimes}: {libelle: string; centimes: number}) {
  return (
    <tr>
      <th scope="row">{libelle}</th>
      <td className="nombre">{formaterCentimes(centimes)}</td>
    </tr>
  );
}
