import {useCallback, useEffect, useState} from 'react';
import {Badge, Banner, Button, Text, Theme, VStack} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';

import {BandeauFormation} from './composants/BandeauFormation';
import {Erreur} from './composants/Erreur';
import {IndicateurSynchro} from './composants/IndicateurSynchro';
import {TicketImprime} from './composants/TicketImprime';
import {ClotureZ} from './ecrans/ClotureZ';
import {Connexion} from './ecrans/Connexion';
import {Especes} from './ecrans/Especes';
import {Fermeture} from './ecrans/Fermeture';
import {OuvertureSession} from './ecrans/OuvertureSession';
import {Paiement} from './ecrans/Paiement';
import {Tickets} from './ecrans/Tickets';
import {Vente} from './ecrans/Vente';
import {dansTauri} from './ipc/client';
import {useClient} from './ipc/ClientContext';
import {messageErreur, type ArticleVue, type EtatPosteVue, type TicketVue} from './ipc/contrat';

type Ecran = 'vente' | 'paiement' | 'ticket' | 'tickets' | 'especes' | 'fermeture' | 'z';

/** Racine du poste de caisse : l'état affiché est toujours celui renvoyé par Rust. */
export function App({horsTauriAutorise = false}: {horsTauriAutorise?: boolean}) {
  return (
    <Theme theme={neutralTheme} mode="light">
      {horsTauriAutorise || dansTauri() ? <Poste /> : <HorsTauri />}
    </Theme>
  );
}

function HorsTauri() {
  return (
    <VStack padding={6}>
      <Banner
        status="warning"
        title="Application Tauri requise"
        description="Ce front s'exécute uniquement dans l'application Tilo Poste (npm run tauri dev) : il ne calcule rien lui-même et dépend du service Rust."
      />
    </VStack>
  );
}

function Poste() {
  const client = useClient();
  const [etat, setEtat] = useState<EtatPosteVue | null>(null);
  const [articles, setArticles] = useState<ArticleVue[]>([]);
  const [ecran, setEcran] = useState<Ecran>('vente');
  const [ticket, setTicket] = useState<TicketVue | null>(null);
  const [erreur, setErreur] = useState<string | null>(null);

  const rafraichir = useCallback(async () => {
    try {
      setEtat(await client.etat());
    } catch (e) {
      setErreur(messageErreur(e));
    }
  }, [client]);

  useEffect(() => {
    void rafraichir();
    client
      .articles()
      .then(setArticles)
      .catch((e: unknown) => setErreur(messageErreur(e)));
  }, [client, rafraichir]);

  if (!etat) {
    return (
      <VStack padding={6}>
        <Erreur message={erreur} />
        {!erreur && <Text>Chargement…</Text>}
      </VStack>
    );
  }

  const formation = etat.mode === 'formation';
  const responsable = etat.operateur?.role === 'responsable';

  const action = async (f: () => Promise<unknown>) => {
    setErreur(null);
    try {
      await f();
    } catch (e) {
      setErreur(messageErreur(e));
    }
    await rafraichir();
  };

  const aller = (e: Ecran) => {
    setEcran(e);
    void rafraichir();
  };

  let contenu;
  if (!etat.operateur) {
    contenu = <Connexion onConnecte={() => void rafraichir()} />;
  } else if (ecran === 'z') {
    contenu = <ClotureZ />;
  } else if (!etat.session) {
    contenu = <OuvertureSession onOuverte={() => aller('vente')} />;
  } else if (ecran === 'paiement') {
    contenu = (
      <Paiement
        panier={etat.panier}
        onRetour={() => setEcran('vente')}
        onTicket={(t) => {
          setTicket(t);
          aller('ticket');
        }}
      />
    );
  } else if (ecran === 'ticket' && ticket) {
    contenu = (
      <VStack gap={3}>
        <TicketImprime ticket={ticket} etablissement={etat.etablissement} />
        <div className="liste-boutons">
          <Button
            label="Duplicata"
            className="tactile"
            clickAction={() => action(async () => setTicket(await client.duplicata(ticket.numero)))}
          />
          <Button label="Nouvelle vente" className="tactile" variant="primary" onClick={() => aller('vente')} />
        </div>
      </VStack>
    );
  } else if (ecran === 'tickets') {
    contenu = <Tickets etablissement={etat.etablissement} />;
  } else if (ecran === 'especes') {
    contenu = <Especes />;
  } else if (ecran === 'fermeture') {
    contenu = <Fermeture onFermee={() => aller('vente')} />;
  } else {
    contenu = (
      <Vente
        articles={articles}
        panier={etat.panier}
        onPanier={(panier) => setEtat({...etat, panier})}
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
      {formation && <BandeauFormation />}
      {etat.provisoire && (
        <div className="bandeau-provisoire">
          Adaptateur provisoire en mémoire : rien n'est enregistré, chaîné ni signé.
        </div>
      )}
      <header className="entete">
        <strong>Tilo</strong>
        <Text color="secondary">
          {etat.etablissement} / {etat.poste}
        </Text>
        {etat.operateur && (
          <nav aria-label="Navigation du poste">
            {onglet('vente', 'Vente', etat.session !== null)}
            {onglet('tickets', 'Tickets', etat.session !== null)}
            {onglet('especes', 'Espèces', etat.session !== null)}
            {onglet('fermeture', 'Fermeture', etat.session !== null)}
            {responsable && onglet('z', 'Clôture Z')}
          </nav>
        )}
        <span className="espace" />
        <IndicateurSynchro synchro={etat.synchro} />
        {etat.operateur && <Badge variant={responsable ? 'purple' : 'neutral'} label={etat.operateur.nom} />}
        {responsable && (
          <Button
            label={formation ? 'Quitter la formation' : 'Mode formation'}
            className="tactile"
            variant={formation ? 'destructive' : 'secondary'}
            clickAction={() => action(() => client.definirModeFormation(!formation))}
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
        <Erreur message={erreur} onFermer={() => setErreur(null)} />
        {contenu}
      </main>
    </div>
  );
}
