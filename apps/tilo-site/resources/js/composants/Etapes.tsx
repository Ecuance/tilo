const ETAPES = ['Panier', 'Créneau', 'Coordonnées'];

/** Avancement de la commande ; `actuelle` part de 1. */
export function Etapes({actuelle}: {actuelle: 1 | 2 | 3}) {
  return (
    <ol className="etapes" aria-label="Étapes de la commande">
      {ETAPES.map((e, i) => (
        <li key={e} aria-current={i + 1 === actuelle ? 'step' : undefined}>
          {i + 1}. {e}
        </li>
      ))}
    </ol>
  );
}
