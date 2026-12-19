//! Vérification différentielle : deux implémentations indépendantes doivent donner le même
//! verdict (MS § 12.5 : `aws-lc-rs` + RustCrypto à l'ingestion et dans `tilo-verify`).

use super::{
    AlgId, ErreurVerification, Verificateur, VerificateurEcdsaP384AwsLc,
    VerificateurEcdsaP384RustCrypto, VerificateurMlDsa87AwsLc, VerificateurMlDsa87RustCrypto,
};

/// Vérificateur qui exige l'accord de deux implémentations d'un même algorithme.
pub struct VerificateurCroise {
    alg_id: AlgId,
    premiere: Box<dyn Verificateur>,
    seconde: Box<dyn Verificateur>,
}

impl core::fmt::Debug for VerificateurCroise {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("VerificateurCroise")
            .field("alg_id", &self.alg_id)
            .field("premiere", &self.premiere.implementation())
            .field("seconde", &self.seconde.implementation())
            .finish()
    }
}

impl VerificateurCroise {
    /// Combine deux vérificateurs ; `None` s'ils ne vérifient pas le même algorithme.
    #[must_use]
    pub fn nouveau(
        premiere: Box<dyn Verificateur>,
        seconde: Box<dyn Verificateur>,
    ) -> Option<Self> {
        let alg_id = premiere.alg_id();
        (seconde.alg_id() == alg_id).then_some(VerificateurCroise {
            alg_id,
            premiere,
            seconde,
        })
    }

    /// ML-DSA-87 : `aws-lc-rs` + RustCrypto.
    #[must_use]
    pub fn ml_dsa_87() -> Self {
        VerificateurCroise {
            alg_id: AlgId::ML_DSA_87,
            premiere: Box::new(VerificateurMlDsa87AwsLc),
            seconde: Box::new(VerificateurMlDsa87RustCrypto),
        }
    }

    /// ECDSA P-384 : `aws-lc-rs` + RustCrypto.
    #[must_use]
    pub fn ecdsa_p384() -> Self {
        VerificateurCroise {
            alg_id: AlgId::ECDSA_P384_SHA384,
            premiere: Box::new(VerificateurEcdsaP384AwsLc),
            seconde: Box::new(VerificateurEcdsaP384RustCrypto),
        }
    }
}

impl Verificateur for VerificateurCroise {
    fn alg_id(&self) -> AlgId {
        self.alg_id
    }

    fn implementation(&self) -> &'static str {
        "croisée (aws-lc-rs + RustCrypto)"
    }

    fn verifier(
        &self,
        spki_der: &[u8],
        message: &[u8],
        signature: &[u8],
    ) -> Result<(), ErreurVerification> {
        let a = self.premiere.verifier(spki_der, message, signature);
        let b = self.seconde.verifier(spki_der, message, signature);
        match (a, b) {
            (Ok(()), Ok(())) => Ok(()),
            (Ok(()), Err(_)) => Err(ErreurVerification::DesaccordImplementations {
                acceptee: self.premiere.implementation(),
                refusee: self.seconde.implementation(),
            }),
            (Err(_), Ok(())) => Err(ErreurVerification::DesaccordImplementations {
                acceptee: self.seconde.implementation(),
                refusee: self.premiere.implementation(),
            }),
            (Err(e), Err(_)) => Err(e),
        }
    }
}
