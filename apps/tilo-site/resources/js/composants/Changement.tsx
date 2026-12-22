import {Heading} from '@astryxdesign/core';

import type {TotalChange} from '../types';

/** Ancien et nouveau total, à lire avant de confirmer de nouveau (F-WEB-02). */
export function Changement({changement}: {changement: TotalChange | null}) {
  if (!changement) return null;
  return (
    <section className="carton changement" aria-labelledby="titre-changement">
      <Heading level={2} id="titre-changement">
        Le total a changé
      </Heading>
      <dl>
        <div>
          <dt>Ancien total</dt>
          <dd>
            <s>{changement.ancien}</s>
          </dd>
        </div>
        <div>
          <dt>Nouveau total</dt>
          <dd>
            <strong>{changement.nouveau}</strong>
          </dd>
        </div>
      </dl>
      <p>Votre commande n'a pas été envoyée. Confirmez-la seulement si le nouveau total vous convient.</p>
    </section>
  );
}
