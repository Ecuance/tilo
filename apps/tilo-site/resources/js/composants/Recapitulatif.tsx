import type {Ligne} from '../types';

/** Lignes et total, tels que calculés par le serveur. */
export function Recapitulatif({lignes, total, tva, mention}: {lignes: Ligne[]; total: string; tva?: string; mention: string}) {
  return (
    <div className="carton">
      <table className="recapitulatif">
        <caption className="masque">Articles commandés</caption>
        <thead className="masque">
          <tr>
            <th scope="col">Article</th>
            <th scope="col">Total</th>
          </tr>
        </thead>
        <tbody>
          {lignes.map((l) => (
            <tr key={l.code}>
              <td>
                {l.quantite} × {l.libelle}
                {l.promotion && <span className="discret"> (promotion déduite)</span>}
              </td>
              <td className="nombre">{l.total}</td>
            </tr>
          ))}
        </tbody>
        <tfoot>
          <tr className="total">
            <th scope="row">Total TTC</th>
            <td className="nombre">{total}</td>
          </tr>
          {tva && (
            <tr>
              <th scope="row">dont TVA</th>
              <td className="nombre">{tva}</td>
            </tr>
          )}
        </tfoot>
      </table>
      <p className="discret">{mention}</p>
    </div>
  );
}
