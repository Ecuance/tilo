import {formaterCentimes, formaterHorodatage, formaterQuantite, formaterTaux} from '../format/montant';
import {LIBELLES_MOYENS, LIBELLES_NATURES, type TicketVue} from '../ipc/contrat';

interface Props {
  ticket: TicketVue;
  etablissement: string;
}

/** Aperçu du ticket tel qu'il sera imprimé (l'impression ESC/POS se fera côté Rust). */
export function TicketImprime({ticket, etablissement}: Props) {
  return (
    <article className="ticket" aria-label={`Ticket ${ticket.numero}`}>
      {ticket.formation && <div className="mention">FORMATION - NE PAS ENCAISSER</div>}
      {ticket.mentionDuplicata && <div className="mention">{ticket.mentionDuplicata}</div>}
      <div>Établissement {etablissement}</div>
      <div>
        {LIBELLES_NATURES[ticket.nature]} n° {ticket.numero}
      </div>
      <div>{formaterHorodatage(ticket.horodatage)}</div>
      <div>Opérateur : {ticket.operateur}</div>
      {ticket.referenceOrigine && <div>Ticket d'origine : {ticket.referenceOrigine}</div>}
      {ticket.motif && <div>Motif : {ticket.motif}</div>}
      <hr />
      <table>
        <tbody>
          {ticket.lignes.map((l) => (
            <tr key={l.id}>
              <td>
                {formaterQuantite(l.quantiteMilliemes)} x {l.libelle}
                {l.remiseCentimes !== 0 && <> (remise {formaterCentimes(l.remiseCentimes)})</>}
              </td>
              <td className="nombre">{formaterCentimes(l.montantTtcCentimes)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <hr />
      {ticket.remiseTicketCentimes !== 0 && (
        <div>Remise ticket : {formaterCentimes(ticket.remiseTicketCentimes)}</div>
      )}
      <div>Total HT : {formaterCentimes(ticket.totalHtCentimes)}</div>
      {ticket.ventilationTva.map((v) => (
        <div key={v.tauxTvaPb}>
          TVA {formaterTaux(v.tauxTvaPb)} : {formaterCentimes(v.tvaCentimes)} (base{' '}
          {formaterCentimes(v.htCentimes)})
        </div>
      ))}
      <div>
        <strong>Total TTC : {formaterCentimes(ticket.totalTtcCentimes)}</strong>
      </div>
      <hr />
      {ticket.reglements.map((r, i) => (
        <div key={i}>
          {LIBELLES_MOYENS[r.moyen]} : {formaterCentimes(r.montantCentimes)}
        </div>
      ))}
      {ticket.renduCentimes !== 0 && <div>Rendu : {formaterCentimes(ticket.renduCentimes)}</div>}
      <hr />
      {ticket.empreinteCourte ? (
        <div>Empreinte : {ticket.empreinteCourte}</div>
      ) : (
        <div>PROVISOIRE - non scellé, sans valeur fiscale</div>
      )}
    </article>
  );
}
