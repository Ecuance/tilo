# tilo-peripheriques

Pilotes des périphériques du poste de caisse Tilo, **implémentés en interne** sur des protocoles
documentés (CLAUDE.md, indépendance) : aucun SDK ni pilote de caisse tiers. Crate propriétaire
(`LicenseRef-Tilo-Proprietaire`, ADR 0003).

| Module | Contenu |
|---|---|
| `codepage` | pages de code CP858 (euro, accents ; par défaut) et PC437 (`€` → `EUR`), translittération, jamais de caractère de contrôle émis depuis un texte |
| `escpos` | encodeur ESC/POS : initialisation, gras, souligné, tailles, alignement, coupe, QR (`GS ( k`), Code 128 / EAN-13, commande du tiroir `ESC p` |
| `transport` | TCP (port 9100 par défaut, délais bornés), fichier (port série / USB exposé par l'OS, jamais créé), simulé (capture des octets, panne simulée) |
| `gabarit` | gabarit de ticket versionné (80 / 58 mm), blocs obligatoires contrôlés, identité `{id, version, hash SHA-512}` scellée dans chaque `IMPRESSION` (D-MET-14) |
| `rendu` | rendu d'un ticket **depuis son canon scellé** : mentions obligatoires, « FORMATION - NE PAS ENCAISSER » et « SIMULATION » en formation (sans QR ni mention de certification), en-tête et pied « DUPLICATA n° k » ; `rendu::cloture` : ticket Z et clôtures M / A depuis `ClotureCanonV1` (gabarit `GabaritCloture` versionné, grands totaux, mentions d'inaltérabilité et de conservation), rapport X « NON FISCAL — NE VAUT PAS CLÔTURE » |
| `config` | configuration `peripheriques` de `tilo-poste.json` (imprimante simulée par défaut) |

Montants en centimes entiers, jamais de flottant. Tests : `cargo test -p tilo-peripheriques`
(snapshots `insta` du texte et des octets, page de code, tiroir, serveur TCP local factice).

L'enregistrement `IMPRESSION` (canon `tilo_fiscal::impression`) et son miroir JET sont écrits
par `tilo-poste-noyau` ; ce crate ne touche à aucune donnée fiscale.
