import {useRef, type FormEvent} from 'react';
import {Link, useForm} from '@inertiajs/react';
import {Button, Heading, RadioList, RadioListItem, TextInput} from '@astryxdesign/core';

import {Changement} from '../composants/Changement';
import {Etapes} from '../composants/Etapes';
import {Gabarit} from '../composants/Gabarit';
import {Recapitulatif} from '../composants/Recapitulatif';
import type {TotalChange, VuePanier} from '../types';

export interface Props {
  changement: TotalChange | null;
  panier: VuePanier;
  creneau: string;
  modes: {code: string; libelle: string}[];
  information_allergenes: string;
  cle: string;
}

const erreur = (message?: string) => (message ? ({type: 'error', message} as const) : undefined);

/** Coordonnées, mode de paiement et confirmation. */
export default function Coordonnees({changement, panier, creneau, modes, information_allergenes, cle}: Props) {
  const {data, setData, post, transform, processing, errors, clearErrors} = useForm({
    nom: '',
    telephone: '',
    mode: modes[0]?.code ?? '',
  });
  const verrou = useRef(false);
  const saisir = (champ: 'nom' | 'telephone', valeur: string) => {
    setData(champ, valeur);
    clearErrors(champ);
  };
  const confirmer = (e: FormEvent) => {
    e.preventDefault();
    // Double clic : un seul envoi ; le serveur écarte de toute façon un doublon par la clé.
    if (verrou.current) return;
    verrou.current = true;
    transform((d) => ({...d, cle, jeu_hash: panier.jeu_hash, total_affiche: panier.total_affiche}));
    post('/commandes', {
      preserveState: true,
      onFinish: () => {
        verrou.current = false;
      },
    });
  };
  return (
    <Gabarit titre="Vos coordonnées">
      <Etapes actuelle={3} />
      <Changement changement={changement} />
      <form onSubmit={confirmer} className="formulaire" noValidate>
        <div className="colonne-saisie">
          <TextInput
            label="Nom pour le retrait"
            value={data.nom}
            onChange={(v) => saisir('nom', v)}
            status={erreur(errors.nom)}
            autoComplete="name"
            isRequired
            size="lg"
            width="100%"
          />
          <TextInput
            label="Téléphone"
            type="tel"
            description="Pour vous joindre au sujet de cette commande seulement. Effacé au bout de 30 jours."
            value={data.telephone}
            onChange={(v) => saisir('telephone', v)}
            status={erreur(errors.telephone)}
            autoComplete="tel"
            isRequired
            size="lg"
            width="100%"
          />
          <RadioList label="Paiement" value={data.mode} onChange={(v) => setData('mode', v)}>
            {modes.map((m) => (
              <RadioListItem key={m.code} value={m.code} label={m.libelle} />
            ))}
          </RadioList>
          <section aria-labelledby="titre-allergenes">
            <Heading level={2} id="titre-allergenes">
              Allergènes
            </Heading>
            <p className="texte-long">{information_allergenes}</p>
          </section>
        </div>
        <div className="colonne-recap">
          <Heading level={2}>Votre commande</Heading>
          <p>
            Retrait : <strong>{creneau}</strong> (<Link href="/retrait">modifier</Link>)
          </p>
          <Recapitulatif lignes={panier.lignes} total={panier.total} tva={panier.tva} mention={panier.mention} />
          <p className="discret">
            En commandant, vous acceptez les <Link href="/conditions-de-vente">conditions de vente</Link>.
          </p>
          <Button type="submit" label="Commander avec obligation de paiement" variant="primary" size="lg" width="100%" isLoading={processing} />
        </div>
      </form>
    </Gabarit>
  );
}
