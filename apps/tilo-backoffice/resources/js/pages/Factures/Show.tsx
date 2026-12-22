import {Badge, Banner, Card, Heading, HStack, Text, VStack} from '@astryxdesign/core';

import {Gabarit} from '../../composants/Gabarit';
import type {VueFacture} from '../../types';

/** Détail d'une facture scellée (lecture seule) ; XML CII EN 16931 et PDF téléchargeables. */
export default function Show({detail}: {detail: VueFacture}) {
  const avoir = detail.nature === 'AVOIR';
  return (
    <Gabarit titre={`${avoir ? 'Avoir' : 'Facture'} ${detail.numero}`}>
      <HStack gap={3}>
        <Heading level={1}>
          {avoir ? 'Avoir' : 'Facture'} {detail.numero}
        </Heading>
        <Badge label={`Cadre ${detail.cadre}`} />
        {detail.annulee_par && <Badge label={`Annulée par ${detail.annulee_par}`} variant="error" />}
      </HStack>
      <Card padding={4}>
        <VStack gap={1}>
          <Text>Émise le {detail.date_emission} — {detail.categorie}</Text>
          <Text>Vendeur : {detail.vendeur}</Text>
          <Text>Client : {detail.client}</Text>
          <Text>Tickets : {detail.tickets.join(' ; ')}</Text>
          {detail.origine && <Text>Facture d'origine : {detail.origine}</Text>}
          {detail.motif && <Text>Motif : {detail.motif}</Text>}
        </VStack>
      </Card>
      <table className="tableau">
        <caption className="sr-only">Lignes</caption>
        <thead>
          <tr>
            <th scope="col">Désignation</th>
            <th scope="col" className="nombre">Quantité</th>
            <th scope="col" className="nombre">Taux</th>
            <th scope="col" className="nombre">HT</th>
            <th scope="col" className="nombre">TTC</th>
          </tr>
        </thead>
        <tbody>
          {detail.lignes.map((l) => (
            <tr key={l.num}>
              <td>{l.libelle}</td>
              <td className="nombre">{l.quantite}</td>
              <td className="nombre">{l.taux}</td>
              <td className="nombre">{l.ht}</td>
              <td className="nombre">{l.ttc}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <table className="tableau">
        <caption className="sr-only">Ventilation de la TVA</caption>
        <thead>
          <tr>
            <th scope="col">Taux</th>
            <th scope="col" className="nombre">HT</th>
            <th scope="col" className="nombre">TVA</th>
            <th scope="col" className="nombre">TTC</th>
          </tr>
        </thead>
        <tbody>
          {detail.tva.map(([t, ht, tva, ttc]) => (
            <tr key={t}>
              <td>{t}</td>
              <td className="nombre">{ht}</td>
              <td className="nombre">{tva}</td>
              <td className="nombre">{ttc}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <Text weight="bold">
        Total TTC {detail.total_ttc} (HT {detail.total_ht}, TVA {detail.total_tva}) — déjà réglé en caisse
      </Text>
      {detail.avertissements.length > 0 && (
        <Banner status="warning" title={`Écarts EN 16931 signalés : ${detail.avertissements.join(' ; ')}`} />
      )}
      <HStack gap={3}>
        <a href={`/factures/${detail.numero}/xml`}>XML CII (EN 16931)</a>
        <a href={`/factures/${detail.numero}/pdf`}>PDF</a>
      </HStack>
      <Text size="sm" color="secondary">
        Auteur : {detail.auteur} — empreinte SHA-512 <span className="empreinte">{detail.empreinte}</span>
      </Text>
    </Gabarit>
  );
}
