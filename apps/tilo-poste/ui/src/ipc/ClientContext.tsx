import {createContext, useContext} from 'react';

import {poste, type ClientPoste} from './client';

/** Client IPC injectable : le vrai client Tauri par défaut, un client factice dans les tests. */
export const ClientContext = createContext<ClientPoste>(poste);

export function useClient(): ClientPoste {
  return useContext(ClientContext);
}
