import {useCallback, useEffect, useMemo, useRef, useState} from 'react';

import {ErreurBorne, type ClientBorne} from './api/client';
import {lireEnvoi, oublierEnvoi, retenirEnvoi} from './envoi';
import type {Carte, Commande, LigneDemandee, NatureDemande, PanierCalcule, VueBorne} from './api/types';

/** Une pièce = 1 000 millièmes (conversion de saisie, aucun calcul de montant). */
const UNE_PIECE = 1000;
const NOUVEL_ESSAI_MS = 5_000;
const SUIVI_MS = 10_000;
/** Prix programmés, plages horaires et articles retirés : la carte affichée ne vieillit pas. */
const CARTE_MS = 60_000;

const enErreur = (e: unknown) =>
  e instanceof ErreurBorne
    ? e
    : new ErreurBorne('INDISPONIBLE', 'Service momentanément indisponible : appelez le personnel.');

/** Panier calculé par Rust, avec les lignes dont il est le calcul. */
interface PanierLu {
  contenu: string;
  valeur: PanierCalcule;
  /** Le prix a pu changer depuis : à recalculer avant tout envoi. */
  perime: boolean;
}

/** Ancien et nouveau total (centimes, calculés par Rust), à montrer avant de confirmer. */
export interface TotalChange {
  ancien: number;
  nouveau: number;
}

const enLignes = (quantites: Record<string, number>): LigneDemandee[] =>
  Object.entries(quantites)
    .filter(([, q]) => q > 0)
    .map(([code_article, q]) => ({code_article, quantite_milli: q * UNE_PIECE}));

const A_CONFIRMER =
  'L’envoi n’est pas confirmé. Appuyez de nouveau sur « Envoyer la commande » : si elle est déjà reçue, elle ne sera pas enregistrée deux fois.';

/** Quantités d'un envoi resté sans réponse avant un rechargement de la page. */
function quantitesGardees(): Record<string, number> {
  return Object.fromEntries((lireEnvoi()?.lignes ?? []).map((l) => [l.code_article, l.quantite_milli / UNE_PIECE]));
}

/** État de la borne : carte, panier et suivi relus ; un envoi sans réponse n'est jamais doublé. */
export function useBorne(client: ClientBorne) {
  const [borne, setBorne] = useState<VueBorne | null>(null);
  const [carte, setCarte] = useState<Carte | null>(null);
  const [quantites, setQuantites] = useState(quantitesGardees);
  const [panier, setPanier] = useState<PanierLu | null>(null);
  const [changement, setChangement] = useState<TotalChange | null>(null);
  const [commandes, setCommandes] = useState<Commande[]>([]);
  /** Heure de la dernière lecture réussie du suivi, si la dernière a échoué. */
  const [suiviArrete, setSuiviArrete] = useState<Date | null>(null);
  const [erreur, setErreur] = useState<string | null>(() => (lireEnvoi() ? A_CONFIRMER : null));
  const [fatale, setFatale] = useState<string | null>(null);
  const [attente, setAttente] = useState<string | null>(null);
  const [info, setInfo] = useState<string | null>(null);
  const [envoi, setEnvoi] = useState(false);
  const [relecture, setRelecture] = useState(0);
  const suiviLu = useRef(new Date());
  const affiche = useRef<PanierLu | null>(null);

  const afficherPanier = useCallback((p: PanierLu | null) => {
    affiche.current = p;
    setPanier(p);
  }, []);

  const signaler = useCallback((e: ErreurBorne) => {
    if (e.code === 'JETON') setFatale(e.message);
    else setErreur(e.message);
  }, []);

  // Démarrage : nouvel essai automatique, sauf jeton refusé.
  useEffect(() => {
    let actif = true;
    let minuterie: ReturnType<typeof setTimeout>;
    const demarrer = async () => {
      try {
        const [b, c] = await Promise.all([client.borne(), client.carte()]);
        if (!actif) return;
        setAttente(null);
        setCarte(c);
        setBorne(b);
      } catch (x) {
        if (!actif) return;
        const e = enErreur(x);
        if (e.code === 'JETON') setFatale(e.message);
        else {
          setAttente(e.message);
          minuterie = setTimeout(() => void demarrer(), NOUVEL_ESSAI_MS);
        }
      }
    };
    void demarrer();
    return () => {
      actif = false;
      clearTimeout(minuterie);
    };
  }, [client]);

  const lireCarte = useCallback(async () => {
    try {
      setCarte(await client.carte());
    } catch (x) {
      const e = enErreur(x);
      if (e.code === 'JETON') setFatale(e.message);
      // Sinon, la carte précédente reste : le panier, lui, est toujours recalculé.
    }
  }, [client]);

  const lireCommandes = useCallback(async () => {
    try {
      setCommandes(await client.commandes());
      suiviLu.current = new Date();
      setSuiviArrete(null);
    } catch (x) {
      const e = enErreur(x);
      if (e.code === 'JETON') setFatale(e.message);
      else setSuiviArrete(suiviLu.current);
    }
  }, [client]);

  const prete = borne !== null && fatale === null;
  useEffect(() => {
    if (!prete) return;
    void lireCommandes();
    const suivi = setInterval(() => void lireCommandes(), SUIVI_MS);
    const relire = setInterval(() => {
      void lireCarte();
      setRelecture((n) => n + 1);
    }, CARTE_MS);
    return () => {
      clearInterval(suivi);
      clearInterval(relire);
    };
  }, [prete, lireCarte, lireCommandes]);

  // Article retiré de la carte : il ne pourrait plus être enlevé du panier.
  useEffect(() => {
    if (!carte) return;
    const connus = new Set(carte.articles.map((a) => a.code));
    if (!Object.entries(quantites).some(([code, q]) => q > 0 && !connus.has(code))) return;
    setQuantites(Object.fromEntries(Object.entries(quantites).filter(([code]) => connus.has(code))));
    setInfo('Un article de votre panier n’est plus proposé : il a été retiré.');
  }, [carte, quantites]);

  const lignes = useMemo(() => enLignes(quantites), [quantites]);
  const contenu = JSON.stringify(lignes);

  // Panier recalculé par Rust à chaque changement, puis avec la carte ; nouvel essai après un échec.
  useEffect(() => {
    if (!prete) return;
    if (lignes.length === 0) {
      afficherPanier(null);
      setChangement(null);
      return;
    }
    let actif = true;
    let minuterie: ReturnType<typeof setTimeout>;
    const calculer = async () => {
      try {
        const valeur = await client.calculer(lignes);
        if (!actif) return;
        const avant = affiche.current;
        if (avant?.contenu !== contenu) setChangement(null);
        else if (avant.valeur.total_ttc !== valeur.total_ttc) {
          setChangement({ancien: avant.valeur.total_ttc, nouveau: valeur.total_ttc});
        }
        afficherPanier({contenu, valeur, perime: false});
      } catch (x) {
        if (!actif) return;
        const e = enErreur(x);
        signaler(e);
        if (e.code === 'SAISIE') void lireCarte();
        else if (e.code !== 'JETON') minuterie = setTimeout(() => void calculer(), NOUVEL_ESSAI_MS);
      }
    };
    void calculer();
    return () => {
      actif = false;
      clearTimeout(minuterie);
    };
  }, [client, prete, lignes, contenu, relecture, afficherPanier, lireCarte, signaler]);

  // Panier calculé sur une autre carte que celle affichée.
  const jeuPanier = panier?.valeur.jeu_hash;
  const jeuCarte = carte?.jeu_hash;
  useEffect(() => {
    if (jeuPanier && jeuCarte && jeuPanier !== jeuCarte) void lireCarte();
  }, [jeuPanier, jeuCarte, lireCarte]);

  const aJour = panier !== null && !panier.perime && panier.contenu === contenu;

  const changer = (code: string, delta: number) => {
    setErreur(null);
    setInfo(null);
    setQuantites((q) => ({...q, [code]: Math.max(0, (q[code] ?? 0) + delta)}));
  };

  const commander = async () => {
    if (!panier || !aJour || envoi) return;
    setErreur(null);
    setInfo(null);
    setEnvoi(true);
    // Un envoi resté sans réponse garde sa clé, même si le panier a changé : s'il avait été reçu,
    // le serveur le dit au lieu d'enregistrer une seconde commande.
    const cle = lireEnvoi()?.cle ?? crypto.randomUUID();
    retenirEnvoi({cle, lignes, le: Date.now()});
    try {
      const c = await client.commander(lignes, cle, panier.valeur.total_ttc);
      oublierEnvoi();
      setQuantites({});
      setInfo(`Commande n° ${c.numero} envoyée : elle est transmise au personnel.`);
    } catch (x) {
      const e = enErreur(x);
      if (e.incertaine) {
        setErreur(`${e.message} ${A_CONFIRMER}`);
      } else {
        oublierEnvoi();
        if (e.code === 'CLE_REUTILISEE') {
          setErreur(
            'Votre envoi précédent avait bien été reçu : il figure dans le suivi. Le panier affiché n’est pas envoyé ; renvoyez-le seulement si vous voulez une commande de plus.',
          );
        } else if (e.code === 'CARTE_CHANGEE') {
          afficherPanier({...panier, perime: true});
          setRelecture((n) => n + 1);
          void lireCarte();
        } else signaler(e);
      }
    } finally {
      setEnvoi(false);
    }
    await lireCommandes();
  };

  const demander = async (nature: NatureDemande) => {
    setErreur(null);
    try {
      await client.demander(nature);
      setInfo(nature === 'ADDITION' ? "L'addition est demandée : un serveur arrive." : 'Un serveur a été appelé.');
    } catch (x) {
      signaler(enErreur(x));
    }
  };

  return {
    borne,
    carte,
    quantites,
    panier: panier?.valeur ?? null,
    aJour,
    changement,
    commandes,
    suiviArrete,
    erreur,
    fatale,
    attente,
    info,
    envoi,
    changer,
    commander,
    demander,
  };
}
