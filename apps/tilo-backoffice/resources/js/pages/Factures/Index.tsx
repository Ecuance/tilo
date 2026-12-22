import {Link} from '@inertiajs/react';
import {Badge, Heading, Text} from '@astryxdesign/core';

import {Gabarit, PaginationListe} from '../../composants/Gabarit';
import type {VueLigneFacture} from '../../types';

/** Factures sur demande et avoirs (lecture seule, F-DOC-01) ; émission par le serveur MCP. */
export default function Index({elements, total, page, par_page}: {elements: VueLigneFacture[]; total: number; page: number; par_page: number}) {
  return (
    <Gabarit titre="Factures">
      <Heading level={1}>Factures</Heading>
      <Text color="secondary">Factures établies à la demande depuis des tickets (TVA déjà collectée) et avoirs. Une facture ne se modifie jamais : elle s'annule par un avoir.</Text>
      <table className="tableau">
        <caption className="sr-only">Factures</caption>
        <thead>
          <tr>
            <th scope="col">Numéro</th>
            <th scope="col">Nature</th>
            <th scope="col">Date</th>
            <th scope="col">Client</th>
            <th scope="col" className="nombre">TTC</th>
            <th scope="col">Lien</th>
          </tr>
        </thead>
        <tbody>
          {elements.map((f) => (
            <tr key={f.numero}>
              <td>
                <Link href={`/factures/${f.numero}`}>{f.numero}</Link>
              </td>
              <td>
                <Badge label={f.nature === 'AVOIR' ? 'Avoir' : 'Facture'} />
              </td>
              <td>{f.date_emission}</td>
              <td>
                {f.client} <span className="empreinte">{f.client_siren}</span>
              </td>
              <td className="nombre">{f.ttc}</td>
              <td>{f.lien ?? ''}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <PaginationListe page={page} total={total} parPage={par_page} base="/factures?" />
    </Gabarit>
  );
}
