import {Card, Heading, Text, VStack} from '@astryxdesign/core';

import type {VueEnregistrement} from '../types';

/** Preuves d'un enregistrement : empreinte vérifiée, chaînage, signatures, canon brut. */
export function Preuves({enregistrement}: {enregistrement: VueEnregistrement}) {
  return (
    <Card padding={4}>
      <VStack gap={3}>
        <Heading level={2}>Preuves</Heading>
        <Text>
          {enregistrement.type_enr} {enregistrement.numero} — source {enregistrement.source_id}, position{' '}
          {enregistrement.seq}, politique {enregistrement.politique}
        </Text>
        <Text>Empreinte SHA-512 (recalculée à la lecture) :</Text>
        <span className="empreinte">{enregistrement.empreinte}</span>
        <Text>Enregistrement précédent :</Text>
        <span className="empreinte">{enregistrement.precedent}</span>
        <table className="tableau">
          <caption className="sr-only">Signatures</caption>
          <thead>
            <tr>
              <th scope="col">Algorithme</th>
              <th scope="col">Rôle</th>
              <th scope="col">Clé</th>
            </tr>
          </thead>
          <tbody>
            {enregistrement.signatures.map((s) => (
              <tr key={`${s.algorithme}-${s.cle}`}>
                <td>{s.algorithme}</td>
                <td>{s.role}</td>
                <td className="empreinte">{s.cle}</td>
              </tr>
            ))}
          </tbody>
        </table>
        <details>
          <summary>Contenu canonique (montants en centimes)</summary>
          <pre className="canon">{JSON.stringify(enregistrement.canon, null, 2)}</pre>
        </details>
      </VStack>
    </Card>
  );
}
