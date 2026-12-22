import {useCallback, useEffect, useState} from 'react';
import {Badge, Banner, Button, Dialog, Heading, HStack, Text, TextInput, Theme, VStack} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';

import {AccordResponsable} from './composants/AccordResponsable';
import {BandeauDeveloppement} from './composants/BandeauDeveloppement';
import {BandeauFormation} from './composants/BandeauFormation';
import {Erreur} from './composants/Erreur';
import {IndicateurSynchro} from './composants/IndicateurSynchro';
import {ClotureZ} from './ecrans/ClotureZ';
import {Connexion} from './ecrans/Connexion';
import {Especes} from './ecrans/Especes';
import {Fermeture} from './ecrans/Fermeture';
import {OuvertureSession} from './ecrans/OuvertureSession';
import {Paiement} from './ecrans/Paiement';
import {Rapports} from './ecrans/Rapports';
import {RefusDemarrage} from './ecrans/RefusDemarrage';
import {Salle} from './ecrans/Salle';
import {Retraits} from './ecrans/Retraits';
import {SourcesFigees} from './ecrans/SourcesFigees';
import {Tables} from './ecrans/Tables';
import {TicketRemis} from './ecrans/TicketRemis';
import {Tickets} from './ecrans/Tickets';
import {Vente} from './ecrans/Vente';
import {formaterCentimes, formaterDateMetier} from './format/montant';
import {dansTauri} from './ipc/client';
import {useClient} from './ipc/ClientContext';
import {
  MARQUAGE_FORMATION,
  versErreur,
  type ErreurIpc,
  type EtatPoste,
  type VueDemarrage,
  type VueOperateurConnu,
  type VuePanier,
  type VueTicket,
} from './ipc/contrat';

type Ecran = 'vente' | 'paiement' | 'ticket' | 'tickets' | 'salle' | 'tables' | 'retraits' | 'especes' | 'fermeture' | 'rapports' | 'z';

/** Racine du poste de caisse : l'état affiché est toujours celui renvoyé par Rust. */
export function App({horsTauriAutorise = false}: {horsTauriAutorise?: boolean}) {
  return (
    <Theme theme={neutralTheme} mode="light">
      {horsTauriAutorise || dansTauri() ? <Demarrage /> : <HorsTauri />}
    </Theme>
  );
}

function HorsTauri() {
  return (
    <VStack padding={6}>
      <Banner
        status="warning"
        title="Application Tauri requise"
        description="Ce front s'exécute uniquement dans l'application Tilo Poste (bun run tauri dev) : il ne calcule rien lui-même et dépend du noyau Rust."
      />
    </VStack>
  );
}

/** Lit l'état de démarrage : refus affiché (poste bloqué) ou poste prêt. */
function Demarrage() {
  const client = useClient();
  const [demarrage, setDemarrage] = useState<VueDemarrage | null>(null);
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);

  useEffect(() => {
    client
      .demarrage()
      .then(setDemarrage)
      .catch((e: unknown) => setErreur(versErreur(e)));
  }, [client]);

  if (!demarrage) {
    return (
      <VStack padding={6}>
        <Erreur erreur={erreur} />
        {!erreur && <Text>Démarrage du poste…</Text>}
      </VStack>
    );
  }
  if (!demarrage.pret || demarrage.refus) {
    return (
      <RefusDemarrage
        refus={demarrage.refus ?? {code: 'INATTENDUE', message: 'Poste non démarré.'}}
        repertoire={demarrage.repertoire}
        sauvegardeDisponible={demarrage.sauvegarde_disponible}
        sourcesFigees={demarrage.sources_figees}
        successeurLocal={demarrage.successeur_local}
        synchronise={demarrage.infos?.synchronisation.active ?? false}
        onRedemarre={setDemarrage}
      />
    );
  }
  return <Poste demarrage={demarrage} />;
}

/** Délai d'inactivité avant le verrouillage automatique de la caisse (F-SEC-03). */
export const DELAI_VERROUILLAGE_MS = 3 * 60 * 1000;

const PANIER_VIDE: VuePanier = {
  mode: 'REEL',
  marquages: [],
  lignes: [],
  remises_ticket: [],
  totaux: {ht: 0, tva: 0, ttc: 0},
  regime: null,
  regimes: [],
  commande: null,
  nb_en_attente: 0,
};

function Poste({demarrage}: {demarrage: VueDemarrage}) {
  const client = useClient();
  const infos = demarrage.infos;
  const moyens = infos?.moyens ?? [];
  const [etat, setEtat] = useState<EtatPoste | null>(null);
  const [panier, setPanier] = useState<VuePanier>(PANIER_VIDE);
  const [operateurs, setOperateurs] = useState<VueOperateurConnu[]>([]);
  const [ecran, setEcran] = useState<Ecran>('vente');
  const [ticket, setTicket] = useState<VueTicket | null>(null);
  const [formation, setFormation] = useState(false);
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);
  const [confirmerHeure, setConfirmerHeure] = useState(false);

  const rafraichir = useCallback(async () => {
    try {
      const e = await client.etat();
      setEtat(e);
      const chaine = e.mode === 'FORMATION' ? e.formation : e.reel;
      setPanier(e.operateur && chaine.session ? await client.panier() : PANIER_VIDE);
    } catch (e) {
      setErreur(versErreur(e));
    }
  }, [client]);

  // F-SEC-03 : verrouillage automatique après inactivité ; le panier est conservé par Rust.
  const connecte = etat?.operateur != null;
  useEffect(() => {
    if (!connecte) return undefined;
    let minuterie = window.setTimeout(verrouillerInactif, DELAI_VERROUILLAGE_MS);
    function verrouillerInactif() {
      client
        .verrouiller('INACTIVITE')
        .catch((e: unknown) => setErreur(versErreur(e)))
        .finally(() => void rafraichir());
    }
    const activite = () => {
      window.clearTimeout(minuterie);
      minuterie = window.setTimeout(verrouillerInactif, DELAI_VERROUILLAGE_MS);
    };
    const evenements = ['pointerdown', 'keydown'] as const;
    evenements.forEach((e) => window.addEventListener(e, activite));
    return () => {
      window.clearTimeout(minuterie);
      evenements.forEach((e) => window.removeEventListener(e, activite));
    };
  }, [client, connecte, rafraichir]);

  useEffect(() => {
    void rafraichir();
    client
      .operateurs()
      .then(setOperateurs)
      .catch((e: unknown) => setErreur(versErreur(e)));
  }, [client, rafraichir]);

  if (!etat) {
    return (
      <VStack padding={6}>
        <Erreur erreur={erreur} />
        {!erreur && <Text>Chargement…</Text>}
      </VStack>
    );
  }

  const enFormation = etat.marquages.includes(MARQUAGE_FORMATION);
  const chaine = etat.mode === 'FORMATION' ? etat.formation : etat.reel;
  const session = chaine.session;
  const responsable = etat.operateur?.role === 'RESPONSABLE';
  const etablissement = infos?.etablissement ?? '';

  const action = async (f: () => Promise<unknown>) => {
    setErreur(null);
    try {
      await f();
    } catch (e) {
      setErreur(versErreur(e));
    }
    await rafraichir();
  };

  const aller = (e: Ecran) => {
    setEcran(e);
    void rafraichir();
  };

  let contenu;
  if (!etat.operateur) {
    contenu = (
      <>
        {etat.verrouille && (
          <Banner
            status="info"
            title="Caisse verrouillée"
            description={
              etat.lignes_panier > 0
                ? `Le panier en cours (${etat.lignes_panier} ligne(s)) est conservé : connectez-vous pour le reprendre.`
                : 'Connectez-vous pour reprendre la vente.'
            }
          />
        )}
        <Connexion operateurs={operateurs} onConnecte={() => void rafraichir()} />
      </>
    );
  } else if (ecran === 'z') {
    contenu = <ClotureZ onCloture={() => void rafraichir()} />;
  } else if (ecran === 'rapports') {
    contenu = (
      <VStack gap={4}>
        <Rapports moyens={moyens} />
        <SourcesFigees sources={demarrage.sources_figees} etablissement={etablissement} moyens={moyens} />
      </VStack>
    );
  } else if (!session) {
    contenu = <OuvertureSession onOuverte={() => aller('vente')} />;
  } else if (ecran === 'paiement') {
    contenu = (
      <Paiement
        panier={panier}
        moyens={moyens}
        onRetour={() => setEcran('vente')}
        onTicket={(t) => {
          setTicket(t);
          aller('ticket');
        }}
      />
    );
  } else if (ecran === 'ticket' && ticket) {
    contenu = (
      <TicketRemis
        ticket={ticket}
        etablissement={etablissement}
        moyens={moyens}
        onTicket={setTicket}
        onNouvelleVente={() => aller('vente')}
      />
    );
  } else if (ecran === 'tickets') {
    contenu = <Tickets etablissement={etablissement} moyens={moyens} sessionSeq={session?.seq ?? null} />;
  } else if (ecran === 'salle') {
    contenu = (
      <Salle
        moyens={moyens}
        onPanier={setPanier}
        onAjouter={() => setEcran('vente')}
        onEncaisser={() => setEcran('paiement')}
        onTicket={(t) => {
          setTicket(t);
          aller('ticket');
        }}
      />
    );
  } else if (ecran === 'retraits') {
    contenu = <Retraits onPanier={setPanier} onEncaisser={() => setEcran('vente')} />;
  } else if (ecran === 'tables') {
    contenu = <Tables source={chaine.tete.source_id} onPanier={setPanier} onEncaisser={() => setEcran('vente')} />;
  } else if (ecran === 'especes') {
    contenu = <Especes />;
  } else if (ecran === 'fermeture') {
    contenu = <Fermeture seuilEcart={infos?.seuil_ecart ?? 0} onFermee={() => aller('vente')} />;
  } else {
    contenu = (
      <Vente
        panier={panier}
        onPanier={setPanier}
        onAbandon={() => void rafraichir()}
        onEncaisser={() => setEcran('paiement')}
      />
    );
  }

  const onglet = (cible: Ecran, libelle: string, actif = true) => (
    <Button
      label={libelle}
      className="tactile"
      variant={ecran === cible ? 'primary' : 'ghost'}
      aria-current={ecran === cible ? 'page' : undefined}
      isDisabled={!actif}
      onClick={() => aller(cible)}
    />
  );

  return (
    <div className="poste">
      {enFormation && <BandeauFormation />}
      {infos && (infos.developpement || infos.signataires === 'LOGICIELS_DEVELOPPEMENT') && (
        <BandeauDeveloppement signataires={infos.signataires} referentiel={infos.referentiel} />
      )}
      <header className="entete">
        <strong>Tilo</strong>
        <Text color="secondary">
          {etablissement} / {infos?.libelle_poste} ({infos?.source})
        </Text>
        {etat.operateur && (
          <nav aria-label="Navigation du poste">
            {onglet('vente', 'Vente', session !== null)}
            {onglet('tickets', 'Tickets', session !== null)}
            {onglet('salle', 'Salle', session !== null)}
            {onglet('tables', 'Bornes', session !== null)}
            {onglet('retraits', 'Site', session !== null)}
            {onglet('especes', 'Espèces', session !== null)}
            {onglet('fermeture', 'Fermeture', session !== null)}
            {onglet('rapports', 'Rapports')}
            {onglet('z', 'Clôture Z')}
          </nav>
        )}
        <span className="espace" />
        <IndicateurSynchro
          etat={etat}
          infos={infos}
          onRelancer={() => action(() => client.relancerSynchronisation())}
        />
        {etat.operateur && (
          <Badge variant={responsable ? 'purple' : 'neutral'} label={etat.operateur.nom_affiche} />
        )}
        {etat.operateur &&
          (enFormation ? (
            <Button
              label="Quitter la formation"
              className="tactile"
              variant="destructive"
              clickAction={() => action(() => client.sortirFormation())}
            />
          ) : (
            <Button label="Mode formation" className="tactile" variant="secondary" onClick={() => setFormation(true)} />
          ))}
        {etat.operateur && (
          <Button
            label="Verrouiller"
            className="tactile"
            variant="ghost"
            clickAction={() => action(() => client.verrouiller('OPERATEUR'))}
          />
        )}
        {etat.operateur && (
          <Button
            label="Déconnexion"
            className="tactile"
            variant="ghost"
            clickAction={() => action(() => client.deconnexion())}
          />
        )}
      </header>
      <main className="poste-contenu">
        {etat.bloque && (
          <Banner status="error" title="Poste bloqué : redémarrage requis" description={etat.bloque} />
        )}
        {etat.erreur_referentiel && (
          <Banner
            status="warning"
            title="Mise à jour du catalogue refusée : vente avec le dernier catalogue appliqué"
            description={etat.erreur_referentiel}
          />
        )}
        {etat.sync_suspendue && (
          <Banner
            status="warning"
            title="Envoi au serveur suspendu : la vente continue, prévenir un responsable"
            description={etat.sync_suspendue}
          />
        )}
        {etat.journee_non_cloturee && (
          <Banner
            status="warning"
            title={`Journée du ${formaterDateMetier(etat.journee_non_cloturee)} non clôturée`}
            description="La clôture Z de secours sera produite dès la fermeture de la session, ou lancez-la depuis l'onglet Clôture Z."
          />
        )}
        {etat.paiements_sans_ticket.length > 0 && (
          <Banner
            status="warning"
            title="Carte débitée sans ticket : annulez le paiement ou enregistrez la vente"
            description={`${etat.paiements_sans_ticket
              .map((t) => `${t.tentative} (${formaterCentimes(t.montant)})`)
              .join(', ')}. À régulariser depuis l'écran de paiement ou la clôture Z.`}
          />
        )}
        <Erreur erreur={erreur} onFermer={() => setErreur(null)} />
        {erreur?.code === 'HORLOGE_RECULEE' && (
          <Button
            label="Confirmer l'heure actuelle (responsable)"
            variant="secondary"
            className="tactile"
            onClick={() => setConfirmerHeure(true)}
          />
        )}
        {contenu}
      </main>
      {confirmerHeure && (
        <AccordResponsable
          titre="Confirmer l'heure actuelle"
          description="Le responsable confirme l'heure affichée par le poste. Aucun enregistrement n'est modifié ; la confirmation est inscrite au journal (HEURE_CORRIGEE)."
          libelleAction="Confirmer"
          onFermer={() => setConfirmerHeure(false)}
          onAccord={async (a) => {
            await client.corrigerHeure(a.responsable_id, a.pin);
            setConfirmerHeure(false);
            setErreur(null);
            await rafraichir();
          }}
        />
      )}
      {formation && (
        <DialogueFormation
          responsables={operateurs.filter((o) => o.role === 'RESPONSABLE')}
          onFermer={() => setFormation(false)}
          onEntree={() => {
            setFormation(false);
            aller('vente');
          }}
        />
      )}
    </div>
  );
}

/** Entrée en mode formation : autorisation d'un responsable (JET ENTREE_ECOLE sur la chaîne réelle). */
function DialogueFormation({
  responsables,
  onFermer,
  onEntree,
}: {
  responsables: VueOperateurConnu[];
  onFermer: () => void;
  onEntree: () => void;
}) {
  const client = useClient();
  const [responsable, setResponsable] = useState<string | null>(responsables[0]?.id ?? null);
  const [pin, setPin] = useState('');
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);

  const entrer = async () => {
    if (!responsable) return;
    setErreur(null);
    try {
      await client.entrerFormation(responsable, pin);
      onEntree();
    } catch (e) {
      setPin('');
      setErreur(versErreur(e));
    }
  };

  return (
    <Dialog isOpen onOpenChange={(o) => !o && onFermer()} purpose="form" width={440}>
      <VStack gap={3}>
        <Heading level={2}>Mode formation</Heading>
        <Text color="secondary">
          Base séparée, tickets marqués « FORMATION », aucun effet sur les totaux réels. Autorisation
          d'un responsable requise.
        </Text>
        <div className="liste-boutons" role="group" aria-label="Responsable">
          {responsables.map((o) => (
            <Button
              key={o.id}
              label={o.nom_affiche}
              variant={responsable === o.id ? 'primary' : 'secondary'}
              aria-pressed={responsable === o.id}
              onClick={() => setResponsable(o.id)}
            />
          ))}
        </div>
        <TextInput
          label="Code PIN du responsable"
          type="password"
          inputMode="numeric"
          autoComplete="off"
          value={pin}
          onChange={(v) => setPin(v.replace(/\D/g, '').slice(0, 8))}
          hasAutoFocus
        />
        <Erreur erreur={erreur} />
        <HStack gap={2} justify="end">
          <Button label="Annuler" variant="secondary" onClick={onFermer} />
          <Button
            label="Entrer en formation"
            variant="primary"
            isDisabled={pin.length < 4 || responsable === null}
            clickAction={entrer}
          />
        </HStack>
      </VStack>
    </Dialog>
  );
}
