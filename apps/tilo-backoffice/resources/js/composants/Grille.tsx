import type {ReactNode} from 'react';

/**
 * Tableau étiqueté ; trop large pour l'écran, il défile seul, au doigt comme au clavier. Un tableau
 * de saisie (`saisie`) devient sur téléphone une fiche par ligne, titrée par `data-titre`.
 */
export function Grille({legende, saisie = false, children}: {legende: string; saisie?: boolean; children: ReactNode}) {
  return (
    <div className="grille" role="region" aria-label={legende} tabIndex={0}>
      <table className={saisie ? 'tableau tableau-saisie' : 'tableau'}>
        <caption className="sr-only">{legende}</caption>
        {children}
      </table>
    </div>
  );
}
