import {useRef, useState, type FormEvent} from 'react';
import {Button, Heading} from '@astryxdesign/core';

import type {ClientPlanning} from './api/client';
import type {Pilotage as Donnees, Planning, SaisieTacheAvance, Tache, TacheAvance} from './api/types';
import {enErreur, intitule, type usePlanning} from './usePlanning';

type Etat = ReturnType<typeof usePlanning>;

const JOURS = ['lun', 'mar', 'mer', 'jeu', 'ven', 'sam', 'dim'];

/** Vue du responsable : charge, retards, réaffectation, tâches d'avance. Rien n'est compté par personne. */
export function Pilotage({client, vue, pilotage, etat}: {client: ClientPlanning; vue: Planning; pilotage: Donnees; etat: Etat}) {
  const suivies = vue.taches.filter((t) => t.retard || t.etat === 'EN_COURS');
  return (
    <>
      <section aria-label="Charge" className="groupe">
        <Heading level={2}>Charge par poste</Heading>
        <div className="defile">
          <table>
            <thead>
              <tr>
                <th scope="col">Poste</th>
                {pilotage.quarts.map((q) => (
                  <th key={q} scope="col">
                    {q}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {pilotage.charge.map((c) => (
                <tr key={c.poste}>
                  <th scope="row">
                    {c.libelle}
                    <small>{c.capacite} de front</small>
                  </th>
                  {c.quarts.map((q, i) => (
                    <td key={i} className={q.pourcent >= 100 ? 'plein' : q.pourcent > 0 ? 'occupe' : ''}>
                      {q.taches === 0 ? (
                        'Libre'
                      ) : (
                        <>
                          {q.pourcent >= 100 ? 'Plein' : `${q.pourcent} %`}
                          <small>
                            {q.taches} tâche{q.taches > 1 ? 's' : ''}
                          </small>
                        </>
                      )}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>

      <section aria-label="En retard et en cours" className="groupe">
        <Heading level={2}>En retard et en cours</Heading>
        {suivies.length === 0 && <p className="vide">Aucun retard, aucune tâche en cours.</p>}
        <ul>
          {suivies.map((t) => (
            <Suivie key={t.id} tache={t} vue={vue} etat={etat} />
          ))}
        </ul>
      </section>

      <Avance client={client} pilotage={pilotage} etat={etat} />
    </>
  );
}

function Suivie({tache: t, vue, etat}: {tache: Tache; vue: Planning; etat: Etat}) {
  const [vers, setVers] = useState('');
  const autres = vue.preparateurs.filter((p) => p.id !== t.preparateur_id);
  const cible = autres.find((p) => p.id === vers)?.id ?? '';
  return (
    <li className={`tache ${t.etat} ${t.signal?.nature ?? ''}`}>
      <div className="quoi">
        <strong className="libelle">{intitule(t)}</strong>
        <span className="details">{[t.libelle_poste, t.origine, t.promesse].filter(Boolean).join(' · ')}</span>
        <span className="qui">{t.etat === 'EN_COURS' ? `En cours${t.preparateur ? ` : ${t.preparateur}` : ''}` : 'À faire'}</span>
        {t.retard && <strong className="retard">{t.retard}</strong>}
        {t.signal && <strong className="signal">{t.signal.texte}</strong>}
      </div>
      {t.actions.includes('REAFFECTER') && autres.length > 0 && (
        <div className="actions">
          <select aria-label={`Confier ${intitule(t)} à`} value={cible} onChange={(e) => setVers(e.target.value)}>
            <option value="">Confier à…</option>
            {autres.map((p) => (
              <option key={p.id} value={p.id}>
                {p.nom}
              </option>
            ))}
          </select>
          <Button
            label="Réaffecter"
            aria-label={`Réaffecter ${intitule(t)}`}
            className="tactile grand"
            variant="primary"
            isDisabled={cible === ''}
            isLoading={etat.occupee(t.id)}
            clickAction={() => etat.agir(t, 'REAFFECTER', cible)}
          />
        </div>
      )}
    </li>
  );
}

const VIDE = {libelle: '', quantite: '', poste: '', duree: '', echeance: '', a_partir_du: '', jours: [] as number[]};

function Avance({client, pilotage, etat}: {client: ClientPlanning; pilotage: Donnees; etat: Etat}) {
  const [saisie, setSaisie] = useState(VIDE);
  const [issue, setIssue] = useState<{ok: boolean; texte: string} | null>(null);
  const [occupe, setOccupe] = useState(false);
  // Identifiant gardé jusqu'à une réponse : un renvoi après une coupure ne crée pas de doublon.
  const ids = useRef(new Map<string, string>());

  const champ = (cle: 'libelle' | 'quantite' | 'poste' | 'duree' | 'echeance' | 'a_partir_du') => ({
    value: saisie[cle],
    onChange: (e: {target: {value: string}}) => {
      const {value} = e.target;
      setSaisie((s) => ({...s, [cle]: value}));
    },
  });

  const essayer = async (action: () => Promise<Planning>, fait: string) => {
    setIssue(null);
    setOccupe(true);
    try {
      await etat.executer(action);
      setIssue({ok: true, texte: fait});
      return true;
    } catch (e) {
      setIssue({ok: false, texte: `${enErreur(e).message} Rien n’est confirmé : recommencez.`});
      return false;
    } finally {
      setOccupe(false);
    }
  };

  const ajouter = async (e: FormEvent) => {
    e.preventDefault();
    if (occupe) return;
    const contenu: Omit<SaisieTacheAvance, 'id'> = {
      libelle: saisie.libelle,
      quantite: saisie.quantite,
      poste: saisie.poste || (pilotage.postes[0]?.code ?? ''),
      duree_min: saisie.duree === '' ? null : Number(saisie.duree),
      echeance: saisie.echeance,
      a_partir_du: saisie.a_partir_du || null,
      jours: saisie.jours,
    };
    const cle = JSON.stringify(contenu);
    const id = ids.current.get(cle) ?? crypto.randomUUID();
    ids.current.set(cle, id);
    if (await essayer(() => client.ajouterAvance({id, ...contenu}), 'Tâche d’avance ajoutée.')) {
      ids.current.clear();
      setSaisie(VIDE);
    }
  };

  const retirer = (t: TacheAvance) =>
    essayer(() => client.retirerAvance(t.id), `${intitule(t)} : retirée. Une tâche déjà en cours reste à terminer.`);

  return (
    <section aria-label="Tâches d'avance" className="groupe">
      <Heading level={2}>Tâches d'avance</Heading>
      {issue && (
        <div role={issue.ok ? 'status' : 'alert'} className={`message ${issue.ok ? 'fait' : 'refus'}`}>
          {issue.texte}
        </div>
      )}
      <ul>
        {pilotage.taches_avance.map((t) => (
          <li key={t.id} className="tache">
            <div className="quoi">
              <strong className="libelle">{intitule(t)}</strong>
              <span className="details">{[t.libelle_poste, t.echeance, t.jours].join(' · ')}</span>
            </div>
            <div className="actions">
              <Button
                label="Retirer"
                aria-label={`Retirer ${intitule(t)}`}
                className="tactile grand"
                variant="secondary"
                isLoading={occupe}
                clickAction={() => void retirer(t)}
              />
            </div>
          </li>
        ))}
      </ul>
      <form onSubmit={(e) => void ajouter(e)}>
        <label>
          Tâche
          <input required maxLength={80} {...champ('libelle')} />
        </label>
        <label>
          Quantité
          <input required inputMode="decimal" {...champ('quantite')} />
        </label>
        <label>
          Poste
          <select {...champ('poste')}>
            {pilotage.postes.map((p) => (
              <option key={p.code} value={p.code}>
                {p.libelle}
              </option>
            ))}
          </select>
        </label>
        <label>
          À finir avant
          <input required type="time" {...champ('echeance')} />
        </label>
        <label>
          Durée en minutes (facultative)
          <input type="number" min={1} max={1440} step={1} {...champ('duree')} />
        </label>
        <label>
          Premier jour (aujourd’hui si vide)
          <input type="date" {...champ('a_partir_du')} />
        </label>
        <fieldset className="prenoms">
          <legend>Répéter chaque semaine (une seule fois si rien n’est coché)</legend>
          {JOURS.map((j, i) => (
            <label key={j}>
              <input
                type="checkbox"
                checked={saisie.jours.includes(i + 1)}
                onChange={(e) => {
                  const {checked} = e.target;
                  setSaisie((s) => ({
                    ...s,
                    jours: checked ? [...s.jours, i + 1].sort() : s.jours.filter((x) => x !== i + 1),
                  }));
                }}
              />
              {j}
            </label>
          ))}
        </fieldset>
        <Button type="submit" label="Ajouter la tâche d'avance" className="tactile grand" variant="primary" isLoading={occupe} />
      </form>
    </section>
  );
}
