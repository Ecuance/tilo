# ADR 0004 — Stack des interfaces (IHM) et accès aux données

- **Statut** : **accepté (2026-12-19)**. Choix exprimés par l'utilisateur, validés par lui le 2026-12-19, y compris la partie « poste de caisse » (Tauri 2 + React 19 + Astryx). Le PoC du poste n'est plus une condition de la décision : il sert à qualifier le matériel cible et les points listés au § Décision 3. Voir l'historique en fin de document.
- **Décisions du registre concernées** : D-IHM-01, D-IHM-02, D-IHM-03, D-IHM-04, D-STO-16 (D-IHM-05, API caisse ↔ serveur, n'est pas modifiée) ([decisions-ouvertes.md](../decisions-ouvertes.md)) ; D-CAT-15, D-REF-05 (forme des tables de versions).
- **Documents liés** : [etude-stack-ihm.md](../etudes/etude-stack-ihm.md) (révisée par le présent ADR), [modele-stockage.md](../conception/modele-stockage.md), [schema-referentiel.md](../conception/schema-referentiel.md), [schema-catalogue-prix.md](../conception/schema-catalogue-prix.md), [ADR 0001](0001-cryptographie-post-quantique.md), [ADR 0002](0002-allocation-sequences-et-verrous.md), [ADR 0003](0003-diffusion-justification-licences.md).
- **Exigences liées** : CLAUDE.md « Indépendance et licences », règles 1, 2, 8 et 9 ; TECH-STO-01, TECH-NUM-01, TECH-VERS-01 ([obligations-caisse.md](../legal/obligations-caisse.md) § 7).

## Contexte

- L'étude IHM (révision 2 du 2026-12-18) recommandait **Tauri 2 + Leptos** pour le poste, avec **egui** en repli, et **Leptos / axum** pour le back-office et les sites. Les décisions D-IHM-01 et D-IHM-02 attendaient un PoC comparatif.
- L'utilisateur a exprimé le 2026-12-19 d'autres choix pour les couches de présentation : **React 19** et le design system **Astryx** pour toutes les interfaces, et le framework **Laravel Rust** pour le back-office et les sites web.
- Le noyau fiscal existe déjà et ne change pas : `tilo-domain` et `tilo-fiscal` sans I/O, `tilo-store-pg` (persistance PostgreSQL en SQL explicite, migrations `crates/tilo-store-pg/migrations/`), `tilo-api-types`, `apps/tilo-serveur` (axum).
- Faits relevés le 2026-12-19 (pages officielles) :
  - **Laravel Rust** (https://laravel.com/rust) : framework web full-stack en Rust, **licence MIT**, bâti sur **Tokio et axum** ; ORM à colonnes typées vérifiées à la compilation et migrations pour **PostgreSQL, MySQL et SQLite** (SQL seulement) ; **Inertia** intégré (pages React, Vue ou Svelte rendues depuis les handlers Rust, sans API séparée) ; files (base, Redis, SQS), cache (mémoire, base, Redis), authentification, autorisations, WebSockets. Statut **bêta (0.1)** selon l'utilisateur ; numéro de version **[à vérifier]** sur crates.io au moment de l'intégration.
  - **Astryx** (https://github.com/meta/astryx, paquet `@astryxdesign/core`) : design system React, **licence MIT**, **bêta** (« Currently in Beta »), React 19 ou plus, construit avec StyleX, plus de 150 composants accessibles, thème et mode sombre.

## Décision

1. **Noyau fiscal inchangé.** `tilo-domain` et `tilo-fiscal` restent des crates **sans I/O**, sans dépendance d'IHM, de réseau ni de base de données. **Tout calcul fiscal reste en Rust** : prix, TVA, remises, rendu, numérotation, canon, chaînage, signatures, totaux et clôtures. **React n'affiche que** : il ne calcule aucun montant, aucun taux ni aucun total ; il présente les valeurs calculées et signées par Rust et lui transmet des intentions (ajouter une ligne, valider, encaisser).
2. **Back-office et sites web** : **Laravel Rust** (MIT, axum / Tokio) + **Inertia** + **React 19** + **Astryx**. Pour les sites web, les vues sont rendues selon les pages soit par des gabarits **Jinja / htmx** côté serveur (pages publiques légères), soit par **Inertia + React** (pages interactives) (D-IHM-04). Les handlers Laravel Rust appellent les services Rust du serveur (crates `tilo-*`) ; aucune logique fiscale dans les contrôleurs ni dans le JavaScript. Les ventes en ligne restent un « poste virtuel » signé par le serveur (CLAUDE.md, architecture cible).
3. **Poste de caisse (accepté le 2026-12-19)** : **Tauri 2** + **React 19** + **Astryx**, avec un **backend Rust local** (commandes Tauri) qui embarque `tilo-domain` et `tilo-fiscal` et persiste dans **SQLite** (`rusqlite`, WAL, triggers d'interdiction de `UPDATE` / `DELETE`, outbox de synchronisation ; MS § 3.7). Le PoC de qualification doit vérifier : démarrage et réactivité sur le matériel cible, fonctionnement hors ligne, impression ESC/POS et tiroir depuis Rust, mises à jour signées (D-IHM-06). Les écrans React reçoivent des modèles d'affichage déjà calculés.
4. **Persistance fiscale en SQL explicite** : `sqlx` côté serveur (`tilo-store-pg`, déjà en place), `rusqlite` côté poste. **Aucun ORM** n'écrit dans les schémas fiscaux : l'ordre des requêtes, les verrous (`SELECT … FOR UPDATE`, ADR 0002), les rôles et les triggers d'ajout seul doivent rester lisibles et auditables par le certificateur.
5. **Référentiel et données de gestion** (catalogue, prix, paramètres, clients, schéma `metier`) : par l'**ORM de Laravel Rust** ou par `sqlx`, au choix par module, à condition de respecter le gabarit des tables de versions (insertion seule de nouvelles versions, `installer_version()`, JET `PARAM_*` ; REF § 5, CAT § 5). Toute écriture qui exige un JET ou une double validation passe par un service Rust commun, pas par un modèle ORM direct.
6. **Base de données** : **PostgreSQL 18**. **JSONB** pour les données souples (colonnes `extensions`, `details` de JET, paramètres), jamais pour une valeur fiscale qui doit être contrainte (colonnes typées + CHECK, D-REF-05 a, D-CAT-15 a). Extension **`btree_gist`** requise (contraintes d'exclusion des séries datées, CAT § 5.1).
7. **Cache, sessions et files** : **Valkey** (licence BSD-3-Clause), via les pilotes Redis de Laravel Rust (compatibilité protocolaire **[à vérifier]** à l'intégration). Valkey ne contient **aucune donnée fiscale** et n'est jamais une source de vérité ; sa perte n'a aucun effet sur la preuve.
8. **Écartés** :
   - **Toasty** (ORM Rust) : doublon de l'ORM de Laravel Rust, et pas de `SELECT … FOR UPDATE` documenté, alors que l'ADR 0002 en dépend ;
   - **DynamoDB** : service propriétaire AWS (contraire à l'indépendance) ; de même, le pilote SQS des files de Laravel Rust et l'offre Laravel Cloud ne sont pas utilisés ;
   - **pgrust** : pas d'extensions PostgreSQL, or `btree_gist` est requise ;
   - **Slint** : licence commerciale ou licence royalty-free excluant les terminaux de point de vente (déjà exclu par l'étude IHM § 0) ;
   - **Leptos** et **egui** pour le poste ne sont plus la cible ; egui reste le repli si le PoC Tauri + React échoue ou si D-IHM-02 refuse WebView2.
9. **Contrôle des licences npm** : les dépendances JavaScript (React, Astryx, Inertia, Vite, etc.) sont soumises à la même politique que `cargo-deny` : liste d'autorisations identique à `deny.toml` (MIT, Apache-2.0, BSD, ISC, Zlib, MPL-2.0, CC0…), copyleft signalé et bloqué, contrôle **bloquant en CI** avec un outil open source de vérification des licences du graphe npm (outil à choisir), fichier de verrouillage versionné et audit des vulnérabilités.

## Conséquences

- **Licences** : Laravel Rust, React, Astryx et Valkey sont sous licences permissives (MIT, BSD) et compatibles avec l'ADR 0003. Le code de présentation et le back-office sont **propriétaires** ; `tilo-fiscal` et `tilo-verify` (Apache-2.0 OR MIT) ne doivent **jamais** dépendre de Laravel Rust, de Tauri ni d'aucune crate propriétaire.
- **Risque de maturité** : Laravel Rust et Astryx sont en **bêta**. Mesures : versions figées (`Cargo.lock`, lockfile npm), aucune dépendance de `tilo-domain` / `tilo-fiscal` / `tilo-store-pg` envers eux, couche d'adaptation fine pour pouvoir revenir à axum + `sqlx` seuls, réévaluation avant la mise en production (lot 3).
- **Runtime web du poste** : Tauri utilise **WebView2** sous Windows (runtime Microsoft gratuit mais propriétaire) et WebKitGTK (LGPL, liaison dynamique) sous Linux. **D-IHM-02 tranchée le 2026-12-19 (option a)** : ces deux moteurs sont acceptés comme **composants du système d'exploitation**, exception consignée à la politique d'indépendance (ni licence payante, ni brique de caisse ; non embarqués dans nos binaires).
- **Typage partagé** : les types échangés avec React sont générés depuis Rust (`tilo-api-types`) pour éviter toute double définition des montants ; les montants circulent en centimes entiers (chaînes ou entiers JSON), jamais en nombres flottants JavaScript.
- **Accessibilité** : Astryx annonce des composants accessibles ; la conformité RGAA / EAA reste à vérifier (D-FON-10).
- **Registre** : D-IHM-01 (toolkit du poste), D-IHM-02 (WebView2 / WebKitGTK), D-IHM-03 (back-office) et D-IHM-04 (sites) passent en « tranchée » le 2026-12-19 avec renvoi à cet ADR. Restent ouvertes : D-IHM-05 (API caisse ↔ serveur), D-IHM-06 (signature des mises à jour : l'updater Tauri utilise minisign / Ed25519, interdit seul par l'ADR 0001) et D-STO-16 (OS des postes).
- **Justification fiscale** : ce choix ne touche pas les 4 critères (inaltérabilité, sécurisation, conservation, archivage) tant que le point 1 est respecté ; le périmètre fiscal déclaré au certificateur (LNE exig. 20) reste celui des crates Rust.

## Historique

| Date | Statut | Modification |
|---|---|---|
| 2026-12-19 | proposé | Rédaction à partir des choix exprimés par l'utilisateur ; partie « poste de caisse » en recommandation à confirmer par PoC |
| 2026-12-19 | **accepté** | Validation par l'utilisateur, y compris la partie poste (Tauri 2 + React 19 + Astryx). Registre : D-IHM-01, D-IHM-02 (a), D-IHM-03 et D-IHM-04 tranchées ; précision des vues des sites (Jinja / htmx ou Inertia React selon les pages) ; D-IHM-05 et D-IHM-06 restent ouvertes |
