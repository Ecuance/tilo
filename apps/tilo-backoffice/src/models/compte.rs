//! Compte d'un utilisateur du back-office. Mot de passe : chaîne PHC Argon2id (jamais bcrypt,
//! jamais en clair) ; 2FA WebAuthn plus tard (D-REF-06).

use laravel::auth::{Authenticatable, RememberToken};
use laravel::hash::PasswordHash;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

/// Compte back-office.
#[model]
#[derive(Authenticatable)]
pub struct Compte {
    /// Clé.
    pub id: u64,
    /// Identifiant de connexion (pseudonyme inscrit au JET comme auteur ou validateur).
    #[auth(username)]
    pub identifiant: String,
    /// Nom affiché.
    pub nom: String,
    /// Rôle (`ADMIN`, `GESTIONNAIRE`, `LECTEUR`).
    pub role: String,
    /// Compte actif.
    pub actif: bool,
    /// Empreinte Argon2id (PHC).
    #[serde(skip)]
    pub password: PasswordHash,
    /// Jeton « se souvenir de moi ».
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    /// Création.
    pub created_at: Timestamp,
    /// Dernière modification.
    pub updated_at: Timestamp,
}

/// Rôles du back-office.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Administration des comptes et toutes les actions.
    Admin,
    /// Gestion du catalogue (import, publication, validation des paramètres fiscaux).
    Gestionnaire,
    /// Consultation seule.
    Lecteur,
}

impl Role {
    /// Code stocké.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Role::Admin => "ADMIN",
            Role::Gestionnaire => "GESTIONNAIRE",
            Role::Lecteur => "LECTEUR",
        }
    }

    /// Lit un code.
    #[must_use]
    pub fn depuis_code(code: &str) -> Option<Self> {
        [Role::Admin, Role::Gestionnaire, Role::Lecteur]
            .into_iter()
            .find(|r| r.code() == code)
    }
}

impl Compte {
    /// Rôle du compte (un code inconnu vaut lecture seule).
    #[must_use]
    pub fn droits(&self) -> Role {
        Role::depuis_code(&self.role).unwrap_or(Role::Lecteur)
    }

    /// Vrai si le compte peut gérer le catalogue et valider un paramètre fiscal.
    #[must_use]
    pub fn peut_gerer_catalogue(&self) -> bool {
        self.actif && matches!(self.droits(), Role::Admin | Role::Gestionnaire)
    }
}

/// Fabrique de comptes pour les tests. Mot de passe par défaut : `MOT_DE_PASSE_TEST`, haché en
/// Argon2id.
#[factory(Compte)]
pub struct CompteFactory;

/// Mot de passe des comptes créés par la fabrique.
pub const MOT_DE_PASSE_TEST: &str = "motdepasse-de-test";

impl CompteFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Compte> {
        let hache =
            crate::services::mots_de_passe::hacher_sync(MOT_DE_PASSE_TEST).unwrap_or_default();
        create!(Compte {
            identifiant: fake.unique().user_name(),
            nom: fake.name(),
            role: Role::Lecteur.code(),
            actif: true,
            password: PasswordHash::from(hache),
        })
    }

    /// Compte gestionnaire du catalogue.
    pub fn gestionnaire(self) -> Self {
        self.state(|compte, _| compte.role(Role::Gestionnaire.code()))
    }

    /// Compte désactivé.
    pub fn inactif(self) -> Self {
        self.state(|compte, _| compte.actif(false))
    }
}
