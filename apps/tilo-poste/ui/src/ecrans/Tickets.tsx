import {useCallback, useEffect, useState} from 'react';
import {Button, Card, Dialog, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {TicketImprime} from '../composants/TicketImprime';
import {PaiementCarte} from './PaiementCarte';
import {analyserMilliemes, formaterCentimes, formaterHorodatage, formaterQuantite} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {
  LIBELLES_NATURES,
  moyensRemboursement,
  versErreur,
  type ErreurIpc,
  type VueMoyen,
  type FiltreTicketsDto,
  type LigneRetourDto,
  type VueEvaluationRetour,
  type VueResumeTicket,
  type VueTicket,
} from '../ipc/contrat';

/** Taille d'une page de consultation. */
const TAILLE_PAGE = 50;

/**
 * Tickets scellés relus depuis la base locale (persistants après redémarrage, paginés, filtrables
 * par journée ou session) : consultation en lecture seule, duplicata (JET DUPLICATA), annulation et retour.
 * Une correction crée un NOUVEAU ticket qui référence l'original, jamais une modification
 * (CLAUDE.md règle 1, LEG-INALT-02).
 */
export function Tickets({
  etablissement,
  moyens,
  sessionSeq = null,
}: {
  etablissement: string;
  moyens: VueMoyen[];
  sessionSeq?: number | null;
}) {
  const client = useClient();
  const [liste, setListe] = useState<VueResumeTicket[]>([]);
  const [suivant, setSuivant] = useState<number | null>(null);
  const [dateDu, setDateDu] = useState('');
  const [dateAu, setDateAu] = useState('');
  const [sessionCourante, setSessionCourante] = useState(false);
  const [ticket, setTicket] = useState<VueTicket | null>(null);
  const [correction, setCorrection] = useState<'annulation' | 'retour' | null>(null);
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);

  const filtre = useCallback(
    (avant: number | null): Partial<FiltreTicketsDto> => ({
      date_du: dateDu.trim() || null,
      date_au: dateAu.trim() || null,
      session_seq: sessionCourante ? sessionSeq : null,
      avant_seq: avant,
      limite: TAILLE_PAGE,
    }),
    [dateDu, dateAu, sessionCourante, sessionSeq],
  );

  const charger = useCallback(async () => {
    setErreur(null);
    try {
      const page = await client.pageTickets(filtre(null));
      setListe(page.tickets);
      setSuivant(page.suivant);
    } catch (e) {
      setErreur(versErreur(e));
    }
  }, [client, filtre]);

  const plusAnciens = async () => {
    if (suivant === null) return;
    setErreur(null);
    try {
      const page = await client.pageTickets(filtre(suivant));
      setListe((l) => [...l, ...page.tickets]);
      setSuivant(page.suivant);
    } catch (e) {
      setErreur(versErreur(e));
    }
  };

  useEffect(() => {
    void charger();
  }, [charger]);

  const ouvrir = async (numero: string, duplicata = false) => {
    setErreur(null);
    try {
      setTicket(duplicata ? await client.duplicata(numero, 'DEMANDE_CLIENT') : await client.lireTicket(numero));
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
            Tickets scellés du mode courant, du plus récent au plus ancien.
          </Text>
          <HStack gap={2} align="end">
            <TextInput label="Du (AAAA-MM-JJ)" value={dateDu} onChange={setDateDu} />
            <TextInput label="Au (AAAA-MM-JJ)" value={dateAu} onChange={setDateAu} />
            <label>
              <input
                type="checkbox"
                checked={sessionCourante}
                disabled={sessionSeq === null}
                onChange={(e) => setSessionCourante(e.target.checked)}
              />{' '}
              Session en cours
            </label>
          </HStack>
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
          {suivant !== null && <Button label="Plus anciens" variant="secondary" clickAction={plusAnciens} />}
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
  // Quantités retournées saisies par ligne (texte), converties en millièmes sans flottant.
  const [saisies, setSaisies] = useState<Record<number, string>>({});
  const [evaluation, setEvaluation] = useState<VueEvaluationRetour | null>(null);
  const [enCours, setEnCours] = useState(false);
  const [versionTpe, setVersionTpe] = useState(0);
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);

  const demandes: LigneRetourDto[] = [];
  let saisieInvalide = false;
  for (const [num, texte] of Object.entries(saisies)) {
    if (texte.trim() === '') continue;
    const q = analyserMilliemes(texte);
    if (q === null) saisieInvalide = true;
    else if (q > 0) demandes.push({num: Number(num), quantite_milli: q});
  }
  const cle = JSON.stringify(demandes);

  // Lignes retournables, cumul des retours antérieurs et remboursement exact (prorata) calculés
  // par Rust (EVALUER_RETOUR, INV-INALT-06) : le front ne calcule rien.
  useEffect(() => {
    if (nature !== 'retour') return;
    let actif = true;
    client
      .evaluerRetourDetail(ticket.numero, JSON.parse(cle) as LigneRetourDto[])
      .then((ev) => {
        if (!actif) return;
        setErreur(null);
        setEvaluation(ev);
      })
      .catch((e: unknown) => actif && setErreur(versErreur(e)));
    return () => {
      actif = false;
    };
  }, [client, cle, nature, ticket.numero]);

  const remboursement = demandes.length > 0 && !saisieInvalide && evaluation ? evaluation.remboursement : null;
  const retournees = demandes;

  // TPE intégré : Rust demande le crédit au terminal avant de sceller la correction ; un crédit
  // non obtenu n'enregistre rien et sa reprise est proposée sous l'erreur (F-PAI-04).
  const valider = async () => {
    setErreur(null);
    setEnCours(true);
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
      setVersionTpe((v) => v + 1);
    } finally {
      setEnCours(false);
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
            <legend>Quantités retournées</legend>
            {evaluation?.lignes.map((l) => (
              <TextInput
                key={l.num}
                label={`${l.libelle} (vendu ${formaterQuantite(l.quantite_vendue)}, retournable ${formaterQuantite(l.retournable)})`}
                inputMode="decimal"
                value={saisies[l.num] ?? ''}
                isDisabled={l.retournable === 0}
                onChange={(v) => setSaisies((s) => ({...s, [l.num]: v}))}
              />
            ))}
            {saisieInvalide && <Text color="secondary">Quantité invalide : trois décimales au plus.</Text>}
            {remboursement !== null && <Text weight="bold">À rembourser : {formaterCentimes(remboursement)}</Text>}
          </fieldset>
        )}
        <TextInput label="Motif (obligatoire)" value={motif} onChange={setMotif} hasAutoFocus />
        {nature === 'retour' && (
          <div className="liste-boutons" role="group" aria-label="Moyen de remboursement">
            {moyensRemboursement(moyens).map((m) => (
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
        {enCours && <Text role="status">Correction en cours : suivre les indications du TPE s'il s'allume…</Text>}
        <Erreur erreur={erreur} />
        {versionTpe > 0 && <PaiementCarte key={versionTpe} montant={null} />}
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
