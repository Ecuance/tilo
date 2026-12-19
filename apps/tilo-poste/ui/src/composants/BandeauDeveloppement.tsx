/**
 * Bandeau permanent tant que le poste tourne avec des clés logicielles et un référentiel de
 * développement (en attendant TPM / HSM et le référentiel synchronisé) : aucune valeur probante.
 */
export function BandeauDeveloppement({signataires, referentiel}: {signataires: string; referentiel: string}) {
  return (
    <div className="bandeau-provisoire" role="status">
      DÉVELOPPEMENT - signataires {signataires === 'LOGICIELS_DEVELOPPEMENT' ? 'logiciels de développement' : signataires}
      {', '}référentiel {referentiel === 'DEVELOPPEMENT' ? 'de démonstration' : referentiel} : aucune valeur probante
    </div>
  );
}
