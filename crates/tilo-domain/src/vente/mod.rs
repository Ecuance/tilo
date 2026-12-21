// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Vente : panier modifiable, ticket validé immuable, corrections (annulation, retour).
//!
//! Typestate : [`Panier`] (seul objet mutable) est **consommé** par [`Panier::valider`], qui
//! produit un [`TicketValide`] immuable dont les invariants I-VEN ont été vérifiés. Le ticket
//! n'est ni sérialisé canoniquement ni signé ici : c'est le rôle de `tilo-fiscal`.

mod correction;
mod panier;
mod ticket;

pub use correction::{CumulLigne, CumulRetours, DemandeRetour};
pub use panier::{
    LignePanier, Panier, RemiseManuelle, RemiseTicket, TypeRemiseLigne, TypeRemiseTicket,
};
pub use ticket::{
    DescriptionLigne, EvenementVente, LigneTicket, NatureTicket, ReferenceDocument,
    RemiseTicketVentilee, TicketValide, VentilationTaux,
};
