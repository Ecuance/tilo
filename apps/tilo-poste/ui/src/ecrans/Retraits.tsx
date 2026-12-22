import {useCallback, useEffect, useState} from 'react';
import {Badge, Banner, Button, Card, Heading, HStack, Text, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {formaterCentimes, formaterHorodatage, formaterQuantite} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {
  versErreur,
  type ErreurIpc,
  type VueCommandeRetrait,
  type VueCommandesRetrait,
  type VuePanier,
} from '../ipc/contrat';

const ETATS: Record<string, string> = {
  PAYEE: 'Reçue',
  PAYEE_A_RETIRER: 'Reçue',
  EN_PREPARATION: 'En préparation',
  PRETE: 'Prête',
};

/**
 * Commandes du site à remettre au comptoir (F-WEB-03) : non fiscales. Une commande à payer au
 * retrait se réserve d'abord auprès du serveur, puis s'encaisse par la vente normale du poste ;
 * une commande payée en ligne se remet seulement. Aucun montant n'est calculé ici.
 */
export function Retraits({onPanier, onEncaisser}: {onPanier: (p: VuePanier) => void; onEncaisser: () => void}) {
  const client = useClient();
  const [file, setFile] = useState<VueCommandesRetrait | null>(null);
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);

  const lire = useCallback(async () => {
    try {
      setFile(await client.commandesRetrait());
    } catch (e) {
      setErreur(versErreur(e));
    }
  }, [client]);

  useEffect(() => {
    void lire();
    const minuterie = setInterval(() => void lire(), 2000);
    return () => clearInterval(minuterie);
  }, [lire]);

  const action = async (f: () => Promise<VueCommandesRetrait>) => {
    setErreur(null);
    try {
      setFile(await f());
    } catch (e) {
      setErreur(versErreur(e));
    }
  };

  const encaisser = async (id: string) => {
    setErreur(null);
    try {
      onPanier(await client.encaisserRetrait(id));
      const vue = await client.commandesRetrait();
      setFile(vue);
      // Écart calculé par Rust : l'opérateur le voit avant de demander le paiement.
      if (!vue.ecart) onEncaisser();
    } catch (e) {
      setErreur(versErreur(e));
    }
  };

  const boutons = (c: VueCommandeRetrait) => {
    if (c.mode === 'EN_LIGNE') {
      return (
        <Button
          label="Remettre au client"
          className="tactile"
          variant="primary"
          clickAction={() => action(() => client.remettreRetrait(c.commande_id))}
        />
      );
    }
    if (c.reservee_ici) {
      return (
        <>
          <Button
            label="Encaisser"
            className="tactile"
            variant="primary"
            isDisabled={file?.reprise != null}
            clickAction={() => encaisser(c.commande_id)}
          />
          <Button
            label="Rendre la réservation"
            className="tactile"
            variant="secondary"
            isDisabled={file?.reprise === c.commande_id}
            clickAction={() => action(() => client.libererRetrait(c.commande_id))}
          />
        </>
      );
    }
    if (c.reservee_par) return <Text color="secondary">Réservée par {c.reservee_par}</Text>;
    if (c.reservation_demandee) {
      return <Text color="secondary">Réservation demandée au serveur : encaissement possible dès son accord.</Text>;
    }
    return (
      <Button
        label="Réserver pour encaisser"
        className="tactile"
        variant="primary"
        clickAction={() => action(() => client.reserverRetrait(c.commande_id))}
      />
    );
  };

  return (
    <VStack gap={4}>
      <HStack gap={3} align="center">
        <Heading level={1}>Commandes du site</Heading>
        <span className="espace" />
        {file?.lue_le && <Text color="secondary">Mise à jour : {formaterHorodatage(file.lue_le)}</Text>}
        <Button label="Actualiser" variant="secondary" className="tactile" clickAction={lire} />
      </HStack>
      {file?.erreur && (
        <Banner
          status="warning"
          title="Serveur injoignable : seules les commandes déjà réservées ici s'encaissent"
          description={file.erreur}
        />
      )}
      {file?.avis && <Banner status="warning" title="Action refusée par le serveur" description={file.avis} />}
      {file?.ecart ? (
        <Banner
          status="warning"
          title="Total différent de celui annoncé au client"
          description={`Écart : ${formaterCentimes(file.ecart)}. Le ticket du poste fait foi : prévenir le client.`}
          endContent={<Button label="Poursuivre l’encaissement" className="tactile" clickAction={onEncaisser} />}
        />
      ) : null}
      <Erreur erreur={erreur} onFermer={() => setErreur(null)} />
      {file && file.commandes.length === 0 && <Text color="secondary">Aucune commande du site à remettre.</Text>}
      {file?.commandes.map((c) => (
        <Card key={c.commande_id} padding={4}>
          <VStack gap={2}>
            <HStack gap={3} align="center">
              <Heading level={2}>
                Commande n° {c.numero}
                {c.nom ? ` — ${c.nom}` : ''}
              </Heading>
              <Badge variant={c.etat === 'PRETE' ? 'purple' : 'neutral'} label={ETATS[c.etat] ?? c.etat} />
              <Badge variant="neutral" label={c.mode === 'EN_LIGNE' ? 'Payée en ligne' : 'À encaisser'} />
              <span className="espace" />
              <Text color="secondary">Retrait : {formaterHorodatage(c.creneau_debut)}</Text>
            </HStack>
            <ul aria-label={`Lignes de la commande ${c.numero}`}>
              {c.lignes.map((l, i) => (
                <li key={i}>
                  {formaterQuantite(l.quantite_milli)} × {l.libelle} — {formaterCentimes(l.total_ttc)}
                </li>
              ))}
            </ul>
            <Text>
              Total annoncé au client : {formaterCentimes(c.total_ttc)}
              {c.mode === 'EN_LIGNE' ? '' : ' (le ticket du poste fait foi)'}
            </Text>
            <HStack gap={2}>{boutons(c)}</HStack>
          </VStack>
        </Card>
      ))}
      {file && file.en_attente_envoi > 0 && (
        <Text color="secondary">{file.en_attente_envoi} action(s) en attente d'envoi au serveur.</Text>
      )}
    </VStack>
  );
}
