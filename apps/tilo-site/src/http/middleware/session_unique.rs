// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Requêtes d'une même session, une à la fois (F-WEB-02, F-WEB-04).
//!
//! Le cadre lit toute la session au début d'une requête et la réécrit à la fin, même pour une
//! simple lecture. Sans verrou, l'actualisation d'un onglet de suivi pendant l'envoi d'une commande
//! dans un autre effacerait le secret de cette commande et ferait revenir le panier.
//!
//! Une instance par site : le verrou est en mémoire.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use laravel::http::{Method, Middleware, Next, Request, Response};

use super::Debit;

/// Au-delà, les verrous que plus personne ne tient sont oubliés.
const VERROUS_GARDES: usize = 1024;

type Verrou = Arc<tokio::sync::Mutex<()>>;

/// Sérialise les requêtes d'une même session. À placer entre `EncryptCookies` et `StartSession`.
#[derive(Clone, Debug, Default)]
pub struct SessionUnique(Arc<Mutex<HashMap<String, Verrou>>>);

impl SessionUnique {
    fn verrou(&self, session: String) -> Verrou {
        let mut verrous = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if verrous.len() >= VERROUS_GARDES {
            verrous.retain(|_, v| Arc::strong_count(v) > 1);
        }
        Arc::clone(verrous.entry(session).or_default())
    }
}

impl Middleware for SessionUnique {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let session = request.cookie(&laravel::config().session.cookie);
        let lecture = matches!(*request.method(), Method::GET | Method::HEAD);
        let verrou = session.map(|s| self.verrou(s));
        let suite = async move {
            let _tenu = match &verrou {
                Some(v) => Some(v.lock().await),
                None => None,
            };
            if verrou.is_none() {
                return Debit::NOUVEAUX.handle(request, next).await;
            }
            Ok(next.run(request).await)
        };
        if lecture {
            return suite.await;
        }
        // Un navigateur qui coupe la connexion n'interrompt pas un envoi : la session retient la
        // commande enregistrée, et le client la retrouve à sa page suivante.
        laravel::task::spawn(suite).await?
    }
}
