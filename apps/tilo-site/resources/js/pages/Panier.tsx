import {Link} from '@inertiajs/react';
import {Button} from '@astryxdesign/core';

import {useEnvoi} from '../composants/envoi';
import {Changement} from '../composants/Changement';
import {Etapes} from '../composants/Etapes';
import {Gabarit} from '../composants/Gabarit';
import type {TotalChange, VuePanier} from '../types';

/** Panier calculé par le serveur. */
export default function Panier({changement, panier, avis}: {changement: TotalChange | null; panier: VuePanier | null; avis: string | null}) {
  const {envoyer} = useEnvoi();
  const geste = (article: string, action: string) => envoyer('/panier', {article, action, retour: 'PANIER'});
  if (!panier) {
    return (
      <Gabarit titre="Votre panier" avis={avis}>
        <p>Votre panier est vide.</p>
        <div className="actions">
          <Button label="Voir la carte" variant="primary" href="/" as={Link} />
        </div>
      </Gabarit>
    );
  }
  return (
    <Gabarit titre="Votre panier" avis={avis}>
      <Etapes actuelle={1} />
      <Changement changement={changement} />
      <ul className="lignes carton">
        {panier.lignes.map((l) => (
          <li key={l.code} className="ligne">
            <div className="article-texte">
              <span className="article-nom">{l.libelle}</span>
              <span className="discret">
                {l.prix} l'unité{l.promotion && ', promotion déduite du total'}
              </span>
            </div>
            <div className="quantite">
              <Button label={`Retirer un ${l.libelle}`} variant="secondary" onClick={() => geste(l.code, 'RETIRER')}>
                −
              </Button>
              <span className="quantite-valeur">
                <span className="masque">Quantité : </span>
                {l.quantite}
              </span>
              <Button label={`Ajouter un ${l.libelle}`} variant="secondary" onClick={() => geste(l.code, 'AJOUTER')}>
                +
              </Button>
            </div>
            <strong className="nombre">{l.total}</strong>
            <Button label={`Supprimer ${l.libelle}`} variant="ghost" onClick={() => geste(l.code, 'SUPPRIMER')}>
              Supprimer
            </Button>
          </li>
        ))}
      </ul>
      <div className="carton total-panier" role="status">
        <span className="total">
          Total TTC <strong>{panier.total}</strong>
        </span>
        <span className="discret">dont TVA {panier.tva}</span>
        <span className="discret">{panier.mention}</span>
      </div>
      <div className="actions">
        <Button label="Choisir un créneau de retrait" variant="primary" href="/retrait" as={Link} />
        <Button label="Continuer mes achats" variant="secondary" href="/" as={Link} />
      </div>
    </Gabarit>
  );
}
