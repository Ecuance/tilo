import {useCallback, useEffect, useState} from 'react';
import {Banner, Button, Card, Heading, HStack, Text, VStack} from '@astryxdesign/core';

import {AccordResponsable} from '../composants/AccordResponsable';
import {Erreur} from '../composants/Erreur';
import {TableauTva} from '../composants/TableauTva';
import {formaterCentimes, formaterHorodatage} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {
  LIBELLES_IMPRESSIONS,
  LIBELLES_NATURES,
  LIBELLES_NIVEAUX,
  libelleMoyen,
  versErreur,
  type AutorisationDto,
  type ErreurIpc,
  type VueCloture,
  type VueImpression,
  type VueMoyen,
  type VueRapportX,
} from '../ipc/contrat';

/** Motif des duplicatas de clôture (contrôle, perte de l'original). */
const MOTIF_DUPLICATA_CLOTURE = 'CONTROLE';

/**
 * Rapports : lecture X (intermédiaire, non fiscale, sans remise à zéro, JET RAPPORT_X) et
 * impression des clôtures Z / M / A rendues par Rust depuis leur canon scellé (original, puis
 * duplicatas avec accord d'un responsable dès le 2e, D-INA-06). Aucun total n'est calculé ici.
 */
export function Rapports({moyens}: {moyens: VueMoyen[]}) {
  const client = useClient();
  const [x, setX] = useState<VueRapportX | null>(null);
  const [clotures, setClotures] = useState<VueCloture[]>([]);
  const [impression, setImpression] = useState<VueImpression | null>(null);
  const [accord, setAccord] = useState<VueCloture | null>(null);
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);

  const charger = useCallback(async () => {
    try {
      setX(await client.rapportX(false));
      setClotures(await client.listeClotures(null));
    } catch (e) {
      setErreur(versErreur(e));
    }
  }, [client]);

  useEffect(() => {
    void charger();
  }, [charger]);

  const imprimerX = async () => {
    setErreur(null);
    try {
      setX(await client.rapportX(true));
    } catch (e) {
      setErreur(versErreur(e));
    }
  };

  const imprimerCloture = async (z: VueCloture, responsable: AutorisationDto | null) => {
    setImpression(
      await client.imprimerCloture(z.seq, z.remise ? MOTIF_DUPLICATA_CLOTURE : null, responsable),
    );
    setAccord(null);
    setClotures(await client.listeClotures(null));
  };

  const imprimer = async (z: VueCloture) => {
    setErreur(null);
    try {
      await imprimerCloture(z, null);
    } catch (e) {
      const err = versErreur(e);
      if (err.code === 'HABILITATION') setAccord(z);
      else setErreur(err);
    }
  };

  return (
    <VStack gap={4} maxWidth={760}>
      <Erreur erreur={erreur} onFermer={() => setErreur(null)} />
      <Card padding={4}>
        <VStack gap={2}>
          <Heading level={1}>Rapport X</Heading>
          <Text color="secondary">
            Lecture intermédiaire non fiscale : elle ne vaut pas clôture et ne remet aucun total à
            zéro. Chaque affichage ou impression est inscrit au journal des événements.
          </Text>
          {x && (
            <>
              {x.marquages.length > 0 && <Marquages marquages={x.marquages} />}
              <Text>
                Journée du {x.date_metier}, calculé le {formaterHorodatage(x.horodatage)} ({x.nb_enregistrements}{' '}
                enregistrements couverts)
              </Text>
              <Text>Chiffre d'affaires HT : {formaterCentimes(x.ca.ht)}</Text>
              <Text>TVA : {formaterCentimes(x.ca.tva)}</Text>
              <Text weight="bold" aria-label="Chiffre d'affaires TTC du rapport X">
                Chiffre d'affaires TTC : {formaterCentimes(x.ca.ttc)}
              </Text>
              <TableauTva ventilation={x.tva} />
              {x.natures.map((n) => (
                <Text key={n.nature}>
                  {LIBELLES_NATURES[n.nature] ?? n.nature} ({n.nb}) : {formaterCentimes(n.ttc)}
                </Text>
              ))}
              {x.moyens.map((m) => (
                <Text key={m.moyen}>
                  {libelleMoyen(moyens, m.moyen)} ({m.nb}) : {formaterCentimes(m.net)}
                </Text>
              ))}
              {x.especes && <Text>Espèces attendues dans le tiroir : {formaterCentimes(x.especes.attendu)}</Text>}
              {x.erreur_impression && (
                <Banner
                  status="warning"
                  title="Imprimante en erreur"
                  description={`Le rapport reste affiché ; l'erreur est inscrite au journal : ${x.erreur_impression}`}
                />
              )}
              {x.imprime && (
                <Text role="status" color="secondary">
                  Rapport X imprimé.
                </Text>
              )}
            </>
          )}
          <HStack gap={2}>
            <Button label="Actualiser le X" className="tactile" variant="secondary" clickAction={charger} />
            <Button label="Imprimer le X" className="tactile" clickAction={imprimerX} />
          </HStack>
        </VStack>
      </Card>

      <Card padding={4}>
        <VStack gap={2}>
          <Heading level={2}>Clôtures scellées</Heading>
          {clotures.length === 0 ? (
            <Text color="secondary">Aucune clôture pour le moment.</Text>
          ) : (
            <table className="tableau">
              <thead>
                <tr>
                  <th scope="col">Clôture</th>
                  <th scope="col">Période</th>
                  <th scope="col" className="nombre">
                    CA TTC
                  </th>
                  <th scope="col" className="nombre">
                    Grand total perpétuel
                  </th>
                  <th scope="col">
                    <span className="sr-only">Impression</span>
                  </th>
                </tr>
              </thead>
              <tbody>
                {clotures.map((z) => (
                  <tr key={z.seq}>
                    <td>
                      {LIBELLES_NIVEAUX[z.niveau] ?? z.niveau} n° {z.numero_niveau}
                    </td>
                    <td>
                      {z.date_debut} au {z.date_fin}
                    </td>
                    <td className="nombre">{formaterCentimes(z.ca.ttc)}</td>
                    <td className="nombre">{formaterCentimes(z.perpetuel_ttc)}</td>
                    <td>
                      <Button
                        label={z.remise ? 'Duplicata' : 'Imprimer'}
                        size="sm"
                        variant="ghost"
                        aria-label={`${z.remise ? 'Duplicata de la' : 'Imprimer la'} clôture ${z.niveau} n° ${z.numero_niveau}`}
                        clickAction={() => imprimer(z)}
                      />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          {impression && (
            <VStack gap={1}>
              <Text role="status">
                {LIBELLES_IMPRESSIONS[impression.nature] ?? impression.nature} ({impression.identifiant})
                {impression.erreur ? ` : ${impression.erreur}` : ''}
              </Text>
              <pre className="apercu" aria-label="Aperçu de la clôture">
                {impression.apercu.join('\n')}
              </pre>
            </VStack>
          )}
        </VStack>
      </Card>

      {accord && (
        <AccordResponsable
          titre="Duplicata de clôture : accord d'un responsable"
          description="Dès le deuxième duplicata d'une même clôture, l'accord d'un responsable est exigé et inscrit au journal des événements."
          libelleAction="Imprimer le duplicata"
          onFermer={() => setAccord(null)}
          onAccord={(a) => imprimerCloture(accord, a)}
        />
      )}
    </VStack>
  );
}

function Marquages({marquages}: {marquages: string[]}) {
  return <div className="mention">{marquages.join(' / ')}</div>;
}
