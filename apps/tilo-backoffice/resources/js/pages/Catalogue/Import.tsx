import {useState} from 'react';
import {useForm} from '@inertiajs/react';
import {CheckboxInput, Banner, Button, Card, Heading, Text, TextArea, TextInput, VStack} from '@astryxdesign/core';

import {Gabarit} from '../../composants/Gabarit';

/**
 * Import d'un fichier de catalogue : les versions sont ajoutées par Rust avec leur JET. Les
 * données fiscales (classes, taux, règles de TVA) exigent un second validateur distinct.
 */
export default function Import() {
  const [afficherMdp, setAfficherMdp] = useState(false);
  const {data, setData, post, processing, errors} = useForm({
    catalogue: '',
    second_validateur: '',
    mot_de_passe_validateur: '',
  });
  return (
    <Gabarit titre="Import du catalogue">
      <Heading level={1}>Importer un fichier de catalogue</Heading>
      <Banner
        status="info"
        title="Ajout seul"
        description="Chaque version importée est inscrite au journal (JET) ; une version déjà publiée ne peut pas être réécrite."
      />
      <Card padding={4}>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            post('/catalogue/import', {onFinish: () => setData('mot_de_passe_validateur', '')});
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
            <Heading level={2}>Double validation (données fiscales)</Heading>
            <TextInput
              label="Identifiant du second validateur"
              value={data.second_validateur}
              onChange={(v) => setData('second_validateur', v)}
              autoComplete="off"
              status={errors.second_validateur ? {type: 'error', message: errors.second_validateur} : undefined}
            />
            <TextInput
              label="Mot de passe du second validateur"
              type={afficherMdp ? 'text' : 'password'}
              value={data.mot_de_passe_validateur}
              onChange={(v) => setData('mot_de_passe_validateur', v)}
              autoComplete="off"
            />
            <CheckboxInput label="Afficher le mot de passe" value={afficherMdp} onChange={setAfficherMdp} />
            <Button type="submit" label="Importer" variant="primary" isLoading={processing} />
          </VStack>
        </form>
      </Card>
    </Gabarit>
  );
}
