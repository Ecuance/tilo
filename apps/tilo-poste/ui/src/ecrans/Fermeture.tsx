import {useEffect, useState} from 'react';
import {Button, Card, Heading, HStack, Text, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {formaterCentimes} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {LIBELLES_MOYENS, messageErreur, type LigneComptage, type RapportFermetureVue} from '../ipc/contrat';

/** Valeurs faciales de l'euro, en centimes. */
const VALEURS = [50000, 20000, 10000, 5000, 2000, 1000, 500, 200, 100, 50, 20, 10, 5, 2, 1];

/** Fermeture de session : comptage du tiroir (total et écart calculés par Rust). */
export function Fermeture({onFermee}: {onFermee: () => void}) {
  const client = useClient();
  const [quantites, setQuantites] = useState<Record<number, number>>({});
  const [total, setTotal] = useState<number | null>(null);
  const [rapport, setRapport] = useState<RapportFermetureVue | null>(null);
  const [erreur, setErreur] = useState<string | null>(null);

  const lignes: LigneComptage[] = VALEURS.filter((v) => (quantites[v] ?? 0) > 0).map((v) => ({
    valeurCentimes: v,
    quantite: quantites[v] ?? 0,
  }));
  const cle = JSON.stringify(lignes);

  useEffect(() => {
    let actif = true;
    client
      .evaluerComptage(JSON.parse(cle) as LigneComptage[])
      .then((t) => actif && setTotal(t))
      .catch((e: unknown) => actif && setErreur(messageErreur(e)));
    return () => {
      actif = false;
    };
  }, [client, cle]);

  const changer = (valeur: number, quantite: number) =>
    setQuantites((q) => ({...q, [valeur]: Math.max(0, quantite)}));

  const fermer = async () => {
    setErreur(null);
    try {
      setRapport(await client.fermerSession(lignes));
    } catch (e) {
      setErreur(messageErreur(e));
    }
  };

  if (rapport) {
    return (
      <VStack gap={3} maxWidth={560}>
        <Heading level={1}>Session {rapport.sessionId} fermée</Heading>
        <Card padding={4}>
          <table className="tableau">
            <tbody>
              <Ligne libelle="Fond de caisse" centimes={rapport.fondCentimes} />
              <Ligne libelle="Espèces des ventes" centimes={rapport.especesVentesCentimes} />
              <Ligne libelle="Apports" centimes={rapport.apportsCentimes} />
              <Ligne libelle="Retraits" centimes={rapport.retraitsCentimes} />
              <Ligne libelle="Attendu" centimes={rapport.attenduCentimes} />
              <Ligne libelle="Compté" centimes={rapport.compteCentimes} />
              <Ligne libelle="Écart" centimes={rapport.ecartCentimes} />
              {rapport.parMoyen.map((m) => (
                <Ligne key={m.moyen} libelle={LIBELLES_MOYENS[m.moyen]} centimes={m.montantCentimes} />
              ))}
            </tbody>
          </table>
        </Card>
        <Button label="Terminer" className="tactile" variant="primary" onClick={onFermee} />
      </VStack>
    );
  }

  return (
    <VStack gap={3} maxWidth={720}>
      <Heading level={1}>Fermeture et comptage</Heading>
      <Card padding={4}>
        <table className="tableau">
          <thead>
            <tr>
              <th scope="col">Valeur</th>
              <th scope="col">Nombre</th>
            </tr>
          </thead>
          <tbody>
            {VALEURS.map((v) => (
              <tr key={v}>
                <td>{formaterCentimes(v)}</td>
                <td>
                  <HStack gap={1} align="center">
                    <Button
                      label="-"
                      className="tactile"
                      aria-label={`Retirer un ${formaterCentimes(v)}`}
                      onClick={() => changer(v, (quantites[v] ?? 0) - 1)}
                    />
                    <input
                      className="tactile"
                      style={{width: '5rem', textAlign: 'center'}}
                      inputMode="numeric"
                      aria-label={`Nombre de ${formaterCentimes(v)}`}
                      value={String(quantites[v] ?? 0)}
                      onChange={(e) => changer(v, Number.parseInt(e.target.value.replace(/\D/g, '') || '0', 10))}
                    />
                    <Button
                      label="+"
                      className="tactile"
                      aria-label={`Ajouter un ${formaterCentimes(v)}`}
                      onClick={() => changer(v, (quantites[v] ?? 0) + 1)}
                    />
                  </HStack>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </Card>
      <HStack justify="between" align="center">
        <Text>Total compté</Text>
        <span className="total-principal" aria-live="polite">
          {total === null ? '…' : formaterCentimes(total)}
        </span>
      </HStack>
      <Erreur message={erreur} onFermer={() => setErreur(null)} />
      <Button label="Fermer la session" className="tactile" variant="primary" clickAction={fermer} />
    </VStack>
  );
}

function Ligne({libelle, centimes}: {libelle: string; centimes: number}) {
  return (
    <tr>
      <th scope="row">{libelle}</th>
      <td className="nombre">{formaterCentimes(centimes)}</td>
    </tr>
  );
}
