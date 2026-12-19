interface Props {
  /** Valeur saisie (texte). */
  valeur: string;
  onChange: (valeur: string) => void;
  /** Ajoute la touche virgule (montants). */
  avecVirgule?: boolean;
  longueurMax?: number;
  libelle: string;
}

/** Pavé numérique tactile : produit du texte, jamais un nombre calculé. */
export function PaveNumerique({valeur, onChange, avecVirgule = false, longueurMax = 12, libelle}: Props) {
  const ajouter = (c: string) => {
    if (valeur.length >= longueurMax) return;
    if (c === ',' && valeur.includes(',')) return;
    onChange(valeur + c);
  };
  const touches = ['1', '2', '3', '4', '5', '6', '7', '8', '9'];
  return (
    <div className="pave" role="group" aria-label={libelle}>
      {touches.map((t) => (
        <button key={t} type="button" className="touche" onClick={() => ajouter(t)}>
          {t}
        </button>
      ))}
      {avecVirgule ? (
        <button type="button" className="touche" onClick={() => ajouter(',')} aria-label="Virgule">
          ,
        </button>
      ) : (
        <button type="button" className="touche" onClick={() => onChange('')} aria-label="Tout effacer">
          C
        </button>
      )}
      <button type="button" className="touche" onClick={() => ajouter('0')}>
        0
      </button>
      <button
        type="button"
        className="touche"
        onClick={() => onChange(valeur.slice(0, -1))}
        aria-label="Corriger le dernier chiffre">
        ⌫
      </button>
    </div>
  );
}
