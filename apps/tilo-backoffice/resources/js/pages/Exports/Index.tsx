import {router} from '@inertiajs/react';
import {Banner, Button, Card, Heading, Text, VStack} from '@astryxdesign/core';

import {Gabarit} from '../../composants/Gabarit';
import type {VueExport} from '../../types';

/** Exports de contrôle (F-FIS-13) : format de tilo-verify, toutes les chaînes, JET compris. */
export default function Index({exports}: {exports: VueExport[]}) {
  return (
    <Gabarit titre="Exports de contrôle">
      <Heading level={1}>Exports de contrôle</Heading>
      <Card padding={4}>
        <VStack gap={2}>
          <Text>
            L'export relit tout le registre sans le modifier (chaînes des postes et du serveur, JET compris, sources, trousseau, jeux de
            référentiel). Il se vérifie avec l'outil libre tilo-verify.
          </Text>
          <Button label="Lancer un export de contrôle" variant="primary" onClick={() => router.post('/exports')} />
        </VStack>
      </Card>
      <Banner
        status="info"
        title="Traçabilité"
        description="Chaque export est attesté par un enregistrement fiscal EXPORT chaîné et doublement signé, avec son miroir au JET (auteur, périmètre, empreinte du manifeste). Pris après l'instantané, cet enregistrement figure dans les exports suivants et dans l'archive."
      />
      {exports.length === 0 ? (
        <Text>Aucun export.</Text>
      ) : (
        <table className="tableau">
          <caption className="sr-only">Exports</caption>
          <thead>
            <tr>
              <th scope="col">Export</th>
              <th scope="col">Demandeur</th>
              <th scope="col">Date</th>
              <th scope="col" className="nombre">
                Enregistrements
              </th>
              <th scope="col">Trace fiscale</th>
              <th scope="col">Fichiers</th>
            </tr>
          </thead>
          <tbody>
            {exports.map((e) => (
              <tr key={e.id}>
                <td className="empreinte">{e.nom}</td>
                <td>{e.demandeur}</td>
                <td>{e.cree_le}</td>
                <td className="nombre">
                  {e.enregistrements} ({e.sources} source(s))
                </td>
                <td className="empreinte">{e.trace ?? '—'}</td>
                <td>
                  {e.fichiers.map((f) => (
                    <a key={f} href={`/exports/${e.id}/${f}`} className="lien-fichier">
                      {f}
                    </a>
                  ))}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </Gabarit>
  );
}
