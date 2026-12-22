import {useEffect, useRef, useState} from 'react';
import {Link, useForm} from '@inertiajs/react';
import {Badge, Banner, Button, Card, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {BoutonConfirme} from '../../composants/BoutonConfirme';
import {useEnvoi} from '../../composants/envoi';
import {instantFr, versLocal} from '../../dates';
import {Gabarit} from '../../composants/Gabarit';
import {ChampCase, ChampChoix, ChampDate} from '../../composants/Champs';
import type {References} from '../../types-edition';
import {versIso} from '../../webauthn';
import {Grille} from '../../composants/Grille';

export interface Promotion {
  id: string;
  version: number;
  etat: 'A_VENIR' | 'EN_COURS' | 'TERMINEE' | 'ANNULEE';
  type_valeur: string;
  valeur_saisie: string;
  articles: string[];
  quantite_min: string;
  cumulable: boolean;
  priorite: number;
  code: string;
  libelle: string;
  valeur: string;
  debut: string;
  fin: string | null;
  etablissements: string[];
  annonce_reduction: boolean;
  prix_reference: [string, string][];
}

const TYPES = [
  {valeur: 'REMISE_POURCENT', libelle: 'Remise en pourcentage'},
  {valeur: 'REMISE_MONTANT', libelle: 'Remise en euros'},
  {valeur: 'PRIX_FIXE', libelle: 'Prix fixe'},
];

const ETATS = {A_VENIR: 'À venir', EN_COURS: 'En cours', TERMINEE: 'Terminée', ANNULEE: 'Annulée'};

/** Création, ou correction par une nouvelle version : la précédente reste au registre. */
function Formulaire({references, promo, onFini}: {references: References; promo: Promotion | null; onFini: () => void}) {
  const commencee = promo?.etat === 'EN_COURS';
  // La liste peut être longue : « Corriger » amène au formulaire.
  const cadre = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (promo) cadre.current?.scrollIntoView();
  }, [promo]);
  const form = useForm({
    code: promo?.code ?? '',
    libelle: promo?.libelle ?? '',
    type_valeur: promo?.type_valeur ?? 'REMISE_POURCENT',
    valeur: promo?.valeur_saisie ?? '',
    debut: versLocal(promo?.debut ?? null),
    fin: versLocal(promo?.fin ?? null),
    articles: promo?.articles ?? [],
    etablissements: promo?.etablissements ?? [],
    quantite_min: promo?.quantite_min ?? '',
    cumulable: promo?.cumulable ?? false,
    priorite: promo?.priorite ?? 0,
    annonce_reduction: promo?.annonce_reduction ?? false,
    version: promo?.version ?? null,
  });
  const {second_facteur: _, ...autres} = form.errors as Record<string, string | undefined>;
  const erreur = Object.values(autres)[0];
  const basculer = (liste: string[], v: string) => (liste.includes(v) ? liste.filter((x) => x !== v) : [...liste, v]);
  return (
    <div ref={cadre}>
      <Card padding={4}>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            form.transform((d) => ({
              ...d,
              // Champ non touché : l'instant exact est renvoyé, sans l'arrondir à la minute.
              debut: d.debut === versLocal(promo?.debut ?? null) ? (promo?.debut ?? null) : versIso(d.debut),
              fin: d.fin === versLocal(promo?.fin ?? null) ? (promo?.fin ?? null) : versIso(d.fin),
            }));
            form.post(promo ? `/catalogue/promotions/${promo.id}` : '/catalogue/promotions', {
              onSuccess: () => {
                form.reset();
                onFini();
              },
            });
          }}>
          <VStack gap={3}>
            <Heading level={2}>{promo ? `Corriger ${promo.code}` : 'Nouvelle promotion'}</Heading>
            {erreur && <Banner status="error" title={erreur} />}
            {commencee && <Text>La promotion a commencé : seuls le libellé et la fin se corrigent. Pour changer le reste, arrêtez-la et créez-en une autre.</Text>}
            <TextInput label="Code" value={form.data.code} onChange={(v) => form.setData('code', v)} isDisabled={promo !== null} />
            <TextInput label="Libellé imprimé" value={form.data.libelle} onChange={(v) => form.setData('libelle', v)} />
            <ChampChoix libelle="Type" valeur={form.data.type_valeur} choix={TYPES} onChange={(v) => form.setData('type_valeur', v)} fige={commencee} />
            <TextInput label="Valeur (€ ou %)" value={form.data.valeur} onChange={(v) => form.setData('valeur', v)} isDisabled={commencee} />
            <ChampDate libelle="Début (défaut : maintenant)" type="datetime-local" valeur={form.data.debut} onChange={(v) => form.setData('debut', v)} fige={commencee} />
            <ChampDate libelle="Fin (facultative)" type="datetime-local" valeur={form.data.fin} onChange={(v) => form.setData('fin', v)} />
            <fieldset disabled={commencee}>
              <legend>Articles ciblés</legend>
              {references.articles.map((a) => (
                <ChampCase
                  key={a.valeur}
                  libelle={a.libelle}
                  valeur={form.data.articles.includes(a.valeur)}
                  onChange={() => form.setData('articles', basculer(form.data.articles, a.valeur))}
                />
              ))}
            </fieldset>
            <fieldset disabled={commencee}>
              <legend>Établissements (aucun coché : tous)</legend>
              {references.etablissements.map((e) => (
                <ChampCase
                  key={e}
                  libelle={e}
                  valeur={form.data.etablissements.includes(e)}
                  onChange={() => form.setData('etablissements', basculer(form.data.etablissements, e))}
                />
              ))}
            </fieldset>
            <ChampCase libelle="Cumulable" valeur={form.data.cumulable} onChange={(v) => form.setData('cumulable', v)} fige={commencee} />
            <ChampCase
              libelle="Annonce de réduction (prix barré, prix de référence calculé)"
              valeur={form.data.annonce_reduction}
              onChange={(v) => form.setData('annonce_reduction', v)}
              fige={commencee}
            />
            <Text color="secondary">La promotion est enregistrée en ajout seul et s'applique aux postes après publication.</Text>
            <HStack gap={2} wrap="wrap">
              <Button type="submit" label={promo ? 'Enregistrer la correction' : 'Créer la promotion'} variant="primary" isLoading={form.processing} />
              {promo && <Button label="Annuler" variant="secondary" onClick={onFini} />}
            </HStack>
          </VStack>
        </form>
      </Card>
    </div>
  );
}

function Liste({promotions, onCorriger, onArret}: {promotions: Promotion[]; onCorriger: (p: Promotion) => void; onArret: () => void}) {
  const {enCours, erreur, envoyer} = useEnvoi();
  return (
    <>
      {erreur && <Banner status="error" title={erreur} />}
      <Grille legende="Promotions">
        <thead>
          <tr>
            <th scope="col">Code</th>
              <th scope="col">État</th>
            <th scope="col">Libellé</th>
            <th scope="col">Valeur</th>
            <th scope="col">Période</th>
            <th scope="col">Prix de référence (30 jours)</th>
              <th scope="col">Action</th>
          </tr>
        </thead>
        <tbody>
          {promotions.map((p) => (
            <tr key={p.id}>
              <td>{p.code}</td>
              <td>
                <Badge label={ETATS[p.etat]} {...(p.etat === 'EN_COURS' && {variant: 'success' as const})} />
              </td>
              <td>
                {p.libelle} {p.annonce_reduction && <Badge label="Prix barré" />}
              </td>
              <td>{p.valeur}</td>
              <td>
                {p.fin ? `Du ${instantFr(p.debut)} au ${instantFr(p.fin)}` : `Depuis le ${instantFr(p.debut)}, sans fin`}
              </td>
              <td>
                {p.prix_reference.map(([a, m]) => (
                  <div key={a}>
                    {a} : {m}
                  </div>
                ))}
              </td>
              <td>
                {(p.etat === 'A_VENIR' || p.etat === 'EN_COURS') && (
                  <VStack gap={1}>
                    <Button label={`Corriger ${p.code}`} variant="secondary" size="sm" onClick={() => onCorriger(p)}>
                      Corriger
                    </Button>
                    <BoutonConfirme
                      court={p.etat === 'EN_COURS' ? 'Arrêter' : 'Annuler'}
                      label={`${p.etat === 'EN_COURS' ? 'Arrêter' : 'Annuler'} ${p.code}`}
                      question={
                        p.etat === 'EN_COURS'
                          ? 'La promotion s’arrête maintenant ; les postes suivent après publication.'
                          : 'La promotion ne commencera pas.'
                      }
                      confirmer={p.etat === 'EN_COURS' ? "Confirmer l'arrêt" : "Confirmer l'annulation"}
                      variant="secondary"
                      enCours={enCours}
                      onConfirme={() => envoyer(`/catalogue/promotions/${p.id}/arret`, {version: p.version}, onArret)}
                    />
                  </VStack>
                )}
              </td>
            </tr>
          ))}
        </tbody>
      </Grille>
    </>
  );
}

/**
 * Promotions simples. Avec annonce de réduction (prix barré), Rust calcule et fige le prix de
 * référence : le plus bas prix pratiqué pendant les 30 jours précédents (LEG-CAT-11).
 */
export default function Promotions({references, promotions}: {references: References; promotions: Promotion[]}) {
  const [corrigee, setCorrigee] = useState<Promotion | null>(null);
  return (
    <Gabarit titre="Promotions">
      <HStack gap={3} wrap="wrap">
        <Heading level={1}>Promotions</Heading>
        <Button label="Retour au catalogue" variant="secondary" href="/catalogue" as={Link} />
      </HStack>
      {promotions.length === 0 ? (
        <Text>Aucune promotion.</Text>
      ) : (
        <Liste promotions={promotions} onCorriger={setCorrigee} onArret={() => setCorrigee(null)} />
      )}
      <Formulaire
        key={corrigee ? `${corrigee.id}-${corrigee.version}` : 'nouvelle'}
        references={references}
        promo={corrigee}
        onFini={() => setCorrigee(null)}
      />
    </Gabarit>
  );
}
