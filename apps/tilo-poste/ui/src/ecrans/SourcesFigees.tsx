import {useState} from 'react';
import {Button, Card, Heading, Text, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {TicketImprime} from '../composants/TicketImprime';
import {formaterCentimes, formaterHorodatage} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {
  LIBELLES_NATURES,
  versErreur,
  type ErreurIpc,
  type PageTickets,
  type VueMoyen,
  type VueSourceFigee,
  type VueTicket,
} from '../ipc/contrat';

/**
 * Anciennes numérotations du poste, figées après une restauration (ADR 0002) : leurs tickets
 * restent consultables en lecture seule, jamais modifiés ni prolongés.
 */
export function SourcesFigees({
  sources,
  etablissement,
  moyens,
}: {
  sources: VueSourceFigee[];
  etablissement: string;
  moyens: VueMoyen[];
}) {
  const client = useClient();
  const [ouverte, setOuverte] = useState<string | null>(null);
  const [page, setPage] = useState<PageTickets | null>(null);
  const [ticket, setTicket] = useState<VueTicket | null>(null);
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);

  if (sources.length === 0) return null;

  const tenter = async (f: () => Promise<void>) => {
    setErreur(null);
    try {
      await f();
    } catch (e) {
      setErreur(versErreur(e));
    }
  };
  const lire = (source: string) =>
    tenter(async () => {
      setTicket(null);
      setPage(await client.ticketsFiges(source));
      setOuverte(source);
    });
  const suite = () =>
    tenter(async () => {
      if (ouverte === null || page === null) return;
      const p = await client.ticketsFiges(ouverte, page.suivant);
      setPage({...p, tickets: [...page.tickets, ...p.tickets]});
    });

  return (
    <Card padding={4}>
      <VStack gap={2}>
        <Heading level={2}>Anciennes numérotations (lecture seule)</Heading>
        {sources.map((s) => (
          <VStack key={s.source} gap={1}>
            <Text>
              {s.source}, dernier enregistrement connu n° {s.seq}
              {s.successeur ? `, remplacée par ${s.successeur}` : ''}
            </Text>
            <Button
              label={`Consulter les tickets de ${s.source}`}
              variant="secondary"
              className="tactile"
              clickAction={() => lire(s.source)}
            />
          </VStack>
        ))}
        <Erreur erreur={erreur} onFermer={() => setErreur(null)} />
        {page && ouverte && (
          <>
            {page.tickets.length === 0 && <Text color="secondary">Aucun ticket.</Text>}
            <table className="tableau">
              <tbody>
                {page.tickets.map((t) => (
                  <tr key={t.numero}>
                    <td>
                      <Button
                        label={t.numero}
                        variant="ghost"
                        clickAction={() => tenter(async () => setTicket(await client.ticketFige(ouverte, t.numero)))}
                      />
                    </td>
                    <td>{LIBELLES_NATURES[t.nature] ?? t.nature}</td>
                    <td>{formaterHorodatage(t.horodatage)}</td>
                    <td className="nombre">{formaterCentimes(t.ttc)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            {page.suivant !== null && <Button label="Plus anciens" variant="secondary" clickAction={suite} />}
          </>
        )}
        {ticket && <TicketImprime ticket={ticket} etablissement={etablissement} moyens={moyens} />}
      </VStack>
    </Card>
  );
}
