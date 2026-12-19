import {useCallback, useEffect, useState} from 'react';
import {Button, Card, Dialog, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {TicketImprime} from '../composants/TicketImprime';
import {formaterCentimes, formaterHorodatage} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {
  LIBELLES_MOYENS,
  LIBELLES_NATURES,
  MOYENS,
  messageErreur,
  type MoyenPaiement,
  type TicketResumeVue,
  type TicketVue,
} from '../ipc/contrat';

/**
 * Derniers tickets : consultation, duplicata (tracé au JET), annulation et retour. Une
 * correction crée un NOUVEAU ticket négatif ; le ticket d'origine n'est jamais modifié.
 */
export function Tickets({etablissement}: {etablissement: string}) {
  const client = useClient();
  const [liste, setListe] = useState<TicketResumeVue[]>([]);
  const [ticket, setTicket] = useState<TicketVue | null>(null);
  const [correction, setCorrection] = useState<'annulation' | 'retour' | null>(null);
  const [erreur, setErreur] = useState<string | null>(null);

  const charger = useCallback(async () => {
    try {
      setListe(await client.tickets());
    } catch (e) {
      setErreur(messageErreur(e));
    }
  }, [client]);

  useEffect(() => {
    void charger();
  }, [charger]);

  const ouvrir = async (numero: string, duplicata = false) => {
    setErreur(null);
    try {
      setTicket(duplicata ? await client.duplicata(numero) : await client.consulterTicket(numero));
    } catch (e) {
      setErreur(messageErreur(e));
    }
  };

  return (
    <div className="vente">
      <Card padding={4}>
        <VStack gap={2}>
          <Heading level={1}>Derniers tickets</Heading>
          {liste.length === 0 && <Text color="secondary">Aucun ticket.</Text>}
          <table className="tableau">
            <tbody>
              {liste.map((t) => (
                <tr key={t.numero}>
                  <td>
                    <Button
                      label={t.numero}
                      variant="ghost"
                      aria-label={`Consulter le ticket ${t.numero}`}
                      onClick={() => void ouvrir(t.numero)}
                    />
                  </td>
                  <td>{LIBELLES_NATURES[t.nature]}{t.corrige ? ' (corrigé)' : ''}</td>
                  <td>{formaterHorodatage(t.horodatage)}</td>
                  <td className="nombre">{formaterCentimes(t.totalTtcCentimes)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </VStack>
      </Card>
      <VStack gap={3}>
        <Erreur message={erreur} onFermer={() => setErreur(null)} />
        {ticket && (
          <>
            <TicketImprime ticket={ticket} etablissement={etablissement} />
            <div className="liste-boutons">
              <Button
                label="Duplicata"
                className="tactile"
                clickAction={() => ouvrir(ticket.numero, true)}
              />
              {ticket.nature === 'vente' && (
                <>
                  <Button
                    label="Retour d'articles"
                    className="tactile"
                    onClick={() => setCorrection('retour')}
                  />
                  <Button
                    label="Annuler le ticket"
                    className="tactile"
                    variant="destructive"
                    onClick={() => setCorrection('annulation')}
                  />
                </>
              )}
            </div>
          </>
        )}
      </VStack>
      {ticket && correction && (
        <DialogueCorrection
          ticket={ticket}
          nature={correction}
          onFermer={() => setCorrection(null)}
          onCorrige={(t) => {
            setCorrection(null);
            setTicket(t);
            void charger();
          }}
        />
      )}
    </div>
  );
}

function DialogueCorrection({
  ticket,
  nature,
  onFermer,
  onCorrige,
}: {
  ticket: TicketVue;
  nature: 'annulation' | 'retour';
  onFermer: () => void;
  onCorrige: (t: TicketVue) => void;
}) {
  const client = useClient();
  const [motif, setMotif] = useState('');
  const [moyen, setMoyen] = useState<MoyenPaiement>('especes');
  const [lignes, setLignes] = useState<number[]>([]);
  const [erreur, setErreur] = useState<string | null>(null);

  const valider = async () => {
    setErreur(null);
    try {
      onCorrige(
        await client.corrigerTicket({
          numeroTicket: ticket.numero,
          nature: nature === 'annulation' ? {type: 'annulation'} : {type: 'retour', ligneIds: lignes},
          motif,
          moyenRemboursement: moyen,
        }),
      );
    } catch (e) {
      setErreur(messageErreur(e));
    }
  };

  return (
    <Dialog isOpen onOpenChange={(o) => !o && onFermer()} purpose="form" width={480}>
      <VStack gap={3}>
        <Heading level={2}>
          {nature === 'annulation' ? 'Annulation' : 'Retour'} du ticket {ticket.numero}
        </Heading>
        {nature === 'retour' && (
          <fieldset>
            <legend>Lignes retournées</legend>
            {ticket.lignes.map((l) => (
              <label key={l.id} style={{display: 'block', padding: '0.5rem 0'}}>
                <input
                  type="checkbox"
                  checked={lignes.includes(l.id)}
                  onChange={(e) =>
                    setLignes((ls) => (e.target.checked ? [...ls, l.id] : ls.filter((x) => x !== l.id)))
                  }
                />{' '}
                {l.libelle} ({formaterCentimes(l.montantTtcCentimes)})
              </label>
            ))}
          </fieldset>
        )}
        <TextInput label="Motif (obligatoire)" value={motif} onChange={setMotif} hasAutoFocus />
        <div className="liste-boutons" role="group" aria-label="Moyen de remboursement">
          {MOYENS.map((m) => (
            <Button
              key={m}
              label={LIBELLES_MOYENS[m]}
              variant={moyen === m ? 'primary' : 'secondary'}
              aria-pressed={moyen === m}
              onClick={() => setMoyen(m)}
            />
          ))}
        </div>
        <Erreur message={erreur} />
        <HStack gap={2} justify="end">
          <Button label="Fermer" variant="secondary" onClick={onFermer} />
          <Button
            label="Valider"
            variant="destructive"
            isDisabled={motif.trim() === '' || (nature === 'retour' && lignes.length === 0)}
            clickAction={valider}
          />
        </HStack>
      </VStack>
    </Dialog>
  );
}
