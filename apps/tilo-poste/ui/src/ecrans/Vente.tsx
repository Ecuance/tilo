import {useEffect, useState} from 'react';
import {Button, Card, Dialog, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {analyserCentiemes, formaterCentimes, formaterQuantite} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {
  LIBELLES_MOTIFS_TIROIR,
  LIBELLES_REGIMES,
  versErreur,
  type ErreurIpc,
  type MotifTiroirDto,
  type RemiseDto,
  type VueGrille,
  type VuePanier,
  type VueTiroir,
} from '../ipc/contrat';

/** Cible d'une remise : ligne du panier (numéro) ou ticket entier. */
type CibleRemise = {type: 'ticket'} | {type: 'ligne'; num: number};

interface Props {
  panier: VuePanier;
  onPanier: (panier: VuePanier) => void;
  onAbandon: () => void;
  onEncaisser: () => void;
}

/**
 * Écran de vente : grille d'articles (référentiel appliqué : catégories, recherche, prix et taux
 * résolus par Rust dans le régime du ticket), régime de consommation, panier, remises. Tous les
 * montants viennent de Rust.
 */
export function Vente({panier, onPanier, onAbandon, onEncaisser}: Props) {
  const client = useClient();
  const [categorie, setCategorie] = useState<string | null>(null);
  const [recherche, setRecherche] = useState('');
  const [grille, setGrille] = useState<VueGrille | null>(null);
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);
  const [remise, setRemise] = useState<CibleRemise | null>(null);
  const [tiroir, setTiroir] = useState(false);
  const [tiroirOuvert, setTiroirOuvert] = useState<VueTiroir | null>(null);

  const vide = panier.lignes.length === 0;
  const regime = panier.regime;

  // Grille filtrée par Rust ; rechargée quand le filtre ou le régime du ticket change.
  useEffect(() => {
    let actif = true;
    client
      .articles(categorie, recherche.trim() || null)
      .then((g) => {
        if (actif) setGrille(g);
      })
      .catch((e: unknown) => {
        if (actif) setErreur(versErreur(e));
      });
    return () => {
      actif = false;
    };
  }, [client, categorie, recherche, regime]);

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
          {(grille?.categories ?? []).map((c) => (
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
        <TextInput label="Rechercher un article" value={recherche} onChange={setRecherche} />
        {panier.regimes.length > 1 && (
          <div className="liste-boutons" role="group" aria-label="Régime de consommation">
            {panier.regimes.map((r) => (
              <Button
                key={r}
                label={LIBELLES_REGIMES[r] ?? r}
                className="tactile"
                variant={regime === r ? 'primary' : 'secondary'}
                aria-pressed={regime === r}
                isDisabled={!vide && regime !== r}
                onClick={() => void executer(() => client.choisirRegime(r))}
              />
            ))}
          </div>
        )}
        <div className="grille-articles">
          {grille && grille.articles.length === 0 && <Text color="secondary">Aucun article ne correspond.</Text>}
          {(grille?.articles ?? []).map((a) => (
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
                        {l.remise_manuelle && (
                          <Button
                            label="Sans remise"
                            size="sm"
                            variant="ghost"
                            aria-label={`Retirer la remise sur ${l.libelle}`}
                            onClick={() => void executer(() => client.retirerRemiseLigne(l.num))}
                          />
                        )}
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
          {panier.remises_ticket.map((r, indice) => (
            <HStack key={`${indice}-${r}`} justify="between" align="center">
              <Text>{r}</Text>
              <Button
                label="Retirer"
                size="sm"
                variant="ghost"
                aria-label={`Retirer la remise ${r}`}
                onClick={() => void executer(() => client.retirerRemiseTicket(indice))}
              />
            </HStack>
          ))}
          {tiroirOuvert && (
            <Text size="sm" color="secondary" role="status">
              Tiroir : ouverture n° {tiroirOuvert.rang_session} de la session tracée au journal
              {tiroirOuvert.commande === 'COMMANDEE' ? '.' : tiroirOuvert.commande === 'ECHEC' ? ` (échec de la commande : ${tiroirOuvert.erreur_commande ?? 'inconnue'}).` : ' (aucun tiroir piloté).'}
            </Text>
          )}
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
            <Button
              label="Ouvrir le tiroir"
              className="tactile"
              variant="secondary"
              isDisabled={panier.mode === 'FORMATION'}
              onClick={() => setTiroir(true)}
            />
            <Button label="Abandonner" className="tactile" variant="destructive" isDisabled={vide} clickAction={abandonner} />
            <Button label="Encaisser" className="tactile" variant="primary" size="lg" isDisabled={vide} onClick={onEncaisser} />
          </div>
        </VStack>
      </Card>

      {tiroir && (
        <DialogueTiroir
          onFermer={() => setTiroir(false)}
          onOuvrir={async (motif, commentaire, responsable) => {
            setTiroirOuvert(await client.ouvrirTiroir(motif, commentaire, responsable));
            setTiroir(false);
          }}
        />
      )}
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

/**
 * Ouverture du tiroir sans vente : motif obligatoire (liste fermée), JET TIROIR_SANS_VENTE scellé
 * avant toute commande physique. Au-delà du seuil de la session, un responsable autorise (D-INA-06).
 */
function DialogueTiroir({
  onFermer,
  onOuvrir,
}: {
  onFermer: () => void;
  onOuvrir: (motif: MotifTiroirDto, commentaire: string | null, responsable: {responsable_id: string; pin: string} | null) => Promise<void>;
}) {
  const [motif, setMotif] = useState<MotifTiroirDto>('MONNAIE');
  const [commentaire, setCommentaire] = useState('');
  const [responsableId, setResponsableId] = useState('');
  const [pin, setPin] = useState('');
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);
  // Les champs responsable apparaissent quand le noyau exige une habilitation supérieure.
  const autorisation = erreur?.code === 'HABILITATION' || erreur?.code === 'AUTHENTIFICATION_REFUSEE' || responsableId !== '';

  const ouvrir = async () => {
    setErreur(null);
    try {
      await onOuvrir(
        motif,
        commentaire.trim() || null,
        responsableId.trim() ? {responsable_id: responsableId.trim(), pin} : null,
      );
    } catch (e) {
      setErreur(versErreur(e));
    }
  };

  return (
    <Dialog isOpen onOpenChange={(ouvert) => !ouvert && onFermer()} purpose="form" width={460}>
      <VStack gap={3}>
        <Heading level={2}>Ouvrir le tiroir sans vente</Heading>
        <div className="liste-boutons" role="group" aria-label="Motif">
          {(Object.keys(LIBELLES_MOTIFS_TIROIR) as MotifTiroirDto[]).map((m) => (
            <Button
              key={m}
              label={LIBELLES_MOTIFS_TIROIR[m] ?? m}
              variant={motif === m ? 'primary' : 'secondary'}
              aria-pressed={motif === m}
              onClick={() => setMotif(m)}
            />
          ))}
        </div>
        <TextInput label="Commentaire" value={commentaire} onChange={setCommentaire} />
        {autorisation && (
          <>
            <TextInput label="Identifiant du responsable" value={responsableId} onChange={setResponsableId} />
            <TextInput label="PIN du responsable" type="password" inputMode="numeric" value={pin} onChange={setPin} />
          </>
        )}
        <Erreur erreur={erreur} />
        <HStack gap={2} justify="end">
          <Button label="Annuler" variant="secondary" onClick={onFermer} />
          <Button label="Ouvrir" variant="primary" clickAction={ouvrir} />
        </HStack>
      </VStack>
    </Dialog>
  );
}
