// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Consultation des tickets scellés, **en lecture seule**, relus depuis la base locale
//! (`tilo-store-local`) : persistants après redémarrage, paginés, filtrés par journée
//! commerciale ou par session. Aucune écriture, aucun JET (la consultation à l'écran n'est ni une
//! impression ni un duplicata, INA § 8).

use tilo_fiscal::numerotation::{NumDoc, Seq, TypeEnr};
use tilo_fiscal::temps::DateMetier;
use tilo_fiscal::ticket::{TicketCanonV1, numero_document};
use tilo_scellement::moteur::ModeCloture;
use tilo_store_local::FiltreConsultation;

use super::{Coeur, PosteNoyau};
use crate::chaine::Chaine;
use crate::erreurs::{ErreurNoyau, donnee};
use crate::ipc::{FiltreTicketsDto, PageTickets, VueResumeTicket, VueTicket};
use crate::vues::{marquages, mode_poste, vue_ticket};
use tilo_fiscal::domaine::Mode;

/// Taille de page par défaut.
const PAGE_DEFAUT: u32 = 50;
/// Taille de page maximale.
const PAGE_MAX: u32 = 200;

fn date(texte: Option<&str>, champ: &str) -> Result<Option<DateMetier>, ErreurNoyau> {
    texte
        .filter(|t| !t.trim().is_empty())
        .map(|t| {
            DateMetier::depuis_texte(t.trim()).map_err(|e| {
                ErreurNoyau::Metier(format!("{champ} invalide (AAAA-MM-JJ attendu) : {e}"))
            })
        })
        .transpose()
}

/// Page de tickets d'une chaîne, du plus récent au plus ancien.
fn page<M: ModeCloture>(c: &Chaine<M>, f: &FiltreTicketsDto) -> Result<PageTickets, ErreurNoyau> {
    let date_du = date(f.date_du.as_deref(), "date de début")?;
    let date_au = date(f.date_au.as_deref(), "date de fin")?;
    if let (Some(du), Some(au)) = (date_du, date_au)
        && du > au
    {
        return Err(ErreurNoyau::Metier(
            "la date de début est postérieure à la date de fin".to_owned(),
        ));
    }
    let limite = f.limite.unwrap_or(PAGE_DEFAUT).clamp(1, PAGE_MAX);
    let taille = usize::try_from(limite).unwrap_or(usize::MAX);
    let mut curseur = f
        .avant_seq
        .map(Seq::depuis_lecture)
        .transpose()
        .map_err(|e| ErreurNoyau::Metier(format!("curseur de page invalide : {e}")))?;
    let mut tickets = Vec::with_capacity(taille);
    // Pagination par curseur `seq` ; le filtre de session s'applique après décodage du canon,
    // d'où des lectures successives jusqu'à remplir la page ou épuiser la chaîne.
    let suivant = 'lecture: loop {
        let lot = c
            .store
            .consulter(
                &c.source,
                &FiltreConsultation {
                    type_enr: TypeEnr::TICKET,
                    date_du,
                    date_au,
                    avant_seq: curseur,
                    // Un de plus que la page : savoir s'il reste des tickets après elle.
                    limite: taille.saturating_add(1),
                },
            )
            .map_err(ErreurNoyau::depuis_store)?;
        let plein = lot.len() > taille;
        let n = lot.len();
        for (i, enr) in lot.iter().enumerate() {
            curseur = Some(enr.en_tete.seq);
            let canon = TicketCanonV1::depuis_enregistrement(enr).map_err(donnee)?;
            let session_seq = canon.session.as_ref().map(|s| s.seq.get());
            if f.session_seq.is_some_and(|s| session_seq != Some(s)) {
                continue;
            }
            let vue = vue_ticket(enr, &canon, &[]);
            tickets.push(VueResumeTicket {
                corrige: c.corrections.contains_key(&vue.numero),
                numero: vue.numero,
                seq: vue.seq,
                nature: vue.nature,
                date_metier: vue.date_metier,
                horodatage: vue.horodatage,
                ttc: vue.totaux.ttc,
                operateur: vue.operateur,
                session_seq,
                origine: vue.origine,
                hors_ligne: vue.hors_ligne,
            });
            if tickets.len() >= taille {
                let reste = i.saturating_add(1) < n;
                break 'lecture reste.then(|| enr.en_tete.seq.get());
            }
        }
        if !plein {
            break None;
        }
    };
    Ok(PageTickets {
        mode: mode_poste(M::MODE),
        marquages: marquages(M::MODE),
        suivant,
        tickets,
    })
}

/// Ticket d'une chaîne par son numéro (`<etab>-<poste>-<num_doc>`), relu depuis la base.
fn lire<M: ModeCloture>(c: &Chaine<M>, numero: &str) -> Result<VueTicket, ErreurNoyau> {
    let inconnu = || ErreurNoyau::DocumentInconnu(numero.to_owned());
    let num_doc = numero
        .rsplit('-')
        .next()
        .and_then(|n| n.parse::<u64>().ok())
        .and_then(|n| NumDoc::depuis_lecture(n).ok())
        .ok_or_else(inconnu)?;
    if numero_document(&c.source, num_doc) != numero {
        return Err(inconnu());
    }
    let enr = c
        .store
        .lire_document(&c.source, &TypeEnr::TICKET, num_doc)
        .map_err(ErreurNoyau::depuis_store)?
        .ok_or_else(inconnu)?;
    let canon = TicketCanonV1::depuis_enregistrement(&enr).map_err(donnee)?;
    Ok(vue_ticket(&enr, &canon, &[]))
}

impl Coeur {
    fn page_tickets(&self, f: &FiltreTicketsDto) -> Result<PageTickets, ErreurNoyau> {
        match self.mode {
            Mode::Reel => page(&self.reel, f),
            Mode::Formation => page(&self.formation, f),
        }
    }

    fn lire_ticket(&self, numero: &str) -> Result<VueTicket, ErreurNoyau> {
        match self.mode {
            Mode::Reel => lire(&self.reel, numero),
            Mode::Formation => lire(&self.formation, numero),
        }
    }
}

impl PosteNoyau {
    /// Tickets scellés du mode courant (base réelle ou base de formation), du plus récent au
    /// plus ancien, relus depuis la base locale : persistants après redémarrage. Lecture seule.
    pub fn tickets(&self, filtre: &FiltreTicketsDto) -> Result<PageTickets, ErreurNoyau> {
        self.verrou()?.page_tickets(filtre)
    }

    /// Ticket scellé du mode courant, relu depuis la base locale (sans JET ni marquage
    /// « DUPLICATA » : consultation à l'écran seulement).
    pub fn lire_ticket(&self, numero: &str) -> Result<VueTicket, ErreurNoyau> {
        self.verrou()?.lire_ticket(numero)
    }
}
