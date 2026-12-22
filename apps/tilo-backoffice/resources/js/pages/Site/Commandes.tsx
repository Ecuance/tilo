import {useState} from 'react';
import {Link, router} from '@inertiajs/react';
import {Badge, Banner, Button, Card, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {Gabarit} from '../../composants/Gabarit';
import {ChampChoix} from '../../composants/Champs';
import {useEnvoi} from '../../composants/envoi';
import {Grille} from '../../composants/Grille';

/** Commande listée (src/services/site_web.rs). */
export interface LigneCommande {
  id: string;
  numero: number;
  recue_le: string;
  creneau: string;
  mode: string;
  etat: string;
  total: string;
  annulation: 'EN_COURS' | 'REFUSEE' | null;
}

export interface Alerte {
  id: number;
  commande_id: string;
  libelle: string;
  conseil: string;
  reference: string;
  attendu: string;
  recu: string;
  suites: string[];
  traitable: boolean;
}

export interface PropsCommandes {
  sites: string[];
  site: string | null;
  filtre: string;
  page: number;
  suite: boolean;
  commandes: LigneCommande[];
  alertes: Alerte[];
  refusees: [string, number][];
  /** Payées, créneau passé, jamais remises : rien ne les clôt d'office. */
  anciennes: LigneCommande[];
  anciennes_tronquees: boolean;
  peut_traiter: boolean;
}

const FILTRES = [
  {valeur: 'EN_COURS', libelle: 'En cours'},
  {valeur: 'CLOSES', libelle: 'Closes'},
  {valeur: 'TOUTES', libelle: 'Toutes'},
];

function FicheAlerte({alerte, site, peutTraiter}: {alerte: Alerte; site: string; peutTraiter: boolean}) {
  const [detail, setDetail] = useState('');
  const {enCours, erreur, envoyer} = useEnvoi();
  return (
    <li aria-label={`${alerte.libelle}, ${alerte.reference}`}>
      <Card padding={4}>
        <VStack gap={2}>
          <Text weight="bold">{alerte.libelle}</Text>
          <Text>{alerte.conseil}</Text>
          <Text color="secondary">
            {alerte.reference} ; attendu {alerte.attendu}, reçu {alerte.recu}
          </Text>
          {alerte.suites.map((s) => (
            <Text key={s}>{s}</Text>
          ))}
          <Link href={`/site/commandes/${alerte.commande_id}?site=${site}`}>Voir la commande</Link>
          {erreur && <Banner status="error" title={erreur} />}
          {peutTraiter && alerte.traitable && (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                envoyer(`/site/alertes/${alerte.id}/traitement`, {site, detail});
              }}>
              <HStack gap={2} vAlign="end" wrap="wrap">
                <TextInput label="Ce qui a été fait" value={detail} onChange={setDetail} />
                <Button type="submit" label="Marquer traitée" variant="secondary" isLoading={enCours} isDisabled={!detail.trim()} />
              </HStack>
            </form>
          )}
        </VStack>
      </Card>
    </li>
  );
}

function TableauCommandes({legende, commandes, site}: {legende: string; commandes: LigneCommande[]; site: string}) {
  return (
    <Grille legende={legende}>
      <thead>
        <tr>
          <th scope="col">Commande</th>
          <th scope="col">Reçue le</th>
          <th scope="col">Retrait</th>
          <th scope="col">Paiement</th>
          <th scope="col">État</th>
          <th scope="col" className="nombre">
            Total TTC
          </th>
        </tr>
      </thead>
      <tbody>
        {commandes.map((c) => (
          <tr key={c.id}>
            <th scope="row">
              <Link href={`/site/commandes/${c.id}?site=${site}`}>n° {c.numero}</Link>
            </th>
            <td>{c.recue_le}</td>
            <td>{c.creneau}</td>
            <td>{c.mode}</td>
            <td>
              {c.etat} {c.annulation === 'EN_COURS' && <Badge label="Annulation en cours" />}
              {c.annulation === 'REFUSEE' && <Badge label="Remboursement refusé" variant="error" />}
            </td>
            <td className="nombre">{c.total}</td>
          </tr>
        ))}
      </tbody>
    </Grille>
  );
}

/** Commandes et alertes du site de vente (F-WEB-01 à F-WEB-04). */
export default function Commandes({sites, site, filtre, page, suite, commandes, alertes, refusees, anciennes, anciennes_tronquees, peut_traiter}: PropsCommandes) {
  if (!site) {
    return (
      <Gabarit titre="Commandes du site">
        <Heading level={1}>Commandes du site</Heading>
        <Text>Aucun site. Il se crée à la page « Réglages du site ».</Text>
      </Gabarit>
    );
  }
  const aller = (choix: {site?: string; filtre?: string; page?: number}) => router.get('/site/commandes', {site, filtre, ...choix});
  return (
    <Gabarit titre="Commandes du site">
      <Heading level={1}>Commandes du site</Heading>
      {refusees.map(([id, numero]) => (
        <Banner
          key={id}
          status="error"
          title={`Commande n° ${numero} : remboursement refusé`}
          description={<Link href={`/site/commandes/${id}?site=${site}`}>La vente n’est pas annulée. Ouvrir la commande pour redemander.</Link>}
        />
      ))}
      {alertes.length > 0 && (
        <section aria-label="Alertes à traiter">
          <VStack gap={3}>
            <Heading level={2}>Alertes à traiter</Heading>
            <ul className="preparateurs">
              {alertes.map((a) => (
                <FicheAlerte key={a.id} alerte={a} site={site} peutTraiter={peut_traiter} />
              ))}
            </ul>
          </VStack>
        </section>
      )}
      {anciennes.length > 0 && (
        <section aria-label="Payées et non retirées">
          <VStack gap={3}>
            <Heading level={2}>Payées et non retirées</Heading>
            <Text>
              Le créneau est passé et la commande n’a pas été remise. Tilo ne les clôt pas : joignez le client, remettez la commande, ou
              annulez-la avec remboursement.
            </Text>
            <TableauCommandes legende="Commandes payées et non retirées" commandes={anciennes} site={site} />
            {anciennes_tronquees && <Text>Seules les plus anciennes sont affichées.</Text>}
          </VStack>
        </section>
      )}
      <HStack gap={3} wrap="wrap">
        {sites.length > 1 && (
          <ChampChoix libelle="Site" valeur={site} choix={sites.map((s) => ({valeur: s, libelle: s}))} onChange={(s) => aller({site: s, page: 1})} />
        )}
        <ChampChoix libelle="Commandes" valeur={filtre} choix={FILTRES} onChange={(f) => aller({filtre: f, page: 1})} />
      </HStack>
      {commandes.length === 0 ? (
        <Text>Aucune commande.</Text>
      ) : (
        <TableauCommandes legende={`Commandes du site ${site}`} commandes={commandes} site={site} />
      )}
      <HStack gap={2} wrap="wrap">
        {page > 1 && <Button label="Précédentes" variant="secondary" onClick={() => aller({page: page - 1})} />}
        {suite && <Button label="Suivantes" variant="secondary" onClick={() => aller({page: page + 1})} />}
      </HStack>
    </Gabarit>
  );
}
