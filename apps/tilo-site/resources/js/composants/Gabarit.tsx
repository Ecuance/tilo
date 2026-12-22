import {useEffect, useRef, useState, type ReactNode} from 'react';
import {Head, Link, router, usePage} from '@inertiajs/react';
import {Banner, Heading, InternationalizationProvider, Theme} from '@astryxdesign/core';
import frFR from '@astryxdesign/core/locales/fr-FR.generated.js';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';

import type {Partage} from '../types';

/** Textes français des composants Astryx (« Obligatoire »…). */
const MESSAGES_ASTRYX = {'fr-FR': frFR};

/** Faux avant la première navigation : le navigateur place alors lui-même le focus. */
let deja_venu = false;

/**
 * Message de la réponse précédente. Il reste affiché pendant l'actualisation automatique du suivi
 * et disparaît au geste suivant du client.
 */
function useMessage(): string | null {
  const recu = (usePage<Partage>().flash as Record<string, unknown> | undefined)?.message;
  const [message, setMessage] = useState<string | null>(null);
  useEffect(() => {
    if (typeof recu === 'string') setMessage(recu);
  }, [recu]);
  useEffect(
    () =>
      router.on('start', (e) => {
        if (e.detail.visit.only.length === 0) setMessage(null);
      }),
    [],
  );
  return message;
}

/** Gabarit commun : en-tête, message, contenu, textes obligatoires. */
export function Gabarit({titre, avis, children}: {titre: string; avis?: string | null; children: ReactNode}) {
  const {nom, simulation, commandes = []} = usePage<Partage>().props;
  const message = useMessage();
  const principal = useRef<HTMLElement>(null);
  useEffect(() => {
    if (deja_venu) principal.current?.focus({preventScroll: true});
    deja_venu = true;
  }, []);
  const derniere = commandes[0];
  return (
    <InternationalizationProvider locale="fr-FR" messages={MESSAGES_ASTRYX}>
      <Theme theme={neutralTheme} mode="light">
        <div className="site">
        <Head title={nom ? `${titre} — ${nom}` : titre} />
        <a className="evitement" href="#contenu">
          Aller au contenu
        </a>
        <header className="entete">
          <div className="colonne entete-ligne">
            <Link href="/" className="marque">
              {nom}
            </Link>
            <nav aria-label="Navigation principale">
              <Link href="/">Carte</Link>
              <Link href="/panier">Panier</Link>
              {derniere && <Link href={`/commandes/${derniere}`}>Ma commande</Link>}
            </nav>
          </div>
          {simulation && <p className="simulation-bandeau">Démonstration : aucun paiement réel</p>}
        </header>
        <main id="contenu" className="colonne contenu" ref={principal} tabIndex={-1}>
          <Heading level={1}>{titre}</Heading>
          <div role="status" className="messages">
            {message && <Banner status="warning" title={message} />}
            {avis && <Banner status="warning" title={avis} />}
          </div>
          {children}
        </main>
        <footer className="pied">
          <nav className="colonne" aria-label="Informations légales">
            <Link href="/mentions-legales">Mentions légales</Link>
            <Link href="/conditions-de-vente">Conditions de vente</Link>
            <Link href="/allergenes">Allergènes</Link>
          </nav>
        </footer>
        </div>
      </Theme>
    </InternationalizationProvider>
  );
}
