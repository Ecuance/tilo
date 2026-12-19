import {Link, useForm} from '@inertiajs/react';
import {Badge, Banner, Button, Card, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {Gabarit} from '../../composants/Gabarit';
import {ChampCase, ChampChoix, ChampDate} from '../../composants/Champs';
import type {References} from '../../types-edition';
import {versIso} from '../../webauthn';

interface Promotion {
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

/**
 * Promotions simples. Avec annonce de réduction (prix barré), Rust calcule et fige le prix de
 * référence : le plus bas prix pratiqué pendant les 30 jours précédents (LEG-CAT-11).
 */
export default function Promotions({references, promotions}: {references: References; promotions: Promotion[]}) {
  const form = useForm({
    code: '',
    libelle: '',
    type_valeur: 'REMISE_POURCENT',
    valeur: '',
    debut: '',
    fin: '',
    articles: [] as string[],
    etablissements: [] as string[],
    cumulable: false,
    annonce_reduction: false,
  });
  const erreurs = form.errors as Record<string, string | undefined>;
  const basculer = (liste: string[], v: string) => (liste.includes(v) ? liste.filter((x) => x !== v) : [...liste, v]);
  return (
    <Gabarit titre="Promotions">
      <HStack gap={3}>
        <Heading level={1}>Promotions</Heading>
        <Button label="Retour au catalogue" variant="secondary" href="/catalogue" as={Link} />
      </HStack>
      {erreurs.formulaire && <Banner status="error" title={erreurs.formulaire} />}
      <table className="tableau">
        <caption className="sr-only">Promotions</caption>
        <thead>
          <tr>
            <th scope="col">Code</th>
            <th scope="col">Libellé</th>
            <th scope="col">Valeur</th>
            <th scope="col">Période</th>
            <th scope="col">Prix de référence (30 jours)</th>
          </tr>
        </thead>
        <tbody>
          {promotions.map((p) => (
            <tr key={p.code}>
              <td>{p.code}</td>
              <td>
                {p.libelle} {p.annonce_reduction && <Badge label="Prix barré" />}
              </td>
              <td>{p.valeur}</td>
              <td>
                {p.debut} → {p.fin ?? '…'}
              </td>
              <td>
                {p.prix_reference.map(([a, m]) => (
                  <div key={a}>
                    {a} : {m}
                  </div>
                ))}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <Card padding={4}>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            form.transform((d) => ({...d, debut: versIso(d.debut), fin: versIso(d.fin)}));
            form.post('/catalogue/promotions', {onSuccess: () => form.reset()});
          }}>
          <VStack gap={3}>
            <Heading level={2}>Nouvelle promotion</Heading>
            <TextInput label="Code" value={form.data.code} onChange={(v) => form.setData('code', v)} />
            <TextInput label="Libellé imprimé" value={form.data.libelle} onChange={(v) => form.setData('libelle', v)} />
            <ChampChoix libelle="Type" valeur={form.data.type_valeur} choix={TYPES} onChange={(v) => form.setData('type_valeur', v)} />
            <TextInput label="Valeur (€ ou %)" value={form.data.valeur} onChange={(v) => form.setData('valeur', v)} />
            <ChampDate libelle="Début (défaut : maintenant)" type="datetime-local" valeur={form.data.debut} onChange={(v) => form.setData('debut', v)} />
            <ChampDate libelle="Fin (facultative)" type="datetime-local" valeur={form.data.fin} onChange={(v) => form.setData('fin', v)} />
            <fieldset>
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
            <fieldset>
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
            <ChampCase libelle="Cumulable" valeur={form.data.cumulable} onChange={(v) => form.setData('cumulable', v)} />
            <ChampCase
              libelle="Annonce de réduction (prix barré, prix de référence calculé)"
              valeur={form.data.annonce_reduction}
              onChange={(v) => form.setData('annonce_reduction', v)}
            />
            <Text color="secondary">La promotion est enregistrée en ajout seul et s'applique aux postes après publication.</Text>
            <Button type="submit" label="Créer la promotion" variant="primary" isLoading={form.processing} />
          </VStack>
        </form>
      </Card>
    </Gabarit>
  );
}
