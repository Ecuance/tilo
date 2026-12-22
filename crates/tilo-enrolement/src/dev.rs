// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! PKI **de démonstration** (fonctionnalité `pki-dev`) : aucune valeur probante, jamais en
//! exploitation réelle, jamais dans le dépôt, jamais activée par un binaire livré (seulement le
//! simulateur et les dev-dependencies ; contrôle : `cargo tree -e features`).
//!
//! - [`AutoriteEnrolement::charger_ou_creer`] : autorité auto-signée créée à la volée ; elle signe
//!   aussi le certificat du serveur de développement ([`AutoriteEnrolement::certificat_serveur`]).
//!   Une seule autorité pour les deux rôles : simplification de démonstration (en production, PKI
//!   des postes et PKI du serveur distinctes, MS § 7.1).
//! - [`siret_fictif`] : SIRET de démonstration (clé de Luhn) pour un établissement sans SIRET.

use std::path::Path;

use rcgen::{KeyPair, PKCS_ECDSA_P384_SHA384};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};

use crate::{
    AutoriteEnrolement, ErreurPki, LISEZMOI_AUTORITE, Usage, charger_certificat, crypto,
    ecrire_nouveau, ecrire_secret, parametres_autorite,
};

/// Nom commun de l'autorité de démonstration.
pub const NOM_AUTORITE: &str = "Tilo autorite de demonstration (aucune valeur probante)";

impl AutoriteEnrolement {
    /// Charge l'autorité de `<racine>/autorite/` (`ca.pem`, `ca.cle.pem`), ou crée une autorité
    /// **de démonstration** auto-signée. Un jeu incomplet (un seul des deux fichiers) est refusé.
    pub fn charger_ou_creer(racine: &Path) -> Result<Self, ErreurPki> {
        let repertoire = racine.join(Self::DOSSIER);
        let cert = repertoire.join("ca.pem");
        let cle = repertoire.join("ca.cle.pem");
        match (cert.exists(), cle.exists()) {
            (true, true) => {}
            (false, false) => {
                let paire = KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384).map_err(crypto)?;
                let certificat = parametres_autorite(NOM_AUTORITE)?
                    .self_signed(&paire)
                    .map_err(crypto)?;
                ecrire_secret(&cle, paire.serialize_pem().as_bytes())?;
                ecrire_nouveau(&cert, certificat.pem().as_bytes())?;
                ecrire_nouveau(
                    &repertoire.join("LISEZMOI.txt"),
                    LISEZMOI_AUTORITE.as_bytes(),
                )?;
            }
            _ => {
                return Err(ErreurPki::Dossier(format!(
                    "autorité incomplète dans {} : refus de la régénérer",
                    repertoire.display()
                )));
            }
        }
        Self::charger(racine)
    }

    /// Certificat du serveur de développement (CN `SRV-…`, noms `127.0.0.1` et `localhost`),
    /// créé au premier appel dans `<racine>/autorite/serveur-<cn>.pem` puis relu.
    pub fn certificat_serveur(
        &self,
        cn: &str,
    ) -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>), ErreurPki> {
        let cert = self.repertoire.join(format!("serveur-{cn}.pem"));
        let cle = self.repertoire.join(format!("serveur-{cn}.cle.pem"));
        if !cert.exists() || !cle.exists() {
            let (c, k) = self.emettre(
                cn,
                &["127.0.0.1".to_owned(), "localhost".to_owned()],
                Usage::Serveur,
            )?;
            ecrire_secret(&cle, k.as_bytes())?;
            ecrire_nouveau(&cert, c.as_bytes())?;
        }
        charger_certificat(&cert, &cle)
    }
}

/// SIRET fictif de démonstration : SIREN suivi du plus petit NIC qui satisfait la clé de Luhn.
#[must_use]
pub fn siret_fictif(siren: &str) -> String {
    for nic in 0..100_000u32 {
        let candidat = format!("{siren}{nic:05}");
        let somme: u32 = candidat
            .bytes()
            .rev()
            .enumerate()
            .map(|(i, c)| {
                let d = u32::from(c.saturating_sub(b'0'));
                if i % 2 == 1 {
                    let x = d * 2;
                    if x > 9 { x - 9 } else { x }
                } else {
                    d
                }
            })
            .sum();
        if somme.is_multiple_of(10) {
            return candidat;
        }
    }
    format!("{siren}00000")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::DossierPoste;

    #[test]
    fn autorite_dossier_et_certificats() {
        let dir = tempfile::tempdir().unwrap();
        let a = AutoriteEnrolement::charger_ou_creer(dir.path()).unwrap();
        let b = AutoriteEnrolement::charger_ou_creer(dir.path()).unwrap();
        assert_eq!(
            a.certificat_pem, b.certificat_pem,
            "autorité relue, jamais régénérée"
        );
        // L'autorité créée est ensuite relue par le chargement de production.
        let c = AutoriteEnrolement::charger(dir.path()).unwrap();
        assert_eq!(a.certificat_pem, c.certificat_pem);
        let d = DossierPoste::nouveau(dir.path(), "P-PIZZ-P01");
        d.generer_cles("reel").unwrap();
        d.ecrire_certificat(&c, "P-PIZZ-P01").unwrap();
        let (chaine, cle) = charger_certificat(&d.certificat(), &d.cle_certificat()).unwrap();
        // Le certificat émis par l'autorité relue est accepté par une configuration TLS.
        let (srv, cle_srv) = a.certificat_serveur("SRV-DEV").unwrap();
        assert!(tilo_tls::config_client(a.racines().unwrap(), chaine, cle).is_ok());
        assert!(tilo_tls::config_serveur(srv, cle_srv, b.racines().unwrap()).is_ok());
    }

    #[test]
    fn siret_fictif_luhn() {
        assert_eq!(siret_fictif("000000000"), "00000000000000");
        assert_eq!(siret_fictif("123456789").len(), 14);
    }
}
