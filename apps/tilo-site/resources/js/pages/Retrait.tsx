import {Link} from '@inertiajs/react';
import {Button, Heading} from '@astryxdesign/core';

import {useEnvoi} from '../composants/envoi';
import {Etapes} from '../composants/Etapes';
import {Gabarit} from '../composants/Gabarit';

export interface Props {
  jour: string | null;
  jours: {valeur: string; libelle: string; choisi: boolean}[];
  creneaux: {debut: string; libelle: string; choisi: boolean}[];
}

/** Choix du créneau, parmi ceux que le serveur propose. */
export default function Retrait({jour, jours, creneaux}: Props) {
  const {envoyer} = useEnvoi();
  return (
    <Gabarit titre="Quand retirez-vous votre commande ?">
      <Etapes actuelle={2} />
      <nav aria-label="Jour de retrait" className="jours">
        {jours.map((j) => (
          <Link
            key={j.valeur}
            href={`/retrait?jour=${j.valeur}`}
            className="jour"
            preserveScroll
            aria-current={j.choisi ? 'date' : undefined}>
            {j.libelle}
          </Link>
        ))}
      </nav>
      <section aria-labelledby="titre-creneaux">
        <Heading level={2} id="titre-creneaux">
          Créneaux du {jours.find((j) => j.choisi)?.libelle ?? 'jour choisi'}
        </Heading>
        {creneaux.length === 0 || !jour ? (
          <p>Aucun créneau n'est disponible ce jour-là. Choisissez un autre jour.</p>
        ) : (
          <ul className="creneaux">
            {creneaux.map((c) => (
              <li key={c.debut}>
                <Button
                  label={c.libelle}
                  variant={c.choisi ? 'primary' : 'secondary'}
                  aria-pressed={c.choisi}
                  width="100%"
                  onClick={() => envoyer('/retrait', {jour, debut: c.debut})}
                />
              </li>
            ))}
          </ul>
        )}
      </section>
      <div className="actions">
        <Button label="Revenir au panier" variant="secondary" href="/panier" as={Link} />
      </div>
    </Gabarit>
  );
}
