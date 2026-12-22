# tilo-preparation

Planning de préparation (F-RES-07, F-WEB-03), **sans I/O ni horloge** : l'instant est un paramètre,
les calculs sont en entiers. Rien n'est fiscal : aucun prix, aucun justificatif, aucune mesure de
performance individuelle.

| Module | Contenu |
|---|---|
| `parametres` | temps par article et par poste, capacité des postes, préparateurs |
| `etat` | états d'une tâche et transitions permises |
| `travail` | construction **unique** des tâches (bons, bornes, site, tâches d'avance) |
| `planification` | `planifier` (planning à rebours), `promesses_tenables` (créneaux encore tenables) |

## Une seule construction des tâches

L'écran de cuisine (`apps/tilo-borne`) et le choix des créneaux du site (`apps/tilo-serveur`) doivent
passer par `travail`. Règles :

- **heure promise = début du créneau** de retrait (F-RES-07), jamais sa fin ;
- une ligne `TERMINEE` ou `ANNULEE`, ou d'un document clos (bon prêt ou servi, commande servie,
  prête ou remise), n'occupe plus la cuisine ;
- une annulation réduit la même ligne de la même commande envoyée avant elle, d'abord au poste qui
  reçoit l'annulation, puis ce qui n'est pas commencé ; à défaut, le même article de la borne de la
  table ; le reste est rendu dans `annulations_sans_tache` ;
- l'échéance d'une tâche d'avance est une heure murale, juste les jours de changement d'heure ; de la
  veille, il ne reste que les tâches en cours ;
- un créneau réservé et pas encore payé compte pour les créneaux (`Reservations::Comptees`), pas pour
  l'écran (`Reservations::Ignorees`).

```text
let [veille, jour] = jours_d_avance(fuseau, maintenant_ms)?;     // jours des tâches d'avance à lire
let sources = Sources { bons, bornes, site, avance };            // vues empruntées aux lectures
let releve  = sources.rassembler(&Routage { plan, categories }, fuseau, maintenant_ms);
let etats   = /* dernier état de releve.ids(), par identifiant */;
let travail = releve.avec_etats(&etats);                         // états, puis annulations
let taches  = travail.taches(&parametres, Reservations::Ignorees);
let planning = planifier(&taches, &capacites, maintenant_ms);
```

Créneaux : `promesses_tenables(&taches, &commande_type, &debuts, &capacites, maintenant_ms)` rend un
booléen par début de créneau, en un seul calcul. Une commande type se construit par le même chemin
(`Sources` d'une seule commande du site, aucun état).

## Tests

`cargo test -p tilo-preparation`. `tests/ancien/` garde le premier calcul du planning, sans
optimisation : `planifier` et `promesses_tenables` doivent rendre exactement les mêmes résultats
(tests de propriétés).
