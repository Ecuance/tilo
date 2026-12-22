import {useState} from 'react';
import {router} from '@inertiajs/react';
import {Banner, Button, Card, Heading, Text, TextArea, TextInput, VStack} from '@astryxdesign/core';

import {Gabarit} from '../../composants/Gabarit';
import {ChampCase, ChampChoix} from '../../composants/Champs';
import {useEnvoi} from '../../composants/envoi';
import {Grille} from '../../composants/Grille';

interface Creneau {
  jour: number;
  debut: string;
  fin: string;
  duree: string;
  capacite: string;
  delai: string;
}

/** Réglages d'un site (src/services/site_web.rs) : heures et nombres en texte, relus par Rust. */
export interface ReglagesSite {
  site: string;
  etablissement: string;
  libelle: string;
  actif: boolean;
  ouvert: boolean;
  version: number;
  creneaux: Creneau[];
  version_textes: number;
  mentions_legales: string;
  conditions_vente: string;
  information_allergenes: string;
}

export interface PropsReglages {
  sites: string[];
  reglages: ReglagesSite | null;
  etablissements: string[];
  ecriture_possible: boolean;
}

const JOURS = ['Lundi', 'Mardi', 'Mercredi', 'Jeudi', 'Vendredi', 'Samedi', 'Dimanche'].map((libelle, i) => ({valeur: String(i + 1), libelle}));

const COLONNES = [
  ['debut', 'De'],
  ['fin', 'À'],
  ['duree', 'Durée (min)'],
  ['capacite', 'Commandes par créneau'],
  ['delai', 'Délai minimal (min)'],
] as const;

function FormulaireSite({reglages, etablissements, fige, onFini}: {reglages: ReglagesSite | null; etablissements: string[]; fige: boolean; onFini?: () => void}) {
  const nouveau = !reglages;
  const [site, setSite] = useState(reglages?.site ?? '');
  const [etablissement, setEtablissement] = useState(reglages?.etablissement ?? etablissements[0] ?? '');
  const [libelle, setLibelle] = useState(reglages?.libelle ?? '');
  const [actif, setActif] = useState(reglages?.actif ?? false);
  const [creneaux, setCreneaux] = useState(reglages?.creneaux ?? []);
  const {enCours, erreur, envoyer} = useEnvoi();
  const changer = (rang: number, champ: Partial<Creneau>) => setCreneaux((l) => l.map((c, i) => (i === rang ? {...c, ...champ} : c)));
  return (
    <Card padding={4}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          envoyer('/site/reglages', {site, etablissement, libelle, actif, version: reglages?.version ?? 0, creneaux}, onFini);
        }}>
        <VStack gap={3}>
          <Heading level={2}>{nouveau ? 'Nouveau site' : `Site ${site}`}</Heading>
          {erreur && <Banner status="error" title={erreur} />}
          {nouveau && (
            <>
              <TextInput label="Code du site" value={site} onChange={(v) => setSite(v.toUpperCase())} isDisabled={fige} />
              <ChampChoix
                libelle="Établissement de retrait (définitif)"
                valeur={etablissement}
                choix={etablissements.map((e) => ({valeur: e, libelle: e}))}
                onChange={setEtablissement}
                fige={fige}
              />
            </>
          )}
          {!nouveau && <Text>Retrait à l’établissement {etablissement}.</Text>}
          <TextInput label="Libellé" value={libelle} onChange={setLibelle} isDisabled={fige} />
          <ChampCase libelle="Le site prend des commandes" valeur={actif} onChange={setActif} fige={fige} />
          <Heading level={3}>Créneaux de retrait</Heading>
          {creneaux.length === 0 ? (
            <Text>Aucun créneau : aucune commande n’est possible.</Text>
          ) : (
            <Grille legende="Créneaux de retrait" saisie>
              <thead>
                <tr>
                  <th scope="col">Jour</th>
                  {COLONNES.map(([, titre]) => (
                    <th key={titre} scope="col">
                      {titre}
                    </th>
                  ))}
                  <th scope="col">Action</th>
                </tr>
              </thead>
              <tbody>
                {creneaux.map((c, i) => (
                  <tr key={i}>
                    <td data-titre="Jour">
                      <select aria-label={`Jour, ligne ${i + 1}`} value={String(c.jour)} disabled={fige} onChange={(e) => changer(i, {jour: Number(e.currentTarget.value)})}>
                        {JOURS.map((j) => (
                          <option key={j.valeur} value={j.valeur}>
                            {j.libelle}
                          </option>
                        ))}
                      </select>
                    </td>
                    {COLONNES.map(([champ, titre]) => (
                      <td key={champ} data-titre={titre}>
                        <TextInput label={`${titre}, ligne ${i + 1}`} isLabelHidden value={c[champ]} onChange={(v) => changer(i, {[champ]: v})} isDisabled={fige} />
                      </td>
                    ))}
                    <td>
                      {!fige && (
                        <Button label={`Retirer la ligne ${i + 1}`} variant="secondary" size="sm" onClick={() => setCreneaux((l) => l.filter((_, k) => k !== i))}>
                          Retirer
                        </Button>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </Grille>
          )}
          {!fige && (
            <>
              <Button
                label="Ajouter un créneau"
                variant="secondary"
                onClick={() => setCreneaux((l) => [...l, {...(l[l.length - 1] ?? {jour: 1, debut: '', fin: '', duree: '', capacite: '', delai: ''})}])}
              />
              <Button type="submit" label={nouveau ? 'Créer le site' : 'Enregistrer le site'} variant="primary" isLoading={enCours} />
              {onFini && <Button label="Annuler" variant="secondary" onClick={onFini} />}
            </>
          )}
        </VStack>
      </form>
    </Card>
  );
}

function FormulaireTextes({reglages, fige}: {reglages: ReglagesSite; fige: boolean}) {
  const [mentions, setMentions] = useState(reglages.mentions_legales);
  const [conditions, setConditions] = useState(reglages.conditions_vente);
  const [allergenes, setAllergenes] = useState(reglages.information_allergenes);
  const {enCours, erreur, envoyer} = useEnvoi();
  const complet = [mentions, conditions, allergenes].every((t) => t.trim());
  return (
    <Card padding={4}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          envoyer('/site/textes', {
            site: reglages.site,
            version: reglages.version_textes,
            mentions_legales: mentions,
            conditions_vente: conditions,
            information_allergenes: allergenes,
          });
        }}>
        <VStack gap={3}>
          <Heading level={2}>Textes obligatoires</Heading>
          <Text>Tilo ne propose aucun texte : faites-les rédiger ou vérifier. Le site reste fermé tant que l’un d’eux manque.</Text>
          {erreur && <Banner status="error" title={erreur} />}
          <TextArea label="Mentions légales" value={mentions} onChange={setMentions} rows={8} isDisabled={fige} />
          <TextArea label="Conditions de vente" value={conditions} onChange={setConditions} rows={12} isDisabled={fige} />
          <TextArea label="Information sur les allergènes" value={allergenes} onChange={setAllergenes} rows={8} isDisabled={fige} />
          {!fige && <Button type="submit" label="Enregistrer les textes" variant="primary" isLoading={enCours} isDisabled={!complet} />}
        </VStack>
      </form>
    </Card>
  );
}

/** Réglages du site de vente : ouverture, créneaux, textes obligatoires. */
export default function Reglages({sites, reglages, etablissements, ecriture_possible}: PropsReglages) {
  const [creation, setCreation] = useState(false);
  const fige = !ecriture_possible;
  return (
    <Gabarit titre="Réglages du site">
      <Heading level={1}>Réglages du site</Heading>
      {fige && (
        <Banner status="info" title="Lecture seule" description="La chaîne serveur (clés de signature) n'est pas configurée : réglages non modifiables." />
      )}
      {sites.length > 1 && reglages && (
        <ChampChoix libelle="Site" valeur={reglages.site} choix={sites.map((s) => ({valeur: s, libelle: s}))} onChange={(site) => router.get('/site/reglages', {site})} />
      )}
      {reglages && !creation && (
        <>
          {reglages.ouvert ? (
            <Banner status="success" title="Le site prend des commandes" />
          ) : (
            <Banner
              status="warning"
              title="Le site est fermé"
              description={reglages.version_textes === 0 ? 'Les textes obligatoires manquent.' : 'Il est désactivé dans ses réglages.'}
            />
          )}
          <FormulaireSite key={`${reglages.site}-${reglages.version}`} reglages={reglages} etablissements={etablissements} fige={fige} />
          <FormulaireTextes key={`${reglages.site}-textes-${reglages.version_textes}`} reglages={reglages} fige={fige} />
          {!fige && <Button label="Créer un autre site" variant="secondary" onClick={() => setCreation(true)} />}
        </>
      )}
      {(creation || !reglages) && <FormulaireSite
          key="nouveau"
          reglages={null}
          etablissements={etablissements}
          fige={fige}
          {...(reglages && {onFini: () => setCreation(false)})}
        />}
    </Gabarit>
  );
}
