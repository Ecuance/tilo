// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Étiquette du visiteur transmise au serveur pour limiter les commandes d'une même origine.

use std::net::IpAddr;

use aws_lc_rs::hmac;

/// Ce qui identifie un client par son adresse : IPv4, ou préfixe /56 d'une IPv6, dont un abonné
/// change librement ([`tilo_tls::connexions::origine`]).
#[must_use]
pub fn reseau(ip: IpAddr) -> Vec<u8> {
    match tilo_tls::connexions::origine(ip) {
        IpAddr::V4(a) => a.octets().to_vec(),
        IpAddr::V6(a) => a.octets().to_vec(),
    }
}

/// Calcule les étiquettes. La clé est tirée au démarrage et ne quitte pas la mémoire : une
/// étiquette ne permet pas de retrouver l'adresse.
pub struct Origines(hmac::Key);

impl Origines {
    /// Clé neuve.
    pub fn nouvelles() -> Result<Self, String> {
        let mut cle = [0_u8; 64];
        aws_lc_rs::rand::fill(&mut cle).map_err(|_| "aléa indisponible".to_owned())?;
        Ok(Origines(hmac::Key::new(hmac::HMAC_SHA512, &cle)))
    }

    /// Étiquette d'une adresse ([`reseau`]).
    #[must_use]
    pub fn etiquette(&self, ip: IpAddr) -> String {
        // 128 caractères : la longueur que le serveur retient.
        hex::encode(hmac::sign(&self.0, &reseau(ip)))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn stable_par_origine_et_sans_l_adresse() {
        let o = Origines::nouvelles().unwrap();
        let e = |t: &str| o.etiquette(t.parse().unwrap());
        assert_eq!(e("192.0.2.1"), e("192.0.2.1"));
        assert_eq!(e("192.0.2.1"), e("::ffff:192.0.2.1"));
        assert_ne!(e("192.0.2.1"), e("192.0.2.2"));
        assert_eq!(e("2001:db8::1"), e("2001:db8::ffff:1"));
        assert_eq!(e("2001:db8::1"), e("2001:db8:0:1::1"));
        assert_ne!(e("2001:db8::1"), e("2001:db8:0:100::1"));
        assert_eq!(e("192.0.2.1").len(), 128);
        let autre = Origines::nouvelles().unwrap();
        assert_ne!(
            e("192.0.2.1"),
            autre.etiquette("192.0.2.1".parse().unwrap())
        );
    }
}
