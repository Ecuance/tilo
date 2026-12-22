import {Link, useForm} from '@inertiajs/react';
import {Banner, Button, Card, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {Gabarit} from '../../composants/Gabarit';
import {ChampCase, type Choix} from '../../composants/Champs';

/** Listes de prix et création de celle de la vente en ligne (F-WEB-01). */
export default function Listes({listes, etablissements}: {listes: Choix[]; etablissements: string[]}) {
  const form = useForm({code: 'WEB', libelle: 'Prix en ligne', etablissements: [] as string[]});
  const erreur = Object.values(form.errors as Record<string, string | undefined>)[0];
  const basculer = (e: string) =>
    form.setData(
      'etablissements',
      form.data.etablissements.includes(e) ? form.data.etablissements.filter((x) => x !== e) : [...form.data.etablissements, e],
    );
  return (
    <Gabarit titre="Listes de prix">
      <HStack gap={3} wrap="wrap">
        <Heading level={1}>Listes de prix</Heading>
        <Button label="Retour au catalogue" variant="secondary" href="/catalogue" as={Link} />
      </HStack>
      <Card padding={4}>
        {listes.length === 0 ? (
          <Text>Aucune liste de prix.</Text>
        ) : (
          <ul>
            {listes.map((l) => (
              <li key={l.valeur}>{l.libelle}</li>
            ))}
          </ul>
        )}
      </Card>
      <Card padding={4}>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            form.post('/catalogue/listes', {onSuccess: () => form.reset()});
          }}>
          <VStack gap={3}>
            <Heading level={2}>Nouvelle liste pour la vente en ligne</Heading>
            {erreur && <Banner status="error" title={erreur} />}
            <TextInput
              label="Code"
              description="WEB pour tous les sites, ou WEB- suivi du code du site"
              value={form.data.code}
              onChange={(v) => form.setData('code', v.toUpperCase())}
            />
            <TextInput label="Libellé" value={form.data.libelle} onChange={(v) => form.setData('libelle', v)} />
            <fieldset>
              <legend>Établissements (aucun coché : tous, pour WEB seulement)</legend>
              {etablissements.map((e) => (
                <ChampCase key={e} libelle={e} valeur={form.data.etablissements.includes(e)} onChange={() => basculer(e)} />
              ))}
            </fieldset>
            <Text color="secondary">
              Prix TTC. Saisissez ensuite les prix dans la fiche de chaque article, puis publiez ; un article sans prix en ligne garde celui de
              l'établissement.
            </Text>
            <Button type="submit" label="Créer la liste" variant="primary" isLoading={form.processing} />
          </VStack>
        </form>
      </Card>
    </Gabarit>
  );
}
