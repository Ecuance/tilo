import {useCallback, useEffect, useState} from 'react';
import {Badge, Banner, Button, Card, Heading, HStack, Text, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {formaterCentimes, formaterHorodatage, formaterQuantite} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {versErreur, type ErreurIpc, type VueCommandesTable, type VuePanier} from '../ipc/contrat';

const ETATS: Record<string, string> = {
  RECUE: 'Reçue',
  PRISE_EN_CHARGE: 'Prise en charge',
  EN_PREPARATION: 'En préparation',
  SERVIE: 'Servie',
};

const NATURES: Record<string, string> = {
  APPEL_SERVEUR: 'Appel du serveur',
  ADDITION: "Demande d'addition",
};

/**
 * Commandes passées sur les bornes de table (F-RES-12) : non fiscales. « Reprendre et
 * encaisser » rejoue les lignes par le catalogue du poste (Rust) ; le ticket validé est ensuite
 * cité dans la commande. Aucun montant n'est calculé ici.
 */
export function Tables({
  source,
  onPanier,
  onEncaisser,
}: {
  /** Source de ce poste : une commande prise par une autre source ne s'encaisse pas ici. */
  source: string | null;
  onPanier: (p: VuePanier) => void;
  onEncaisser: () => void;
}) {
  const client = useClient();
  const [file, setFile] = useState<VueCommandesTable | null>(null);
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);

  const lire = useCallback(async () => {
    try {
      setFile(await client.commandesTable());
    } catch (e) {
      setErreur(versErreur(e));
    }
  }, [client]);

  useEffect(() => {
    void lire();
    const minuterie = setInterval(() => void lire(), 5000);
    return () => clearInterval(minuterie);
  }, [lire]);

  const action = async (f: () => Promise<VueCommandesTable>) => {
    setErreur(null);
    try {
      setFile(await f());
    } catch (e) {
      setErreur(versErreur(e));
    }
  };

  const reprendre = async (id: string) => {
    setErreur(null);
    try {
      onPanier(await client.reprendreCommandeTable(id));
      onEncaisser();
    } catch (e) {
      setErreur(versErreur(e));
    }
  };

  return (
    <VStack gap={4}>
      <HStack gap={3} align="center">
        <Heading level={1}>Commandes à table</Heading>
        <span className="espace" />
        {file?.lue_le && <Text color="secondary">Mise à jour : {formaterHorodatage(file.lue_le)}</Text>}
        <Button label="Actualiser" variant="secondary" className="tactile" clickAction={lire} />
      </HStack>
      {file?.erreur && (
        <Banner status="warning" title="Serveur injoignable : file affichée hors ligne" description={file.erreur} />
      )}
      {file && file.avis.length > 0 && (
        <VStack gap={2}>
          <Banner status="error" title="À vérifier avec les autres postes" description={file.avis.join(' ')} />
          <Button
            label="J'ai vérifié"
            variant="secondary"
            className="tactile"
            clickAction={() => action(() => client.masquerAvisTables())}
          />
        </VStack>
      )}
      {file?.reprise_non_confirmee && (
        <Banner
          status="warning"
          title="Prise en charge non confirmée par le serveur"
          description="Un autre poste peut encaisser la même commande : vérifiez avec lui avant de faire payer."
        />
      )}
      <Erreur erreur={erreur} onFermer={() => setErreur(null)} />
      {file && file.demandes.length > 0 && (
        <Card padding={4}>
          <VStack gap={2}>
            <Heading level={2}>Demandes</Heading>
            {file.demandes.map((d) => (
              <HStack key={d.demande_id} gap={3} align="center">
                <Badge variant={d.nature === 'ADDITION' ? 'purple' : 'neutral'} label={`Table ${d.table}`} />
                <Text>{NATURES[d.nature] ?? d.nature}</Text>
                <Text color="secondary">{formaterHorodatage(d.emise_le)}</Text>
                <span className="espace" />
                <Button
                  label="Traitée"
                  className="tactile"
                  variant="secondary"
                  clickAction={() => action(() => client.traiterDemandeTable(d.demande_id))}
                />
              </HStack>
            ))}
          </VStack>
        </Card>
      )}
      {file && file.commandes.length === 0 && <Text color="secondary">Aucune commande à table en cours.</Text>}
      {file?.commandes.map((c) => (
        <Card key={c.commande_id} padding={4}>
          <VStack gap={2}>
            <HStack gap={3} align="center">
              <Heading level={2}>
                Table {c.table} — commande n° {c.numero}
              </Heading>
              <Badge variant={c.etat === 'RECUE' ? 'purple' : 'neutral'} label={ETATS[c.etat] ?? c.etat} />
              {c.prise_par && c.prise_par !== source && <Badge variant="neutral" label={`Prise par ${c.prise_par}`} />}
              <span className="espace" />
              <Text color="secondary">{formaterHorodatage(c.recue_le)}</Text>
            </HStack>
            <ul aria-label={`Lignes de la commande ${c.numero}`}>
              {c.lignes.map((l, i) => (
                <li key={i}>
                  {formaterQuantite(l.quantite_milli)} × {l.libelle} — {formaterCentimes(l.total_ttc)}
                </li>
              ))}
            </ul>
            <Text>
              Total indiqué par la borne : {formaterCentimes(c.total_ttc)} (le ticket du poste fait foi)
            </Text>
            <HStack gap={2}>
              <Button
                label="Reprendre et encaisser"
                className="tactile"
                variant="primary"
                isDisabled={(c.prise_par !== null && c.prise_par !== source) || (file.reprise !== null && file.reprise !== c.commande_id)}
                clickAction={() => reprendre(c.commande_id)}
              />
              <Button
                label="En préparation"
                className="tactile"
                variant="secondary"
                isDisabled={c.etat === 'EN_PREPARATION' || c.etat === 'SERVIE'}
                clickAction={() => action(() => client.marquerCommandeTable(c.commande_id, 'EN_PREPARATION'))}
              />
              <Button
                label="Servie"
                className="tactile"
                variant="secondary"
                isDisabled={c.etat === 'SERVIE'}
                clickAction={() => action(() => client.marquerCommandeTable(c.commande_id, 'SERVIE'))}
              />
              <Button
                label="Annuler la commande"
                className="tactile"
                variant="destructive"
                clickAction={() => action(() => client.marquerCommandeTable(c.commande_id, 'ANNULEE'))}
              />
            </HStack>
          </VStack>
        </Card>
      ))}
      {file && file.en_attente_envoi > 0 && (
        <Text color="secondary">{file.en_attente_envoi} changement(s) en attente d'envoi au serveur.</Text>
      )}
    </VStack>
  );
}
