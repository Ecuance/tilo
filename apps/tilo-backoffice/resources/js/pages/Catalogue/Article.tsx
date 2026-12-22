import {Link, useForm} from '@inertiajs/react';
import {Banner, Button, Card, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {Gabarit} from '../../composants/Gabarit';
import {ChampCase, ChampChoix, ChampDate, MODES_QUANTITE, NATURES, NATURES_OPERATION, UNITES} from '../../composants/Champs';
import type {References} from '../../types-edition';
import {instantFr, jourFr} from '../../dates';
import {versIso} from '../../webauthn';
import {Grille} from '../../composants/Grille';

interface Article {
  id: string;
  version: number;
  /** Dernier numéro inscrit : une saisie faite avant est refusée. */
  derniere: number;
  effet: string;
  code: string;
  libelle: string;
  libelle_ticket?: string;
  categorie: string;
  classe_fiscale: string;
  nature: string;
  nature_operation: string;
  unite: string;
  mode_quantite: string;
  prix_libre: boolean;
  actif: boolean;
  codes_barres?: string[];
  etablissements?: string[];
}

interface Props {
  references: References;
  article: Article | null;
  programmes: {version: number; depuis: string; changements: [string, string, string][]}[];
  prix: {liste: string; palier: string; debut: string; fin: string | null; montant: string}[];
  historique: {version: number; valide_depuis: string; effet: string; empreinte: string}[];
  /** Jour futur affiché ; absent : aujourd'hui. */
  jour?: string | null;
}

/**
 * Article : chaque enregistrement crée une nouvelle version (ajout seul, JET PARAM_MODIFIE).
 * Les montants saisis sont convertis en centimes par Rust ; rien n'est calculé ici.
 */
export default function ArticlePage(props: Props) {
  const {article, jour} = props;
  // Chaque version inscrite repart d'un formulaire neuf ; un refus garde la saisie.
  return <Fiche key={`${article?.id}-${article?.derniere}-${jour}`} {...props} />;
}

function Fiche({references, article, programmes, prix, historique, jour}: Props) {
  const form = useForm({
    code: article?.code ?? '',
    libelle: article?.libelle ?? '',
    libelle_ticket: article?.libelle_ticket ?? '',
    categorie: article?.categorie ?? references.categories[0]?.valeur ?? '',
    classe_fiscale: article?.classe_fiscale ?? references.classes[0]?.valeur ?? '',
    nature: article?.nature ?? 'STANDARD',
    nature_operation: article?.nature_operation ?? 'BIEN',
    unite: article?.unite ?? 'PIECE',
    mode_quantite: article?.mode_quantite ?? 'ENTIERE',
    prix_libre: article?.prix_libre ?? false,
    actif: article?.actif ?? true,
    codes_barres: (article?.codes_barres ?? []).join(' '),
    etablissements: (article?.etablissements ?? []).join(' '),
    effet: jour ?? '',
    liste: references.listes[0]?.valeur ?? '',
    prix: '',
  });
  const prixForm = useForm({liste: references.listes[0]?.valeur ?? '', montant: '', palier: '', debut: '', fin: ''});
  const erreurs = form.errors as Record<string, string | undefined>;
  const {second_facteur: _, prix: __, etablissements: ___, ...autres} = {...(prixForm.errors as Record<string, string | undefined>), ...erreurs};
  const erreur = Object.values(autres)[0];

  return (
    <Gabarit titre={article ? `Article ${article.code}` : 'Nouvel article'}>
      <HStack gap={3} wrap="wrap">
        <Heading level={1}>{article ? `Article ${article.code} (v${article.version})` : 'Nouvel article'}</Heading>
        <Button label="Retour au catalogue" variant="secondary" href="/catalogue" as={Link} />
      </HStack>
      {erreur && <Banner status="error" title={erreur} />}
      {article && jour && (
        <Banner
          status="info"
          title={`Fiche telle qu'elle sera le ${jourFr(jour)}`}
          description={<Link href={`/catalogue/articles/${article.id}`}>Voir la fiche d’aujourd’hui</Link>}
        />
      )}
      {article && programmes.length > 0 && (
        <Card padding={4}>
          <VStack gap={2}>
            <Heading level={2}>Changements programmés</Heading>
            <Text>Une modification faite maintenant ne les annule pas : elle s’y ajoute.</Text>
            <ul aria-label="Changements programmés">
              {programmes.map((p) => (
                <li key={p.version}>
                  À partir du {jourFr(p.depuis)} :{' '}
                  {p.changements.length === 0
                    ? 'aucun champ changé'
                    : p.changements.map(([champ, avant, apres]) => `${champ} « ${avant} » devient « ${apres} »`).join(' ; ')}{' '}
                  <Link href={`/catalogue/articles/${article.id}?au=${p.depuis}`}>Ouvrir à cette date</Link>
                </li>
              ))}
            </ul>
          </VStack>
        </Card>
      )}
      <Card padding={4}>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            form.transform((d) => ({
              ...d,
              version: article?.version ?? null,
              derniere: article?.derniere ?? null,
              codes_barres: d.codes_barres.split(/[\s,;]+/).filter(Boolean),
              etablissements: d.etablissements.split(/[\s,;]+/).filter(Boolean).map((e) => e.toUpperCase()),
              effet: d.effet || null,
              liste: article ? null : d.liste || null,
              prix: article ? null : d.prix || null,
            }));
            form.post(article ? `/catalogue/articles/${article.id}` : '/catalogue/articles');
          }}>
          <VStack gap={3}>
            <TextInput label="Code (figé)" value={form.data.code} onChange={(v) => form.setData('code', v)} isDisabled={article !== null} />
            <TextInput label="Libellé" value={form.data.libelle} onChange={(v) => form.setData('libelle', v)} />
            <TextInput label="Libellé du ticket" value={form.data.libelle_ticket} onChange={(v) => form.setData('libelle_ticket', v)} />
            <ChampChoix libelle="Catégorie" valeur={form.data.categorie} choix={references.categories} onChange={(v) => form.setData('categorie', v)} />
            <ChampChoix
              libelle="Classe fiscale"
              valeur={form.data.classe_fiscale}
              choix={references.classes}
              onChange={(v) => form.setData('classe_fiscale', v)}
            />
            <ChampChoix libelle="Nature" valeur={form.data.nature} choix={NATURES} onChange={(v) => form.setData('nature', v)} />
            <ChampChoix
              libelle="Nature d'opération"
              valeur={form.data.nature_operation}
              choix={NATURES_OPERATION}
              onChange={(v) => form.setData('nature_operation', v)}
            />
            <ChampChoix libelle="Unité" valeur={form.data.unite} choix={UNITES} onChange={(v) => form.setData('unite', v)} />
            <ChampChoix
              libelle="Mode de quantité"
              valeur={form.data.mode_quantite}
              choix={MODES_QUANTITE}
              onChange={(v) => form.setData('mode_quantite', v)}
            />
            <TextInput
              label="Codes-barres GS1 (séparés par des espaces)"
              value={form.data.codes_barres}
              onChange={(v) => form.setData('codes_barres', v)}
            />
            <TextInput
              label="Réservé aux établissements (codes séparés par des espaces ; vide : tous)"
              value={form.data.etablissements}
              onChange={(v) => form.setData('etablissements', v)}
              status={erreurs.etablissements ? {type: 'error', message: erreurs.etablissements} : undefined}
            />
            <ChampCase libelle="Prix libre" valeur={form.data.prix_libre} onChange={(v) => form.setData('prix_libre', v)} />
            <ChampCase libelle="Actif" valeur={form.data.actif} onChange={(v) => form.setData('actif', v)} />
            <ChampDate libelle="Date d'effet (défaut : aujourd'hui)" type="date" valeur={form.data.effet} onChange={(v) => form.setData('effet', v)} />
            {!article && (
              <>
                <ChampChoix libelle="Liste du prix initial" valeur={form.data.liste} choix={references.listes} onChange={(v) => form.setData('liste', v)} />
                <TextInput
                  label="Prix initial (€)"
                  value={form.data.prix}
                  onChange={(v) => form.setData('prix', v)}
                  status={erreurs.prix ? {type: 'error', message: erreurs.prix} : undefined}
                />
              </>
            )}
            <Button type="submit" label={article ? 'Enregistrer une nouvelle version' : "Créer l'article"} variant="primary" isLoading={form.processing} />
          </VStack>
        </form>
      </Card>
      {article && (
        <>
          <Card padding={4}>
            <VStack gap={3}>
              <Heading level={2}>Prix datés</Heading>
              <Grille legende="Prix datés">
                <thead>
                  <tr>
                    <th scope="col">Liste</th>
                    <th scope="col">Palier</th>
                    <th scope="col">Début</th>
                    <th scope="col">Fin</th>
                    <th scope="col">Prix</th>
                  </tr>
                </thead>
                <tbody>
                  {prix.map((p) => (
                    <tr key={`${p.liste}-${p.palier}-${p.debut}`}>
                      <td>{p.liste}</td>
                      <td>{p.palier}</td>
                      <td>{instantFr(p.debut)}</td>
                      <td>{p.fin ? instantFr(p.fin) : '—'}</td>
                      <td>{p.montant}</td>
                    </tr>
                  ))}
                </tbody>
              </Grille>
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  prixForm.transform((d) => ({...d, debut: versIso(d.debut), fin: versIso(d.fin), palier: d.palier || null}));
                  prixForm.post(`/catalogue/articles/${article.id}/prix`, {onSuccess: () => prixForm.reset()});
                }}>
                <VStack gap={2}>
                  <Text>Un changement de prix n'est jamais rétroactif : il s'applique à partir du début choisi. Sans date de fin, il remplace aussi les prix déjà prévus après ce début.</Text>
                  <ChampChoix libelle="Liste" valeur={prixForm.data.liste} choix={references.listes} onChange={(v) => prixForm.setData('liste', v)} />
                  <TextInput
                    label="Nouveau prix (€)"
                    value={prixForm.data.montant}
                    onChange={(v) => prixForm.setData('montant', v)}
                    status={prixForm.errors.montant ? {type: 'error', message: prixForm.errors.montant} : undefined}
                  />
                  <TextInput label="Palier de quantité (facultatif)" value={prixForm.data.palier} onChange={(v) => prixForm.setData('palier', v)} />
                  <ChampDate libelle="Début (défaut : maintenant)" type="datetime-local" valeur={prixForm.data.debut} onChange={(v) => prixForm.setData('debut', v)} />
                  <ChampDate libelle="Fin (facultative)" type="datetime-local" valeur={prixForm.data.fin} onChange={(v) => prixForm.setData('fin', v)} />
                  <Button type="submit" label="Enregistrer le prix" variant="primary" isLoading={prixForm.processing} />
                </VStack>
              </form>
            </VStack>
          </Card>
          <Card padding={4}>
            <VStack gap={2}>
              <Heading level={2}>Historique des versions</Heading>
              <ul aria-label="Historique des versions">
                {historique.map((h) => (
                  <li key={h.version}>
                    v{h.version} — inscrite le {instantFr(h.valide_depuis)}, effet {jourFr(h.effet)}, empreinte <span className="empreinte">{h.empreinte}…</span>
                  </li>
                ))}
              </ul>
            </VStack>
          </Card>
        </>
      )}
    </Gabarit>
  );
}
