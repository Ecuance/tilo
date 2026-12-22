// Écran de cuisine Tilo (F-RES-07) : affichage seul, aucun calcul (les bons viennent du serveur).
"use strict";
(function () {
  var CLE = "tilo-kds-jeton";
  var PERIODE_MS = 2000;
  // Au-delà, le serveur est considéré comme injoignable.
  var DELAI_MS = 10000;
  // Après une action, le même bouton change de sens (« Prêt », puis « Servi ») : pas de double appui.
  var VERROU_MS = 1500;

  var fragment = new URLSearchParams(location.hash.slice(1)).get("jeton");
  // L'onglet garde son écran ; le stockage local le retrouve après un redémarrage de la tablette.
  if (fragment) {
    sessionStorage.setItem(CLE, fragment);
    localStorage.setItem(CLE, fragment);
    history.replaceState(null, "", location.pathname);
  }
  var jeton = sessionStorage.getItem(CLE) || localStorage.getItem(CLE);
  var zone = document.getElementById("bons");
  var message = document.getElementById("message");
  var coupure = document.getElementById("coupure");
  var refus = document.getElementById("refus");
  var actualise = document.getElementById("actualise");
  var recu = null;
  // Bons dont le bouton est bloqué : demande en cours, ou tout juste répondue.
  var verrous = {};
  // Change à chaque action : une lecture commencée avant elle est périmée.
  var generation = 0;

  function quantite(milli) {
    return milli % 1000 === 0 ? String(milli / 1000) : (milli / 1000).toFixed(3).replace(".", ",");
  }
  function heure(date, secondes) {
    return date.toLocaleTimeString("fr-FR", {
      hour: "2-digit", minute: "2-digit", second: secondes ? "2-digit" : undefined
    });
  }
  function element(nom, texte) {
    var e = document.createElement(nom);
    if (texte !== undefined) e.textContent = texte;
    return e;
  }
  function appel(chemin, options) {
    options.headers = Object.assign({ "Authorization": "Bearer " + jeton }, options.headers);
    options.cache = "no-store";
    options.signal = AbortSignal.timeout(DELAI_MS);
    return fetch(chemin, options);
  }
  function bloquer(bon, oui) {
    if (oui) verrous[bon] = true; else delete verrous[bon];
    zone.querySelectorAll("button").forEach(function (b) {
      if (b.dataset.bon === bon) b.disabled = oui;
    });
  }
  function marquer(bon, etat) {
    if (verrous[bon]) return;
    bloquer(bon, true);
    generation += 1;
    refus.textContent = "";
    appel("/api/cuisine/bons/" + encodeURIComponent(bon) + "/etat", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ etat: etat })
    }).then(function (r) {
      if (r.ok) return;
      return r.json().catch(function () { return {}; }).then(function (e) {
        refus.textContent = "Refusé : " + (e.message || "service indisponible") + ".";
      });
    }).catch(function () {
      refus.textContent = "Action peut-être non enregistrée : vérifiez le bon, puis recommencez.";
    }).then(function () {
      generation += 1;
      setTimeout(function () { bloquer(bon, false); }, VERROU_MS);
      return lire();
    });
  }
  function details(b) {
    var origine = { BORNE: " · borne, suivi en caisse", SITE: " · suivi au planning" }[b.origine] || "";
    var quand = b.pour ? "" : " · " + heure(new Date(b.emis_le));
    var rang = b.origine === "POSTE" ? " · bon " + b.rang : "";
    return b.libelle_poste + rang + quand + origine;
  }
  function afficher(vue) {
    document.getElementById("titre").textContent =
      vue.libelle + (vue.poste_preparation ? " — " + vue.poste_preparation : "");
    zone.replaceChildren();
    vue.bons.forEach(function (b) {
      var carte = element("article");
      carte.className = "bon " + b.nature + " " + b.etat;
      var titre = (b.table ? "Table " + b.table : b.source) +
        (b.couverts ? " · " + b.couverts + " couv." : "") +
        (b.pour ? " · pour " + b.pour : "");
      carte.appendChild(element("h2", (b.nature === "ANNULATION" ? "ANNULATION — " : "") + titre));
      carte.appendChild(element("small", details(b)));
      var liste = element("ul");
      b.lignes.forEach(function (l) {
        liste.appendChild(element("li", quantite(l.quantite_milli) + " × " + l.libelle));
      });
      carte.appendChild(liste);
      if (b.origine === "POSTE") {
        var suivant = b.etat === "RECU" ? "PRET" : "SERVI";
        var bouton = element("button", suivant === "PRET" ? "Prêt" : "Servi");
        bouton.dataset.bon = b.bon_id;
        bouton.disabled = !!verrous[b.bon_id];
        bouton.addEventListener("click", function () { marquer(b.bon_id, suivant); });
        carte.appendChild(bouton);
      }
      zone.appendChild(carte);
    });
    message.textContent = vue.avertissement ? "Attention : " + vue.avertissement + "." :
      (vue.bons.length === 0 ? "Aucun bon en cours." : "");
  }
  function signaler(texte) {
    coupure.textContent = texte;
    coupure.hidden = !texte;
    zone.classList.toggle("perimes", !!texte);
  }
  // Rend vrai s'il faut continuer à lire.
  function lire() {
    var debut = generation;
    return appel("/api/cuisine/bons", {}).then(function (r) {
      if (r.status === 401) {
        zone.replaceChildren();
        message.textContent = "";
        signaler("Écran non reconnu ou révoqué : ouvrir l'adresse remise à son enregistrement.");
        return false;
      }
      if (!r.ok) throw new Error();
      return r.json().then(function (vue) {
        recu = new Date();
        actualise.textContent = "Actualisé à " + heure(recu, true);
        signaler("");
        if (debut === generation) afficher(vue);
        return true;
      });
    }).catch(function () {
      signaler("Serveur injoignable. " + (recu
        ? "Bons affichés : ceux de " + heure(recu, true) + ", peut-être dépassés."
        : "Aucun bon reçu."));
      return true;
    });
  }
  function tour() {
    lire().then(function (suite) { if (suite) setTimeout(tour, PERIODE_MS); });
  }
  if (jeton) tour();
  else signaler("Écran non enregistré : ouvrir l'adresse remise à son enregistrement.");
})();
