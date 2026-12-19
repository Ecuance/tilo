import {useState} from 'react';
import {router, useForm} from '@inertiajs/react';
import {Banner, Button, Card, Heading, Text, TextInput, Theme, VStack} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';

import {authentifier, webauthnDisponible} from '../webauthn';

interface Props {
  options: Record<string, unknown>;
  identifiant: string;
}

/** Second facteur à la connexion (D-REF-06) : clé de sécurité ES384 ou ES256, ou code de secours. */
export default function SecondFacteur({options, identifiant}: Props) {
  const [erreur, setErreur] = useState<string | null>(null);
  const [enCours, setEnCours] = useState(false);
  const secours = useForm({code: ''});
  const disponible = webauthnDisponible();

  async function utiliserCle() {
    setErreur(null);
    setEnCours(true);
    try {
      const reponse = await authentifier(options);
      router.post('/connexion/second-facteur', {reponse}, {onError: (e) => setErreur(e.reponse ?? 'Refus.')});
    } catch (e) {
      setErreur(e instanceof Error ? e.message : 'Clé indisponible.');
    } finally {
      setEnCours(false);
    }
  }

  return (
    <Theme theme={neutralTheme} mode="light">
      <VStack align="center" padding={8}>
        <Card padding={6} maxWidth={460}>
          <VStack gap={4}>
            <Heading level={1}>Second facteur</Heading>
            <Text color="secondary">Compte {identifiant} : présentez votre clé de sécurité.</Text>
            {!disponible && (
              <Banner status="warning" title="Navigateur non compatible" description="Utilisez un navigateur récent ou un code de secours." />
            )}
            {erreur && <Banner status="error" title={erreur} />}
            <Button label="Utiliser ma clé de sécurité" variant="primary" onClick={() => void utiliserCle()} isLoading={enCours} isDisabled={!disponible} />
            <form
              onSubmit={(e) => {
                e.preventDefault();
                secours.post('/connexion/secours', {onFinish: () => secours.setData('code', '')});
              }}>
              <VStack gap={2}>
                <TextInput
                  label="Code de secours"
                  value={secours.data.code}
                  onChange={(v) => secours.setData('code', v)}
                  autoComplete="one-time-code"
                  status={secours.errors.code ? {type: 'error', message: secours.errors.code} : undefined}
                />
                <Button type="submit" label="Utiliser un code de secours" variant="secondary" isLoading={secours.processing} />
              </VStack>
            </form>
          </VStack>
        </Card>
      </VStack>
    </Theme>
  );
}
