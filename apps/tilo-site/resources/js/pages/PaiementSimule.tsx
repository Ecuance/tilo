import {Button} from '@astryxdesign/core';

import {useEnvoi} from '../composants/envoi';
import {Gabarit} from '../composants/Gabarit';

export interface Props {
  transaction: string;
  commande: string;
  numero: number;
  total: string;
}

/** Page du prestataire simulé : développement et démonstration seulement. */
export default function PaiementSimule({transaction, numero, total}: Props) {
  const {envoyer} = useEnvoi();
  const decider = (issue: string) => envoyer(`/paiement-simule/${encodeURIComponent(transaction)}`, {issue});
  return (
    <Gabarit titre="Page de paiement">
      <div className="simulation" role="note">
        <strong>SIMULATION</strong>
        <p>Cette page remplace celle d'un prestataire de paiement. Aucune carte n'est demandée, aucun argent n'est débité.</p>
      </div>
      <p>
        Commande n° {numero} : <strong>{total}</strong>
      </p>
      <div className="actions">
        <Button label="Accepter le paiement" variant="primary" onClick={() => decider('ACCEPTER')} />
        <Button label="Refuser la carte" variant="secondary" onClick={() => decider('REFUSER')} />
        <Button label="Abandonner" variant="secondary" onClick={() => decider('ABANDONNER')} />
      </div>
    </Gabarit>
  );
}
