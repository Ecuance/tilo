import {useState} from 'react';
import {Link} from '@inertiajs/react';
import {Badge, Banner, Button, Card, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {Gabarit} from '../../composants/Gabarit';
import {ChampCase, ChampChoix} from '../../composants/Champs';
import {useEnvoi} from '../../composants/envoi';
import type {LigneCommande} from './Commandes';

interface TicketCite {
  numero: string;
  source: string;
  seq: number;
}

/** Commande détaillée (src/services/site_web.rs). */
export interface DetailCommande extends LigneCommande {
  lignes: [string, string, string][];
  client: string | null;
  ticket: TicketCite | null;
  ticket_annulation: TicketCite | null;
  historique: [string, string, string, string | null][];
  paiements: [string, string, string, string, string][];
  reservee_par: string | null;
  annulable: boolean;
  remboursement: boolean;
}

export interface PropsCommande {
  site: string;
  commande: DetailCommande;
  peut_annuler: boolean;
  peut_liberer: boolean;
}

/** Liste fermée des motifs de correction (INA § 4.3), contrôlée par Rust. */
const MOTIFS = [
  {valeur: 'ANNULATION_CLIENT', libelle: 'Annulation par le client'},
  {valeur: 'PRODUIT_DEFECTUEUX', libelle: 'Produit défectueux'},
  {valeur: 'RETOUR_CLIENT', libelle: 'Retour du client'},
  {valeur: 'GESTE_COMMERCIAL', libelle: 'Geste commercial'},
  {valeur: 'ERREUR_SAISIE', libelle: 'Erreur de saisie'},
  {valeur: 'ERREUR_MOYEN_PAIEMENT', libelle: 'Erreur de moyen de paiement'},
  {valeur: 'AUTRE', libelle: 'Autre'},
];

const PHASES: Record<string, string> = {
  INITIEE: 'demandé',
  ACCEPTEE: 'accepté',
  REFUSEE: 'refusé',
  ANNULEE: 'annulé',
  ABANDONNEE: 'abandonné',
  INCONNUE: 'sans réponse',
};

function LienTicket({libelle, ticket}: {libelle: string; ticket: TicketCite}) {
  return (
    <Text>
      {libelle} : <Link href={`/tickets/${ticket.source}/${ticket.seq}`}>{ticket.numero}</Link>
    </Text>
  );
}

function Annulation({site, commande}: {site: string; commande: DetailCommande}) {
  const [code, setCode] = useState('');
  const [motif, setMotif] = useState('');
  const {enCours, erreur, envoyer} = useEnvoi();
  return (
    <Card padding={4}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          envoyer(`/site/commandes/${commande.id}/annulation`, {site, motif_code: code, motif});
        }}>
        <VStack gap={3}>
          <Heading level={2}>Annuler la commande</Heading>
          <Text>
            {commande.remboursement
              ? `Le client est remboursé de ${commande.total}, puis un ticket d’annulation est émis. Le ticket de vente est conservé.`
              : 'Rien n’est encaissé : la commande est annulée aussitôt et son créneau est rendu.'}
          </Text>
          {erreur && <Banner status="error" title={erreur} />}
          <ChampChoix libelle="Motif" valeur={code} vide="Choisir…" choix={MOTIFS} onChange={setCode} />
          <TextInput label="Précision" value={motif} onChange={setMotif} />
          <Button
            type="submit"
            label={commande.remboursement ? 'Rembourser et annuler' : 'Annuler la commande'}
            variant="destructive"
            isLoading={enCours}
            isDisabled={!code || !motif.trim()}
          />
        </VStack>
      </form>
    </Card>
  );
}

function Reservation({site, commande, poste, peutLiberer}: {site: string; commande: DetailCommande; poste: string; peutLiberer: boolean}) {
  const [lu, setLu] = useState(false);
  const {enCours, erreur, envoyer} = useEnvoi();
  return (
    <Card padding={4}>
      <VStack gap={3}>
        <Heading level={2}>Réservée par le poste {poste}</Heading>
        <Text>Ce poste est en train d’encaisser la commande, ou l’a fait sans réseau.</Text>
        {peutLiberer && (
          <>
            <Banner
              status="warning"
              title="Risque de double encaissement"
              description={`Si le poste ${poste} est hors ligne, il a peut-être déjà encaissé cette commande, ou peut encore le faire. Vérifiez sur ce poste avant de lever la réservation. En cas de second ticket, une alerte s’affichera et l’un des deux sera à annuler.`}
            />
            {erreur && <Banner status="error" title={erreur} />}
            <ChampCase libelle={`J’ai vérifié : le poste ${poste} n’a pas encaissé cette commande.`} valeur={lu} onChange={setLu} />
            <Button
              label="Lever la réservation"
              variant="destructive"
              isLoading={enCours}
              isDisabled={!lu}
              onClick={() => envoyer(`/site/commandes/${commande.id}/liberation`, {site, poste, risque_accepte: lu})}
            />
          </>
        )}
      </VStack>
    </Card>
  );
}

/** Détail d'une commande du site : contenu figé, historique, annulation, réservation. */
export default function Commande({site, commande, peut_annuler, peut_liberer}: PropsCommande) {
  const c = commande;
  return (
    <Gabarit titre={`Commande n° ${c.numero}`}>
      <Link href={`/site/commandes?site=${site}`}>Toutes les commandes</Link>
      <HStack gap={3}>
        <Heading level={1}>Commande n° {c.numero}</Heading>
        <Badge label={c.etat} />
      </HStack>
      {c.annulation === 'EN_COURS' && (
        <Banner status="info" title="Annulation en cours" description="Le remboursement est demandé au prestataire. La commande ne doit pas être remise." />
      )}
      {c.annulation === 'REFUSEE' && (
        <Banner status="error" title="Remboursement refusé par le prestataire" description="La vente n’est pas annulée. L’annulation peut être redemandée." />
      )}
      <Card padding={4}>
        <VStack gap={1}>
          <Text>Reçue le {c.recue_le}</Text>
          <Text>Retrait : {c.creneau}</Text>
          <Text>Paiement : {c.mode}</Text>
          {c.client && <Text>Client : {c.client}</Text>}
          {c.ticket && <LienTicket libelle="Ticket" ticket={c.ticket} />}
          {c.ticket_annulation && <LienTicket libelle="Ticket d’annulation" ticket={c.ticket_annulation} />}
        </VStack>
      </Card>
      <table className="tableau">
        <caption className="sr-only">Articles</caption>
        <thead>
          <tr>
            <th scope="col">Article</th>
            <th scope="col" className="nombre">Quantité</th>
            <th scope="col" className="nombre">Total TTC</th>
          </tr>
        </thead>
        <tbody>
          {c.lignes.map(([libelle, quantite, total], i) => (
            <tr key={i}>
              <td>{libelle}</td>
              <td className="nombre">{quantite}</td>
              <td className="nombre">{total}</td>
            </tr>
          ))}
          <tr>
            <th scope="row" colSpan={2}>Total</th>
            <td className="nombre">{c.total}</td>
          </tr>
        </tbody>
      </table>
      {c.reservee_par && <Reservation site={site} commande={c} poste={c.reservee_par} peutLiberer={peut_liberer} />}
      {peut_annuler && c.annulable && <Annulation site={site} commande={c} />}
      <Heading level={2}>Historique</Heading>
      <table className="tableau">
        <caption className="sr-only">Historique de la commande</caption>
        <thead>
          <tr>
            <th scope="col">Le</th>
            <th scope="col">Fait</th>
            <th scope="col">Par</th>
            <th scope="col">Motif</th>
          </tr>
        </thead>
        <tbody>
          {c.historique.map(([quand, fait, acteur, motif], i) => (
            <tr key={i}>
              <td>{quand}</td>
              <td>{fait}</td>
              <td>{acteur}</td>
              <td>{motif}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {c.paiements.length > 0 && (
        <>
          <Heading level={2}>Paiements</Heading>
          <table className="tableau">
            <caption className="sr-only">Paiements et remboursements</caption>
            <thead>
              <tr>
                <th scope="col">Le</th>
                <th scope="col">Opération</th>
                <th scope="col">Transaction</th>
                <th scope="col" className="nombre">Montant</th>
              </tr>
            </thead>
            <tbody>
              {c.paiements.map(([transaction, sens, phase, montant, quand]) => (
                <tr key={`${transaction}-${phase}`}>
                  <td>{quand}</td>
                  <td>
                    {sens} {PHASES[phase] ?? phase}
                  </td>
                  <td>{transaction}</td>
                  <td className="nombre">{montant}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      )}
    </Gabarit>
  );
}
