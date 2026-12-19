import type {VueJour} from '../types';

/** Chiffre d'affaires par journée commerciale (montants calculés par Rust). */
export function TableauJours({jours}: {jours: VueJour[]}) {
  return (
    <table className="tableau">
      <caption className="sr-only">Chiffre d'affaires par journée</caption>
      <thead>
        <tr>
          <th scope="col">Journée</th>
          <th scope="col" className="nombre">Tickets</th>
          <th scope="col" className="nombre">HT</th>
          <th scope="col" className="nombre">TVA</th>
          <th scope="col" className="nombre">TTC</th>
          <th scope="col">Par taux (TTC)</th>
        </tr>
      </thead>
      <tbody>
        {jours.map((j) => (
          <tr key={j.date}>
            <td>{j.date}</td>
            <td className="nombre">{j.nb_tickets}</td>
            <td className="nombre">{j.ht}</td>
            <td className="nombre">{j.tva}</td>
            <td className="nombre">{j.ttc}</td>
            <td>{j.taux.map((t) => `${t.taux} : ${t.ttc}`).join(' · ')}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
