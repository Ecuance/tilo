import {Link, router} from '@inertiajs/react';
import {Badge, Banner, Button, Card, Heading, HStack, Text, VStack} from '@astryxdesign/core';
import {usePage} from '@inertiajs/react';

import {Gabarit} from '../../composants/Gabarit';
import type {Partage, VueArticle} from '../../types';

interface Props {
  articles: VueArticle[];
  publication: {jeu: string; jet: string} | null;
  nb_versions: number;
  ecriture_possible: boolean;
}

/** Catalogue maître : versions en ajout seul, publication signée d'un jeu pour les postes. */
export default function Index({articles, publication, nb_versions, ecriture_possible}: Props) {
  const {auth} = usePage<Partage>().props;
  const gestion = auth.peut_gerer_catalogue && ecriture_possible;
  return (
    <Gabarit titre="Catalogue">
      <HStack gap={3}>
        <Heading level={1}>Catalogue</Heading>
        {gestion && (
          <>
            <Button label="Nouvel article" variant="secondary" href="/catalogue/articles/nouveau" as={Link} />
            <Button label="Listes de prix" variant="secondary" href="/catalogue/listes" as={Link} />
            <Button label="Promotions" variant="secondary" href="/catalogue/promotions" as={Link} />
            <Button label="Paramètres fiscaux" variant="secondary" href="/catalogue/propositions" as={Link} />
            <Button label="Importer un fichier" variant="secondary" href="/catalogue/import" as={Link} />
            <Button label="Aperçu" variant="secondary" href="/catalogue/apercu" as={Link} />
            <Button
              label="Publier le jeu courant"
              variant="primary"
              onClick={() => router.post('/catalogue/publications')}
            />
          </>
        )}
      </HStack>
      {!ecriture_possible && (
        <Banner
          status="info"
          title="Lecture seule"
          description="La chaîne serveur (clés de signature) n'est pas configurée : import et publication indisponibles."
        />
      )}
      <Card padding={4}>
        <VStack gap={1}>
          <Text>{nb_versions} version(s) en ajout seul ; une modification crée une nouvelle version.</Text>
          <Text>
            Publication courante (postes) :{' '}
            {publication ? (
              <>
                jeu <span className="empreinte">{publication.jeu}…</span> — {publication.jet}
              </>
            ) : (
              'aucune'
            )}
          </Text>
        </VStack>
      </Card>
      <table className="tableau">
        <caption className="sr-only">Articles</caption>
        <thead>
          <tr>
            <th scope="col">Code</th>
            <th scope="col">Libellé</th>
            <th scope="col">Version</th>
            <th scope="col">Effet</th>
            <th scope="col">Prix datés</th>
          </tr>
        </thead>
        <tbody>
          {articles.map((a) => (
            <tr key={a.id}>
              <td>{gestion ? <Link href={`/catalogue/articles/${a.id}`}>{a.code}</Link> : a.code}</td>
              <td>
                {a.libelle} {!a.actif && <Badge label="Retiré" />}
              </td>
              <td>v{a.version}</td>
              <td>{a.effet}</td>
              <td>
                {a.prix.map((p) => (
                  <div key={`${p.liste}-${p.debut}-${p.palier}`}>
                    {p.liste} : {p.montant} depuis {p.debut}
                    {p.fin ? ` jusqu'au ${p.fin}` : ''}
                    {p.palier !== '0' ? ` (dès ${p.palier})` : ''}
                  </div>
                ))}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </Gabarit>
  );
}
