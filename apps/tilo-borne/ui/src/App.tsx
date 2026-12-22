import {useCallback, useEffect, useMemo, useRef, useState} from 'react';
import {Badge, Banner, Button, Card, Heading, HStack, Text, Theme, VStack} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';

import {ErreurBorne, type ClientBorne} from './api/client';
import type {Carte, Commande, EtatCommande, LigneDemandee, NatureDemande, PanierCalcule, VueBorne} from './api/types';
import {formaterCentimes, formaterQuantite} from './format/montant';

/** Une pièce = 1 000 millièmes (conversion de saisie, aucun calcul de montant). */
const UNE_PIECE = 1000;

const ETATS: Record<EtatCommande, string> = {
  RECUE: 'Reçue',
  PRISE_EN_CHARGE: 'Prise en charge',
  EN_PREPARATION: 'En préparation',
  SERVIE: 'Servie',
  ENCAISSEE: 'Réglée',
  ANNULEE: 'Annulée',
};

function message(e: unknown): string {
  return e instanceof ErreurBorne ? e.message : 'Service momentanément indisponible : appelez le personnel.';
}

/**
 * Borne de commande à table (F-RES-12). Tous les prix et totaux affichés viennent de Rust
 * (tilo-borne, mêmes calculs que le poste : TECH-RES-03). La commande n'est pas une vente :
 * le ticket est remis par la caisse (TECH-RES-01).
 */
export function App({client}: {client: ClientBorne}) {
  return (
    <Theme theme={neutralTheme} mode="light">
      <main className="borne">
        <Borne client={client} />
      </main>
    </Theme>
  );
}

function Borne({client}: {client: ClientBorne}) {
  const [borne, setBorne] = useState<VueBorne | null>(null);
  const [carte, setCarte] = useState<Carte | null>(null);
  const [categorie, setCategorie] = useState<string | null>(null);
  const [quantites, setQuantites] = useState<Record<string, number>>({});
  const [panier, setPanier] = useState<PanierCalcule | null>(null);
  const [commandes, setCommandes] = useState<Commande[]>([]);
  const [erreur, setErreur] = useState<string | null>(null);
  const [fatale, setFatale] = useState<string | null>(null);
  const [info, setInfo] = useState<string | null>(null);
  const [envoi, setEnvoi] = useState(false);
  // Clé d'envoi de chaque panier : gardée jusqu'à une réponse, pour qu'un renvoi après une
  // coupure ne crée pas de seconde commande.
  const cles = useRef(new Map<string, string>());

  useEffect(() => {
    let actif = true;
    (async () => {
      try {
        const [b, c] = await Promise.all([client.borne(), client.carte()]);
        if (!actif) return;
        setBorne(b);
        setCarte(c);
        setCategorie([...c.categories].sort((x, y) => x.ordre - y.ordre)[0]?.code ?? null);
      } catch (e) {
        if (actif) setFatale(message(e));
      }
    })();
    return () => {
      actif = false;
    };
  }, [client]);

  const lireCommandes = useCallback(async () => {
    try {
      setCommandes(await client.commandes());
    } catch {
      // Suivi best effort : une coupure ne bloque pas la prise de commande.
    }
  }, [client]);

  useEffect(() => {
    if (!borne) return;
    void lireCommandes();
    const minuterie = setInterval(() => void lireCommandes(), 10000);
    return () => clearInterval(minuterie);
  }, [borne, lireCommandes]);

  const lignes: LigneDemandee[] = useMemo(
    () =>
      Object.entries(quantites)
        .filter(([, q]) => q > 0)
        .map(([code_article, q]) => ({code_article, quantite_milli: q * UNE_PIECE})),
    [quantites],
  );

  // Panier recalculé par Rust à chaque changement.
  useEffect(() => {
    if (lignes.length === 0) {
      setPanier(null);
      return;
    }
    let actif = true;
    client
      .calculer(lignes)
      .then((p) => {
        if (actif) setPanier(p);
      })
      .catch((e: unknown) => {
        if (actif) setErreur(message(e));
      });
    return () => {
      actif = false;
    };
  }, [client, lignes]);

  const changer = (code: string, delta: number) => {
    setErreur(null);
    setInfo(null);
    setQuantites((q) => ({...q, [code]: Math.max(0, (q[code] ?? 0) + delta)}));
  };

  const commander = async () => {
    setErreur(null);
    setEnvoi(true);
    try {
      const contenu = JSON.stringify(lignes);
      const cle = cles.current.get(contenu) ?? crypto.randomUUID();
      cles.current.set(contenu, cle);
      const c = await client.commander(lignes, cle);
      cles.current.clear();
      setQuantites({});
      setInfo(`Commande n° ${c.numero} envoyée : elle est transmise au personnel.`);
      await lireCommandes();
    } catch (e) {
      setErreur(message(e));
    } finally {
      setEnvoi(false);
    }
  };

  const demander = async (nature: NatureDemande) => {
    setErreur(null);
    try {
      await client.demander(nature);
      setInfo(nature === 'ADDITION' ? "L'addition est demandée : un serveur arrive." : 'Un serveur a été appelé.');
    } catch (e) {
      setErreur(message(e));
    }
  };

  if (fatale) {
    return <Banner status="error" title="Commande à table indisponible" description={fatale} />;
  }
  if (!borne || !carte) {
    return <Text>Chargement de la carte…</Text>;
  }

  const categories = [...carte.categories].sort((x, y) => x.ordre - y.ordre);
  const articles = carte.articles.filter((a) => categorie === null || a.categorie === categorie);

  return (
    <VStack gap={4}>
      <HStack gap={3} align="center">
        <Heading level={1}>Table {borne.table}</Heading>
        <span className="espace" />
        <Text color="secondary">{borne.libelle}</Text>
      </HStack>
      {erreur && <Banner status="error" title="Action impossible" description={erreur} />}
      {info && <Banner status="success" title={info} />}

      <nav className="categories" aria-label="Catégories">
        {categories.map((c) => (
          <Button
            key={c.code}
            label={c.libelle}
            className="tactile"
            variant={c.code === categorie ? 'primary' : 'secondary'}
            clickAction={() => setCategorie(c.code)}
          />
        ))}
      </nav>

      <section aria-label="Carte">
        {articles.map((a) => (
          <div key={a.code} className="article">
            <VStack gap={1}>
              <Text>{a.libelle}</Text>
              <Text color="secondary">
                {a.prix_barre !== null && <span className="prix-barre">{formaterCentimes(a.prix_barre)}</span>}
                {formaterCentimes(a.pu_ttc)}
              </Text>
              {a.prix_par_quantite?.map((p) => (
                <Text key={p.quantite_min_milli} color="secondary">
                  {`${formaterQuantite(p.quantite_min_milli)} pour ${formaterCentimes(p.total_ttc)}`}
                </Text>
              ))}
            </VStack>
            <span className="espace" />
            {(quantites[a.code] ?? 0) > 0 && (
              <>
                <Button
                  label="−"
                  aria-label={`Retirer ${a.libelle}`}
                  className="tactile"
                  variant="secondary"
                  clickAction={() => changer(a.code, -1)}
                />
                <Text aria-label={`Quantité ${a.libelle}`}>{quantites[a.code]}</Text>
              </>
            )}
            <Button
              label="+"
              aria-label={`Ajouter ${a.libelle}`}
              className="tactile"
              variant="primary"
              clickAction={() => changer(a.code, 1)}
            />
          </div>
        ))}
        <Text color="secondary" className="mention">
          {carte.mention_allergenes}
        </Text>
      </section>

      {panier && (
        <Card padding={4}>
          <VStack gap={2}>
            <Heading level={2}>Ma commande</Heading>
            <ul aria-label="Panier">
              {panier.lignes.map((l) => (
                <li key={l.code_article}>
                  {formaterQuantite(l.quantite_milli)} × {l.libelle} — {formaterCentimes(l.total_ttc)}
                </li>
              ))}
            </ul>
            <Text>Total TTC : {formaterCentimes(panier.total_ttc)}</Text>
            <Text color="secondary" className="mention">
              {panier.mention}
            </Text>
            <Button
              label="Envoyer la commande"
              className="tactile"
              variant="primary"
              isDisabled={envoi}
              clickAction={commander}
            />
          </VStack>
        </Card>
      )}

      {commandes.length > 0 && (
        <Card padding={4}>
          <VStack gap={2}>
            <Heading level={2}>Suivi</Heading>
            {commandes.map((c) => (
              <HStack key={c.commande_id} gap={3} align="center">
                <Text>Commande n° {c.numero}</Text>
                <Badge variant={c.etat === 'SERVIE' ? 'purple' : 'neutral'} label={ETATS[c.etat]} />
                <span className="espace" />
                <Text>{formaterCentimes(c.total_ttc)}</Text>
              </HStack>
            ))}
          </VStack>
        </Card>
      )}

      <HStack gap={2}>
        <Button
          label="Appeler un serveur"
          className="tactile"
          variant="secondary"
          clickAction={() => demander('APPEL_SERVEUR')}
        />
        <Button
          label="Demander l'addition"
          className="tactile"
          variant="secondary"
          clickAction={() => demander('ADDITION')}
        />
      </HStack>
      <Text color="secondary" className="mention">
        {borne.mention}
      </Text>
    </VStack>
  );
}
