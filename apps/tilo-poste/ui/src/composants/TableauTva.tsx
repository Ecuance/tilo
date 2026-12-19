import {formaterCentimes, formaterTaux} from '../format/montant';
import type {VentilationTvaVue} from '../ipc/contrat';

/** Ventilation de TVA telle que calculée par Rust. */
export function TableauTva({ventilation}: {ventilation: VentilationTvaVue[]}) {
  if (ventilation.length === 0) return null;
  return (
    <table className="tableau">
      <caption className="sr-only">Ventilation de la TVA</caption>
      <thead>
        <tr>
          <th scope="col">Taux</th>
          <th scope="col" className="nombre">HT</th>
          <th scope="col" className="nombre">TVA</th>
          <th scope="col" className="nombre">TTC</th>
        </tr>
      </thead>
      <tbody>
        {ventilation.map((v) => (
          <tr key={v.tauxTvaPb}>
            <td>{formaterTaux(v.tauxTvaPb)}</td>
            <td className="nombre">{formaterCentimes(v.htCentimes)}</td>
            <td className="nombre">{formaterCentimes(v.tvaCentimes)}</td>
            <td className="nombre">{formaterCentimes(v.ttcCentimes)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
