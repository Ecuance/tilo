# ADR 0003 — Diffusion du logiciel, justification fiscale et licences

- **Statut** : accepté (2026-12-18). D-CERT-01, D-CERT-02 et D-CERT-03 ont été tranchées par l'assistant sur délégation explicite de l'utilisateur. Elles sont **à confirmer** avec un expert-comptable (D-CERT-01) et sur devis du certificateur (D-CERT-02, D-CERT-03).
- **Décisions du registre** : D-CERT-04, D-CERT-01, D-CERT-02, D-CERT-03, D-STO-13 (`docs/decisions-ouvertes.md`, § 6 et § 7).
- **Exigences liées** : LEG-JUST-01 à LEG-JUST-06, LEG-VERS-02 (`docs/legal/obligations-caisse.md` § 8) ; `CLAUDE.md` règle 10 et « Indépendance et licences ».

## Contexte

- Tilo est un logiciel édité pour être **vendu** à des tiers : licence installée chez le client ou **SaaS hébergé multi-client** (réponse de l'utilisateur du 2026-12-18).
- L'art. 286 I 3° bis du CGI admet, depuis le 21/02/2026, deux justificatifs : un certificat d'un organisme accrédité **ou** une attestation individuelle de l'éditeur. L'attestation a été supprimée par la LF 2025 (art. 43), puis rétablie par la loi n° 2026-103 (LF 2026), art. 125 (ACTU-2026-00073). En revanche, LPF L. 80 O (27/06/2026) et CGI art. 1770 duodecies (2027) ne visent que le certificat, et le décret d'application de CIBS L. 216-40 n'est pas publié (OC § 8.2 et § 11, V-03).
- `tilo-verify` doit pouvoir être remis à un contrôleur et inclus en source dans chaque archive (D-A09) : il lui faut une licence permissive.

## Décision

1. **Diffusion (D-CERT-04 a)** : logiciel édité et vendu (licence ou SaaS multi-client). Conséquences : PKI opérée par l'éditeur en SaaS (D-STO-02 a, à trancher au lot 2), isolation par assujetti (D-STO-01).
2. **Justification (D-CERT-01 a)** : **certification par un organisme accrédité**. L'attestation éditeur reste un repli légal transitoire, mais pas la cible. Raisons : instabilité du texte (supprimée en 2025, rétablie en 2026) ; L. 80 O et 1770 duodecies ne visent que le certificat ; argument commercial auprès des clients assujettis.
3. **Organisme (D-CERT-02 a)** : **LNE (BYCYB)** par défaut, à confirmer sur devis. Son référentiel est public et ses exigences sont déjà mappées. NF525 seulement si un client l'exige.
4. **Calendrier (D-CERT-03 a)** : prise de contact et inscription **immédiates**, pour obtenir le référentiel et un pré-audit **avant** de figer `canon_v = 1`, `code_v = 1` et `FR-TILO-ARCHIVE/1`.
5. **Licences (D-STO-13)** :
   - `tilo-verify` (`caisse-verify` dans les premières versions des documents de conception) : **Apache-2.0 OR MIT** ;
   - reste du projet : **propriétaire** (option c) ;
   - conséquence directe : les crates dont `tilo-verify` dépend pour vérifier (aujourd'hui `tilo-fiscal` : canon, chaînage, signatures, politiques, JET) sont aussi sous **Apache-2.0 OR MIT**. Sinon, l'outil remis au contrôleur ne pourrait pas être librement compilé ni audité. Le code métier, les IHM, le serveur et le back-office restent propriétaires ;
   - la politique `cargo-deny` reste inchangée : uniquement des dépendances permissives, toute dépendance copyleft étant signalée.

## Conséquences

- Champ `license` des `Cargo.toml` : `Apache-2.0 OR MIT` pour `tilo-fiscal` et `tilo-verify`, et une licence propriétaire (`LicenseRef-Tilo-Proprietaire`, avec `publish = false`) pour les autres crates, à poser à leur création. Les fichiers `LICENSE-APACHE` et `LICENSE-MIT` sont à ajouter avant le premier commit.
- Si l'expert-comptable ou le certificateur infirme une décision, le registre et cet ADR sont amendés (nouvelle ligne au § 6 du registre).
- Toute évolution du statut de l'attestation (décret CIBS, LF 2027) est suivie par la veille de OC § 11 ; elle ne remet pas en cause la cible « certificat ».
