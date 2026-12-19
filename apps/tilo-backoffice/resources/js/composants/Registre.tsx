import {useState} from 'react';
import {Link, router} from '@inertiajs/react';
import {Badge, Button, EmptyState, HStack, Text} from '@astryxdesign/core';

import type {Filtres, VueLigneCloture, VueLigneJet, VueLigneTicket, VueSource} from '../types';

/** Base d'URL de pagination qui conserve les filtres (se termine par « ? » ou « & »). */
export function basePagination(chemin: string, filtres: Partial<Filtres>): string {
  const params = new URLSearchParams();
  for (const [cle, valeur] of Object.entries(filtres)) {
    if (valeur) params.set(cle, valeur);
  }
  const texte = params.toString();
  return texte ? `${chemin}?${texte}&` : `${chemin}?`;
}

type Champ = 'source' | 'du' | 'au' | 'code' | 'gravite' | 'niveau';

/** Formulaire de filtres d'une liste du registre (lecture seule : navigation GET). */
export function FiltresRegistre({
  chemin,
  filtres,
  champs,
  options = {},
}: {
  chemin: string;
  filtres: Filtres;
  champs: Champ[];
  options?: Partial<Record<Champ, {valeur: string; libelle: string}[]>>;
}) {
  const [valeurs, setValeurs] = useState<Record<string, string>>(() =>
    Object.fromEntries(champs.map((c) => [c, filtres[c] ?? ''])),
  );
  const libelles: Record<Champ, string> = {
    source: 'Source',
    du: 'Du',
    au: 'Au',
    code: 'Code',
    gravite: 'Gravité',
    niveau: 'Niveau',
  };
  return (
    <form
      aria-label="Filtres"
      onSubmit={(e) => {
        e.preventDefault();
        const requete = Object.fromEntries(Object.entries(valeurs).filter(([, v]) => v !== ''));
        router.get(chemin, requete, {preserveState: true});
      }}>
      <HStack gap={3} align="end" wrap="wrap">
        {champs.map((c) => {
          const choix = options[c];
          const maj = (v: string) => setValeurs({...valeurs, [c]: v});
          return (
            <label key={c} className="filtre">
              <Text>{libelles[c]}</Text>
              {choix ? (
                <select value={valeurs[c]} onChange={(e) => maj(e.currentTarget.value)}>
                  <option value="">Tous</option>
                  {choix.map((o) => (
                    <option key={o.valeur} value={o.valeur}>
                      {o.libelle}
                    </option>
                  ))}
                </select>
              ) : (
                <input type={c === 'du' || c === 'au' ? 'date' : 'text'} value={valeurs[c]} onChange={(e) => maj(e.currentTarget.value)} />
              )}
            </label>
          );
        })}
        <Button type="submit" label="Filtrer" variant="secondary" />
      </HStack>
    </form>
  );
}

function Vide({libelle}: {libelle: string}) {
  return <EmptyState title={`Aucun ${libelle} pour ces critères`} description="Les enregistrements apparaissent après synchronisation des postes." />;
}

function lien(base: string, l: {source_id: string; seq: number; numero: string}) {
  return <Link href={`${base}/${encodeURIComponent(l.source_id)}/${l.seq}`}>{l.numero}</Link>;
}

/** Tickets (lecture seule : aucune action de modification ni de suppression). */
export function TableauTickets({elements}: {elements: VueLigneTicket[]}) {
  if (elements.length === 0) return <Vide libelle="ticket" />;
  return (
    <table className="tableau">
      <caption className="sr-only">Tickets</caption>
      <thead>
        <tr>
          <th scope="col">Numéro</th>
          <th scope="col">Source</th>
          <th scope="col">Journée</th>
          <th scope="col">Nature</th>
          <th scope="col" className="nombre">
            Total TTC
          </th>
          <th scope="col">Empreinte</th>
        </tr>
      </thead>
      <tbody>
        {elements.map((t) => (
          <tr key={`${t.source_id}-${t.seq}`}>
            <td>{lien('/tickets', t)}</td>
            <td>{t.source_id}</td>
            <td>{t.date_metier ?? '—'}</td>
            <td>
              {t.nature} {t.mode === 'FORMATION' && <Badge label="FORMATION" variant="error" />}
            </td>
            <td className="nombre">{t.ttc}</td>
            <td className="empreinte">{t.empreinte}…</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

const NIVEAUX: Record<string, string> = {J: 'Z journalier', M: 'Mensuelle', A: 'Exercice'};

/** Clôtures et grand total perpétuel (lus dans les clôtures signées, jamais recalculés). */
export function TableauClotures({elements}: {elements: VueLigneCloture[]}) {
  if (elements.length === 0) return <Vide libelle="clôture" />;
  return (
    <table className="tableau">
      <caption className="sr-only">Clôtures</caption>
      <thead>
        <tr>
          <th scope="col">Numéro</th>
          <th scope="col">Niveau</th>
          <th scope="col">Période</th>
          <th scope="col" className="nombre">
            CA TTC
          </th>
          <th scope="col" className="nombre">
            Perpétuel TTC
          </th>
          <th scope="col">Empreinte</th>
        </tr>
      </thead>
      <tbody>
        {elements.map((c) => (
          <tr key={`${c.source_id}-${c.seq}`}>
            <td>{lien('/clotures', c)}</td>
            <td>
              {NIVEAUX[c.niveau] ?? c.niveau} {c.mode === 'FORMATION' && <Badge label="FORMATION" variant="error" />}
            </td>
            <td>{c.date_debut ? `${c.date_debut} → ${c.date_fin}` : '—'}</td>
            <td className="nombre">{c.ca_ttc}</td>
            <td className="nombre">{c.perpetuel_ttc}</td>
            <td className="empreinte">{c.empreinte}…</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** Événements du JET ; chaque ligne renvoie au détail de l'événement (F-BO-07). */
export function TableauJet({elements, libelle = 'événement'}: {elements: VueLigneJet[]; libelle?: string}) {
  if (elements.length === 0) return <Vide libelle={libelle} />;
  return (
    <table className="tableau">
      <caption className="sr-only">Événements du JET</caption>
      <thead>
        <tr>
          <th scope="col">Numéro</th>
          <th scope="col">Horodatage (UTC)</th>
          <th scope="col">Code</th>
          <th scope="col">Gravité</th>
          <th scope="col">Opérateur</th>
          <th scope="col">Détails</th>
        </tr>
      </thead>
      <tbody>
        {elements.map((e) => (
          <tr key={`${e.source_id}-${e.seq}`}>
            <td>{lien('/journal', e)}</td>
            <td>{e.horodatage ?? '—'}</td>
            <td title={e.libelle}>{e.code}</td>
            <td>
              <Badge label={e.gravite || '—'} variant={e.gravite === 'CRITIQUE' ? 'error' : e.gravite === 'ALERTE' ? 'warning' : undefined} />
            </td>
            <td>{e.operateur ?? '—'}</td>
            <td>{e.resume_details || '—'}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

const STATUTS: Record<string, string> = {
  A_JOUR: 'À jour',
  EN_RETARD: 'En retard',
  BLOQUEE: 'Bloquée',
  JAMAIS: 'Jamais synchronisée',
  SERVEUR: 'Chaîne du serveur',
};

/** État de synchronisation des sources. */
export function TableauSources({sources}: {sources: VueSource[]}) {
  if (sources.length === 0) return <EmptyState title="Aucune source enrôlée" description="Les postes apparaissent après leur enrôlement." />;
  return (
    <table className="tableau">
      <caption className="sr-only">Sources</caption>
      <thead>
        <tr>
          <th scope="col">Source</th>
          <th scope="col">Nature</th>
          <th scope="col">État</th>
          <th scope="col" className="nombre">
            Dernière position
          </th>
          <th scope="col">Dernière réception (UTC)</th>
          <th scope="col" className="nombre">
            Quarantaines
          </th>
        </tr>
      </thead>
      <tbody>
        {sources.map((s) => (
          <tr key={s.source_id}>
            <td>
              <Link href={`/journal?source=${encodeURIComponent(s.source_id)}`}>{s.source_id}</Link> <Text size="sm">{s.libelle}</Text>
            </td>
            <td>{s.nature}</td>
            <td>
              <Badge
                label={STATUTS[s.statut] ?? s.statut}
                variant={s.statut === 'BLOQUEE' ? 'error' : s.statut === 'EN_RETARD' || s.statut === 'JAMAIS' ? 'warning' : undefined}
              />
              {s.retard_heures !== null && s.statut !== 'SERVEUR' && <Text size="sm"> {s.retard_heures} h</Text>}
              {s.motif_blocage && <Text size="sm"> — {s.motif_blocage}</Text>}
            </td>
            <td className="nombre">{s.dernier_seq}</td>
            <td>{s.dernier_recu_le ?? '—'}</td>
            <td className="nombre">{s.quarantaines}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
