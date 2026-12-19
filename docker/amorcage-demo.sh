#!/bin/sh
# Amorçage de la DÉMONSTRATION docker-compose de Tilo (docs/deploiement/docker.md).
#
#   tilo-amorcage-demo amorcer   génère, une seule fois, dans le volume ${TILO_DEMO_DIR} :
#                                - clés de signature de la chaîne serveur (ML-DSA-87 et ECDSA
#                                  P-384, PKCS#8 DER, par « tilo-backoffice cles:generer ») ;
#                                - autorité, certificat serveur et certificat de poste mTLS
#                                  (ECDSA P-384, SHA-384) ;
#                                - APP_KEY du back-office (fichier .env du répertoire courant).
#   tilo-amorcage-demo sante     contrôle /up (back-office) et /sante (serveur, mTLS).
#
# DÉMONSTRATION UNIQUEMENT : ces clés sont générées sans HSM, sans cérémonie ni séquestre et
# sont lisibles par tout conteneur qui monte le volume. Elles ne doivent JAMAIS signer des
# données fiscales réelles (CLAUDE.md, règle 2 ; ADR 0001).
set -eu

DEMO="${TILO_DEMO_DIR:-/var/lib/tilo/demo}"
SOURCE_POSTE="${TILO_DEMO_POSTE:-P-E01-P01}"
JOURS=825

amorcer() {
    if [ -f "$DEMO/AMORCE" ]; then
        echo "Amorçage de démonstration déjà fait ($DEMO) : rien à faire."
        return 0
    fi
    umask 077
    tmp="$DEMO/.amorcage-en-cours"
    rm -rf "$tmp"
    mkdir -p "$tmp/cles" "$tmp/tls" "$tmp/backoffice"

    echo "Clés de signature de DÉMONSTRATION (ML-DSA-87 + ECDSA P-384)…"
    tilo-backoffice cles:generer "$tmp/cles"

    echo "Autorité et certificats mTLS de DÉMONSTRATION (ECDSA P-384)…"
    cd "$tmp/tls"
    openssl req -x509 -new -newkey ec -pkeyopt ec_paramgen_curve:secp384r1 -sha384 -nodes \
        -keyout ca.key -out ca.pem -days "$JOURS" \
        -subj "/O=Tilo DEMONSTRATION/CN=Autorite Tilo de demonstration (NON PRODUCTION)" \
        -addext "basicConstraints=critical,CA:TRUE" \
        -addext "keyUsage=critical,keyCertSign,cRLSign" 2>/dev/null
    certificat() { # nom, CN, extensions
        openssl req -new -newkey ec -pkeyopt ec_paramgen_curve:secp384r1 -nodes \
            -keyout "$1.key" -out "$1.csr" -subj "/CN=$2" 2>/dev/null
        printf '%s\n' "$3" > "$1.ext"
        openssl x509 -req -in "$1.csr" -CA ca.pem -CAkey ca.key -CAcreateserial -sha384 \
            -days "$JOURS" -out "$1.pem" -extfile "$1.ext" 2>/dev/null
        rm -f "$1.csr" "$1.ext"
    }
    certificat serveur serveur "basicConstraints=critical,CA:FALSE
keyUsage=critical,digitalSignature
extendedKeyUsage=serverAuth
subjectAltName=DNS:serveur,DNS:localhost,IP:127.0.0.1"
    # Le CN du certificat de poste est sa source (identité mTLS, MS § 7.2).
    certificat poste "$SOURCE_POSTE" "basicConstraints=critical,CA:FALSE
keyUsage=critical,digitalSignature
extendedKeyUsage=clientAuth"
    rm -f ca.srl
    cd /tmp

    echo "APP_KEY du back-office…"
    printf 'APP_KEY=base64:%s\n' "$(openssl rand -base64 32)" > "$tmp/backoffice/.env"

    cat > "$tmp/LISEZMOI-DEMONSTRATION.txt" <<'FIN'
Volume d'amorçage de la DÉMONSTRATION docker-compose de Tilo.

Clés et certificats JETABLES, générés sans HSM ni cérémonie : ne JAMAIS les utiliser pour des
données fiscales réelles. Voir docs/deploiement/docker.md, section « Production ».
FIN
    # Lecture par les autres conteneurs (même utilisateur non root 65532).
    chmod -R u=rwX,go= "$tmp"
    for f in cles tls backoffice LISEZMOI-DEMONSTRATION.txt; do
        rm -rf "${DEMO:?}/$f"
        mv "$tmp/$f" "$DEMO/$f"
    done
    rmdir "$tmp"
    date -u +%Y-%m-%dT%H:%M:%SZ > "$DEMO/AMORCE"
    echo "Amorçage de démonstration terminé : $DEMO (NON PRODUCTION)."
}

sante() {
    bo="${TILO_DEMO_BACKOFFICE_URL:-http://backoffice:8000}"
    srv="${TILO_DEMO_SERVEUR_URL:-https://serveur:8443}"
    curl -fsS "$bo/up" > /dev/null
    echo "back-office : $bo/up OK"
    # Groupes d'échange de clés du serveur : SecP384r1MLKEM1024 ou MLKEM1024 (ADR 0001).
    curl -fsS --curves SecP384r1MLKEM1024:MLKEM1024 \
        --cacert "$DEMO/tls/ca.pem" --cert "$DEMO/tls/poste.pem" --key "$DEMO/tls/poste.key" \
        "$srv/sante" > /dev/null
    echo "serveur : $srv/sante OK (mTLS, poste $SOURCE_POSTE)"
}

case "${1:-amorcer}" in
    amorcer) amorcer ;;
    sante) sante ;;
    *)
        echo "usage : tilo-amorcage-demo [amorcer|sante]" >&2
        exit 64
        ;;
esac
