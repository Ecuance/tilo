import type {VueTaux} from '../types';

/** Ventilation par taux de TVA, telle que calculée par Rust. */
export function TableauTaux({ventilation, titre = 'Ventilation de la TVA'}: {ventilation: VueTaux[]; titre?: string}) {
  if (ventilation.length === 0) return null;
  return (
    <table className="tableau">
      <caption className="sr-only">{titre}</caption>
      <thead>
        <tr>
          <th scope="col">Taux</th>
          <th scope="col" className="nombre">Base HT</th>
          <th scope="col" className="nombre">TVA</th>
          <th scope="col" className="nombre">TTC</th>
        </tr>
      </thead>
      <tbody>
        {ventilation.map((v) => (
          <tr key={v.taux_bp}>
            <td>{v.taux}</td>
            <td className="nombre">{v.base_ht}</td>
            <td className="nombre">{v.tva}</td>
            <td className="nombre">{v.ttc}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
