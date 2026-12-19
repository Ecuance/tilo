import {useState} from 'react';
import {Link, router, useForm} from '@inertiajs/react';
import {Badge, Banner, Button, Card, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {Gabarit} from '../../composants/Gabarit';
import {ChampCase, ChampChoix, ChampDate} from '../../composants/Champs';
import type {References} from '../../types-edition';

interface Proposition {
  id: number;
  auteur: string;
  nature: string;
  resume: string;
  empreinte: string;
  creee: string;
  decision: string | null;
  validateur: string | null;
  motif: string | null;
  peut_decider: boolean;
}

interface Props {
  references: References;
  propositions: Proposition[];
  classes: {id: string; code: string; actif: boolean; version: number}[];
  taux: {libelle: string; periodes: {debut: string; fin: string | null; taux: string}[]}[];
}

const CODES_TAUX = ['NORMAL', 'INTERMEDIAIRE', 'REDUIT', 'PARTICULIER', 'SPECIFIQUE', 'ZERO', 'EXONERE', 'HORS_CHAMP', 'FRANCHISE', 'AUTOLIQUIDATION'].map(
  (v) => ({valeur: v, libelle: v}),
);
const TERRITOIRES = ['METROPOLE', 'CORSE', 'DOM_GMR', 'DOM_GM'].map((v) => ({valeur: v, libelle: v}));
const CATEGORIES = ['S', 'Z', 'E', 'AE', 'K', 'G', 'O'].map((v) => ({valeur: v, libelle: v}));

/**
 * Paramètres fiscaux (classes, taux) : proposition par un gestionnaire, validation par un autre
 * (double validation, REF § 1.5). Rien n'est écrit au registre avant la validation.
 */
export default function Propositions({propositions, classes, taux}: Props) {
  const classe = useForm({id: '', code: '', actif: true, effet: ''});
  const tauxForm = useForm({code_taux: 'NORMAL', territoire: 'METROPOLE', debut: '', fin: '', taux: '', categorie: 'S', vatex: '', mention: ''});
  const [motifs, setMotifs] = useState<Record<number, string>>({});
  const erreurs = {...classe.errors, ...tauxForm.errors} as Record<string, string | undefined>;
  return (
    <Gabarit titre="Paramètres fiscaux">
      <HStack gap={3}>
        <Heading level={1}>Paramètres fiscaux — double validation</Heading>
        <Button label="Retour au catalogue" variant="secondary" href="/catalogue" as={Link} />
      </HStack>
      {erreurs.formulaire && <Banner status="error" title={erreurs.formulaire} />}
      <Heading level={2}>Propositions</Heading>
      {propositions.length === 0 && <Text>Aucune proposition.</Text>}
      {propositions.map((p) => (
        <Card key={p.id} padding={4}>
          <VStack gap={2}>
            <HStack gap={2}>
              <Text weight="bold">
                n° {p.id} — {p.nature}
              </Text>
              {p.decision ? <Badge label={p.decision === 'VALIDEE' ? 'Validée' : 'Refusée'} /> : <Badge label="En attente" />}
            </HStack>
            <Text>{p.resume}</Text>
            <Text color="secondary">
              Proposée par {p.auteur} le {p.creee} — empreinte <span className="empreinte">{p.empreinte}…</span>
              {p.validateur && ` — décision de ${p.validateur}`}
              {p.motif && ` : ${p.motif}`}
            </Text>
            {p.peut_decider && (
              <HStack gap={2}>
                <Button label="Valider" variant="primary" onClick={() => router.post(`/catalogue/propositions/${p.id}/validation`)} />
                <TextInput label="Motif du refus" value={motifs[p.id] ?? ''} onChange={(v) => setMotifs({...motifs, [p.id]: v})} />
                <Button
                  label="Refuser"
                  variant="secondary"
                  onClick={() => router.post(`/catalogue/propositions/${p.id}/refus`, {motif: motifs[p.id] ?? ''})}
                />
              </HStack>
            )}
          </VStack>
        </Card>
      ))}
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
    </Gabarit>
  );
}
