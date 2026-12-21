import {useState} from 'react';
import {useForm} from '@inertiajs/react';
import {Button, Card, CheckboxInput, Heading, Text, TextInput, Theme, VStack} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';

/** Connexion au back-office (mot de passe vérifié en Argon2id par Rust). */
export default function Connexion() {
  const {data, setData, post, processing, errors} = useForm({identifiant: '', mot_de_passe: ''});
  const erreur = errors.identifiant ?? errors.mot_de_passe;
  const [afficher, setAfficher] = useState(false);
  return (
    <Theme theme={neutralTheme} mode="light">
      <VStack align="center" padding={8}>
        <Card padding={6} maxWidth={420}>
          <form
            onSubmit={(e) => {
              e.preventDefault();
              post('/connexion', {onFinish: () => setData('mot_de_passe', '')});
            }}>
            <VStack gap={4}>
              <Heading level={1}>Tilo back-office</Heading>
              <Text color="secondary">Connectez-vous avec votre compte personnel.</Text>
              <TextInput
                label="Identifiant"
                value={data.identifiant}
                onChange={(v) => setData('identifiant', v)}
                autoComplete="username"
                hasAutoFocus
                status={errors.identifiant ? {type: 'error', message: errors.identifiant} : undefined}
              />
              <TextInput
                label="Mot de passe"
                type={afficher ? 'text' : 'password'}
                value={data.mot_de_passe}
                onChange={(v) => setData('mot_de_passe', v)}
                autoComplete="current-password"
              />
              <CheckboxInput label="Afficher le mot de passe" value={afficher} onChange={setAfficher} />
              <Button type="submit" label="Se connecter" variant="primary" isLoading={processing} />
              {erreur && !errors.identifiant && <Text color="secondary">{erreur}</Text>}
            </VStack>
          </form>
        </Card>
      </VStack>
    </Theme>
  );
}
