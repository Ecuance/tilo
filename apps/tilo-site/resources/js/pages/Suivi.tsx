import {useEffect, useState} from 'react';
import {router, usePoll} from '@inertiajs/react';
import {Button, Heading, TextInput} from '@astryxdesign/core';

import {useEnvoi} from '../composants/envoi';
import {Gabarit} from '../composants/Gabarit';
import {Recapitulatif} from '../composants/Recapitulatif';
import type {Ligne} from '../types';

export interface Commande {
  id: string;
  numero: number;
  etat: string;
  libelle: string;
  explication: string;
  creneau: string;
  lignes: Ligne[];
  total: string;
  mention: string;
  payable: boolean;
  ticket_disponible: boolean;
  actualiser: boolean;
}

const PERIODE_MS = 15_000;

/** Suivi d'une commande ; son état est relu au serveur. */
export default function Suivi({commande: c, lien}: {commande: Commande; lien: string | null}) {
  const {enCours, envoyer} = useEnvoi();
  const [copie, setCopie] = useState<boolean | null>(null);
  const {start, stop} = usePoll(PERIODE_MS, {only: ['commande']}, {autoStart: false});
  useEffect(() => {
    if (c.actualiser) start();
    return stop;
    // start et stop changent à chaque rendu : seul l'état de la commande compte.
  }, [c.actualiser]);
  const copier = async () => {
    try {
      await navigator.clipboard.writeText(lien ?? '');
      setCopie(true);
    } catch {
      setCopie(false);
    }
  };
  return (
    <Gabarit titre={`Commande n° ${c.numero}`}>
      <div className={`carton etat etat-${c.etat.toLowerCase()}`} role="status">
        <Heading level={2}>{c.libelle}</Heading>
        <p>{c.explication}</p>
      </div>
      <p>
        Retrait : <strong>{c.creneau}</strong>
      </p>
      {(c.payable || c.ticket_disponible) && (
        <div className="actions">
          {c.payable && (
            <Button label={`Payer ${c.total}`} variant="primary" size="lg" isLoading={enCours} onClick={() => envoyer(`/commandes/${c.id}/paiement`)} />
          )}
          {c.ticket_disponible && (
            <Button label="Obtenir mon ticket" variant="primary" size="lg" isLoading={enCours} onClick={() => envoyer(`/commandes/${c.id}/ticket`)} />
          )}
        </div>
      )}
      {c.ticket_disponible && (
        <p className="discret">
          Le ticket est remis une fois, puis une seconde fois comme duplicata : pensez à l'imprimer ou à l'enregistrer.
        </p>
      )}
      {lien && (
        <section className="carton lien-a-garder" aria-labelledby="titre-lien">
          <Heading level={2} id="titre-lien">
            Gardez le lien de cette commande
          </Heading>
          <p>
            Il rouvre le suivi et le ticket, même depuis un autre appareil. Ce navigateur ne garde la commande que
            quelques jours.
          </p>
          <div className="lien-suivi">
            <TextInput label="Lien de suivi" isLabelHidden value={lien} isReadOnly width="100%" />
            <Button label="Copier le lien" variant={c.payable || c.ticket_disponible ? 'secondary' : 'primary'} onClick={() => void copier()} />
          </div>
          <p role="status" className="discret">
            {copie === null ? "Toute personne qui a ce lien peut voir la commande." : copie ? 'Lien copié.' : 'Copie impossible : sélectionnez le lien, puis copiez-le.'}
          </p>
        </section>
      )}
      <Recapitulatif lignes={c.lignes} total={c.total} mention={c.mention} />
      {c.actualiser && (
        <div className="actions">
          <Button label="Actualiser" variant="secondary" onClick={() => router.reload({only: ['commande']})} />
        </div>
      )}
    </Gabarit>
  );
}
