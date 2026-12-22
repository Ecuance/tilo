import {useState} from 'react';
import {router} from '@inertiajs/react';
import {Banner, Button, Card, Heading, HStack, Text, VStack} from '@astryxdesign/core';

import {Gabarit} from '../composants/Gabarit';
import {TableauJours} from '../composants/TableauJours';
import {TableauTaux} from '../composants/TableauTaux';
import type {VueTableau} from '../types';

/** Tableau de bord : CA par jour et par taux (agrégats du moteur de clôture, en Rust). */
export default function Tableau({du, au, tableau, refus}: {du: string; au: string; tableau: VueTableau | null; refus: string | null}) {
  const [periode, setPeriode] = useState({du, au});
  return (
    <Gabarit titre="Tableau de bord">
      <Heading level={1}>Tableau de bord</Heading>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          router.get('/', periode, {preserveState: true});
        }}>
        <HStack gap={3} align="end" wrap="wrap">
          <label>
            <Text>Du</Text>
            <input type="date" value={periode.du} onChange={(e) => setPeriode({...periode, du: e.currentTarget.value})} />
          </label>
          <label>
            <Text>Au</Text>
            <input type="date" value={periode.au} onChange={(e) => setPeriode({...periode, au: e.currentTarget.value})} />
          </label>
          <Button type="submit" label="Afficher" variant="secondary" />
        </HStack>
      </form>
      {refus && <Banner status="error" title={refus} />}
      {tableau && (
        <>
          <Card padding={4}>
            <VStack gap={2}>
              <Heading level={2}>
                Du {du} au {au}
              </Heading>
              <Text>
                {tableau.nb_tickets} ticket(s) — CA TTC {tableau.ttc} (HT {tableau.ht}, TVA {tableau.tva})
              </Text>
              {tableau.nb_formation > 0 && (
                <Text className="formation">{tableau.nb_formation} ticket(s) de FORMATION exclu(s) des totaux.</Text>
              )}
            </VStack>
          </Card>
          <Heading level={2}>Par taux de TVA</Heading>
          <TableauTaux ventilation={tableau.taux} />
          <Heading level={2}>Par journée</Heading>
          {tableau.jours.length === 0 ? <Text>Aucun ticket sur la période.</Text> : <TableauJours jours={tableau.jours} />}
        </>
      )}
    </Gabarit>
  );
}
