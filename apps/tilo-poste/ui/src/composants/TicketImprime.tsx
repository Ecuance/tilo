import {formaterCentimes, formaterHorodatage, formaterQuantite, formaterTaux} from '../format/montant';
import {LIBELLES_NATURES, MARQUAGE_FORMATION, libelleMoyen, type VueMoyen, type VueTicket} from '../ipc/contrat';
import {TableauTva} from './TableauTva';

interface Props {
  ticket: VueTicket;
  etablissement: string;
  moyens: VueMoyen[];
}

/** Aperçu du ticket scellé tel que renvoyé par Rust (l'impression ESC/POS se fera côté Rust). */
export function TicketImprime({ticket, etablissement, moyens}: Props) {
  const formation = ticket.marquages.includes(MARQUAGE_FORMATION);
  return (
    <article className="ticket" aria-label={`Ticket ${ticket.numero}`}>
      {formation && <div className="mention">FORMATION - NE PAS ENCAISSER</div>}
      {ticket.marquages
        .filter((m) => m !== MARQUAGE_FORMATION)
        .map((m) => (
          <div key={m} className="mention">
            {m}
          </div>
        ))}
      <div>{etablissement}</div>
      <div>
        {LIBELLES_NATURES[ticket.nature] ?? ticket.nature} n° {ticket.numero}
      </div>
      <div>{formaterHorodatage(ticket.horodatage)}</div>
      {ticket.operateur && <div>Opérateur : {ticket.operateur}</div>}
      {ticket.origine && <div>Ticket d'origine : {ticket.origine}</div>}
      {ticket.hors_ligne && <div>Émis hors ligne</div>}
      <hr />
      <table>
        <tbody>
          {ticket.lignes.map((l) => (
            <tr key={l.num}>
              <td>
                {formaterQuantite(l.quantite_milli)} x {l.libelle}
                {l.taux_bp !== null && <> ({formaterTaux(l.taux_bp)})</>}
              </td>
              <td className="nombre">{formaterCentimes(l.net.ttc)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <hr />
      <div>Total HT : {formaterCentimes(ticket.totaux.ht)}</div>
      <TableauTva ventilation={ticket.tva} />
      <div>
        <strong>Total TTC : {formaterCentimes(ticket.totaux.ttc)}</strong>
      </div>
      <hr />
      {ticket.reglements.map((r, i) => (
        <div key={i}>
          {libelleMoyen(moyens, r.moyen)} : {formaterCentimes(r.montant)}
          {r.rendu !== 0 && <> - Rendu : {formaterCentimes(r.rendu)}</>}
        </div>
      ))}
      <hr />
      <div className="empreinte">Empreinte SHA-512 : {ticket.hash.slice(0, 16)}…</div>
    </article>
  );
}
