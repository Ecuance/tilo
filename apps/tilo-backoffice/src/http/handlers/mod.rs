//! Handlers HTTP, par ressource.

pub mod catalogue;
pub mod clotures;
pub mod connexion;
pub mod edition_catalogue;
pub mod imports_catalogue;
pub mod journal;
pub mod publications_catalogue;
pub mod securite;
pub mod tableau;
pub mod tickets;

/// Pagination des listes du registre (lecture seule).
#[laravel::query]
pub struct Pagination {
    /// Page demandée (à partir de 1).
    #[default = 1]
    #[validate(min_value(1))]
    pub page: u32,
    /// Filtre sur une source.
    pub source: Option<String>,
}

/// Taille d'une page de liste.
pub const PAR_PAGE: u32 = 50;

impl Pagination {
    /// Décalage SQL de la page.
    #[must_use]
    pub fn decalage(&self) -> u32 {
        self.page.saturating_sub(1).saturating_mul(PAR_PAGE)
    }
}
