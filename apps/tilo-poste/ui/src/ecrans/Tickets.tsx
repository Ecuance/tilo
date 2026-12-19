import {useCallback, useEffect, useState} from 'react';
import {Button, Card, Dialog, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {TicketImprime} from '../composants/TicketImprime';
import {formaterCentimes, formaterHorodatage, formaterQuantite} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {
  LIBELLES_NATURES,
  versErreur,
  type ErreurIpc,
  type VueMoyen,
  type VueTicket,
  type VueTicketResume,
} from '../ipc/contrat';

/**
 * Tickets émis depuis le lancement : consultation, duplicata (JET DUPLICATA), annulation et retour.
 * Une correction crée un NOUVEAU ticket qui référence l'original, jamais une modification
 * (CLAUDE.md règle 1, LEG-INALT-02).
 */
export function Tickets({etablissement, moyens}: {etablissement: string; moyens: VueMoyen[]}) {
  const client = useClient();
  const [liste, setListe] = useState<VueTicketResume[]>([]);
  const [ticket, setTicket] = useState<VueTicket | null>(null);
  const [correction, setCorrection] = useState<'annulation' | 'retour' | null>(null);
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);

  const charger = useCallback(async () => {
    try {
      setListe(await client.tickets());
    } catch (e) {
      setErreur(versErreur(e));
    }
  }, [client]);

  useEffect(() => {
    void charger();
  }, [charger]);

  const ouvrir = async (numero: string, duplicata = false) => {
    setErreur(null);
    try {
      setTicket(duplicata ? await client.duplicata(numero, 'DEMANDE_CLIENT') : await client.ticket(numero));
    } catch (e) {
      setErreur(versErreur(e));
    }
  };

  return (
    <div className="vente">
      <Card padding={4}>
        <VStack gap={2}>
          <Heading level={1}>Tickets émis</Heading>
          <Text size="sm" color="secondary">
            Tickets émis depuis le lancement du poste, dans le mode courant.
          </Text>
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
                  <td>
                    {LIBELLES_NATURES[t.nature] ?? t.nature}
                    {t.corrige ? ' (corrigé)' : ''}
                  </td>
                  <td>{formaterHorodatage(t.horodatage)}</td>
                  <td className="nombre">{formaterCentimes(t.ttc)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </VStack>
      </Card>
      <VStack gap={3}>
        <Erreur erreur={erreur} onFermer={() => setErreur(null)} />
        {ticket && (
          <>
            <TicketImprime ticket={ticket} etablissement={etablissement} moyens={moyens} />
            <div className="liste-boutons">
              <Button label="Duplicata" className="tactile" clickAction={() => ouvrir(ticket.numero, true)} />
              {ticket.nature === 'VENTE' && (
                <>
                  <Button label="Retour d'articles" className="tactile" onClick={() => setCorrection('retour')} />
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
          moyens={moyens}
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
  moyens,
  onFermer,
  onCorrige,
}: {
  ticket: VueTicket;
  nature: 'annulation' | 'retour';
  moyens: VueMoyen[];
  onFermer: () => void;
  onCorrige: (t: VueTicket) => void;
}) {
  const client = useClient();
  const [motif, setMotif] = useState('');
  const [moyen, setMoyen] = useState<string>(moyens[0]?.code ?? 'ESPECES');
  const [lignes, setLignes] = useState<number[]>([]);
  const [remboursement, setRemboursement] = useState<number | null>(null);
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);

  const retournees = ticket.lignes
    .filter((l) => lignes.includes(l.num))
    .map((l) => ({num: l.num, quantite_milli: l.quantite_milli}));
  const cle = JSON.stringify(retournees);

  // Remboursement exact calculé par Rust (EVALUER_RETOUR) : lignes entières seulement.
  useEffect(() => {
    if (nature !== 'retour' || cle === '[]') {
      setRemboursement(null);
      return;
    }
    let actif = true;
    client
      .evaluerRetour(ticket.numero, JSON.parse(cle) as {num: number; quantite_milli: number}[])
      .then((m) => actif && setRemboursement(m))
      .catch((e: unknown) => actif && setErreur(versErreur(e)));
    return () => {
      actif = false;
    };
  }, [client, cle, nature, ticket.numero]);

  const valider = async () => {
    setErreur(null);
    const texte = motif.trim();
    try {
      if (nature === 'annulation') {
        onCorrige(await client.annuler(ticket.numero, 'ANNULATION', texte));
      } else if (remboursement !== null) {
        onCorrige(
          await client.retourner(
            ticket.numero,
            retournees,
            [{moyen, montant: remboursement, ref_externe: null}],
            'RETOUR',
            texte,
          ),
        );
      }
    } catch (e) {
      setErreur(versErreur(e));
    }
  };

  return (
    <Dialog isOpen onOpenChange={(o) => !o && onFermer()} purpose="form" width={520}>
      <VStack gap={3}>
        <Heading level={2}>
          {nature === 'annulation' ? 'Annulation' : 'Retour'} du ticket {ticket.numero}
        </Heading>
        {nature === 'retour' && (
          <fieldset>
            <legend>Lignes retournées (entières)</legend>
            {ticket.lignes.map((l) => (
              <label key={l.num} style={{display: 'block', padding: '0.5rem 0'}}>
                <input
                  type="checkbox"
                  checked={lignes.includes(l.num)}
                  onChange={(e) =>
                    setLignes((ls) => (e.target.checked ? [...ls, l.num] : ls.filter((x) => x !== l.num)))
                  }
                />{' '}
                {formaterQuantite(l.quantite_milli)} x {l.libelle} ({formaterCentimes(l.net.ttc)})
              </label>
            ))}
            {remboursement !== null && <Text weight="bold">À rembourser : {formaterCentimes(remboursement)}</Text>}
          </fieldset>
        )}
        <TextInput label="Motif (obligatoire)" value={motif} onChange={setMotif} hasAutoFocus />
        {nature === 'retour' && (
          <div className="liste-boutons" role="group" aria-label="Moyen de remboursement">
            {moyens.map((m) => (
              <Button
                key={m.code}
                label={m.libelle}
                variant={moyen === m.code ? 'primary' : 'secondary'}
                aria-pressed={moyen === m.code}
                onClick={() => setMoyen(m.code)}
              />
            ))}
          </div>
        )}
        <Erreur erreur={erreur} />
        <HStack gap={2} justify="end">
          <Button label="Fermer" variant="secondary" onClick={onFermer} />
          <Button
            label="Valider"
            variant="destructive"
            isDisabled={motif.trim() === '' || (nature === 'retour' && remboursement === null)}
            clickAction={valider}
          />
        </HStack>
      </VStack>
    </Dialog>
  );
}
