import type {Choix} from './composants/Champs';

/** Références du catalogue pour les formulaires (src/services/edition.rs). */
export interface References {
  categories: Choix[];
  classes: Choix[];
  listes: Choix[];
  articles: Choix[];
  etablissements: string[];
}
