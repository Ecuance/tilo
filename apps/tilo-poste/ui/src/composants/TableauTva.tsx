import {formaterCentimes, formaterTaux} from '../format/montant';
import type {VueTva} from '../ipc/contrat';

/** Ventilation de TVA telle que calculée et scellée par Rust. */
export function TableauTva({ventilation}: {ventilation: VueTva[]}) {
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
          <tr key={v.taux_bp}>
            <td>{formaterTaux(v.taux_bp)}</td>
            <td className="nombre">{formaterCentimes(v.montants.ht)}</td>
            <td className="nombre">{formaterCentimes(v.montants.tva)}</td>
            <td className="nombre">{formaterCentimes(v.montants.ttc)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
