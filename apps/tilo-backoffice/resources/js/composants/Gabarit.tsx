import {useState, type ReactNode} from 'react';
import {Head, Link, usePage} from '@inertiajs/react';
import {Banner, Button, HStack, Text, Theme, VStack} from '@astryxdesign/core';
import {neutralTheme} from '@astryxdesign/theme-neutral/built';

import type {Partage} from '../types';
import {BandeauSecondFacteur} from './SecondFacteur';

/** Liens de navigation ; `droit` : droit du référentiel exigé pour voir le lien. */
const LIENS: {href: string; libelle: string; droit?: string}[] = [
  {href: '/', libelle: 'Tableau de bord', droit: 'LECTURE_FISCALE'},
  {href: '/catalogue', libelle: 'Catalogue'},
  {href: '/cuisine', libelle: 'Cuisine', droit: 'CATALOGUE_GERER'},
  {href: '/site/commandes', libelle: 'Commandes du site', droit: 'LECTURE_FISCALE'},
  {href: '/site/reglages', libelle: 'Réglages du site', droit: 'CATALOGUE_GERER'},
  {href: '/tickets', libelle: 'Tickets', droit: 'LECTURE_FISCALE'},
  {href: '/factures', libelle: 'Factures', droit: 'LECTURE_FISCALE'},
  {href: '/clotures', libelle: 'Clôtures', droit: 'LECTURE_FISCALE'},
  {href: '/journal', libelle: 'Journal (JET)', droit: 'LECTURE_FISCALE'},
  {href: '/synchronisation', libelle: 'Synchronisation', droit: 'LECTURE_FISCALE'},
  {href: '/archives', libelle: 'Archives', droit: 'LECTURE_FISCALE'},
  {href: '/exports', libelle: 'Exports de contrôle', droit: 'EXPORT_CONTROLE'},
];

/** Gabarit commun : navigation, compte connecté, messages flash. */
export function Gabarit({titre, children}: {titre: string; children: ReactNode}) {
  const page = usePage<Partage>();
  const compte = page.props.auth.compte;
  const flash = page.flash as Record<string, unknown>;
  const actif = page.url.split('?')[0] ?? '/';
  const droits = page.props.auth.droits ?? [];
  const [menu, setMenu] = useState(false);
  const liens = LIENS.filter((l) => !l.droit || droits.includes(l.droit));
  return (
    <Theme theme={neutralTheme} mode="light">
      <Head title={titre} />
      <div className="gabarit">
        <nav className="navigation" aria-label="Navigation principale">
          <div className="navigation-tete">
            <Text weight="bold">Tilo back-office</Text>
            <button type="button" className="menu-bouton" aria-expanded={menu} aria-controls="menu" onClick={() => setMenu(!menu)}>
              Menu
            </button>
          </div>
          <div id="menu" className={menu ? 'menu menu-ouvert' : 'menu'}>
            {liens.map((l) => (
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
          </div>
        </nav>
        <main className="contenu">
          <VStack gap={4}>
            {typeof flash?.succes === 'string' && <Banner status="success" title={flash.succes} />}
            {typeof flash?.erreur === 'string' && <Banner status="error" title={flash.erreur} />}
            {actif !== '/compte/securite' && <BandeauSecondFacteur />}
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
    <HStack gap={2} wrap="wrap">
      <Text>
        Page {page} / {pages} — {total} enregistrement(s)
      </Text>
      {page > 1 && <Button label="Précédente" variant="secondary" href={`${base}page=${page - 1}`} as={Link} />}
      {page < pages && <Button label="Suivante" variant="secondary" href={`${base}page=${page + 1}`} as={Link} />}
    </HStack>
  );
}
