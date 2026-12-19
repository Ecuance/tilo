import {useMemo, useState} from 'react';
import {Button, Card, Dialog, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {analyserCentiemes, formaterCentimes, formaterQuantite} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {versErreur, type ErreurIpc, type RemiseDto, type VueArticle, type VuePanier} from '../ipc/contrat';

/** Cible d'une remise : ligne du panier (numéro) ou ticket entier. */
type CibleRemise = {type: 'ticket'} | {type: 'ligne'; num: number};

interface Props {
  articles: VueArticle[];
  panier: VuePanier;
  onPanier: (panier: VuePanier) => void;
  onAbandon: () => void;
  onEncaisser: () => void;
}

/** Écran de vente : grille d'articles, panier, remises. Tous les montants viennent de Rust. */
export function Vente({articles, panier, onPanier, onAbandon, onEncaisser}: Props) {
  const client = useClient();
  const [categorie, setCategorie] = useState<string | null>(null);
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);
  const [remise, setRemise] = useState<CibleRemise | null>(null);

  const categories = useMemo(() => [...new Set(articles.map((a) => a.categorie))], [articles]);
  const visibles = categorie ? articles.filter((a) => a.categorie === categorie) : articles;
  const vide = panier.lignes.length === 0;

  const executer = async (action: () => Promise<VuePanier>) => {
    setErreur(null);
    try {
      onPanier(await action());
    } catch (e) {
      setErreur(versErreur(e));
    }
  };

  const abandonner = async () => {
    setErreur(null);
    try {
      await client.abandonnerPanier('ABANDON_CLIENT');
      onAbandon();
    } catch (e) {
      setErreur(versErreur(e));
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
              key={a.code}
              type="button"
              className="tuile-article"
              aria-label={`Ajouter ${a.libelle}, ${formaterCentimes(a.pu)}`}
              onClick={() => void executer(() => client.ajouterLigne(a.code, 1000))}>
              <span>{a.libelle}</span>
              <span>{formaterCentimes(a.pu)}</span>
            </button>
          ))}
        </div>
      </VStack>

      <Card padding={4}>
        <VStack gap={3}>
          <Heading level={2}>Panier</Heading>
          <Erreur erreur={erreur} onFermer={() => setErreur(null)} />
          {vide ? (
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
                  <tr key={l.num}>
                    <td>
                      {l.libelle}
                      {l.remises.map((r) => (
                        <Text key={r} size="sm" color="secondary" display="block">
                          {r}
                        </Text>
                      ))}
                    </td>
                    <td className="nombre">{formaterQuantite(l.quantite_milli)}</td>
                    <td className="nombre">{formaterCentimes(l.brut)}</td>
                    <td>
                      <HStack gap={1}>
                        <Button
                          label="Remise"
                          size="sm"
                          variant="ghost"
                          aria-label={`Remise sur ${l.libelle}`}
                          onClick={() => setRemise({type: 'ligne', num: l.num})}
                        />
                        <Button
                          label="Retirer"
                          size="sm"
                          variant="ghost"
                          aria-label={`Retirer ${l.libelle}`}
                          onClick={() => void executer(() => client.retirerLigne(l.num, null))}
                        />
                      </HStack>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          {panier.remises_ticket.map((r) => (
            <Text key={r}>{r}</Text>
          ))}
          <HStack justify="between">
            <Text color="secondary">Total HT : {formaterCentimes(panier.totaux.ht)}</Text>
            <Text color="secondary">TVA : {formaterCentimes(panier.totaux.tva)}</Text>
          </HStack>
          <HStack justify="between" align="center">
            <Text>Total TTC</Text>
            <span className="total-principal" aria-live="polite" aria-label="Total à payer">
              {formaterCentimes(panier.totaux.ttc)}
            </span>
          </HStack>
          <div className="liste-boutons">
            <Button label="Remise ticket" className="tactile" isDisabled={vide} onClick={() => setRemise({type: 'ticket'})} />
            <Button label="Abandonner" className="tactile" variant="destructive" isDisabled={vide} clickAction={abandonner} />
            <Button label="Encaisser" className="tactile" variant="primary" size="lg" isDisabled={vide} onClick={onEncaisser} />
          </div>
        </VStack>
      </Card>

      {remise && (
        <DialogueRemise
          cible={remise}
          onFermer={() => setRemise(null)}
          onAppliquer={async (r) => {
            onPanier(remise.type === 'ticket' ? await client.remiseTicket(r) : await client.remiseLigne(remise.num, r));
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
  onAppliquer: (remise: RemiseDto) => Promise<void>;
}) {
  const [type, setType] = useState<'POURCENT' | 'MONTANT'>('POURCENT');
  const [saisie, setSaisie] = useState('');
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);
  const valeur = analyserCentiemes(saisie);

  const appliquer = async (remise: RemiseDto) => {
    setErreur(null);
    try {
      await onAppliquer(remise);
    } catch (e) {
      setErreur(versErreur(e));
    }
  };

  // Libellé imprimé : texte saisi, sans calcul (Rust calcule le montant de la remise).
  const libelle = `Remise ${saisie.trim()}${type === 'POURCENT' ? ' %' : ' €'}`;

  return (
    <Dialog isOpen onOpenChange={(ouvert) => !ouvert && onFermer()} purpose="form" width={420}>
      <VStack gap={3}>
        <Heading level={2}>{cible.type === 'ticket' ? 'Remise sur le ticket' : 'Remise sur la ligne'}</Heading>
        <HStack gap={2}>
          <Button
            label="Pourcentage"
            variant={type === 'POURCENT' ? 'primary' : 'secondary'}
            aria-pressed={type === 'POURCENT'}
            onClick={() => setType('POURCENT')}
          />
          <Button
            label="Montant"
            variant={type === 'MONTANT' ? 'primary' : 'secondary'}
            aria-pressed={type === 'MONTANT'}
            onClick={() => setType('MONTANT')}
          />
        </HStack>
        <TextInput
          label={type === 'POURCENT' ? 'Remise (%)' : 'Remise (€)'}
          inputMode="decimal"
          value={saisie}
          onChange={setSaisie}
          hasAutoFocus
        />
        <Erreur erreur={erreur} />
        <HStack gap={2} justify="end">
          {cible.type === 'ligne' && (
            <Button
              label="Offert"
              variant="ghost"
              clickAction={() => appliquer({type_remise: {type: 'OFFERT'}, libelle: 'Offert', motif: null})}
            />
          )}
          <Button label="Annuler" variant="secondary" onClick={onFermer} />
          <Button
            label="Appliquer"
            variant="primary"
            isDisabled={valeur === null || valeur === 0}
            clickAction={() =>
              valeur === null
                ? Promise.resolve()
                : appliquer({
                    type_remise:
                      type === 'POURCENT' ? {type: 'POURCENT', points_de_base: valeur} : {type: 'MONTANT', centimes: valeur},
                    libelle,
                    motif: null,
                  })
            }
          />
        </HStack>
      </VStack>
    </Dialog>
  );
}
