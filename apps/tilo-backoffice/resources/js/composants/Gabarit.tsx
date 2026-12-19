import type {ReactNode} from 'react';
import {Head, Link, usePage} from '@inertiajs/react';
import {Banner, Button, HStack, Text, Theme, VStack} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';

import type {Partage} from '../types';

const LIENS = [
  {href: '/', libelle: 'Tableau de bord'},
  {href: '/catalogue', libelle: 'Catalogue'},
  {href: '/tickets', libelle: 'Tickets'},
  {href: '/clotures', libelle: 'Clôtures'},
  {href: '/journal', libelle: 'Journal (JET)'},
];

/** Gabarit commun : navigation, compte connecté, messages flash. */
export function Gabarit({titre, children}: {titre: string; children: ReactNode}) {
  const page = usePage<Partage>();
  const compte = page.props.auth.compte;
  const flash = page.flash as Record<string, unknown>;
  const actif = page.url.split('?')[0] ?? '/';
  return (
    <Theme theme={neutralTheme} mode="light">
      <Head title={titre} />
      <div className="gabarit">
        <nav className="navigation" aria-label="Navigation principale">
          <Text weight="bold">Tilo back-office</Text>
          {LIENS.map((l) => (
            <Link
              key={l.href}
              href={l.href}
              aria-current={(l.href === '/' ? actif === '/' : actif.startsWith(l.href)) ? 'page' : undefined}>
              {l.libelle}
            </Link>
          ))}
          {compte && (
            <VStack gap={2}>
              <Text size="sm" color="secondary">
                {compte.nom} ({compte.role})
              </Text>
              <Link href="/compte/securite">Sécurité du compte</Link>
              <Link href="/deconnexion" method="post" as="button">
                Se déconnecter
              </Link>
            </VStack>
          )}
        </nav>
        <main className="contenu">
          <VStack gap={4}>
            {typeof flash?.succes === 'string' && <Banner status="success" title={flash.succes} />}
            {typeof flash?.erreur === 'string' && <Banner status="error" title={flash.erreur} />}
            {children}
          </VStack>
        </main>
      </div>
    </Theme>
  );
}

/** Pagination simple d'une liste du registre. */
export function PaginationListe({page, total, parPage, base}: {page: number; total: number; parPage: number; base: string}) {
  const pages = Math.max(1, Math.ceil(total / parPage));
  return (
    <HStack gap={2}>
      <Text>
        Page {page} / {pages} — {total} enregistrement(s)
      </Text>
      {page > 1 && <Button label="Précédente" variant="secondary" href={`${base}page=${page - 1}`} as={Link} />}
      {page < pages && <Button label="Suivante" variant="secondary" href={`${base}page=${page + 1}`} as={Link} />}
    </HStack>
  );
}
