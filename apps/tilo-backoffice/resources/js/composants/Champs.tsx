import type {ReactNode} from 'react';
import {Text} from '@astryxdesign/core';

export interface Choix {
  valeur: string;
  libelle: string;
}

/** Liste déroulante native étiquetée (valeurs fournies par Rust). */
export function ChampChoix({
  libelle,
  valeur,
  choix,
  onChange,
  erreur,
  vide,
  fige = false,
}: {
  libelle: string;
  valeur: string;
  choix: Choix[];
  onChange: (v: string) => void;
  erreur?: string;
  vide?: string;
  fige?: boolean;
}) {
  return (
    <label className="champ">
      <Text>{libelle}</Text>
      <select value={valeur} disabled={fige} onChange={(e) => onChange(e.currentTarget.value)} aria-invalid={erreur ? true : undefined}>
        {vide !== undefined && <option value="">{vide}</option>}
        {choix.map((c) => (
          <option key={c.valeur} value={c.valeur}>
            {c.libelle}
          </option>
        ))}
      </select>
      {erreur && <Text color="secondary">{erreur}</Text>}
    </label>
  );
}

/** Case à cocher étiquetée. */
export function ChampCase({libelle, valeur, onChange, fige = false}: {libelle: string; valeur: boolean; onChange: (v: boolean) => void; fige?: boolean}) {
  return (
    <label className="champ-case">
      <input type="checkbox" checked={valeur} disabled={fige} onChange={(e) => onChange(e.currentTarget.checked)} />
      <Text>{libelle}</Text>
    </label>
  );
}

/** Champ date ou instant natif. */
export function ChampDate({
  libelle,
  type,
  valeur,
  onChange,
  aide,
  fige = false,
}: {
  libelle: string;
  type: 'date' | 'datetime-local';
  valeur: string;
  onChange: (v: string) => void;
  aide?: ReactNode;
  fige?: boolean;
}) {
  return (
    <label className="champ">
      <Text>{libelle}</Text>
      <input type={type} value={valeur} disabled={fige} onChange={(e) => onChange(e.currentTarget.value)} />
      {aide && <Text color="secondary">{aide}</Text>}
    </label>
  );
}

/** Choix des codes d'énumération du canon (libellés français). */
export const NATURES: Choix[] = [
  {valeur: 'STANDARD', libelle: 'Article standard'},
  {valeur: 'BON_UNIQUE', libelle: 'Bon à usage unique'},
];
export const NATURES_OPERATION: Choix[] = [
  {valeur: 'BIEN', libelle: 'Livraison de bien'},
  {valeur: 'SERVICE', libelle: 'Prestation de service'},
];
export const UNITES: Choix[] = [
  {valeur: 'PIECE', libelle: 'Pièce'},
  {valeur: 'KG', libelle: 'Kilogramme'},
  {valeur: 'LITRE', libelle: 'Litre'},
  {valeur: 'METRE', libelle: 'Mètre'},
  {valeur: 'METRE_CARRE', libelle: 'Mètre carré'},
  {valeur: 'HEURE', libelle: 'Heure'},
];
export const MODES_QUANTITE: Choix[] = [
  {valeur: 'ENTIERE', libelle: 'Entière'},
  {valeur: 'DECIMALE', libelle: 'Décimale'},
  {valeur: 'PESEE', libelle: 'Pesée'},
  {valeur: 'DUREE', libelle: 'Durée'},
];
