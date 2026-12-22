import {useState} from 'react';
import {router} from '@inertiajs/react';
import {Badge, Banner, Button, Card, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {Gabarit} from '../../composants/Gabarit';
import {ChampChoix, type Choix} from '../../composants/Champs';

interface Temps {
  code: string;
  libelle: string;
  fixe: string;
  par_unite: string;
}

interface Poste extends Temps {
  capacite: string;
  parametre: boolean;
}

interface Preparateur {
  id: string;
  nom: string;
  actif: boolean;
}

/** Réglages d'un établissement (src/services/cuisine.rs) : durées en texte, relues par Rust. */
export interface Cuisine {
  etablissement: string;
  version: number;
  delai: string;
  postes: Poste[];
  articles: Temps[];
  choix_articles: Choix[];
  preparateurs: Preparateur[];
  taches: {id: string; libelle: string; quantite: string; poste: string; echeance: string; jours: string}[];
}

interface Props {
  etablissements: string[];
  cuisine: Cuisine | null;
  ecriture_possible: boolean;
}

/** Envoi vers Rust : une requête à la fois, motif du refus affiché près du formulaire. */
function useEnvoi() {
  const [enCours, setEnCours] = useState(false);
  const [erreur, setErreur] = useState<string | null>(null);
  const envoyer = (route: string, corps: Record<string, unknown>, onSuccess?: () => void) => {
    if (enCours) return;
    setEnCours(true);
    setErreur(null);
    router.post(route, corps as Parameters<typeof router.post>[1], {
      preserveScroll: true,
      onError: (e) => setErreur(Object.values(e)[0] ?? 'Saisie refusée'),
      onFinish: () => setEnCours(false),
      ...(onSuccess && {onSuccess}),
    });
  };
  return {enCours, erreur, envoyer};
}

function Duree({libelle, valeur, onChange, fige}: {libelle: string; valeur: string; onChange: (v: string) => void; fige: boolean}) {
  return <TextInput label={libelle} isLabelHidden value={valeur} onChange={onChange} isDisabled={fige} />;
}

/** Temps et capacités : tout le tableau est enregistré d'un coup, en une nouvelle version. */
function FormulaireTemps({cuisine, fige}: {cuisine: Cuisine; fige: boolean}) {
  const [postes, setPostes] = useState(cuisine.postes);
  const [articles, setArticles] = useState(cuisine.articles);
  const [delai, setDelai] = useState(cuisine.delai);
  const {enCours, erreur, envoyer} = useEnvoi();
  const poste = (code: string, champ: Partial<Poste>) =>
    setPostes((l) => l.map((p) => (p.code === code ? {...p, ...champ} : p)));
  const article = (code: string, champ: Partial<Temps>) =>
    setArticles((l) => l.map((a) => (a.code === code ? {...a, ...champ} : a)));
  const libres = cuisine.choix_articles.filter((c) => !articles.some((a) => a.code === c.valeur));
  return (
    <Card padding={4}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          envoyer('/cuisine/temps', {
            etablissement: cuisine.etablissement,
            version: cuisine.version,
            delai,
            postes: postes.map(({code, capacite, fixe, par_unite}) => ({code, capacite, fixe, par_unite})),
            articles: articles.map(({code, fixe, par_unite}) => ({code, fixe, par_unite})),
          });
        }}>
        <VStack gap={3}>
          <Heading level={2}>Temps de préparation</Heading>
          <Text color="secondary">Durées en minutes (5) ou minutes et secondes (1:30).</Text>
          {erreur && <Banner status="error" title={erreur} />}
          <table className="tableau">
            <caption className="sr-only">Postes de préparation</caption>
            <thead>
              <tr>
                <th scope="col">Poste</th>
                <th scope="col">Tâches de front</th>
                <th scope="col">Durée fixe</th>
                <th scope="col">Durée par unité</th>
              </tr>
            </thead>
            <tbody>
              {postes.map((p) => (
                <tr key={p.code}>
                  <th scope="row">
                    {p.libelle} {!p.parametre && <Badge label="Par défaut" />}
                  </th>
                  <td>
                    <Duree libelle={`Tâches de front, ${p.libelle}`} valeur={p.capacite} onChange={(capacite) => poste(p.code, {capacite})} fige={fige} />
                  </td>
                  <td>
                    <Duree libelle={`Durée fixe, ${p.libelle}`} valeur={p.fixe} onChange={(fixe) => poste(p.code, {fixe})} fige={fige} />
                  </td>
                  <td>
                    <Duree libelle={`Durée par unité, ${p.libelle}`} valeur={p.par_unite} onChange={(par_unite) => poste(p.code, {par_unite})} fige={fige} />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          <Heading level={3}>Articles ayant leur propre temps</Heading>
          {articles.length === 0 ? (
            <Text>Aucun : chaque article suit le temps de son poste.</Text>
          ) : (
            <table className="tableau">
              <caption className="sr-only">Articles ayant leur propre temps</caption>
              <thead>
                <tr>
                  <th scope="col">Article</th>
                  <th scope="col">Durée fixe</th>
                  <th scope="col">Durée par unité</th>
                  <th scope="col">Action</th>
                </tr>
              </thead>
              <tbody>
                {articles.map((a) => (
                  <tr key={a.code}>
                    <th scope="row">{a.libelle}</th>
                    <td>
                      <Duree libelle={`Durée fixe, ${a.libelle}`} valeur={a.fixe} onChange={(fixe) => article(a.code, {fixe})} fige={fige} />
                    </td>
                    <td>
                      <Duree libelle={`Durée par unité, ${a.libelle}`} valeur={a.par_unite} onChange={(par_unite) => article(a.code, {par_unite})} fige={fige} />
                    </td>
                    <td>
                      {!fige && (
                        <Button
                          label={`Retirer ${a.libelle}`}
                          variant="secondary"
                          size="sm"
                          onClick={() => setArticles((l) => l.filter((x) => x.code !== a.code))}>
                          Retirer
                        </Button>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          {!fige && (
            <ChampChoix
              libelle="Ajouter un article"
              valeur=""
              vide="Choisir…"
              choix={libres}
              onChange={(code) => {
                const c = libres.find((x) => x.valeur === code);
                if (c) setArticles((l) => [...l, {code: c.valeur, libelle: c.libelle, fixe: '', par_unite: ''}]);
              }}
            />
          )}
          <TextInput label="Délai visé d'une commande sans heure promise" value={delai} onChange={setDelai} isDisabled={fige} />
          {!fige && <Button type="submit" label="Enregistrer les temps" variant="primary" isLoading={enCours} />}
        </VStack>
      </form>
    </Card>
  );
}

function LignePreparateur({p, etablissement, fige, envoi}: {p: Preparateur; etablissement: string; fige: boolean; envoi: ReturnType<typeof useEnvoi>}) {
  const [nom, setNom] = useState(p.nom);
  const [confirme, setConfirme] = useState(false);
  const modifier = (champ: {nom: string; actif: boolean}) => envoi.envoyer(`/cuisine/preparateurs/${p.id}`, {etablissement, ...champ});
  return (
    <li aria-label={p.nom} className="preparateur">
      {fige ? <Text>{p.nom}</Text> : <TextInput label={`Prénom ou code de ${p.nom}`} isLabelHidden value={nom} onChange={setNom} />}
      {!p.actif && <Badge label="Inactif" />}
      {!fige &&
        (confirme ? (
          <>
            <Text>Le prénom sera supprimé, sans retour possible.</Text>
            <Button
              label={`Effacer définitivement ${p.nom}`}
              variant="destructive"
              size="sm"
              onClick={() => envoi.envoyer(`/cuisine/preparateurs/${p.id}/effacement`, {etablissement})}>
              Effacer définitivement
            </Button>
            <Button label="Annuler" variant="secondary" size="sm" onClick={() => setConfirme(false)} />
          </>
        ) : (
          <>
            <Button label={`Renommer ${p.nom}`} variant="secondary" size="sm" isDisabled={nom.trim() === p.nom} onClick={() => modifier({nom, actif: p.actif})}>
              Renommer
            </Button>
            <Button
              label={`${p.actif ? 'Désactiver' : 'Activer'} ${p.nom}`}
              variant="secondary"
              size="sm"
              onClick={() => modifier({nom: p.nom, actif: !p.actif})}>
              {p.actif ? 'Désactiver' : 'Activer'}
            </Button>
            <Button label={`Effacer ${p.nom}`} variant="secondary" size="sm" onClick={() => setConfirme(true)}>
              Effacer
            </Button>
          </>
        ))}
    </li>
  );
}

function Preparateurs({cuisine, fige}: {cuisine: Cuisine; fige: boolean}) {
  const [nouveau, setNouveau] = useState('');
  const envoi = useEnvoi();
  const {etablissement, preparateurs} = cuisine;
  return (
    <Card padding={4}>
      <VStack gap={3}>
        <Heading level={2}>Préparateurs</Heading>
        <Text color="secondary">Prénom ou code affiché au planning, sans nom de famille.</Text>
        {envoi.erreur && <Banner status="error" title={envoi.erreur} />}
        {preparateurs.length === 0 && <Text>Aucun préparateur.</Text>}
        <ul className="preparateurs">
          {preparateurs.map((p) => (
            <LignePreparateur key={`${p.id}-${p.nom}`} p={p} etablissement={etablissement} fige={fige} envoi={envoi} />
          ))}
        </ul>
        {!fige && (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              envoi.envoyer('/cuisine/preparateurs', {etablissement, nom: nouveau}, () => setNouveau(''));
            }}>
            <HStack gap={2} vAlign="end">
              <TextInput label="Nouveau préparateur" value={nouveau} onChange={setNouveau} />
              <Button type="submit" label="Ajouter" variant="primary" isLoading={envoi.enCours} />
            </HStack>
          </form>
        )}
      </VStack>
    </Card>
  );
}

/** Cuisine (F-RES-07) : temps et capacités, préparateurs, tâches d'avance. */
export default function Index({etablissements, cuisine, ecriture_possible}: Props) {
  const fige = !ecriture_possible;
  return (
    <Gabarit titre="Cuisine">
      <Heading level={1}>Cuisine</Heading>
      {fige && (
        <Banner status="info" title="Lecture seule" description="La chaîne serveur (clés de signature) n'est pas configurée : réglages non modifiables." />
      )}
      {cuisine && etablissements.length > 1 && (
        <ChampChoix
          libelle="Établissement"
          valeur={cuisine.etablissement}
          choix={etablissements.map((e) => ({valeur: e, libelle: e}))}
          onChange={(etablissement) => router.get('/cuisine', {etablissement})}
        />
      )}
      {!cuisine && <Text>Aucun établissement.</Text>}
      {cuisine && (
        <>
          <FormulaireTemps key={`${cuisine.etablissement}-${cuisine.version}`} cuisine={cuisine} fige={fige} />
          <Preparateurs cuisine={cuisine} fige={fige} />
          <Card padding={4}>
            <VStack gap={3}>
              <Heading level={2}>Tâches d'avance</Heading>
              <Text color="secondary">Elles se créent et se retirent à l'écran de cuisine du responsable.</Text>
              {cuisine.taches.length === 0 ? (
                <Text>Aucune tâche à venir.</Text>
              ) : (
                <table className="tableau">
                  <caption className="sr-only">Tâches d'avance</caption>
                  <thead>
                    <tr>
                      <th scope="col">Pour</th>
                      <th scope="col">Tâche</th>
                      <th scope="col">Quantité</th>
                      <th scope="col">Poste</th>
                      <th scope="col">Jours</th>
                    </tr>
                  </thead>
                  <tbody>
                    {cuisine.taches.map((t) => (
                      <tr key={t.id}>
                        <td>{t.echeance}</td>
                        <td>{t.libelle}</td>
                        <td>{t.quantite}</td>
                        <td>{t.poste}</td>
                        <td>{t.jours}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
            </VStack>
          </Card>
        </>
      )}
    </Gabarit>
  );
}
