# Étude technique : stacks IHM possibles en Rust pour le logiciel de caisse (révision 2 : 100 % open source et indépendante)

> **Révision 2026-12-19 — voir l'[ADR 0004](../adr/0004-stack-ihm-et-acces-donnees.md) (accepté le 2026-12-19)** : les choix de l'utilisateur **remplacent** les recommandations de cette étude sur les couches de présentation. Back-office et sites web : **Laravel Rust** (MIT, axum / Tokio, Inertia) + **React 19** + **Astryx** ; poste de caisse : **Tauri 2 + React + Astryx** avec backend Rust local SQLite (**accepté** le 2026-12-19 ; PoC de qualification sur le matériel cible) au lieu de Tauri + Leptos / egui ; persistance fiscale en SQL explicite (`sqlx`, `rusqlite`) ; PostgreSQL 18 + JSONB ; Valkey pour cache, sessions et files ; tout calcul fiscal reste en Rust. Le reste de l'étude (périphériques, exigences d'indépendance, `cargo-deny`, risques WebView2) reste valable. **Registre** : D-IHM-01, D-IHM-02 (a : WebView2 et WebKitGTK acceptés comme composants du système, exception consignée), D-IHM-03 (Laravel Rust + React + Astryx) et D-IHM-04 (Laravel Rust, vues Jinja / htmx ou Inertia React selon les pages) sont tranchées ; D-IHM-05 et D-IHM-06 (l'updater Tauri utilise minisign / Ed25519, interdit seul par l'ADR 0001) restent ouvertes. Les recommandations Leptos / egui / Loco.rs / askama des § 2.4, § 6 et § 13 sont donc historiques.

> **Révision 2026-12-18** : les mentions de `ed25519-dalek` / Ed25519 (signature dans `tilo-fiscal`, vérification des mises à jour) sont **remplacées** par l'[ADR 0001](../adr/0001-cryptographie-post-quantique.md) : SHA-512, double signature ML-DSA-87 + ECDSA P-384, mises à jour signées en ML-DSA-87 (ou LMS) en plus du mécanisme Tauri. Voir la décision D-IHM-06 dans [decisions-ouvertes.md](../decisions-ouvertes.md).

> Projet : logiciel de caisse enregistreuse conforme art. 286, I-3° bis du CGI (BOI-TVA-DECLA-30-10-30) / NF525
> Date : 2026-12-18. Révision 2, qui remplace intégralement la révision 1.
> Périmètre : IHM poste de caisse, périphériques, back-office, sites web, frameworks full-stack, partage de code, tests/CI/packaging.
> Méthode : versions et **licences relevées via l'API crates.io** (champ `license` de la dernière version stable, consultée le 2026-12-18). État des projets vérifié par recherches web (sources en fin de document). Ce qui n'est pas confirmé est marqué **[à vérifier]**.

---

## 0. Exigences d'indépendance (nouvelles par rapport à la révision 1)

| Exigence | Traduction concrète |
|---|---|
| **Aucune licence commerciale** | Exclusion de toute brique payante ou sous licence propriétaire. **Slint est exclu** : sa licence commerciale n'est pas acceptable, et sa licence royalty-free exclut les terminaux de point de vente (voir 2.3) |
| **Aucune brique déjà codée pour la caisse** | Exclusion des logiciels de caisse existants, middlewares de caisse, SDK POS/TPE propriétaires (Nepting, etc.), SDK PSP propriétaires embarqués dans le poste. Le métier caisse (ventes, TVA, JET, clôtures, tickets) est **entièrement développé en interne** |
| **Seulement des briques open source génériques** | Licences **permissives** de préférence : MIT, Apache-2.0, BSD, ISC, Zlib, Unicode, Unlicense. **MPL-2.0** est tolérée (copyleft faible, limité au fichier, sans effet sur notre code tant qu'on ne modifie pas ses fichiers). **GPL/LGPL/AGPL** sont signalées et exclues des dépendances liées au binaire |
| **Périphériques et TPE** | Implémentation maison sur protocoles documentés ou standards (ESC/POS, série RS-232, HID, USB, TCP). Aucun SDK constructeur |
| **Contrôle automatique** | Politique `cargo-deny` bloquante en CI (section 9) |

**Conséquence sur le copyleft (GPL)** : pour une bibliothèque liée statiquement à un binaire Rust (cas général), la GPLv3 impose de distribuer **tout le produit sous GPLv3** avec ses sources. Ainsi, Slint sous GPLv3 obligerait à publier le logiciel de caisse sous GPL. C'est incompatible avec la politique retenue, sauf décision explicite de publier le produit en open source GPL. La **LGPL** (GTK, WebKitGTK) est acceptable seulement en **liaison dynamique** avec une bibliothèque système non modifiée, et doit rester signalée.

**Composants système non Rust (à connaître)** :
- **WebView2** (Windows, utilisé par Tauri/wry) : runtime **propriétaire Microsoft**, gratuit et redistribuable, livré avec Windows 10/11. Ce n'est ni une licence commerciale payante ni une brique caisse, mais ce n'est pas de l'open source. Si l'indépendance doit être absolue sous Windows, l'alternative sans webview (egui) s'impose (voir 2.4).
- **WebKitGTK** (Linux) : LGPL-2.1+, liaison dynamique, acceptable.
- **Android System WebView** : Chromium (BSD-3), distribué par Google avec l'OS.
- **SQLite** : domaine public.

---

## 1. Contraintes légales qui touchent l'IHM (rappel)

1. **Aucune suppression ni modification destructive** : annulation, retour et correction passent par écriture inverse ou complémentaire (ticket d'annulation, avoir), toujours tracée.
2. **Mode école / formation** séparé visuellement (bandeau, couleur, mention « FORMATION » sur ticket) et techniquement (journal séparé, aucun mélange des totaux).
3. **Clôtures** journalières, mensuelles et annuelles, déclenchées depuis l'IHM et exécutées par le cœur fiscal. Affichage des grands totaux et totaux perpétuels.
4. **Version logicielle tracée dans le JET.** Un certificat ou une attestation couvre une version majeure (BOFiP §330 selon sources secondaires, **[à vérifier]** sur la version en vigueur). Les mises à jour doivent donc être signées et maîtrisées.
5. **Hors-ligne** : le poste produit localement des enregistrements chaînés et signés, synchronisés sans réécriture.
6. **Ticket** : mentions obligatoires. Les duplicatas sont marqués et tracés.

Principe d'architecture conservé : **l'IHM ne détient jamais la vérité fiscale.** Le JET, le chaînage, la signature, les totaux et les clôtures vivent dans des crates Rust internes (`tilo-domain`, `tilo-fiscal`) sans dépendance IHM ni réseau. L'IHM est remplaçable sans toucher au périmètre certifié.

---

## 2. Module A : IHM poste de caisse (panorama complet)

### 2.1 Panorama des toolkits IHM Rust (versions et licences crates.io au 2026-12-18)

| Toolkit | Version | Licence (crates.io) | Rendu | Dernière publication | Statut / remarques | Éligible ? |
|---|---|---|---|---|---|---|
| **Tauri 2** (+ wry, tao) | 2.13.1 (wry 0.58.2, tao 0.38.0) | Apache-2.0 OR MIT (tao : Apache-2.0) | Webview système | 2026-12-13 | Stable depuis oct. 2024, très actif. Desktop + Android/iOS. Webview système (voir §0) | **Oui** |
| **Leptos** (frontend dans Tauri ou web) | 0.8.23 (0.9.0-rc2) | MIT | DOM (WASM) | 2026-12-04 | Réactivité fine, SSR, islands | **Oui** |
| **Dioxus 0.7** (webview / mobile) | 0.7.10 | MIT OR Apache-2.0 | Webview ou natif | 2026-11-27 | Hot-patching, fullstack. 0.8 en alpha | **Oui** |
| **Dioxus Native / Blitz** | 0.7.10 / blitz 0.2.1 | MIT OR Apache-2.0 | HTML/CSS sur GPU (WGPU + Vello), sans webview | 2026-12-17 | Jeune, peu utilisé (≈900 téléchargements récents pour blitz) | Oui, mais immature |
| **egui / eframe** | 0.38.1 | MIT OR Apache-2.0 | Immédiat, GPU (wgpu/glow) | 2026-12-15 | Très actif, AccessKit par défaut. Pas de webview : 100 % Rust + pilotes GPU | **Oui** |
| **Iced** | 0.14.0 | MIT | Retenu, GPU (wgpu) / logiciel | 2025-12-07 | 0.15 non publiée. **Pas d'accessibilité** en 0.14. Tactile minimal | Oui, déconseillé |
| **Freya** | 0.5.4 | MIT (Skia : BSD-3, via skia-safe MIT) | Skia | 2026-12-13 | Réécriture 0.4 (juil. 2026) sans Dioxus, support Android. Bus factor faible | Oui, en veille |
| **Xilem** | 0.5.0 | Apache-2.0 | Vello | 2026-12-03 | Expérimental (Linebender) | Veille |
| **Makepad** | 1.0.0 | MIT OR Apache-2.0 | GPU, DSL live | 2025-05-13 | Aucune release crates.io depuis 19 mois | Non (risque d'abandon) |
| **Floem** | 0.2.0 | MIT | Vello/wgpu | 2024-11-14 | Inactif sur crates.io | Non |
| **gtk4-rs** (+ Relm4) | 0.11.5 (relm4 0.11.0) | MIT (liaisons). **GTK lui-même : LGPL-2.1+** | GTK natif | 2026-09-20 | Mûr sous Linux, lourd sous Windows, pas de mobile | Possible avec réserve LGPL (liaison dynamique) |
| **Slint** | 1.19.1 | GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0 | Natif, léger | 2026-11-24 | Techniquement excellent pour le tactile et le matériel modeste | **Exclu** (voir 2.3) |

### 2.2 Matrice comparative des candidats éligibles (note de 1 à 5)

| Critère | Tauri 2 + Leptos | Tauri 2 + Dioxus | egui / eframe | Dioxus Native | Freya | Iced | gtk4-rs |
|---|---|---|---|---|---|---|---|
| Tactile (grandes cibles, gestes, clavier virtuel) | 5 | 5 | 3 (thème tactile à construire) | 3 | 3 | 2 | 4 |
| Accessibilité | 5 (a11y navigateur) | 5 | 4 (AccessKit) | 2 **[à vérifier]** | 2 **[à vérifier]** | 1 | 4 |
| Performance sur matériel modeste | 3 (WebView2 correct, WebKitGTK problématique) | 3 | 4 | 4 | 4 | 4 | 4 |
| Android / iOS | 4 | 4 | 3 | 2 | 3 (Android) | 2 | 0 |
| Kiosque, multi-écran (afficheur client) | 5 | 4 | 4 | 3 | 3 | 4 | 4 |
| Packaging + MAJ signées intégrés | 5 | 4 | 3 (cargo-packager / cargo-dist) | 3 | 3 | 3 | 3 |
| Indépendance (100 % OSS, aucun runtime propriétaire) | 4 (WebView2 propriétaire sous Windows) | 4 | **5** | 5 | 5 | 5 | 4 (LGPL) |
| Maturité / écosystème | 5 | 4 | 5 | 2 | 2 | 3 | 4 |
| Partage d'UI avec le back-office web | 5 | 5 | 2 (egui web possible, mais pas de SSR/SEO) | 3 | 1 | 1 | 1 |
| **Total /45** | **41** | **38** | **33** | **27** | **26** | **25** | **28** |

### 2.3 Pourquoi Slint est exclu

- **Licence commerciale** (LicenseRef-Slint-Software-3.0) : exclue par principe.
- **Royalty-free 2.0** : réservée aux applications desktop, mobile et web, avec attribution obligatoire (widget `AboutSlint` ou badge). Elle **interdit les systèmes embarqués**, et la FAQ Slint cite explicitement *« a point-of-sale terminal »* comme système embarqué. Une caisse en relève donc probablement, d'où une insécurité juridique.
- **GPLv3** : imposerait de publier tout le logiciel de caisse sous GPLv3 (voir §0).

### 2.4 Recommandation pour le poste de caisse

**Choix principal : Tauri 2 + Leptos 0.8 (CSR/WASM) + cœur Rust natif.** Toutes les briques sont MIT ou Apache-2.0.
- Le processus Rust de Tauri héberge `tilo-fiscal`, SQLite (`rusqlite`, MIT), les pilotes de périphériques maison et le client TPE maison. La webview ne fait qu'afficher et appeler des commandes Tauri typées (IPC).
- Leptos est aussi utilisé pour le back-office : bibliothèque de composants partagée `ui-kit` et structs serde partagées sans TypeScript.
- Tactile, accessibilité et rendu typographique viennent du moteur web. Le kiosque est simple (plein écran, toujours au premier plan). Une deuxième fenêtre sert d'afficheur client.
- Mises à jour : `tauri-plugin-updater` (Apache-2.0 OR MIT), dont la **signature est obligatoire et ne peut pas être désactivée**.
- Réserve d'indépendance : sous Windows, WebView2 est un runtime Microsoft propriétaire (gratuit, composant de l'OS). Sous Linux, WebKitGTK (LGPL) est fragile en performance. On cible donc Windows et Android en priorité, avec du matériel Linux qualifié.

**Alternative : egui / eframe 0.38 (MIT OR Apache-2.0)**, 100 % Rust, sans aucun webview.
- Rendu GPU par wgpu (MIT OR Apache-2.0), fenêtre winit (Apache-2.0), accessibilité AccessKit (MIT OR Apache-2.0).
- Aucune dépendance à un runtime propriétaire : c'est l'option **la plus indépendante**. Elle est très stable et très active, et ses performances sont bonnes sur matériel modeste.
- Coûts : thème et composants tactiles à construire en interne (pavé numérique, boutons larges, défilement inertiel), pas de partage d'UI avec le web, packaging et MAJ signées à outiller (`cargo-packager` + vérification de signature `ed25519-dalek` maison).
- Grâce à l'architecture « cœur fiscal séparé », la bascule de Tauri vers egui ne touche que la couche `apps/pos-*`.

**Écartés ou en veille** : Iced (pas d'accessibilité, 0.15 non sortie), Freya (prometteur, MIT, mais porté par un seul mainteneur), Dioxus Native (trop jeune), Xilem (expérimental), Makepad et Floem (inactifs), gtk4-rs (LGPL et pas de mobile), Slint (exclu).

---

## 3. Module B : périphériques et TPE (implémentation maison)

Principe : une crate interne `caisse-devices` définit des traits (`TicketPrinter`, `CashDrawer`, `CustomerDisplay`, `Scanner`, `Scale`, `PaymentTerminal`). Les **implémentations sont écrites en interne** au-dessus de transports génériques open source. Des simulateurs servent aux tests et au mode école.

| Périphérique | Protocole (documenté/standard) | Implémentation maison sur | Licence du transport |
|---|---|---|---|
| Imprimante ticket | **ESC/POS** (jeu de commandes Epson publiquement documenté, repris par la plupart des imprimantes thermiques) | Encodeur ESC/POS interne (`caisse-escpos` : texte, styles, codes-barres, QR, image raster, coupe) sur USB (`nusb`), série (`serialport`) ou TCP 9100 (std) | nusb : Apache-2.0 OR MIT ; serialport : MPL-2.0 |
| Tiroir-caisse | Impulsion ESC/POS `ESC p m t1 t2` via l'imprimante | Même encodeur. Chaque ouverture est tracée dans le JET | — |
| Afficheur client | Second écran (fenêtre IHM) ou VFD série (jeux de commandes type CD5220/ESC-POS) | Fenêtre Tauri/egui, ou pilote série maison | serialport : MPL-2.0 |
| Lecteur codes-barres | HID clavier (wedge), HID POS, série | Capture IHM (wedge) ou lecture `hidapi` / `serialport`. Décodage EAN/GTIN maison | hidapi : MIT (bibliothèque C hidapi tri-licence, retenir la BSD) |
| Balance | Série, protocoles publiés par les fabricants (p. ex. Dialog 06) **[à vérifier]** | Pilote série maison | serialport : MPL-2.0 |
| Génération QR / codes-barres (ticket, PDF) | ISO/IEC 18004, EAN-13 | `qrcode` (MIT OR Apache-2.0), `barcoders` (MIT OR Apache-2.0, peu actif depuis 2024) ou encodeur maison | — |
| PDF (Z, rapports, archives) | PDF / PDF/A | `typst` (Apache-2.0) ou `pdf-writer` / `krilla` (MIT OR Apache-2.0). Polices sous OFL-1.1 | — |
| Impression A4 système | Spouleur OS (CUPS / Windows) | `printers` (MIT) | — |

**Note sur la crate `escpos` (MIT, 0.20.2)** : c'est une bibliothèque générique de protocole d'imprimante, pas un logiciel de caisse. Elle reste admissible au regard des exclusions. Pour une indépendance maximale et une maîtrise complète des tickets (contenu certifié), la recommandation est néanmoins un **encodeur interne** (ESC/POS est un flux d'octets simple, quelques centaines de lignes). `escpos` peut servir de référence de tests.

**TPE bancaire** :
- **Caisse-AP** (ex-Concert, v3.20, IP ou série) est le protocole interprofessionnel caisse-TPE en France. Sa spécification est un **document payant** vendu par l'**Association du Paiement** (≈950 € selon une source secondaire, **[à vérifier]**). C'est l'achat d'une **norme écrite**, pas d'un logiciel ni d'un SDK. L'implémentation reste **100 % maison** (crate interne `tpe-caisse-ap` sur TCP/série) et ne crée aucune dépendance logicielle tierce.
- Aucune crate Rust open source n'implémente Caisse-AP. **On n'utilise aucun SDK constructeur ou PSP** (Nepting, SDK Ingenico/Verifone, etc. : exclus).
- **Alternative sans achat de spécification : intégration différée.** En phase 1, le TPE fonctionne en **mode autonome** : l'opérateur saisit le montant sur le TPE, et la caisse enregistre le règlement « CB » avec le montant (et éventuellement le numéro d'autorisation saisi). C'est conforme, sans aucune dépendance. En phase 2, `tpe-caisse-ap` est implémentée en interne.
- Piste à étudier : **nexo Retailer** (protocole caisse-terminal issu des standards nexo/ISO 20022), dont les spécifications seraient librement téléchargeables **[à vérifier : accès aux specs et support par les TPE vendus en France]**.
- Variantes propriétaires (SE1042 Ingenico, CTEP Worldline) : non retenues.

---

## 4. Module C : web, back-office et sites (bibliothèques)

| Option | Version | Licence | Rôle |
|---|---|---|---|
| **axum** | 0.8.9 | MIT | Serveur HTTP (tokio/tower), base de la plupart des frameworks |
| **actix-web** | 4.24.2 | MIT OR Apache-2.0 | Alternative mûre |
| **ntex** | 4.13.2 | MIT OR Apache-2.0 | Alternative (lignée actix) |
| **Leptos** + **leptos_axum** | 0.8.23 / 0.8.10 | MIT | SSR + hydratation, islands |
| **Dioxus fullstack** | 0.7.10 | MIT OR Apache-2.0 | Server functions sur axum |
| **Yew** | 0.23.0 | MIT OR Apache-2.0 | CSR mûr, SSR moins abouti |
| **Sycamore** | 0.9.4 | MIT | Petit écosystème |
| **askama** / **askama_web** | 0.16.1 / 0.16.0 | MIT OR Apache-2.0 | Templates compilés |
| **maud** | 0.28.0 | MIT OR Apache-2.0 | HTML en macro |
| **minijinja** | 3.1.0 | Apache-2.0 | Templates dynamiques (thèmes de sites) |
| **tera** | 2.4.0 | MIT | Templates Jinja-like |
| **axum-htmx** | 0.8.1 | MIT OR Apache-2.0 | htmx (htmx lui-même : 0BSD **[à vérifier]**) |
| **openidconnect** | 4.1.0 | MIT | OIDC (IdP open source auto-hébergé, p. ex. Keycloak Apache-2.0 / Kanidm MPL-2.0) |
| **axum-login** / **tower-sessions** | 0.19.0 / 0.15.0 | MIT / MIT | Sessions authentifiées |
| **argon2** | 0.6.0 | MIT OR Apache-2.0 | Hachage de mots de passe |
| **webauthn-rs** | 0.6.3 | **MPL-2.0** | Passkeys (copyleft faible, toléré) |

---

## 5. Frameworks full-stack « batteries incluses »

### 5.1 Panorama

| Framework | Version / statut | Licence | Base | Batteries | Frontend | Remarques |
|---|---|---|---|---|---|---|
| **Laravel Rust** (Laravel for Rust) | **Bêta** depuis le **1er déc. 2026**, tags v0.1.x. Stable annoncée ≈6 à 8 semaines plus tard | **MIT** (README de `laravel/rust-framework`, branche `0.x`) | axum + tokio | Routing, validation typée, modèles à colonnes typées vérifiées à la compilation, migrations PG/MySQL/SQLite (non réversibles pour l'instant), cache, stockage S3, auth, autorisations, OAuth, notifications, queues (DB/Redis/SQS), **workflows durables**, planification, broadcasting WebSocket | **Inertia** avec React/Vue/Svelte en SSR, donc **toolchain JS/Node** **[à vérifier : rendu HTML serveur sans Inertia, pas de Blade pour l'instant]** | Éditeur : Laravel (société) qui vend Laravel Cloud, Forge, etc. Les benchmarks officiels tournent sur Laravel Cloud. Le cœur est MIT et basé sur axum, donc **a priori auto-hébergeable** comme binaire **[à vérifier : guide de déploiement]**. Dépôts créés le 5 oct. 2026, ≈234 k lignes, 23 crates, **≈76 % des commits produits par un agent IA** (analyse dev.to). Nom de crate officiel sur crates.io non identifié (`laravel` = crate tierce de 2022 ; l'org `laravel-rust/crates` qui publie des `laravel-*` n'a pas d'affiliation confirmée) **[à vérifier]**. Compilation à froid ≈3 min |
| **Loco.rs** | 1.4.0 (2026-11-30), stable | Apache-2.0 | axum + SeaORM | Générateurs, ORM/migrations (SeaORM), workers/jobs, mailers, auth JWT, tâches planifiées, stockage | Vues serveur (Tera) ou SPA au choix | « Rails pour Rust », le plus mûr des batteries incluses |
| **Cot** | 0.8.0 (2026-11-09), pré-1.0 | MIT OR Apache-2.0 | axum | ORM intégré (basé SeaORM), migrations automatiques, sessions, auth, **panneau d'admin**, OpenAPI, cache, email | Templates serveur | « Django pour Rust ». Jeune mais actif |
| **Rocket** | 0.5.4 (nov. 2026), 0.6.0-rc.1 | MIT OR Apache-2.0 | hyper/tokio | Routing typé, guards, formulaires, templates (rocket_dyn_templates), pools DB | Templates serveur | Mûr, rythme de releases lent, fondation RWF2 |
| **Poem** (+ poem-openapi) | 3.1.12 / 5.1.16 (dernière publication juil. 2025) | MIT OR Apache-2.0 | hyper/tokio | OpenAPI de premier ordre, middlewares | API | Activité en baisse depuis mi-2025 |
| **Pavex** | 0.2.10 (nov. 2025) | Apache-2.0 (initialement prévu payant, aujourd'hui open source) | génération de code | Injection de dépendances vérifiée à la compilation | API | Pré-1.0, activité faible en 2026 |
| **Rwf** | 0.2.1 (déc. 2024), bêta | MIT | propre | MVC, ORM, migrations, jobs, WebSocket, templates | Templates serveur | Pas de release depuis 2 ans : à écarter |
| **Salvo** | 1.3.0 stable / 2.0.0-rc.2 **[à vérifier]** | Apache-2.0 | hyper | Routing, OpenAPI, ACME, HTTP/3 | API/serveur | Actif |
| **Dioxus fullstack** | 0.7.10 (0.8 alpha) | MIT OR Apache-2.0 | axum | Server functions, SSE, WebSocket, streaming, formulaires typés | **Rust/WASM** (même code UI web/desktop/mobile) | Pas d'ORM ni de migrations intégrés (à ajouter : sqlx/SeaORM) |
| **Leptos** (template start-axum, `cargo-leptos` 0.3.13 MIT) | 0.8.23 (0.9 RC) | MIT | axum | SSR, hydratation, islands, server functions | **Rust/WASM** | Pas d'ORM ni d'auth intégrés : on compose (sqlx, axum-login, apalis) |
| **Rapina** | 0.14.0 (2026) | MIT | — | Inspiré de FastAPI | API | Très jeune |
| Briques à composer soi-même | `apalis` 1.4.0 (jobs, MIT OR Apache-2.0), `underway` 0.2.0 (workflows durables sur Postgres, MIT OR Apache-2.0), `sea-orm` 2.0.4 / `diesel` 2.4.1 / `sqlx` 0.9.1 (MIT OR Apache-2.0), `refinery` 0.10 (MIT), `socketioxide` 0.19 (MIT), `axum-inertia` 0.10 (MIT OR Apache-2.0) | | | | | « Batteries » assemblées sur axum |

Exclus pour licence non standard ou non déclarée sur crates.io : **tuono** (licence « non-standard », React), **inertia-rust** (licence « non-standard »). Exclu pour couplage à une plateforme : **shuttle-runtime** (dépend de la plateforme d'hébergement Shuttle).

### 5.2 Adéquation par module

| Framework | Serveur de stockage fiscal (append-only) | Back-office | Sites web (SEO) | Côté poste (Tauri) |
|---|---|---|---|---|
| **Laravel Rust** | **Non** : ORM généraliste (save/update/delete), migrations auto, bêta | Plus tard : riche fonctionnellement mais impose un frontend JS (React/Vue/Svelte via Inertia), bêta, gouvernance d'éditeur. **À réévaluer après la stable (T1 2027)** | Possible (Inertia SSR) mais JS lourd pour une vitrine | Non (framework serveur) |
| **Loco.rs** | Non pour le cœur (SeaORM générique). Acceptable pour les services annexes | **Oui** (alternative crédible) | Oui (vues Tera) | Non |
| **Cot** | Non | Oui à terme (admin intégré), pré-1.0 | Oui | Non |
| **Rocket / Poem / Salvo / ntex** | Possible (équivalents d'axum) | Bas niveau (à composer) | Oui avec templates | Non |
| **Pavex / Rwf** | Non (maturité, activité) | Non | Non | Non |
| **Dioxus fullstack** | Non (pas sa vocation) | Oui | Moyen (SSR) | **Oui** (même code UI dans Tauri ou en desktop Dioxus) |
| **Leptos (start-axum)** | Non (pas sa vocation) | **Oui** | Oui (SSR/islands) | **Oui** (CSR dans Tauri) |
| **axum + sqlx (sans framework)** | **Oui (recommandé)** : contrôle total du SQL, tables INSERT-only, rôles DB sans UPDATE/DELETE, surface minimale | Oui (avec askama/htmx ou Leptos) | Oui | Possible en localhost, **déconseillé** (préférer l'IPC Tauri) |

**Point clé pour le serveur de stockage** : les frameworks batteries incluses exposent des ORM génériques (modèles « actifs » avec update/delete) et des migrations automatiques. C'est contraire à l'esprit d'inaltérabilité. Le serveur de stockage reste donc sur **axum + sqlx avec SQL explicite**, comme dans l'étude stockage. Les frameworks batteries incluses sont réservés au back-office ou aux sites, et ne lisent les données fiscales qu'au travers d'une API ou de vues en lecture seule.

---

## 6. Recommandations finales (100 % open source permissif)

| Module | Choix principal | Alternative | Licences principales |
|---|---|---|---|
| **Poste de caisse** | **Tauri 2 + Leptos 0.8 (CSR)**, cœur Rust interne, SQLite (rusqlite), pilotes et TPE maison | **egui / eframe 0.38**, 100 % Rust, sans webview (indépendance maximale) | Apache-2.0/MIT ; MIT ; MIT OR Apache-2.0 |
| **Back-office** | **Leptos 0.8 SSR + hydratation sur axum 0.8** (partage `ui-kit` avec la caisse) + sqlx, axum-login, apalis | **Loco.rs 1.4** (batteries incluses, Apache-2.0), avec vues serveur | MIT ; Apache-2.0 |
| **Sites web** (vitrine, click & collect) | **axum + askama + htmx** (SEO, légèreté, peu de JS) | **Leptos SSR en mode islands** | MIT / MIT OR Apache-2.0 |
| **Serveur de stockage** (rappel) | **axum + sqlx**, SQL explicite append-only | **actix-web** ou **ntex** + sqlx | MIT ; MIT OR Apache-2.0 |
| **API caisse ↔ serveur** | REST/JSON + OpenAPI (**utoipa**, MIT OR Apache-2.0) + WebSocket | gRPC **tonic** (MIT) / **prost** (Apache-2.0) | — |

**En veille** : **Laravel Rust** (MIT, très riche, mais en bêta depuis le 01/12/2026, frontend JS Inertia obligatoire, code produit majoritairement par IA, distribution crates.io à clarifier) : réévaluer pour le back-office après la version stable. **Cot** (admin intégré) : réévaluer à la 1.0. **Freya** et **Dioxus Native** : réévaluer pour le poste en 2027.

---

## 7. Partage de code, API et hors-ligne

- Crates internes communes : `tilo-domain` (montants `rust_decimal` MIT, TVA, arrondis figés), `tilo-fiscal` (JET, chaînage `sha2` MIT OR Apache-2.0, signature `ed25519-dalek` BSD-3-Clause, totaux perpétuels, clôtures), `caisse-api-types` (DTO serde + `utoipa::ToSchema`).
- La caisse (Leptos CSR) et le back-office (Leptos SSR) consomment les mêmes structs, sans génération de types. Si un client TypeScript devient nécessaire : `ts-rs` (MIT).
- **Hors-ligne** : JET append-only par poste (séquence, hash précédent, signature de poste). La synchro pousse les événements tels quels, le serveur vérifie et ajoute sans réécrire, et l'idempotence porte sur (poste, séquence). Pas de CRDT sur le fiscal (`automerge` MIT possible pour du non-fiscal). SQLite local en WAL, `synchronous=FULL`, triggers interdisant UPDATE/DELETE sur les tables du JET.
- Temps : `jiff` (Unlicense OR MIT) ou `chrono` (MIT OR Apache-2.0). Identifiants : `uuid` v7 (Apache-2.0 OR MIT).

---

## 8. Tests, CI, packaging, mises à jour

- **Tests** : `cargo-nextest` (Apache-2.0 OR MIT), `proptest` 1.12 (MIT OR Apache-2.0), `insta` 1.49 (Apache-2.0 : snapshots des flux ESC/POS et du JET), `loom` 0.7.3 (MIT), `wasm-bindgen-test` 0.3.80 (MIT OR Apache-2.0), E2E via WebDriver avec `thirtyfour` 0.38.3 / `fantoccini` 0.22.2 (MIT OR Apache-2.0) et `tauri-driver` (Windows/Linux). Simulateurs maison des périphériques et du TPE.
- **Suite « scénarios fiscaux »** : vente, annulation, avoir, clôtures J/M/A, coupure réseau, reprise, falsification détectée, isolation du mode école.
- **CI** : `cargo fmt`, `clippy -D warnings`, tests, **`cargo-deny` 0.22.3** (licences, advisories, sources), `cargo-audit` 0.23 (Apache-2.0 OR MIT), SBOM `cargo-cyclonedx` 0.5.10 (Apache-2.0).
- **Version tracée** : `vergen` 10.1.0 (MIT OR Apache-2.0) injecte semver + hash git + date de build. Cet identifiant est écrit dans chaque événement du JET et dans les clôtures et archives.
- **Packaging** : bundler Tauri (MSI/NSIS, AppImage/deb, APK/AAB). `cargo-packager` 0.11.8 (Apache-2.0 OR MIT) pour la variante egui. `cargo-dist` 0.34.0 (MIT OR Apache-2.0) pour le serveur et les outils CLI. WiX est sous MS-RL (outil de build, non distribué dans le binaire) **[à vérifier]**. La signature Authenticode nécessite un certificat de signature de code (achat d'un certificat, pas d'une licence logicielle).
- **Mises à jour** : `tauri-plugin-updater` 2.14.1 (signature obligatoire, clé privée seulement en CI ou HSM). Pour egui, vérification Ed25519 maison du paquet avant installation. Installation uniquement après clôture journalière, avec un événement JET « changement de version ». Les versions majeures non justifiées (certificat ou attestation) sont bloquées.

---

## 9. Politique `cargo-deny` proposée (`deny.toml`)

```toml
[graph]
all-features = true

[advisories]
version = 2
yanked = "deny"
# ignore = []   # toute exception doit être justifiée et datée

[licenses]
version = 2
confidence-threshold = 0.93
allow = [
  "MIT",
  "Apache-2.0",
  "Apache-2.0 WITH LLVM-exception",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "ISC",
  "Zlib",
  "0BSD",
  "Unicode-3.0",
  "Unlicense",
  "CC0-1.0",
  "BSL-1.0",
  "CDLA-Permissive-2.0",   # webpki-roots
  "OFL-1.1",               # polices embarquées (typst)
  "MPL-2.0",               # copyleft faible : serialport, webauthn-rs, progenitor — ne pas modifier leurs fichiers
]
# Tout le reste est refusé par défaut : GPL-*, LGPL-*, AGPL-*, SSPL, BUSL, Elastic, licences propriétaires,
# LicenseRef-Slint-*, licences « non-standard » ou absentes.
exceptions = [
  # { allow = ["..."], crate = "..." },   # exceptions nominatives, revue obligatoire
]

[licenses.private]
ignore = true   # crates internes du workspace (publish = false)

[bans]
multiple-versions = "warn"
wildcards = "deny"
deny = [
  { crate = "slint" },          # licence commerciale / royalty-free excluant les POS / GPL
  { crate = "openssl-sys" },    # préférer rustls (Apache-2.0 OR ISC OR MIT)
  { crate = "shuttle-runtime" },# couplage à une plateforme d'hébergement
]

[sources]
unknown-registry = "deny"
unknown-git = "deny"
allow-registry = ["https://github.com/rust-lang/crates.io-index"]
```

Règle complémentaire en revue de code : aucune dépendance (même sous licence permissive) **ne doit implémenter de logique métier caisse** (TVA, JET, ticket, clôture, protocole TPE). Ces fonctions sont internes. Clés de format **[à vérifier]** avec la documentation `cargo-deny` 0.22.

---

## 10. Structure de workspace Cargo

```
caisse-enregistreuse/
├── Cargo.toml                  # [workspace] + [workspace.dependencies] (versions figées)
├── deny.toml                   # politique de licences (section 9)
├── rust-toolchain.toml
├── crates/                     # tout le métier caisse est INTERNE
│   ├── tilo-domain/          # modèles, montants, TVA, arrondis — sans I/O
│   ├── tilo-fiscal/          # JET, chaînage, signature, totaux perpétuels, clôtures
│   ├── caisse-api-types/       # DTO serde partagés client/serveur/WASM
│   ├── caisse-sync/            # synchro poste → serveur
│   ├── caisse-store-local/     # SQLite poste (rusqlite), triggers anti-UPDATE/DELETE
│   ├── caisse-devices/         # traits périphériques + simulateurs
│   ├── caisse-escpos/          # encodeur ESC/POS maison
│   ├── tpe-caisse-ap/          # protocole Caisse-AP maison (phase 2)
│   ├── caisse-print/           # gabarits ticket, Z, PDF (typst)
│   ├── caisse-i18n/            # Fluent (.ftl)
│   ├── caisse-version/         # identifiant de build (vergen)
│   └── ui-kit/                 # composants Leptos partagés
├── apps/
│   ├── pos-tauri/              # choix principal : src-tauri (Rust) + ui (Leptos CSR, trunk)
│   ├── pos-egui/               # alternative (PoC comparatif)
│   ├── server-storage/         # axum + sqlx, append-only
│   ├── backoffice/             # Leptos SSR (cargo-leptos)
│   └── site-web/               # axum + askama + htmx
├── tools/tilo-verify/           # CLI de vérification d'intégrité (contrôle fiscal)
├── tools/device-sim/           # simulateurs imprimante/TPE/balance
└── tests/e2e/
```

---

## 11. Crates recommandées : versions et licences vérifiées (crates.io, 2026-12-18)

| Domaine | Crate | Version | Licence |
|---|---|---|---|
| IHM caisse | tauri / tauri-cli | 2.13.1 | Apache-2.0 OR MIT |
| | wry / tao | 0.58.2 / 0.38.0 | Apache-2.0 OR MIT / Apache-2.0 |
| | tauri-plugin-updater | 2.14.1 | Apache-2.0 OR MIT |
| | leptos / leptos_router | 0.8.23 / 0.8.17 | MIT |
| | leptos-use | 0.20.0 | MIT OR Apache-2.0 |
| | trunk | 0.22.2 | MIT/Apache-2.0 |
| IHM alternative | egui / eframe / egui_extras | 0.38.1 | MIT OR Apache-2.0 |
| | wgpu / winit | 31.0.1 / 0.30.13 | MIT OR Apache-2.0 / Apache-2.0 |
| | accesskit | 0.25.2 | MIT OR Apache-2.0 |
| | dioxus | 0.7.10 | MIT OR Apache-2.0 |
| Web | axum | 0.8.9 | MIT |
| | leptos_axum / cargo-leptos | 0.8.10 / 0.3.13 | MIT |
| | tower-http | 0.7.1 | MIT |
| | askama / askama_web | 0.16.1 / 0.16.0 | MIT OR Apache-2.0 |
| | maud | 0.28.0 | MIT OR Apache-2.0 |
| | minijinja | 3.1.0 | Apache-2.0 |
| | axum-htmx | 0.8.1 | MIT OR Apache-2.0 |
| | loco-rs (alternative back-office) | 1.4.0 | Apache-2.0 |
| Auth | openidconnect | 4.1.0 | MIT |
| | axum-login / tower-sessions | 0.19.0 / 0.15.0 | MIT |
| | argon2 | 0.6.0 | MIT OR Apache-2.0 |
| | jsonwebtoken | 12.0.0 | MIT |
| | webauthn-rs | 0.6.3 | MPL-2.0 |
| | rustls | 0.23.49 | Apache-2.0 OR ISC OR MIT |
| API | utoipa / utoipa-axum | 6.0.0 / 0.3.0 | MIT OR Apache-2.0 |
| | tonic / prost | 0.14.11 / 0.14.6 | MIT / Apache-2.0 |
| | reqwest | 0.13.5 | MIT OR Apache-2.0 |
| | tokio-tungstenite | 0.30.0 | MIT |
| Données | serde / serde_json | 1.0.230 / 1.0.157 | MIT OR Apache-2.0 |
| | rust_decimal | 1.43.0 | MIT |
| | jiff / chrono | 1.1.1 / 0.4.46 | Unlicense OR MIT / MIT OR Apache-2.0 |
| | uuid | 1.29.3 | Apache-2.0 OR MIT |
| | ts-rs (optionnel) | 12.0.1 | MIT |
| Crypto | sha2 | 0.11.3 | MIT OR Apache-2.0 |
| | ed25519-dalek | 3.0.0 | BSD-3-Clause |
| | zeroize | 1.9.2 | Apache-2.0 OR MIT |
| Stockage | rusqlite | 0.44.0 | MIT |
| | sqlx / sqlx-cli | 0.9.1 | MIT OR Apache-2.0 |
| Jobs | apalis | 1.4.0 | MIT OR Apache-2.0 |
| Périphériques | serialport / tokio-serial | 4.10.1 / 5.5.0 | MPL-2.0 / MIT |
| | nusb | 0.2.9 | Apache-2.0 OR MIT |
| | hidapi | 2.6.7 | MIT |
| | printers | 2.3.0 | MIT |
| | qrcode | 0.15.0 | MIT OR Apache-2.0 |
| | escpos (référence/tests, optionnel) | 0.20.2 | MIT |
| PDF / images | typst | 0.15.1 | Apache-2.0 |
| | pdf-writer / krilla | 0.16.0 / 0.8.2 | MIT OR Apache-2.0 |
| | image | 0.25.10 | MIT OR Apache-2.0 |
| i18n | fluent / fluent-bundle | 0.17.0 / 0.16.0 | Apache-2.0 OR MIT |
| | fluent-templates | 0.15.1 | MIT/Apache-2.0 |
| Graphiques | charming | 0.7.0 | MIT OR Apache-2.0 |
| Runtime / logs | tokio | 1.54.2 | MIT |
| | tracing / tracing-subscriber | 0.1.45 / 0.3.24 | MIT |
| | thiserror / anyhow | 2.0.21 / 1.0.105 | MIT OR Apache-2.0 |
| Tests | proptest | 1.12.0 | MIT OR Apache-2.0 |
| | insta | 1.49.0 | Apache-2.0 |
| | loom | 0.7.3 | MIT |
| | wasm-bindgen-test | 0.3.80 | MIT OR Apache-2.0 |
| | thirtyfour / fantoccini | 0.38.3 / 0.22.2 | MIT OR Apache-2.0 |
| Outillage | cargo-deny | 0.22.3 | MIT OR Apache-2.0 |
| | cargo-audit | 0.23.0 | Apache-2.0 OR MIT |
| | cargo-cyclonedx | 0.5.10 | Apache-2.0 |
| | cargo-nextest | 0.9.154 | Apache-2.0 OR MIT |
| | vergen | 10.1.0 | MIT OR Apache-2.0 |
| | cargo-dist | 0.34.0 | MIT OR Apache-2.0 |
| | cargo-packager | 0.11.8 | Apache-2.0 OR MIT |

**Exclus ou déconseillés** : slint (licences, voir 2.3), tuono et inertia-rust (licence non standard), shuttle-runtime (plateforme), makepad / floem / rwf (inactifs), recibo / escpos-rs / thermal-printer (abandonnés), progenitor (MPL-2.0, utile mais non nécessaire), tout SDK TPE/PSP/POS propriétaire.

---

## 12. Registre des risques

| # | Risque | Prob. | Impact | Mitigation |
|---|---|---|---|---|
| R1 | Performances WebKitGTK sous Linux | Moyenne | Moyen | Priorité Windows/Android, matériel qualifié, bascule egui possible |
| R2 | Dépendance au runtime propriétaire WebView2 (Windows) | Certaine si Tauri sous Windows | Faible-moyen | Composant OS gratuit. PoC egui pour une option 100 % OSS |
| R3 | Breaking changes Leptos 0.9 | Certaine | Faible-moyen | Versions figées, migration planifiée |
| R4 | TPE : spec Caisse-AP payante, implémentation maison, variations entre constructeurs | Élevée | Moyen | Phase 1 en TPE autonome, phase 2 maison, banc de TPE, simulateur |
| R5 | Dépendance transitive sous licence non autorisée | Moyenne | Élevé | cargo-deny bloquant, SBOM à chaque release |
| R6 | Mise à jour qui touche le périmètre certifié sans justification | Moyenne | Très élevé | Cœur fiscal isolé, classification majeure/mineure en CI |
| R7 | Adoption prématurée d'un framework en bêta (Laravel Rust, Cot) | Moyenne | Moyen | Mise en veille, réévaluation après stable |
| R8 | Thème tactile egui à construire (si alternative retenue) | Moyenne | Moyen | `ui-kit` egui dédié, tests utilisateurs |
| R9 | Mode école mal isolé | Faible | Élevé | Journal séparé, marquages, tests dédiés |

---

## 13. Prochaines étapes

1. **PoC comparatif (2 à 3 semaines)** : écran d'encaissement identique en **Tauri + Leptos** et en **egui**, sur poste Windows bas de gamme et tablette Android. Mesures : démarrage, latence tactile, RAM. Impression via l'encodeur ESC/POS maison + tiroir.
2. Mettre `deny.toml` en place dès le premier commit. SBOM à chaque build.
3. Développer `tilo-domain` / `tilo-fiscal` avec tests de propriétés avant toute IHM.
4. TPE : démarrer en mode autonome. Décider de l'achat de la spécification Caisse-AP (document) ou de l'étude nexo Retailer pour la phase 2.
5. Réévaluer Laravel Rust (stable) et Cot (1.0) au T1-T2 2027 pour le back-office.

---

## Sources

- Versions et licences : API crates.io, `https://crates.io/api/v1/crates/<nom>` (2026-12-18)
- Laravel Rust : https://laravel.com/rust ; annonce (01/12/2026) : https://laravel.com/blog/introducing-laravel-for-rust ; dépôt et licence MIT : https://github.com/laravel/rust-framework/blob/0.x/README.md ; analyse du dépôt : https://dev.to/khalidelgazzar/laravel-rust-what-the-benchmark-and-the-github-numbers-say-i29
- Loco.rs : https://github.com/loco-rs/loco ; Cot : https://github.com/cot-rs/cot et https://cot.rs/guide/latest/framework-comparison/ ; Rocket : https://github.com/rwf2/Rocket ; Pavex : https://github.com/LukeMathWalker/pavex ; Rwf : https://github.com/levkk/rwf ; Poem : https://github.com/poem-web/poem ; panorama 2026 : https://blog.jetbrains.com/rust/2026/06/25/rust-web-development-2026/
- Tauri updater (signature obligatoire) : https://v2.tauri.app/plugin/updater/ ; problèmes WebKitGTK : https://github.com/orgs/tauri-apps/discussions/8524
- Slint, licences : https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md ; FAQ (POS = embarqué) : https://github.com/slint-ui/slint/blob/master/FAQ.md
- Dioxus 0.7 : https://dioxuslabs.com/blog/release-070/ ; Leptos 0.8 : https://github.com/leptos-rs/leptos/releases/tag/v0.8.0 ; Leptos 0.9 : https://github.com/leptos-rs/leptos/pull/4522
- Iced 0.14 : https://github.com/iced-rs/iced/releases/tag/0.14.0 ; accessibilité Iced : https://docs.cairn-ehr.org/spikes/0004-iced-reference-ui-viability/ ; Freya 0.4 : https://freyaui.dev/posts/0.4 ; Makepad : https://news.ycombinator.com/item?id=43971829 ; egui/AccessKit : https://github.com/emilk/egui/pull/2294
- escpos : https://docs.rs/escpos/latest/escpos/
- Caisse-AP / Association du Paiement : https://associationdupaiement.fr/protocoles-ap/ ; https://www.web-jungle.fr/blog/protocole-caisse-tpe-se1042-caisse-ap ; https://fr.mobiletransaction.org/protocole-caisse-ap/
- cargo-deny : https://github.com/EmbarkStudios/cargo-deny
- Certificat / attestation (2026) : https://kerawen.com/23770/certification-logiciel-caisse/ (source secondaire, à recouper avec le BOFiP)
- BOFiP BOI-TVA-DECLA-30-10-30 : https://bofip.impots.gouv.fr/bofip/10691-PGP.html/identifiant%3DBOI-TVA-DECLA-30-10-30-20251001
