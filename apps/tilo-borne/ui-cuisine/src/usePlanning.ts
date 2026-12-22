import {useCallback, useEffect, useRef, useState} from 'react';

import {ErreurPlanning, type ClientPlanning} from './api/client';
import type {Action, DemandeAction, Planning, Tache} from './api/types';

const PERIODE_MS = 2000;
/** Après une action, les boutons de la tâche changent de sens : pas de double appui. */
const VERROU_MS = 800;
/** Actions sans réponse, par écran : elles survivent à un redémarrage de la tablette. */
export const cleEnvois = (ecran: string) => `tilo-planning-envois:${ecran}`;

export const VERBES: Record<Action, string> = {
  PRENDRE: 'Prendre',
  TERMINER: 'Terminer',
  RENDRE: 'Rendre',
  RETIRER: 'Retirer',
  REAFFECTER: 'Réaffecter',
};

export const intitule = (t: {quantite: string; libelle: string}) => `${t.quantite} × ${t.libelle}`;

/** Action pas encore confirmée par le serveur. */
export interface Envoi {
  tache: string;
  texte: string;
  demande: DemandeAction;
  /** Un premier envoi a échoué : la demande est répétée à l'identique jusqu'à une réponse. */
  echec: boolean;
}

export const enErreur = (e: unknown) =>
  e instanceof ErreurPlanning ? e : new ErreurPlanning('ERREUR', 'Erreur inattendue de l’écran.');

function envoisGardes(ecran: string): Envoi[] {
  try {
    const lus = JSON.parse(window.localStorage.getItem(cleEnvois(ecran)) ?? '[]') as Envoi[];
    return lus.map((e) => ({...e, echec: true}));
  } catch {
    return [];
  }
}

/** Planning relu toutes les 2 secondes ; aucune action n'est perdue sans être annoncée. */
export function usePlanning(client: ClientPlanning) {
  const [vue, setVue] = useState<Planning | null>(null);
  const [injoignable, setInjoignable] = useState(false);
  const [fatale, setFatale] = useState<string | null>(null);
  const [refus, setRefus] = useState<string[]>([]);
  const [envois, setEnvois] = useState<Envoi[]>(() => envoisGardes(client.ecran));
  const [verrous, setVerrous] = useState<string[]>([]);
  const file = useRef(envois);
  const enVol = useRef(new Set<string>());
  // Change au début et à la fin de chaque action : une lecture commencée avant est périmée.
  const generation = useRef(0);

  const majFile = useCallback((suivants: Envoi[]) => {
    file.current = suivants;
    setEnvois(suivants);
    window.localStorage.setItem(cleEnvois(client.ecran), JSON.stringify(suivants));
  }, [client]);

  const echec = useCallback((e: ErreurPlanning) => {
    if (e.code === 'JETON') setFatale(e.message);
    else if (e.aRenvoyer) setInjoignable(true);
  }, []);

  const lire = useCallback(async () => {
    const debut = generation.current;
    try {
      const lue = await client.lire();
      if (generation.current === debut) setVue(lue);
      setInjoignable(false);
    } catch (e) {
      echec(enErreur(e));
    }
  }, [client, echec]);

  /** Exécute une action et affiche le planning qu'elle rend ; l'erreur est laissée à l'appelant. */
  const executer = useCallback(async (action: () => Promise<Planning>) => {
    generation.current += 1;
    try {
      setVue(await action());
      setInjoignable(false);
    } catch (e) {
      echec(enErreur(e));
      throw e;
    } finally {
      generation.current += 1;
    }
  }, [echec]);

  const envoyer = useCallback(
    async (envoi: Envoi) => {
      if (enVol.current.has(envoi.tache)) return;
      enVol.current.add(envoi.tache);
      const sansLui = () => file.current.filter((x) => x.tache !== envoi.tache);
      try {
        await executer(() => client.agir(envoi.tache, envoi.demande));
        setVerrous((v) => [...v, envoi.tache]);
        setTimeout(() => setVerrous((v) => v.filter((x) => x !== envoi.tache)), VERROU_MS);
        majFile(sansLui());
      } catch (e) {
        const erreur = enErreur(e);
        if (erreur.aRenvoyer) {
          majFile(file.current.map((x) => (x.tache === envoi.tache ? {...x, echec: true} : x)));
        } else {
          majFile(sansLui());
          setRefus((r) => [...r, `${envoi.texte} : ${erreur.message}`]);
          void lire();
        }
      } finally {
        enVol.current.delete(envoi.tache);
      }
    },
    [client, executer, lire, majFile],
  );

  const agir = useCallback(
    (t: Tache, action: Action, preparateur: string | null = null) => {
      if (file.current.some((x) => x.tache === t.id)) return;
      const envoi: Envoi = {
        tache: t.id,
        texte: `${VERBES[action]} ${intitule(t)}`,
        demande: {action, rang: t.rang, preparateur},
        echec: false,
      };
      majFile([...file.current, envoi]);
      void envoyer(envoi);
    },
    [envoyer, majFile],
  );

  useEffect(() => {
    if (fatale) return;
    let actif = true;
    let minuterie: ReturnType<typeof setTimeout>;
    const tour = async () => {
      for (const e of file.current.filter((x) => x.echec)) await envoyer(e);
      if (actif) await lire();
      if (actif) minuterie = setTimeout(() => void tour(), PERIODE_MS);
    };
    void tour();
    return () => {
      actif = false;
      clearTimeout(minuterie);
    };
  }, [envoyer, fatale, lire]);

  return {
    vue,
    injoignable,
    fatale,
    refus,
    oublierRefus: () => setRefus([]),
    envois,
    occupee: (id: string) => verrous.includes(id) || envois.some((e) => e.tache === id),
    agir,
    executer,
  };
}
