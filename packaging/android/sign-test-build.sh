#!/usr/bin/env bash
# SPDX-FileCopyrightText: MailCraft contributors
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# The fork: signs an unsigned APK that CI built, for trying it on a device before a release
# (docs/android.md, Test builds of the fork). The same steps as android.yml's sign job. It builds nothing.
#
#   sign-test-build.sh <unsigned.apk> <signed.apk> <keystore> <alias> <password file>
#
# The password is read by apksigner from its file and is never on a command line or printed.
# Needs ANDROID_HOME with build-tools 36, and Java.
set -euo pipefail

if [ "$#" -ne 5 ]; then
  echo "usage: $0 <unsigned.apk> <signed.apk> <keystore> <alias> <password file>" >&2
  exit 2
fi
unsigned="$1" signed="$2" keystore="$3" alias="$4" password="$5"
: "${ANDROID_HOME:?set ANDROID_HOME to the Android SDK}"

tools="$(find "$ANDROID_HOME/build-tools" -mindepth 1 -maxdepth 1 -type d -name '36.*' | sort -V | tail -n 1)"
[ -n "$tools" ] || { echo "no build-tools 36 in the Android SDK" >&2; exit 1; }
# (The jar itself: on Windows the tool beside it is a .bat.)
apksigner() { java -jar "$tools/lib/apksigner.jar" "$@"; }

work="$(mktemp -d "$(dirname "$signed")/sign-test-build.XXXXXX")"
trap 'rm -rf -- "$work"' EXIT
aligned="$work/aligned.apk"
"$tools/zipalign" -f -P 16 4 "$unsigned" "$aligned"
# (The store's password is the key's too: a PKCS#12 store has one.)
apksigner sign --ks "$keystore" --ks-key-alias "$alias" --ks-pass "file:$password" \
  --v4-signing-enabled false --out "$signed" "$aligned"
apksigner verify --print-certs "$signed" | grep -E 'certificate (DN|SHA-256)'
"$tools/aapt2" dump badging "$signed" | grep -E '^package:'
