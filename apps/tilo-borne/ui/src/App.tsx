import {useState} from 'react';
import {Badge, Banner, Button, Card, Heading, HStack, Text, Theme, VStack} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';

import type {ClientBorne} from './api/client';
import type {EtatCommande} from './api/types';
import {formaterCentimes, formaterQuantite} from './format/montant';
import {useBorne} from './useBorne';

const ETATS: Record<EtatCommande, string> = {
  RECUE: 'Reçue',
  PRISE_EN_CHARGE: 'Prise en charge',
  EN_PREPARATION: 'En préparation',
  SERVIE: 'Servie',
  ENCAISSEE: 'Réglée',
  ANNULEE: 'Annulée',
};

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
  const {borne, carte, quantites, panier, aJour, changement, commandes, suiviArrete, ...b} = useBorne(client);
  const [choisie, setChoisie] = useState<string | null>(null);

  if (b.fatale) {
    return <Banner status="error" title="Commande à table indisponible" description={b.fatale} />;
  }
  if (!borne || !carte) {
    return b.attente ? (
      <Banner status="warning" title="Commande à table indisponible" description={`${b.attente} Nouvel essai automatique.`} />
    ) : (
      <Text>Chargement de la carte…</Text>
    );
  }

  const categories = [...carte.categories].sort((x, y) => x.ordre - y.ordre);
  // La catégorie choisie peut disparaître d'une carte relue.
  const categorie = (categories.find((c) => c.code === choisie) ?? categories[0])?.code;
  const articles = carte.articles.filter((a) => categorie === undefined || a.categorie === categorie);

  return (
    <VStack gap={4}>
      <HStack gap={3} align="center">
        <Heading level={1}>Table {borne.table}</Heading>
        <span className="espace" />
        <Text color="secondary">{borne.libelle}</Text>
      </HStack>
      {b.erreur && <Banner status="error" title="À vérifier" description={b.erreur} />}
      {b.info && <Banner status="success" title={b.info} />}

      <nav className="categories" aria-label="Catégories">
        {categories.map((c) => (
          <Button
            key={c.code}
            label={c.libelle}
            className="tactile"
            variant={c.code === categorie ? 'primary' : 'secondary'}
            clickAction={() => setChoisie(c.code)}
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
                  clickAction={() => b.changer(a.code, -1)}
                />
                <Text aria-label={`Quantité ${a.libelle}`}>{quantites[a.code]}</Text>
              </>
            )}
            <Button
              label="+"
              aria-label={`Ajouter ${a.libelle}`}
              className="tactile"
              variant="primary"
              clickAction={() => b.changer(a.code, 1)}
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
            {changement && (
              <div className="changement" role="alert">
                <strong>Le total a changé</strong>
                <span>
                  Ancien total : <s>{formaterCentimes(changement.ancien)}</s>
                </span>
                <span>
                  Nouveau total : <strong>{formaterCentimes(changement.nouveau)}</strong>
                </span>
                <span>Rien n’est envoyé. Envoyez seulement si le nouveau total vous convient.</span>
              </div>
            )}
            <Text>{aJour ? `Total TTC : ${formaterCentimes(panier.total_ttc)}` : 'Calcul du total…'}</Text>
            <Text color="secondary" className="mention">
              {panier.mention}
            </Text>
            <Button
              label="Envoyer la commande"
              className="tactile"
              variant="primary"
              isDisabled={b.envoi || !aJour}
              clickAction={b.commander}
            />
          </VStack>
        </Card>
      )}

      {commandes.length > 0 && (
        <Card padding={4}>
          <VStack gap={2}>
            <Heading level={2}>Suivi</Heading>
            {suiviArrete && (
              <Banner
                status="warning"
                title={`Suivi non actualisé depuis ${suiviArrete.toLocaleTimeString('fr-FR', {hour: '2-digit', minute: '2-digit'})}`}
              />
            )}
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
          clickAction={() => b.demander('APPEL_SERVEUR')}
        />
        <Button
          label="Demander l'addition"
          className="tactile"
          variant="secondary"
          clickAction={() => b.demander('ADDITION')}
        />
      </HStack>
      <Text color="secondary" className="mention">
        {borne.mention}
      </Text>
    </VStack>
  );
}
