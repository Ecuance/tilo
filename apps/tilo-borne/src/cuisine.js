// Écran de cuisine Tilo (F-RES-07) : affichage seul, aucun calcul (les bons viennent du serveur).
"use strict";
(function () {
  var cle = "tilo-kds-jeton";
  var fragment = new URLSearchParams(location.hash.slice(1)).get("jeton");
  if (fragment) {
    sessionStorage.setItem(cle, fragment);
    history.replaceState(null, "", location.pathname);
  }
  var jeton = sessionStorage.getItem(cle);
  var zone = document.getElementById("bons");
  var message = document.getElementById("message");

  function quantite(milli) {
    return milli % 1000 === 0 ? String(milli / 1000) : (milli / 1000).toFixed(3).replace(".", ",");
  }
  function heure(iso) {
    var d = new Date(iso);
    return d.toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
  }
  function element(nom, texte) {
    var e = document.createElement(nom);
    if (texte !== undefined) e.textContent = texte;
    return e;
  }
  function marquer(bon, etat) {
    fetch("/api/cuisine/bons/" + encodeURIComponent(bon) + "/etat", {
      method: "POST",
      headers: { "Authorization": "Bearer " + jeton, "Content-Type": "application/json" },
      body: JSON.stringify({ etat: etat })
    }).then(function (r) {
      if (r.ok) { rafraichir(); return; }
      return r.json().then(function (e) { message.textContent = "Refusé : " + e.message; });
    }).catch(function () { message.textContent = "Erreur : serveur indisponible"; });
  }
  function afficher(vue) {
    document.getElementById("titre").textContent =
      vue.libelle + (vue.poste_preparation ? " — " + vue.poste_preparation : "");
    zone.replaceChildren();
    vue.bons.forEach(function (b) {
      var carte = element("article");
      carte.className = "bon " + b.nature + " " + b.etat;
      var titre = (b.table ? "Table " + b.table : b.source) +
        (b.couverts ? " · " + b.couverts + " couv." : "");
      carte.appendChild(element("h2", (b.nature === "ANNULATION" ? "ANNULATION — " : "") + titre));
      carte.appendChild(element("small", b.libelle_poste + " · bon " + b.rang + " · " + heure(b.emis_le) +
        (b.origine === "BORNE" ? " · borne" : "")));
      var liste = element("ul");
      b.lignes.forEach(function (l) {
        liste.appendChild(element("li", quantite(l.quantite_milli) + " × " + l.libelle));
      });
      carte.appendChild(liste);
      if (b.origine === "POSTE") {
        var suivant = b.etat === "RECU" ? "PRET" : "SERVI";
        var bouton = element("button", suivant === "PRET" ? "Prêt" : "Servi");
        bouton.addEventListener("click", function () { marquer(b.bon_id, suivant); });
        carte.appendChild(bouton);
      }
      zone.appendChild(carte);
    });
    message.textContent = vue.avertissement ? "Attention : " + vue.avertissement :
      (vue.bons.length === 0 ? "Aucun bon en cours." : "");
  }
  function rafraichir() {
    document.getElementById("heure").textContent = new Date().toLocaleTimeString("fr-FR");
    if (!jeton) {
      message.textContent = "Écran non enregistré : ouvrir l'adresse remise par l'outil ecran_cuisine_enregistrer.";
      return;
    }
    fetch("/api/cuisine/bons", { headers: { "Authorization": "Bearer " + jeton } })
      .then(function (r) {
        if (!r.ok) throw new Error(r.status === 401 ? "écran non reconnu ou révoqué" : "serveur indisponible");
        return r.json();
      })
      .then(afficher)
      .catch(function (e) { message.textContent = "Erreur : " + e.message; });
  }
  rafraichir();
  setInterval(rafraichir, 2000);
})();
