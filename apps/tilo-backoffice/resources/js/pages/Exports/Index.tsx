import {Banner, Card, Heading, Text, VStack} from '@astryxdesign/core';

import {BoutonConfirme} from '../../composants/BoutonConfirme';
import {useEnvoi} from '../../composants/envoi';
import {Gabarit} from '../../composants/Gabarit';
import {instantFr} from '../../dates';
import type {VueExport} from '../../types';
import {Grille} from '../../composants/Grille';

/** Exports de contrôle (F-FIS-13) : format de tilo-verify, toutes les chaînes, JET compris. */
export default function Index({exports}: {exports: VueExport[]}) {
  const {enCours, erreur, envoyer} = useEnvoi();
  return (
    <Gabarit titre="Exports de contrôle">
      <Heading level={1}>Exports de contrôle</Heading>
      <Card padding={4}>
        <VStack gap={2}>
          <Text>
            L'export relit tout le registre sans le modifier (chaînes des postes et du serveur, JET compris, sources, trousseau, jeux de
            référentiel). Il se vérifie avec l'outil libre tilo-verify.
          </Text>
          {erreur && <Banner status="error" title={erreur} />}
          <BoutonConfirme
            label="Lancer un export de contrôle"
            question="Tout le registre est relu et l'export est inscrit définitivement à la chaîne fiscale."
            confirmer="Lancer l'export"
            enCours={enCours}
            onConfirme={() => envoyer('/exports', {})}
          />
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
        <Grille legende="Exports">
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
                <td>{instantFr(e.cree_le)}</td>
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
        </Grille>
      )}
    </Gabarit>
  );
}
