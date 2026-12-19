import {useState} from 'react';
import {Button, Text, VStack} from '@astryxdesign/core';

import {AccordResponsable} from '../composants/AccordResponsable';
import {Erreur} from '../composants/Erreur';
import {TicketImprime} from '../composants/TicketImprime';
import {useClient} from '../ipc/ClientContext';
import {
  LIBELLES_IMPRESSIONS,
  versErreur,
  type AutorisationDto,
  type ErreurIpc,
  type VueImpression,
  type VueMoyen,
  type VueTicket,
} from '../ipc/contrat';

/** Motif de duplicata transmis au noyau (liste fermée côté Rust : les autres textes donnent AUTRE). */
const MOTIF_DUPLICATA = 'DEMANDE_CLIENT';

interface Props {
  ticket: VueTicket;
  etablissement: string;
  moyens: VueMoyen[];
  onTicket: (ticket: VueTicket) => void;
  onNouvelleVente: () => void;
}

/**
 * Ticket validé : impression de l'original (une seule remise, MS § 3.4.5) et duplicatas
 * (enregistrement IMPRESSION + JET DUPLICATA) ; dès le 2e duplicata, Rust exige l'accord d'un
 * responsable (D-INA-06) : la demande est alors rejouée avec son PIN.
 */
export function TicketRemis({ticket, etablissement, moyens, onTicket, onNouvelleVente}: Props) {
  const client = useClient();
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);
  const [impression, setImpression] = useState<VueImpression | null>(null);
  const [accord, setAccord] = useState(false);

  const imprimer = async () => {
    setErreur(null);
    try {
      setImpression(await client.imprimer(ticket.numero));
    } catch (e) {
      setErreur(versErreur(e));
    }
  };

  const dupliquer = async (responsable: AutorisationDto | null) => {
    onTicket(await client.duplicata(ticket.numero, MOTIF_DUPLICATA, responsable));
    setImpression(null);
    setAccord(false);
  };

  const duplicata = async () => {
    setErreur(null);
    try {
      await dupliquer(null);
    } catch (e) {
      const err = versErreur(e);
      if (err.code === 'HABILITATION') setAccord(true);
      else setErreur(err);
    }
  };

  return (
    <VStack gap={3}>
      <TicketImprime ticket={ticket} etablissement={etablissement} moyens={moyens} />
      <Erreur erreur={erreur} onFermer={() => setErreur(null)} />
      {impression && (
        <Text role="status" color={impression.imprime ? 'secondary' : undefined}>
          {LIBELLES_IMPRESSIONS[impression.nature] ?? impression.nature} ({impression.identifiant})
          {impression.erreur ? ` : ${impression.erreur}` : ''}
        </Text>
      )}
      <div className="liste-boutons">
        <Button label="Imprimer le ticket" className="tactile" clickAction={imprimer} />
        <Button label="Duplicata" className="tactile" clickAction={duplicata} />
        <Button label="Nouvelle vente" className="tactile" variant="primary" onClick={onNouvelleVente} />
      </div>
      {accord && (
        <AccordResponsable
          titre="Duplicata : accord d'un responsable"
          description="Dès le deuxième duplicata d'un même ticket, l'accord d'un responsable est exigé et inscrit au journal des événements."
          libelleAction="Imprimer le duplicata"
          onFermer={() => setAccord(false)}
          onAccord={dupliquer}
        />
      )}
    </VStack>
  );
}
