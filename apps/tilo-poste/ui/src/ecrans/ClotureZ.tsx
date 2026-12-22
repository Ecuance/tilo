import {useState} from 'react';
import {Button, Card, Heading, Text, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {formaterCentimes} from '../format/montant';
import {PaiementCarte} from './PaiementCarte';
import {useClient} from '../ipc/ClientContext';
import {LIBELLES_NIVEAUX, versErreur, type ErreurIpc, type VueCloture} from '../ipc/contrat';

/**
 * Clôture Z : la session ouverte est fermée d'office, puis Z (et M / A en cascade) scellées
 * par Rust, avec grand total perpétuel (LEG-CLOT-01 à 05).
 */
export function ClotureZ({onCloture}: {onCloture: () => void}) {
  const client = useClient();
  const [clotures, setClotures] = useState<VueCloture[] | null>(null);
  const [forcerMensuelle, setForcerMensuelle] = useState(false);
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);

  const cloturer = async () => {
    setErreur(null);
    try {
      setClotures(await client.clotureZ(forcerMensuelle ? true : null));
      onCloture();
    } catch (e) {
      setErreur(versErreur(e));
    }
  };

  return (
    <VStack gap={3} maxWidth={640}>
      <Heading level={1}>Clôture Z</Heading>
      {!clotures && (
        <>
          <Text color="secondary">
            La clôture est définitive : la session ouverte est fermée d'office, les totaux de la
            journée sont arrêtés et le grand total perpétuel est cumulé. La clôture mensuelle suit
            automatiquement le dernier jour du mois.
          </Text>
          <label>
            <input type="checkbox" checked={forcerMensuelle} onChange={(e) => setForcerMensuelle(e.target.checked)} />{' '}
            Clôturer aussi le mois (dernier Z du mois)
          </label>
          {/* Un paiement sans issue connue diffère le Z (CLOTURE_DIFFEREE) : il se régularise ici. */}
          <PaiementCarte montant={null} />
          <Button label="Effectuer la clôture Z" className="tactile" variant="primary" clickAction={cloturer} />
        </>
      )}
      <Erreur erreur={erreur} onFermer={() => setErreur(null)} />
      {clotures?.map((z) => (
        <Card key={`${z.niveau}-${String(z.numero_niveau)}`} padding={4}>
          <VStack gap={2}>
            <Heading level={2}>
              {LIBELLES_NIVEAUX[z.niveau] ?? z.niveau} n° {z.numero_niveau}
            </Heading>
            <Text>
              Période : {z.date_debut} au {z.date_fin}
            </Text>
            <Text>Chiffre d'affaires HT : {formaterCentimes(z.ca.ht)}</Text>
            <Text>TVA : {formaterCentimes(z.ca.tva)}</Text>
            <Text weight="bold">Chiffre d'affaires TTC : {formaterCentimes(z.ca.ttc)}</Text>
            {z.especes_attendu !== null && <Text>Espèces attendues : {formaterCentimes(z.especes_attendu)}</Text>}
            <Text weight="bold">Grand total perpétuel : {formaterCentimes(z.perpetuel_ttc)}</Text>
            <Text>Grand total perpétuel (valeur absolue) : {formaterCentimes(z.perpetuel_abs_ttc)}</Text>
            <Text color="secondary">Empreinte SHA-512 : {z.hash.slice(0, 16)}…</Text>
          </VStack>
        </Card>
      ))}
    </VStack>
  );
}
