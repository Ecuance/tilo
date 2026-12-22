import {useForm} from '@inertiajs/react';
import {Banner, Button, Card, Heading, Text, TextArea, VStack} from '@astryxdesign/core';

import {Gabarit} from '../../composants/Gabarit';

/**
 * Import d'un fichier de catalogue : les versions sont ajoutées par Rust avec leur JET. Un
 * fichier qui apporte des données fiscales (classes, taux, règles de TVA) devient une proposition,
 * acceptée par un autre gestionnaire dans sa propre session.
 */
export default function Import() {
  const {data, setData, post, processing, errors} = useForm({catalogue: ''});
  return (
    <Gabarit titre="Import du catalogue">
      <Heading level={1}>Importer un fichier de catalogue</Heading>
      <Banner
        status="info"
        title="Ajout seul"
        description="Chaque version importée est inscrite au journal (JET) ; une version déjà publiée ne peut pas être réécrite."
      />
      <Banner
        status="info"
        title="Données fiscales"
        description="Un fichier qui apporte une classe fiscale, un taux ou une règle de TVA n'est pas importé tout de suite : un autre gestionnaire doit l'accepter dans la page Propositions."
      />
      <Card padding={4}>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            post('/catalogue/import');
          }}>
          <VStack gap={4}>
            <label>
              <Text>Fichier JSON</Text>
              <input
                type="file"
                accept="application/json,.json"
                onChange={(e) => {
                  const fichier = e.currentTarget.files?.[0];
                  if (fichier) void fichier.text().then((texte) => setData('catalogue', texte));
                }}
              />
            </label>
            <TextArea
              label="Contenu du catalogue"
              rows={10}
              value={data.catalogue}
              onChange={(v) => setData('catalogue', v)}
              status={errors.catalogue ? {type: 'error', message: errors.catalogue} : undefined}
            />
            <Button type="submit" label="Importer" variant="primary" isLoading={processing} />
          </VStack>
        </form>
      </Card>
    </Gabarit>
  );
}
