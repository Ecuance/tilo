import {useEffect, useState} from 'react';
import {Button, HStack, Text} from '@astryxdesign/core';

import {formaterCentimes} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {versErreur, type ComptageDto, type ErreurIpc} from '../ipc/contrat';

/** Valeurs faciales de l'euro, en centimes (saisie, pas calcul). */
const VALEURS = [50000, 20000, 10000, 5000, 2000, 1000, 500, 200, 100, 50, 20, 10, 5, 2, 1];

/**
 * Saisie d'un comptage par coupure. Le total est calculé par Rust (EVALUER_COMPTAGE) à chaque
 * modification ; le front ne fait que compter des pièces saisies.
 */
export function SaisieComptage({
  onChange,
  onErreur,
}: {
  onChange: (comptage: ComptageDto) => void;
  onErreur: (e: ErreurIpc) => void;
}) {
  const client = useClient();
  const [nombres, setNombres] = useState<Record<number, number>>({});
  const [total, setTotal] = useState<number | null>(null);

  const comptage: ComptageDto = {
    coupures: VALEURS.filter((v) => (nombres[v] ?? 0) > 0).map((v) => ({valeur: v, nombre: nombres[v] ?? 0})),
    autres: {},
  };
  const cle = JSON.stringify(comptage);

  useEffect(() => {
    let actif = true;
    const c = JSON.parse(cle) as ComptageDto;
    onChange(c);
    client
      .evaluerComptage(c)
      .then((v) => actif && setTotal(v.total))
      .catch((e: unknown) => actif && onErreur(versErreur(e)));
    return () => {
      actif = false;
    };
    // onChange / onErreur : rappels du parent, volontairement non suivis.
  }, [client, cle]);

  const changer = (valeur: number, nombre: number) =>
    setNombres((n) => ({...n, [valeur]: Math.max(0, Math.min(nombre, 99999))}));

  return (
    <>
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
                    onClick={() => changer(v, (nombres[v] ?? 0) - 1)}
                  />
                  <input
                    className="tactile"
                    style={{width: '5rem', textAlign: 'center'}}
                    inputMode="numeric"
                    aria-label={`Nombre de ${formaterCentimes(v)}`}
                    value={String(nombres[v] ?? 0)}
                    onChange={(e) => changer(v, Number.parseInt(e.target.value.replace(/\D/g, '') || '0', 10))}
                  />
                  <Button
                    label="+"
                    className="tactile"
                    aria-label={`Ajouter un ${formaterCentimes(v)}`}
                    onClick={() => changer(v, (nombres[v] ?? 0) + 1)}
                  />
                </HStack>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <HStack justify="between" align="center">
        <Text>Total compté</Text>
        <span className="total-principal" aria-live="polite" aria-label="Total compté">
          {total === null ? '…' : formaterCentimes(total)}
        </span>
      </HStack>
    </>
  );
}
