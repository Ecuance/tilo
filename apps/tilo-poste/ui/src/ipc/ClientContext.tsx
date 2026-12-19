import {createContext, useContext} from 'react';

import {clientTauri, type ClientPoste} from './client';

/** Client IPC injectable : le vrai client Tauri par défaut, un transport simulé dans les tests. */
export const ClientContext = createContext<ClientPoste>(clientTauri);

export function useClient(): ClientPoste {
  return useContext(ClientContext);
}
