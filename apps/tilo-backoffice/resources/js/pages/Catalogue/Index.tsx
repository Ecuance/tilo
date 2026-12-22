import {Link} from '@inertiajs/react';
import {Badge, Banner, Button, Card, Heading, HStack, Text, VStack} from '@astryxdesign/core';
import {usePage} from '@inertiajs/react';

import {BoutonConfirme} from '../../composants/BoutonConfirme';
import {useEnvoi} from '../../composants/envoi';
import {Gabarit} from '../../composants/Gabarit';
import {instantFr, jourFr} from '../../dates';
import type {Partage, VueArticle} from '../../types';
import {Grille} from '../../composants/Grille';

interface Props {
  articles: VueArticle[];
  publication: {jeu: string; jet: string} | null;
  nb_versions: number;
  ecriture_possible: boolean;
  /** Seul établissement que ce back-office publie. */
  etablissement: string | null;
  autres_etablissements: string[];
}

/** Catalogue maître : versions en ajout seul, publication signée d'un jeu pour les postes. */
export default function Index({articles, publication, nb_versions, ecriture_possible, etablissement, autres_etablissements}: Props) {
  const {enCours, erreur, envoyer} = useEnvoi();
  const {auth} = usePage<Partage>().props;
  const gestion = auth.peut_gerer_catalogue && ecriture_possible;
  return (
    <Gabarit titre="Catalogue">
      <HStack gap={3} wrap="wrap">
        <Heading level={1}>Catalogue</Heading>
        {gestion && (
          <>
            <Button label="Nouvel article" variant="secondary" href="/catalogue/articles/nouveau" as={Link} />
            <Button label="Listes de prix" variant="secondary" href="/catalogue/listes" as={Link} />
            <Button label="Promotions" variant="secondary" href="/catalogue/promotions" as={Link} />
            <Button label="Paramètres fiscaux" variant="secondary" href="/catalogue/propositions" as={Link} />
            <Button label="Importer un fichier" variant="secondary" href="/catalogue/import" as={Link} />
            <Button label="Aperçu" variant="secondary" href="/catalogue/apercu" as={Link} />
            <BoutonConfirme
              label="Publier le jeu courant"
              question={`Le jeu est signé et envoyé aux postes de l'établissement ${etablissement ?? ''}.`}
              confirmer="Publier"
              enCours={enCours}
              onConfirme={() => envoyer('/catalogue/publications', {})}
            />
          </>
        )}
      </HStack>
      {erreur && <Banner status="error" title={erreur} />}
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
            Publication courante (postes{etablissement ? ` de ${etablissement}` : ''}) :{' '}
            {publication ? (
              <>
                jeu <span className="empreinte">{publication.jeu}…</span> — {publication.jet}
              </>
            ) : (
              'aucune'
            )}
          </Text>
          {autres_etablissements.length > 0 && (
            <Text>
              Ce back-office ne publie que pour {etablissement}. {autres_etablissements.join(', ')} : publier avec l’outil d’administration (MCP).
            </Text>
          )}
        </VStack>
      </Card>
      <Grille legende="Articles">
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
                {a.libelle} {!a.actif && <Badge label="Retiré" />} {a.change_le && <Badge label={`Change le ${jourFr(a.change_le)}`} />}
              </td>
              <td>v{a.version}</td>
              <td>{jourFr(a.effet)}</td>
              <td>
                {a.prix.map((p) => (
                  <div key={`${p.liste}-${p.debut}-${p.palier}`}>
                    {p.liste} : {p.montant} depuis le {instantFr(p.debut)}
                    {p.fin ? ` jusqu'au ${instantFr(p.fin)}` : ''}
                    {p.palier !== '0' ? ` (dès ${p.palier})` : ''}
                  </div>
                ))}
              </td>
            </tr>
          ))}
        </tbody>
      </Grille>
    </Gabarit>
  );
}
