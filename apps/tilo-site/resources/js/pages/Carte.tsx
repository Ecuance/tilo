import {Link} from '@inertiajs/react';
import {Button, Heading} from '@astryxdesign/core';

import {useEnvoi} from '../composants/envoi';
import {Gabarit} from '../composants/Gabarit';
import type {VuePanier} from '../types';

interface Article {
  code: string;
  libelle: string;
  prix: string;
  prix_barre: string | null;
  /** « 3 pour 3,00 € » ; vide si le prix ne dépend pas de la quantité. */
  prix_par_quantite: string[];
  quantite: string | null;
}

export interface Props {
  libelle: string;
  categories: {code: string; libelle: string; articles: Article[]}[];
  mention_allergenes: string;
  panier: VuePanier | null;
  avis: string | null;
}

/** Carte : prix à emporter, ajout au panier. */
export default function Carte({libelle, categories, mention_allergenes, panier, avis}: Props) {
  const {envoyer} = useEnvoi();
  const geste = (article: string, action: string) => envoyer('/panier', {article, action, retour: 'CARTE'});
  return (
    <Gabarit titre={libelle} avis={avis}>
      <p>
        {mention_allergenes} <Link href="/allergenes">Informations sur les allergènes</Link>
      </p>
      {categories.length === 0 && <p>Aucun article n'est proposé pour le moment.</p>}
      {categories.map((c) => (
        <section key={c.code} aria-labelledby={`cat-${c.code}`}>
          <Heading level={2} id={`cat-${c.code}`}>
            {c.libelle}
          </Heading>
          <ul className="articles">
            {c.articles.map((a) => (
              <li key={a.code} className="carton article">
                <div className="article-texte">
                  <span className="article-nom">{a.libelle}</span>
                  <span>
                    {a.prix_barre && (
                      <>
                        <span className="masque">Ancien prix : </span>
                        <s>{a.prix_barre}</s> <span className="masque">Nouveau prix : </span>
                      </>
                    )}
                    <strong>{a.prix}</strong>
                  </span>
                  {a.prix_par_quantite.map((p) => (
                    <span key={p}>{p}</span>
                  ))}
                </div>
                <div className="quantite">
                  {a.quantite && (
                    <>
                      <Button label={`Retirer un ${a.libelle}`} variant="secondary" onClick={() => geste(a.code, 'RETIRER')}>
                        −
                      </Button>
                      <span className="quantite-valeur">
                        <span className="masque">Quantité : </span>
                        {a.quantite}
                      </span>
                    </>
                  )}
                  <Button label={`Ajouter ${a.libelle}`} variant="secondary" onClick={() => geste(a.code, 'AJOUTER')}>
                    {a.quantite ? '+' : 'Ajouter'}
                  </Button>
                </div>
              </li>
            ))}
          </ul>
        </section>
      ))}
      {panier && (
        <div className="barre-panier">
          <span role="status">
            {panier.nombre} article(s), <strong>{panier.total}</strong>
          </span>
          <Button label="Voir le panier" variant="primary" href="/panier" as={Link} />
        </div>
      )}
    </Gabarit>
  );
}
