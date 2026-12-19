# tilo-scellement

Pont entre le modèle métier (`tilo-domain`) et le noyau fiscal (`tilo-fiscal`), jalon J1. Crate
**sans I/O** (pas de base, pas de réseau, pas d'horloge) ; licence propriétaire
(`LicenseRef-Tilo-Proprietaire`). `tilo-fiscal` ne dépend jamais d'elle (ADR 0003).

## Contenu

| Module | Rôle | Références |
|---|---|---|
| `conversion` | `TicketValide` + `ContexteTicket` (établissement, poste, opérateur, horodatage, correction…) → `TicketCanonV1` validé ; correspondance exhaustive des énumérations métier | MS § 3.4.1, MDM |
| `moteur` | `MoteurCloture<Reel>` / `MoteurCloture<Formation>` (mode = paramètre de type) : scellement des ventes, refus d'une vente datée d'une période close, Z journalière, M mensuelle, clôture d'exercice, grand total perpétuel jamais remis à zéro, auto-vérification de chaque clôture par le recalcul normatif de `tilo-fiscal` | CL § 2–8, LEG-CLOT-*, INV-CLO-* |
| `erreurs` | `Erreur` typée (`thiserror`) | |

Hypothèses : la cascade M / A suit immédiatement le dernier Z de la période ; l'appelant fait
`EtatChaine::avancer` puis `MoteurCloture::observer` après la validation durable.

## Tests

- `tests/scenarios.rs` : vente → scellement → Z → M → exercice, annulation (période close),
  retour partiel, correction de règlement (annulation + ré-émission), règles de cascade,
  falsification détectée (INV-CLO-01/02/03/04), isolation du mode formation (INV-CLO-13),
  instantané `insta` d'un ticket converti.
- `tests/proprietes.rs` (`proptest`) : perpétuel monotone en valeur absolue cumulée et égal à
  la somme des Z, somme des taux = total, additivité, aller-retour du canon.

## Reste à faire

- Sessions, mouvements d'espèces, notes et tickets hors ligne dans les compteurs des clôtures.
- Déclenchement automatique (heure de coupure, fuseau) et clôture d'exercice décalée.
- Persistance de l'état du moteur (reconstruction depuis la chaîne au démarrage).
