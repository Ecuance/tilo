import {useMemo, useState} from 'react';
import {Button, Card, Dialog, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {TableauTva} from '../composants/TableauTva';
import {analyserCentiemes, formaterCentimes, formaterQuantite} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {
  messageErreur,
  type ArticleVue,
  type CibleRemise,
  type NatureRemise,
  type PanierVue,
} from '../ipc/contrat';

interface Props {
  articles: ArticleVue[];
  panier: PanierVue;
  onPanier: (panier: PanierVue) => void;
  onEncaisser: () => void;
}

/** Écran de vente : grille d'articles, panier, remises. Tous les montants viennent de Rust. */
export function Vente({articles, panier, onPanier, onEncaisser}: Props) {
  const client = useClient();
  const [categorie, setCategorie] = useState<string | null>(null);
  const [erreur, setErreur] = useState<string | null>(null);
  const [remise, setRemise] = useState<CibleRemise | null>(null);

  const categories = useMemo(() => [...new Set(articles.map((a) => a.categorie))], [articles]);
  const visibles = categorie ? articles.filter((a) => a.categorie === categorie) : articles;

  const executer = async (action: () => Promise<PanierVue>) => {
    setErreur(null);
    try {
      onPanier(await action());
    } catch (e) {
      setErreur(messageErreur(e));
    }
  };

  return (
    <div className="vente">
      <VStack gap={3}>
        <div className="liste-boutons" role="toolbar" aria-label="Catégories">
          <Button
            label="Tous"
            className="tactile"
            variant={categorie === null ? 'primary' : 'secondary'}
            aria-pressed={categorie === null}
            onClick={() => setCategorie(null)}
          />
          {categories.map((c) => (
            <Button
              key={c}
              label={c}
              className="tactile"
              variant={categorie === c ? 'primary' : 'secondary'}
              aria-pressed={categorie === c}
              onClick={() => setCategorie(c)}
            />
          ))}
        </div>
        <div className="grille-articles">
          {visibles.map((a) => (
            <button
              key={a.id}
              type="button"
              className="tuile-article"
              aria-label={`Ajouter ${a.libelle}, ${formaterCentimes(a.prixTtcCentimes)}`}
              onClick={() => void executer(() => client.ajouterLigne(a.id, 1000))}>
              <span>{a.libelle}</span>
              <span>{formaterCentimes(a.prixTtcCentimes)}</span>
            </button>
          ))}
        </div>
      </VStack>

      <Card padding={4}>
        <VStack gap={3}>
          <Heading level={2}>Panier</Heading>
          <Erreur message={erreur} onFermer={() => setErreur(null)} />
          {panier.lignes.length === 0 ? (
            <Text color="secondary">Touchez un article pour l'ajouter.</Text>
          ) : (
            <table className="tableau">
              <thead>
                <tr>
                  <th scope="col">Article</th>
                  <th scope="col" className="nombre">Qté</th>
                  <th scope="col" className="nombre">Montant</th>
                  <th scope="col">
                    <span className="sr-only">Actions</span>
                  </th>
                </tr>
              </thead>
              <tbody>
                {panier.lignes.map((l) => (
                  <tr key={l.id}>
                    <td>
                      {l.libelle}
                      {l.remiseCentimes !== 0 && (
                        <Text size="sm" color="secondary" display="block">
                          Remise {formaterCentimes(l.remiseCentimes)}
                        </Text>
                      )}
                    </td>
                    <td className="nombre">{formaterQuantite(l.quantiteMilliemes)}</td>
                    <td className="nombre">{formaterCentimes(l.montantTtcCentimes)}</td>
                    <td>
                      <HStack gap={1}>
                        <Button
                          label="Remise"
                          size="sm"
                          variant="ghost"
                          aria-label={`Remise sur ${l.libelle}`}
                          onClick={() => setRemise({type: 'ligne', ligneId: l.id})}
                        />
                        <Button
                          label="Retirer"
                          size="sm"
                          variant="ghost"
                          aria-label={`Retirer ${l.libelle}`}
                          onClick={() => void executer(() => client.retirerLigne(l.id))}
                        />
                      </HStack>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          {panier.remiseTicketCentimes !== 0 && (
            <Text>Remise ticket : {formaterCentimes(panier.remiseTicketCentimes)}</Text>
          )}
          <TableauTva ventilation={panier.ventilationTva} />
          <HStack justify="between" align="center">
            <Text>Total TTC</Text>
            <span className="total-principal" aria-live="polite" aria-label="Total à payer">
              {formaterCentimes(panier.totalTtcCentimes)}
            </span>
          </HStack>
          <div className="liste-boutons">
            <Button
              label="Remise ticket"
              className="tactile"
              isDisabled={panier.lignes.length === 0}
              onClick={() => setRemise({type: 'ticket'})}
            />
            <Button
              label="Abandonner"
              className="tactile"
              variant="destructive"
              isDisabled={panier.lignes.length === 0}
              onClick={() => void executer(() => client.viderPanier())}
            />
            <Button
              label="Encaisser"
              className="tactile"
              variant="primary"
              size="lg"
              isDisabled={panier.lignes.length === 0}
              onClick={onEncaisser}
            />
          </div>
        </VStack>
      </Card>

      {remise && (
        <DialogueRemise
          cible={remise}
          onFermer={() => setRemise(null)}
          onAppliquer={async (nature) => {
            const p = await client.appliquerRemise({cible: remise, nature});
            onPanier(p);
            setRemise(null);
          }}
        />
      )}
    </div>
  );
}

function DialogueRemise({
  cible,
  onFermer,
  onAppliquer,
}: {
  cible: CibleRemise;
  onFermer: () => void;
  onAppliquer: (nature: NatureRemise) => Promise<void>;
}) {
  const [type, setType] = useState<'pourcentage' | 'montant'>('pourcentage');
  const [saisie, setSaisie] = useState('');
  const [erreur, setErreur] = useState<string | null>(null);
  const valeur = analyserCentiemes(saisie);

  const appliquer = async (nature: NatureRemise) => {
    setErreur(null);
    try {
      await onAppliquer(nature);
    } catch (e) {
      setErreur(messageErreur(e));
    }
  };

  return (
    <Dialog isOpen onOpenChange={(ouvert) => !ouvert && onFermer()} purpose="form" width={420}>
      <VStack gap={3}>
        <Heading level={2}>{cible.type === 'ticket' ? 'Remise sur le ticket' : 'Remise sur la ligne'}</Heading>
        <HStack gap={2}>
          <Button
            label="Pourcentage"
            variant={type === 'pourcentage' ? 'primary' : 'secondary'}
            aria-pressed={type === 'pourcentage'}
            onClick={() => setType('pourcentage')}
          />
          <Button
            label="Montant"
            variant={type === 'montant' ? 'primary' : 'secondary'}
            aria-pressed={type === 'montant'}
            onClick={() => setType('montant')}
          />
        </HStack>
        <TextInput
          label={type === 'pourcentage' ? 'Remise (%)' : 'Remise (€)'}
          inputMode="decimal"
          value={saisie}
          onChange={setSaisie}
          hasAutoFocus
        />
        <Erreur message={erreur} />
        <HStack gap={2} justify="end">
          <Button label="Supprimer la remise" variant="ghost" clickAction={() => appliquer({type: 'aucune'})} />
          <Button label="Annuler" variant="secondary" onClick={onFermer} />
          <Button
            label="Appliquer"
            variant="primary"
            isDisabled={valeur === null || valeur === 0}
            clickAction={() =>
              valeur === null
                ? Promise.resolve()
                : appliquer(
                    type === 'pourcentage'
                      ? {type: 'pourcentage', pointsDeBase: valeur}
                      : {type: 'montant', centimes: valeur},
                  )
            }
          />
        </HStack>
      </VStack>
    </Dialog>
  );
}
