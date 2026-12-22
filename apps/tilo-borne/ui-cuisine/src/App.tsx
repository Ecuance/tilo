import {useEffect, useRef, useState} from 'react';
import {Banner, Button, Heading, Text, Theme} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';

import type {ClientPlanning} from './api/client';
import type {Action, Planning, Tache} from './api/types';
import {Pilotage} from './Pilotage';
import {VERBES, intitule, usePlanning} from './usePlanning';

const CLE_PREPARATEUR = 'tilo-planning-preparateur';

const GROUPES: {code: Tache['groupe']; titre: string}[] = [
  {code: 'MAINTENANT', titre: 'Maintenant'},
  {code: 'ENSUITE', titre: 'Ensuite'},
  {code: 'AVANCE', titre: "Tâches d'avance"},
];

/**
 * Planning de préparation (F-RES-07, F-WEB-03) : tâches dans l'ordre conseillé, prises, terminées
 * ou rendues d'un appui. Ordre, heures et retards viennent de Rust (tilo-borne).
 */
export function App({client}: {client: ClientPlanning}) {
  return (
    <Theme theme={neutralTheme} mode="light">
      <main className="planning">
        <Ecran client={client} />
      </main>
    </Theme>
  );
}

function Ecran({client}: {client: ClientPlanning}) {
  const etat = usePlanning(client);
  const [onglet, setOnglet] = useState<'PREPARATION' | 'PILOTAGE'>('PREPARATION');
  const [choisi, setChoisi] = useState(() => window.sessionStorage.getItem(CLE_PREPARATEUR));
  const {vue} = etat;

  if (etat.fatale) {
    return <Banner status="error" title="Planning indisponible" description={etat.fatale} />;
  }
  if (!vue) {
    return <Text>{etat.injoignable ? 'Serveur injoignable : nouvel essai toutes les 2 secondes…' : 'Chargement du planning…'}</Text>;
  }

  // Un préparateur retiré entre-temps n'est plus proposé.
  const preparateur = vue.preparateurs.find((p) => p.id === choisi)?.id ?? null;
  const choisir = (id: string | null) => {
    setChoisi(id);
    if (id) window.sessionStorage.setItem(CLE_PREPARATEUR, id);
    else window.sessionStorage.removeItem(CLE_PREPARATEUR);
  };
  const agir = (t: Tache, action: Action) => etat.agir(t, action, action === 'PRENDRE' ? preparateur : null);
  const enAttente = etat.envois.filter((e) => e.echec);

  return (
    <>
      <header className="entete">
        <Heading level={1}>{vue.titre}</Heading>
        {vue.pilotage && (
          <nav className="onglets" aria-label="Vues">
            <Button
              label="Préparation"
              className="tactile"
              aria-pressed={onglet === 'PREPARATION'}
              variant={onglet === 'PREPARATION' ? 'primary' : 'secondary'}
              clickAction={() => setOnglet('PREPARATION')}
            />
            <Button
              label="Pilotage"
              className="tactile"
              aria-pressed={onglet === 'PILOTAGE'}
              variant={onglet === 'PILOTAGE' ? 'primary' : 'secondary'}
              clickAction={() => setOnglet('PILOTAGE')}
            />
          </nav>
        )}
        <span className="espace" />
        {vue.en_retard > 0 && <strong className="compteur retard">{vue.en_retard} en retard</strong>}
        {vue.retards_prevus > 0 && (
          <strong className="compteur prevu">
            {vue.retards_prevus} retard{vue.retards_prevus > 1 ? 's' : ''} prévu{vue.retards_prevus > 1 ? 's' : ''}
          </strong>
        )}
        <time className="heure">{vue.heure}</time>
      </header>

      {etat.injoignable && (
        <div role="status" className="message coupure">
          Serveur injoignable : planning de {vue.heure}, peut-être dépassé. Nouvel essai toutes les 2 secondes.
        </div>
      )}
      {enAttente.length > 0 && (
        <div role="status" className="message coupure">
          En attente d’envoi : {enAttente.map((e) => e.texte).join(' ; ')}
        </div>
      )}
      {etat.refus.length > 0 && (
        <div role="alert" className="message refus">
          <ul>
            {etat.refus.map((r, i) => (
              <li key={i}>{r}</li>
            ))}
          </ul>
          <Button label="Compris" className="tactile" variant="secondary" clickAction={etat.oublierRefus} />
        </div>
      )}
      {vue.alertes.map((a) => (
        <div key={a} role="status" className="message alerte">
          {a}
        </div>
      ))}

      {vue.pilotage && onglet === 'PILOTAGE' ? (
        <Pilotage client={client} vue={vue} pilotage={vue.pilotage} etat={etat} />
      ) : (
        <Preparation vue={vue} preparateur={preparateur} choisir={choisir} agir={agir} occupee={etat.occupee} />
      )}
    </>
  );
}

function Preparation({
  vue,
  preparateur,
  choisir,
  agir,
  occupee,
}: {
  vue: Planning;
  preparateur: string | null;
  choisir: (id: string | null) => void;
  agir: (t: Tache, action: Action) => void;
  occupee: (id: string) => boolean;
}) {
  const zone = useRef<HTMLDivElement>(null);
  const position = useRef<number | null>(null);
  const cartes = () => [...(zone.current?.querySelectorAll<HTMLElement>('li') ?? [])];
  // Clavier : quand la tâche en cours de saisie disparaît, le focus passe à celle qui prend sa
  // place (la carte, pas un bouton : un second appui ne déclenche rien).
  useEffect(() => {
    if (position.current === null || document.activeElement !== document.body) return;
    const restantes = cartes();
    restantes[Math.min(position.current, restantes.length - 1)]?.focus({preventScroll: true});
  });

  return (
    <div
      ref={zone}
      onFocus={(e) => {
        const i = cartes().findIndex((c) => c.contains(e.target));
        position.current = i < 0 ? null : i;
      }}
    >
      {vue.preparateurs.length > 0 && (
        <fieldset className="prenoms">
          <legend>Je suis</legend>
          {[...vue.preparateurs, {id: null, nom: 'Sans prénom'}].map((p) => (
            <label key={p.id ?? ''}>
              <input type="radio" name="preparateur" checked={preparateur === p.id} onChange={() => choisir(p.id)} />
              {p.nom}
            </label>
          ))}
        </fieldset>
      )}
      {vue.taches.length === 0 && <p className="vide">Rien à préparer pour le moment.</p>}
      {GROUPES.map(({code, titre}) => {
        const taches = vue.taches.filter((t) => t.groupe === code);
        if (taches.length === 0) return null;
        return (
          <section key={code} aria-label={titre} className={`groupe ${code}`}>
            <Heading level={2}>{titre}</Heading>
            <ul>
              {taches.map((t) => (
                <Carte key={t.id} tache={t} poste={vue.titre} occupee={occupee(t.id)} agir={agir} />
              ))}
            </ul>
          </section>
        );
      })}
    </div>
  );
}

function Carte({
  tache: t,
  poste,
  occupee,
  agir,
}: {
  tache: Tache;
  poste: string;
  occupee: boolean;
  agir: (t: Tache, action: Action) => void;
}) {
  // La réaffectation se fait dans le pilotage. « Rendre » remplace « Prendre » au même endroit (et
  // garde le focus) : un double appui ne termine jamais une tâche.
  const actions = t.actions.filter((a) => a !== 'REAFFECTER').reverse();
  return (
    <li tabIndex={-1} className={`tache ${t.etat} ${t.signal?.nature ?? ''}`}>
      <div className="quoi">
        <strong className="libelle">{intitule(t)}</strong>
        <span className="details">
          {[
            t.origine === "D'avance" ? null : t.origine,
            t.promesse,
            t.debut && `Commencer à ${t.debut}`,
            t.libelle_poste === poste ? null : t.libelle_poste,
          ]
            .filter(Boolean)
            .join(' · ')}
        </span>
        {t.etat === 'EN_COURS' && <span className="qui">En cours{t.preparateur && ` : ${t.preparateur}`}</span>}
        {t.retard && <strong className="retard">{t.retard}</strong>}
        {t.signal && <strong className="signal">{t.signal.texte}</strong>}
      </div>
      <div className="actions">
        {actions.map((a, i) => (
          <Button
            key={i}
            label={VERBES[a]}
            aria-label={`${VERBES[a]} ${intitule(t)}`}
            className="tactile grand"
            variant={a === 'RENDRE' ? 'secondary' : 'primary'}
            isLoading={occupee}
            clickAction={() => agir(t, a)}
          />
        ))}
      </div>
    </li>
  );
}
