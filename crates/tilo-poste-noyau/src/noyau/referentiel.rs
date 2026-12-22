// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Application du référentiel (catalogue) sur le poste (schema-catalogue-prix § 6.4 étapes 5-6,
//! § 8.3) : vérification complète du jeu reçu, enregistrement dans le cache local en ajout seul,
//! JET `REFERENTIEL_APPLIQUE` dans la chaîne réelle, bascule atomique du catalogue en mémoire.
//!
//! Un jeu altéré ou incomplet (signature de la publication, racine, empreinte d'une version,
//! cohérence à une date future) est **refusé** et inscrit au JET (`ANOMALIE_INTEGRITE`) ; le jeu
//! précédent reste en vigueur (I-CAT-25, LEG-SECU-01). Au démarrage, le dernier jeu appliqué
//! (celui que cite le dernier `REFERENTIEL_APPLIQUE` de la chaîne) est relu du cache et
//! revérifié : le poste vend hors ligne avec le jeu qu'il a appliqué, bascules futures comprises.

use std::collections::BTreeMap;

use tilo_api_types::EnregistrementDto;
use tilo_fiscal::chaine::chronologie::horodatage_canon;
use tilo_fiscal::chaine::{ContexteVerification, EnregistrementScelle};
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::jet::{CodeJet, EvenementJet};
use tilo_fiscal::numerotation::{Seq, TypeEnr};
use tilo_fiscal::politique::RegistrePolitiques;
use tilo_fiscal::referentiel::{ApplicationJeu, decoder_manifeste, verifier_publication};
use tilo_fiscal::signature::{Verificateur, verificateurs_croises};
use tilo_fiscal::trousseau::Trousseau;
use tilo_referentiel::JeuCatalogue;
use tilo_store_local::{CacheReferentiel, CleVersionCache};
use tilo_sync::ClientSync;
use tilo_sync::referentiel::JeuTelecharge;

use super::{Coeur, PosteNoyau, texte};
use crate::erreurs::ErreurNoyau;
use crate::operations::{self as op, Ctx};
use crate::referentiel::CatalogueReferentiel;
use crate::services::InstantPoste;

/// Périmètre des jeux servis aux postes.
const PERIMETRE: &str = "POSTE";

fn refus(e: impl core::fmt::Display) -> ErreurNoyau {
    ErreurNoyau::Catalogue(format!("référentiel refusé : {e}"))
}

fn cache_err(e: impl core::fmt::Display) -> ErreurNoyau {
    ErreurNoyau::Catalogue(format!("cache du référentiel : {e}"))
}

/// Jeu vérifié, prêt à être appliqué.
struct JeuVerifie {
    jeu: JeuCatalogue,
    hash: Empreinte512,
    publication: EnregistrementScelle,
    bascules_futures_nb: u64,
}

impl Coeur {
    fn ouvrir_cache(&self) -> Result<CacheReferentiel, ErreurNoyau> {
        CacheReferentiel::ouvrir(
            &self
                .cfg
                .repertoire
                .join(CacheReferentiel::nom_fichier(&self.cfg.source)),
        )
        .map_err(cache_err)
    }

    /// Vérifie une publication, le manifeste et les canons ; contrôle la cohérence du jeu à
    /// l'instant courant et à chaque bascule future.
    fn verifier_jeu(
        &self,
        trousseau: &Trousseau,
        publication: &EnregistrementScelle,
        manifeste: &[u8],
        canons: &BTreeMap<CleVersionCache, Vec<u8>>,
        inst: &InstantPoste,
    ) -> Result<JeuVerifie, ErreurNoyau> {
        let politiques = RegistrePolitiques::par_defaut();
        let verifs = verificateurs_croises();
        let verificateurs: Vec<&dyn Verificateur> =
            verifs.iter().map(|v| v as &dyn Verificateur).collect();
        let ctx = ContexteVerification {
            politiques: &politiques,
            trousseau,
            verificateurs: &verificateurs,
        };
        let etab = &self.cfg.etab_id;
        let (_, details) =
            verifier_publication(publication, etab, PERIMETRE, &ctx).map_err(refus)?;
        let jeu = JeuCatalogue::recu(manifeste, &details.jeu_hash, canons).map_err(refus)?;
        jeu.verifier_coherence(etab, inst.horodatage.ms_unix(), inst.date_metier)
            .map_err(refus)?;
        let (_, bascules_futures_nb) =
            jeu.bascules_futures(inst.horodatage.ms_unix(), inst.date_metier);
        Ok(JeuVerifie {
            jeu,
            hash: details.jeu_hash,
            publication: publication.clone(),
            bascules_futures_nb,
        })
    }

    /// Refuse le retour à une publication **antérieure** à celle que la chaîne cite en dernier :
    /// une ancienne publication reste bien signée, mais la réappliquer ferait vendre à des prix
    /// et des taux périmés.
    ///
    /// Un serveur restauré repart d'un numéro inférieur : ses **nouvelles** publications, datées
    /// après la dernière application de ce poste, sont acceptées. Il suffit donc de republier.
    fn controler_anteriorite(&self, publication: &EnregistrementScelle) -> Result<(), ErreurNoyau> {
        let Some((derniere, appliquee_le)) = &self.reel.dernier_referentiel else {
            return Ok(());
        };
        let nouvelle = publication.reference();
        let precedente = &derniere.publication_ref;
        let posterieure = nouvelle.source_id == precedente.source_id
            && (nouvelle.seq > precedente.seq || nouvelle == *precedente);
        let republiee = horodatage_canon(publication).is_some_and(|h| h > *appliquee_le);
        if posterieure || republiee {
            return Ok(());
        }
        Err(refus(format!(
            "publication n° {} antérieure à la publication n° {} déjà appliquée ; si le serveur \
             a été restauré, publier de nouveau le référentiel",
            nouvelle.seq, precedente.seq
        )))
    }

    /// Inscrit le refus d'une publication, une seule fois tant que la même, pour le même motif, est présentée à chaque
    /// cycle de synchronisation.
    fn signaler_refus(
        &mut self,
        publication: Empreinte512,
        inst: InstantPoste,
        erreur: &ErreurNoyau,
    ) -> Result<(), ErreurNoyau> {
        let refuse = (publication, erreur.to_string());
        if self.referentiel_refuse.as_ref() != Some(&refuse) {
            self.anomalie_referentiel(inst, &refuse.1)?;
            self.referentiel_refuse = Some(refuse);
        }
        Ok(())
    }

    /// `ANOMALIE_INTEGRITE` (gravité critique) dans la chaîne réelle.
    fn anomalie_referentiel(
        &mut self,
        inst: InstantPoste,
        detail: &str,
    ) -> Result<(), ErreurNoyau> {
        let x = ctx!(self, inst);
        op::jet(
            &mut self.reel,
            &x,
            CodeJet::AnomalieIntegrite,
            vec![
                ("nature", texte("REFERENTIEL")),
                ("invariant_id", texte("I-CAT-25")),
                ("source", texte(self.cfg.source.as_str())),
                ("detail", texte(detail)),
            ],
        )?;
        Ok(())
    }

    /// Enregistre (cache), journalise (`REFERENTIEL_APPLIQUE`) et installe un jeu vérifié.
    fn appliquer_verifie(
        &mut self,
        catalogue: &CatalogueReferentiel,
        v: JeuVerifie,
        nouvelles: &BTreeMap<CleVersionCache, Vec<u8>>,
        inst: InstantPoste,
    ) -> Result<Empreinte512, ErreurNoyau> {
        let precedent = catalogue.jeu_courant()?;
        let publication =
            serde_json::to_vec(&EnregistrementDto::from(&v.publication)).map_err(cache_err)?;
        let manifeste = v.jeu.manifeste().map_err(refus)?;
        let mut cache = self.ouvrir_cache()?;
        let ms = inst.horodatage.ms_unix();
        cache
            .enregistrer_jeu(
                v.hash.octets().as_slice(),
                &manifeste,
                &publication,
                nouvelles,
                ms,
            )
            .map_err(cache_err)?;
        // Ligne inscrite avant le JET, au seq qu'il recevra (verrou du cœur tenu).
        let seq = self.reel.tete()?.seq.saturating_add(1);
        cache
            .noter_application(v.hash.octets().as_slice(), seq, ms)
            .map_err(cache_err)?;
        let application = ApplicationJeu {
            hash_jeu: v.hash,
            nb_versions: u64::try_from(v.jeu.versions().len()).map_err(refus)?,
            jeu_precedent: precedent,
            publication_ref: v.publication.reference(),
            bascules_futures_nb: v.bascules_futures_nb,
        };
        let details = application.details().map_err(refus)?;
        let x = ctx!(self, inst);
        let enr = op::jet(&mut self.reel, &x, CodeJet::ReferentielApplique, details)?;
        if enr.en_tete.seq.get() != seq {
            return Err(ErreurNoyau::Bloque(format!(
                "REFERENTIEL_APPLIQUE au seq {} au lieu de {seq}",
                enr.en_tete.seq
            )));
        }
        catalogue.installer(v.jeu, v.hash)?;
        tracing::info!(jeu = %v.hash.en_hex(), seq, "référentiel appliqué");
        Ok(v.hash)
    }

    /// Dernier jeu appliqué : application du cache dont le JET `REFERENTIEL_APPLIQUE` existe
    /// dans la chaîne réelle avec la même racine.
    fn derniere_application(
        &self,
        cache: &CacheReferentiel,
    ) -> Result<Option<(ApplicationJeu, Vec<u8>)>, ErreurNoyau> {
        for a in cache.applications().map_err(cache_err)? {
            let Ok(seq) = Seq::depuis_lecture(a.jet_seq) else {
                continue;
            };
            let enrs = self
                .reel
                .store
                .lire_chaine(&self.cfg.source, seq, 1)
                .map_err(ErreurNoyau::depuis_store)?;
            let Some(enr) = enrs.first().filter(|e| e.en_tete.type_enr == TypeEnr::JET) else {
                continue;
            };
            let Ok(ev) = EvenementJet::depuis_canon(&enr.canon) else {
                continue;
            };
            match ApplicationJeu::depuis_evenement(&ev) {
                Ok(app) if app.hash_jeu.octets().as_slice() == a.jeu_hash.as_slice() => {
                    return Ok(Some((app, a.jeu_hash)));
                }
                _ => {}
            }
        }
        Ok(None)
    }
}

impl PosteNoyau {
    /// Recharge et revérifie, au démarrage, le dernier jeu appliqué par ce poste. `Ok(None)` si
    /// aucun jeu n'a encore été appliqué ; un cache altéré est refusé et inscrit au JET.
    pub fn charger_referentiel(
        &self,
        catalogue: &CatalogueReferentiel,
        trousseau_serveur: &Trousseau,
    ) -> Result<Option<Empreinte512>, ErreurNoyau> {
        let mut coeur = self.verrou()?;
        let inst = coeur.maintenant()?;
        let cache = coeur.ouvrir_cache()?;
        let Some((application, hash)) = coeur.derniere_application(&cache)? else {
            return Ok(None);
        };
        // Le cache n'est pas scellé : s'il a perdu la dernière application que cite la chaîne, il
        // rendrait un jeu plus ancien.
        let perimee = coeur
            .reel
            .dernier_referentiel
            .as_ref()
            .is_some_and(|(d, _)| {
                d.hash_jeu != application.hash_jeu
                    || d.publication_ref != application.publication_ref
            });
        let verifie = if perimee {
            Err(cache_err(
                "dernier jeu appliqué absent, un jeu antérieur n'est pas rechargé",
            ))
        } else {
            Ok(())
        }
        .and_then(|()| cache.charger(&hash).map_err(cache_err))
        .and_then(|j| j.ok_or_else(|| cache_err("jeu appliqué absent du cache")))
        .and_then(|j| {
            let dto: EnregistrementDto =
                serde_json::from_slice(&j.publication).map_err(cache_err)?;
            let publication = EnregistrementScelle::try_from(&dto).map_err(cache_err)?;
            // Le cache garde la première publication d'un jeu ; le même jeu a pu être republié
            // depuis (retour à un tarif, serveur restauré). L'identité exigée est donc celle du
            // **contenu** : publication authentique, et racine égale à celle que cite le JET.
            let v = coeur.verifier_jeu(
                trousseau_serveur,
                &publication,
                &j.manifeste,
                &j.canons,
                &inst,
            )?;
            if v.hash != application.hash_jeu {
                return Err(refus("jeu différent de celui cité par le JET"));
            }
            Ok(v)
        });
        drop(cache);
        match verifie {
            Ok(v) => {
                let h = v.hash;
                catalogue.installer(v.jeu, h)?;
                Ok(Some(h))
            }
            Err(e) => {
                coeur.anomalie_referentiel(inst, &e.to_string())?;
                Err(e)
            }
        }
    }

    /// Applique un jeu téléchargé : complète les canons par ceux du cache, vérifie tout, puis
    /// enregistre, journalise et bascule. Un jeu refusé laisse le jeu précédent en vigueur et
    /// est inscrit au JET (`ANOMALIE_INTEGRITE`).
    // F-SYN-05 : Distribution du référentiel.
    pub fn appliquer_referentiel(
        &self,
        catalogue: &CatalogueReferentiel,
        trousseau_serveur: &Trousseau,
        telecharge: &JeuTelecharge,
    ) -> Result<Empreinte512, ErreurNoyau> {
        let mut coeur = self.verrou()?;
        let inst = coeur.maintenant()?;
        if catalogue.jeu_courant()? == Some(telecharge.details.jeu_hash) {
            return Ok(telecharge.details.jeu_hash);
        }
        let verifie = (|| {
            let cache = coeur.ouvrir_cache()?;
            let mut canons = telecharge.canons.clone();
            for m in decoder_manifeste(&telecharge.manifeste).map_err(refus)? {
                let cle = (m.domaine, m.objet_id, m.version);
                if !canons.contains_key(&cle)
                    && let Some(c) = cache.canon(&cle).map_err(cache_err)?
                {
                    canons.insert(cle, c);
                }
            }
            let v = coeur.verifier_jeu(
                trousseau_serveur,
                &telecharge.publication,
                &telecharge.manifeste,
                &canons,
                &inst,
            )?;
            // Après la vérification : une publication non authentique n'a pas de rang.
            coeur.controler_anteriorite(&v.publication)?;
            Ok(v)
        })();
        match verifie {
            Ok(v) => coeur.appliquer_verifie(catalogue, v, &telecharge.canons, inst),
            Err(e) => {
                coeur.signaler_refus(telecharge.publication.hash, inst, &e)?;
                Err(e)
            }
        }
    }

    /// Synchronisation descendante : télécharge le jeu publié s'il a changé (sans tenir le
    /// verrou pendant l'échange réseau) puis l'applique. `Ok(None)` : rien de nouveau.
    pub async fn synchroniser_referentiel(
        &self,
        client: &ClientSync,
        catalogue: &CatalogueReferentiel,
    ) -> Result<Option<Empreinte512>, ErreurNoyau> {
        let (resultat, hors_ligne) = match self.descendre_referentiel(client, catalogue).await {
            Ok(r) => (r, false),
            Err(e) => (Err(e), true),
        };
        // Un refus reste affiché jusqu'à la prochaine réponse du serveur ; une simple coupure ne
        // l'efface pas et n'en crée pas (l'état du réseau est affiché à part).
        if !hors_ligne {
            self.verrou()?.sync.erreur_referentiel =
                resultat.as_ref().err().map(ToString::to_string);
        }
        resultat
    }

    /// Échange et application ; l'erreur externe est une coupure du réseau, l'interne un refus.
    #[allow(clippy::type_complexity)]
    async fn descendre_referentiel(
        &self,
        client: &ClientSync,
        catalogue: &CatalogueReferentiel,
    ) -> Result<Result<Option<Empreinte512>, ErreurNoyau>, ErreurNoyau> {
        let (etab, chemin) = {
            let coeur = self.verrou()?;
            (
                coeur.cfg.etab_id.clone(),
                coeur
                    .cfg
                    .repertoire
                    .join(CacheReferentiel::nom_fichier(&coeur.cfg.source)),
            )
        };
        let connues = CacheReferentiel::ouvrir(&chemin)
            .and_then(|c| c.versions_connues())
            .map_err(cache_err)?;
        let courant = catalogue.jeu_courant()?;
        let telecharge = client
            .telecharger_referentiel(&etab, courant.as_ref(), &connues)
            .await;
        match telecharge {
            Ok(None) => Ok(Ok(None)),
            Ok(Some(t)) => Ok(self
                .appliquer_referentiel(catalogue, client.trousseau_serveur(), &t)
                .map(Some)),
            Err(tilo_sync::ErreurSync::ReferentielInvalide(e)) => {
                let mut coeur = self.verrou()?;
                let inst = coeur.maintenant()?;
                coeur.anomalie_referentiel(inst, &e.to_string())?;
                Ok(Err(refus(e)))
            }
            Err(e) => {
                let erreur = ErreurNoyau::Catalogue(format!(
                    "synchronisation du référentiel : {}",
                    crate::sync::message_operateur(&e)
                ));
                if matches!(e, tilo_sync::ErreurSync::Reseau { .. }) {
                    Err(erreur)
                } else {
                    Ok(Err(erreur))
                }
            }
        }
    }
}
