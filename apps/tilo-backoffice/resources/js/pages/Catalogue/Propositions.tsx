import {useState} from 'react';
import {Link, router, useForm} from '@inertiajs/react';
import {Badge, Banner, Button, Card, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {Gabarit} from '../../composants/Gabarit';
import {ChampCase, ChampChoix, ChampDate} from '../../composants/Champs';
import type {References} from '../../types-edition';

interface TraceJet {
  source: string;
  premier: number;
  dernier: number;
}

interface Lot {
  libelle: string;
  auteur: string;
  resume: string;
  details: string[];
  ids: number[];
  creee: string;
  statut: 'EN_ATTENTE' | 'VALIDEE' | 'REFUSEE';
  peut_decider: boolean;
  decision_par: string | null;
  decidee_le: string | null;
  mandat: boolean;
  mention: string | null;
  motif: string | null;
  jet: TraceJet | null;
}

interface Politique {
  code: 'HUMAIN' | 'AGENT_MANDATE';
  explication: string;
  variable: string;
  trace: {politique: string; version: number; source: string; seq: number; horodatage: string | null; auteur: string | null} | null;
}

interface Props {
  references: References;
  politique: Politique;
  lots: Lot[];
  journal: Lot[];
  classes: {id: string; code: string; actif: boolean; version: number}[];
  taux: {libelle: string; periodes: {debut: string; fin: string | null; taux: string}[]}[];
}

const CODES_TAUX = ['NORMAL', 'INTERMEDIAIRE', 'REDUIT', 'PARTICULIER', 'SPECIFIQUE', 'ZERO', 'EXONERE', 'HORS_CHAMP', 'FRANCHISE', 'AUTOLIQUIDATION'].map(
  (v) => ({valeur: v, libelle: v}),
);
const TERRITOIRES = ['METROPOLE', 'CORSE', 'DOM_GMR', 'DOM_GM'].map((v) => ({valeur: v, libelle: v}));
const CATEGORIES = ['S', 'Z', 'E', 'AE', 'K', 'G', 'O'].map((v) => ({valeur: v, libelle: v}));

/** Lien vers la trace JET (journal) d'une décision. */
function LienJet({jet}: {jet: TraceJet | null}) {
  if (!jet) return null;
  return (
    <Link href={`/journal/${jet.source}/${jet.premier}`}>
      JET {jet.source} n° {jet.premier}
      {jet.dernier !== jet.premier ? ` à ${jet.dernier}` : ''}
    </Link>
  );
}

/** Détail repliable des propositions d'un lot (consultation seulement, jamais ligne à ligne). */
function Detail({lot}: {lot: Lot}) {
  return (
    <details>
      <summary>Voir le détail ({lot.details.length})</summary>
      <ul>
        {lot.details.map((d, i) => (
          <li key={i}>{d}</li>
        ))}
      </ul>
    </details>
  );
}

/** Une opération proposée par l'IA : récapitulatif et une seule décision pour tout le lot. */
function DecisionLot({lot}: {lot: Lot}) {
  const [motif, setMotif] = useState('');
  return (
    <Card padding={4}>
      <VStack gap={2}>
        <Heading level={3}>
          {lot.auteur.startsWith('MCP:') ? "L'IA propose" : `${lot.auteur} propose`} : {lot.libelle}
        </Heading>
        <Text>{lot.resume}</Text>
        <Text color="secondary">Proposé le {lot.creee}</Text>
        <Detail lot={lot} />
        {lot.peut_decider ? (
          <HStack gap={2}>
            <Button label="Accepter" variant="primary" onClick={() => router.post('/catalogue/lots/acceptation', {ids: lot.ids})} />
            <TextInput label="Motif du refus" value={motif} onChange={setMotif} />
            <Button label="Refuser" variant="secondary" onClick={() => router.post('/catalogue/lots/refus', {ids: lot.ids, motif})} />
          </HStack>
        ) : (
          <Text color="secondary">Proposé par vous : la décision revient à un autre gestionnaire.</Text>
        )}
      </VStack>
    </Card>
  );
}

/** Entrée du journal « ce que l'IA a changé ». */
function EntreeJournal({lot}: {lot: Lot}) {
  const accepte = lot.statut === 'VALIDEE';
  return (
    <Card padding={4}>
      <VStack gap={2}>
        <HStack gap={2}>
          <Text weight="bold">
            {lot.libelle} {accepte ? 'paramétré' : 'refusé'} : {lot.resume}
          </Text>
          {lot.mandat && <Badge label="Mandat IA" />}
        </HStack>
        <Text color="secondary">
          Par {lot.decision_par ?? lot.auteur} le {lot.decidee_le ?? lot.creee}
          {lot.mention && ` — ${lot.mention}`}
          {!accepte && lot.motif && ` — motif : ${lot.motif}`}
        </Text>
        <HStack gap={3}>
          <LienJet jet={lot.jet} />
          <Detail lot={lot} />
        </HStack>
      </VStack>
    </Card>
  );
}

/**
 * Paramètres fiscaux pilotés par l'IA (D-MCP-02). Jamais de validation ligne à ligne :
 * - politique AGENT_MANDATE : aucune action demandée, journal lisible des changements de l'IA ;
 * - politique HUMAIN : une seule décision (Accepter / Refuser) par opération cohérente.
 * Rien n'est écrit au registre avant la décision ; toute correction est une nouvelle version.
 */
export default function Propositions({politique, lots, journal, classes, taux}: Props) {
  const classe = useForm({id: '', code: '', actif: true, effet: ''});
  const tauxForm = useForm({code_taux: 'NORMAL', territoire: 'METROPOLE', debut: '', fin: '', taux: '', categorie: 'S', vatex: '', mention: ''});
  const erreurs = {...classe.errors, ...tauxForm.errors} as Record<string, string | undefined>;
  const mandat = politique.code === 'AGENT_MANDATE';
  return (
    <Gabarit titre="Paramètres fiscaux">
      <HStack gap={3}>
        <Heading level={1}>{mandat ? "Paramètres fiscaux — ce que l'IA a changé" : 'Paramètres fiscaux'}</Heading>
        <Button label="Retour au catalogue" variant="secondary" href="/catalogue" as={Link} />
      </HStack>
      <Banner
        status="info"
        title={`Politique en vigueur : ${mandat ? "validation par mandat de l'IA" : 'double validation humaine'}`}
        description={`${politique.explication} (${politique.variable}${politique.trace ? `, inscrite au JET n° ${politique.trace.seq}` : ', valeur par défaut'})`}
      />
      {erreurs.formulaire && <Banner status="error" title={erreurs.formulaire} />}
      {lots.length > 0 && (
        <>
          <Heading level={2}>{mandat ? 'Décisions en attente (propositions humaines)' : 'À décider'}</Heading>
          {lots.map((l) => (
            <DecisionLot key={l.ids.join('-')} lot={l} />
          ))}
        </>
      )}
      {!mandat && lots.length === 0 && <Text>Aucune décision en attente.</Text>}
      <Heading level={2}>{mandat ? 'Journal des changements' : 'Historique'}</Heading>
      {journal.length === 0 && <Text>Aucun changement.</Text>}
      {journal.map((l) => (
        <EntreeJournal key={l.ids.join('-')} lot={l} />
      ))}
      <details>
        <summary>Saisie manuelle (exceptionnelle)</summary>
      <Card padding={4}>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            classe.transform((d) => ({...d, id: d.id || null, effet: d.effet || null}));
            classe.post('/catalogue/propositions/classes', {onSuccess: () => classe.reset()});
          }}>
          <VStack gap={3}>
            <Heading level={2}>Proposer une classe fiscale</Heading>
            <ChampChoix
              libelle="Classe"
              valeur={classe.data.id}
              vide="Nouvelle classe"
              choix={classes.map((c) => ({valeur: c.id, libelle: `${c.code} (v${c.version}${c.actif ? '' : ', inactive'})`}))}
              onChange={(v) => {
                classe.setData('id', v);
                const c = classes.find((x) => x.id === v);
                if (c) classe.setData((d) => ({...d, id: v, code: c.code, actif: c.actif}));
              }}
            />
            <TextInput label="Code" value={classe.data.code} onChange={(v) => classe.setData('code', v)} />
            <ChampCase libelle="Active" valeur={classe.data.actif} onChange={(v) => classe.setData('actif', v)} />
            <ChampDate libelle="Date d'effet (défaut : aujourd'hui)" type="date" valeur={classe.data.effet} onChange={(v) => classe.setData('effet', v)} />
            <Button type="submit" label="Proposer" variant="primary" isLoading={classe.processing} />
          </VStack>
        </form>
      </Card>
      <Card padding={4}>
        <VStack gap={3}>
          <Heading level={2}>Taux en vigueur</Heading>
          <ul aria-label="Taux en vigueur">
            {taux.map((t) => (
              <li key={t.libelle}>
                {t.libelle} : {t.periodes.map((p) => `${p.taux} depuis ${p.debut}${p.fin ? ` jusqu'au ${p.fin}` : ''}`).join(' ; ')}
              </li>
            ))}
          </ul>
          <form
            onSubmit={(e) => {
              e.preventDefault();
              tauxForm.transform((d) => ({...d, fin: d.fin || null, vatex: d.vatex || null, mention: d.mention || null}));
              tauxForm.post('/catalogue/propositions/taux', {onSuccess: () => tauxForm.reset()});
            }}>
            <VStack gap={2}>
              <Heading level={3}>Proposer un changement de taux (non rétroactif)</Heading>
              <ChampChoix libelle="Code de taux" valeur={tauxForm.data.code_taux} choix={CODES_TAUX} onChange={(v) => tauxForm.setData('code_taux', v)} />
              <ChampChoix libelle="Territoire" valeur={tauxForm.data.territoire} choix={TERRITOIRES} onChange={(v) => tauxForm.setData('territoire', v)} />
              <ChampDate libelle="Début" type="date" valeur={tauxForm.data.debut} onChange={(v) => tauxForm.setData('debut', v)} />
              <ChampDate libelle="Fin (facultative)" type="date" valeur={tauxForm.data.fin} onChange={(v) => tauxForm.setData('fin', v)} />
              <TextInput
                label="Taux (%)"
                value={tauxForm.data.taux}
                onChange={(v) => tauxForm.setData('taux', v)}
                status={tauxForm.errors.taux ? {type: 'error', message: tauxForm.errors.taux} : undefined}
              />
              <ChampChoix libelle="Catégorie UNTDID" valeur={tauxForm.data.categorie} choix={CATEGORIES} onChange={(v) => tauxForm.setData('categorie', v)} />
              <TextInput label="Code VATEX" value={tauxForm.data.vatex} onChange={(v) => tauxForm.setData('vatex', v)} />
              <TextInput label="Mention légale" value={tauxForm.data.mention} onChange={(v) => tauxForm.setData('mention', v)} />
              <Button type="submit" label="Proposer" variant="primary" isLoading={tauxForm.processing} />
            </VStack>
          </form>
        </VStack>
      </Card>
      </details>
    </Gabarit>
  );
}
