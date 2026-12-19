import {Link, router} from '@inertiajs/react';
import {Banner, Button, Card, Heading, HStack, Text, VStack} from '@astryxdesign/core';

import {Gabarit} from '../../composants/Gabarit';

interface Ligne {
  objet: string;
  version: number;
  effet: string;
}

interface Apercu {
  jeu: string;
  identique: boolean;
  nb_versions: number;
  nouvelles: Ligne[];
  bascules: Ligne[];
  nb_bascules: number;
  erreur: string | null;
  etablissement: string;
}

/** Aperçu du jeu avant publication (lecture seule, même calcul que la publication). */
export default function ApercuPage({apercu}: {apercu: Apercu | null}) {
  return (
    <Gabarit titre="Aperçu de la publication">
      <HStack gap={3}>
        <Heading level={1}>Aperçu avant publication</Heading>
        <Button label="Retour au catalogue" variant="secondary" href="/catalogue" as={Link} />
      </HStack>
      {apercu && (
        <>
          {apercu.erreur ? (
            <Banner status="error" title="La publication serait refusée" description={apercu.erreur} />
          ) : apercu.identique ? (
            <Banner status="info" title="Jeu identique au jeu publié : rien à publier." />
          ) : (
            <Banner status="success" title="Jeu cohérent, prêt à être publié." />
          )}
          <Card padding={4}>
            <VStack gap={1}>
              <Text>
                Établissement {apercu.etablissement} — jeu <span className="empreinte">{apercu.jeu}…</span> — {apercu.nb_versions} version(s)
              </Text>
              <Text>{apercu.nb_bascules} bascule(s) programmée(s).</Text>
            </VStack>
          </Card>
          <Heading level={2}>Nouveautés par rapport au jeu publié</Heading>
          <ul aria-label="Nouveautés">
            {apercu.nouvelles.map((n) => (
              <li key={`${n.objet}-${n.version}`}>
                {n.objet} (v{n.version}, effet {n.effet})
              </li>
            ))}
          </ul>
          <Heading level={2}>Bascules futures</Heading>
          <ul aria-label="Bascules futures">
            {apercu.bascules.map((b) => (
              <li key={`${b.objet}-${b.version}-${b.effet}`}>
                {b.objet} (v{b.version}) le {b.effet}
              </li>
            ))}
          </ul>
          {!apercu.erreur && !apercu.identique && (
            <Button label="Publier ce jeu" variant="primary" onClick={() => router.post('/catalogue/publications')} />
          )}
        </>
      )}
    </Gabarit>
  );
}
