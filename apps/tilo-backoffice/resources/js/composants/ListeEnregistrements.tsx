import {Link} from '@inertiajs/react';
import {EmptyState} from '@astryxdesign/core';

import type {VueResume} from '../types';

/** Liste d'enregistrements fiscaux (lecture seule : aucune action de modification). */
export function ListeEnregistrements({elements, base, libelle}: {elements: VueResume[]; base: string; libelle: string}) {
  if (elements.length === 0) {
    return <EmptyState title={`Aucun ${libelle} synchronisé`} description="Les enregistrements apparaissent après synchronisation des postes." />;
  }
  return (
    <table className="tableau">
      <caption className="sr-only">{libelle}</caption>
      <thead>
        <tr>
          <th scope="col">Numéro</th>
          <th scope="col">Source</th>
          <th scope="col">Journée</th>
          <th scope="col">Horodatage (UTC)</th>
          <th scope="col">Empreinte</th>
        </tr>
      </thead>
      <tbody>
        {elements.map((e) => (
          <tr key={`${e.source_id}-${e.seq}`}>
            <td>
              <Link href={`${base}/${encodeURIComponent(e.source_id)}/${e.seq}`}>{e.numero}</Link>
            </td>
            <td>{e.source_id}</td>
            <td>{e.date_metier ?? '—'}</td>
            <td>{e.horodatage ?? '—'}</td>
            <td className="empreinte">{e.empreinte}…</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
