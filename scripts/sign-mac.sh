#!/bin/bash
# Signs a FogChamp.app built on this Mac. build-mac.sh runs it:
#
#   bash scripts/sign-mac.sh <FogChamp.app> <work folder>
#
# macOS remembers Accessibility and Screen Recording by the app's signature.
# Without a certificate every build counts as a new app and has to be allowed
# again. So the first run makes a certificate for this Mac only, in a keychain
# of its own in <work folder>/signing, and later builds use the same one. No
# Apple account, no password prompt, and your own keychain is not touched.
# Keep that folder private: whoever has it can sign an app as this one.
# Deleting it does no harm, but the next build must be allowed again.

set -uo pipefail

APP="$1"
DIR="$2/signing"
KEYCHAIN="$DIR/fogchamp.keychain-db"
SSL=/usr/bin/openssl # Homebrew's makes files that macOS cannot import

make_certificate() {
  security delete-keychain "$KEYCHAIN" >/dev/null 2>&1
  rm -rf "$DIR"
  mkdir -p "$DIR" && chmod 700 "$DIR" || return 1
  (
    umask 077
    cd "$DIR" || exit 1
    cat > cert.conf <<'CONF'
[req]
prompt = no
distinguished_name = name
x509_extensions = usage
[name]
CN = FogChamp (this Mac)
[usage]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
CONF
    "$SSL" rand -hex 24 > password &&
      PASS="$(cat password)" &&
      "$SSL" req -x509 -newkey rsa:2048 -nodes -sha256 -days 7300 -config cert.conf -keyout key.pem -out cert.pem &&
      "$SSL" pkcs12 -export -inkey key.pem -in cert.pem -name "FogChamp (this Mac)" -passout "pass:$PASS" -out cert.p12 &&
      security create-keychain -p "$PASS" "$KEYCHAIN" &&
      security set-keychain-settings "$KEYCHAIN" &&
      security unlock-keychain -p "$PASS" "$KEYCHAIN" &&
      security import cert.p12 -k "$KEYCHAIN" -P "$PASS" -T /usr/bin/codesign &&
      security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$PASS" "$KEYCHAIN" >/dev/null &&
      "$SSL" x509 -noout -fingerprint -sha1 -in cert.pem | sed 's/.*=//; s/://g' > id
    ok=$?
    rm -f key.pem cert.p12 cert.conf
    exit $ok
  )
}

# Signed with the certificate, and macOS will know the app by it?
signed() { codesign -d -r- "$APP" 2>&1 | grep -q "certificate"; }

sign() {
  security unlock-keychain -p "$(cat "$DIR/password")" "$KEYCHAIN" || return 1
  codesign --force --deep --timestamp=none --keychain "$KEYCHAIN" --sign "$(cat "$DIR/id")" "$APP" && signed && return 0
  # Some versions only look in the keychains on the user's list: put it there
  # for a moment.
  local list=() line
  while IFS= read -r line; do
    line="${line#"${line%%[![:space:]]*}"}"
    line="${line#\"}"
    list+=("${line%\"}")
  done < <(security list-keychains -d user)
  [ "${#list[@]}" -gt 0 ] || return 1
  security list-keychains -d user -s "${list[@]}" "$KEYCHAIN" || return 1
  codesign --force --deep --timestamp=none --sign "$(cat "$DIR/id")" "$APP"
  security list-keychains -d user -s "${list[@]}"
  signed
}

NEW=
if [ ! -s "$DIR/id" ]; then
  echo "Making a certificate for this Mac, so macOS keeps your permissions between versions"
  make_certificate && NEW=1
fi
if [ -s "$DIR/id" ] && sign; then
  if [ -n "$NEW" ]; then
    echo "Allow FogChamp once more after this update. The versions after it keep the permissions."
  else
    echo "Signed as before: macOS keeps the permissions you gave FogChamp."
  fi
  exit 0
fi

echo "Could not sign with a certificate, so macOS will ask for the permissions again."
echo "The app works all the same. Send the lines above to Claude to get this fixed."
codesign --force --deep --sign - "$APP"
