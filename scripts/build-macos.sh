#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

INSTALL_APP=0
HAS_BUNDLES_FLAG=0
TAURI_ARGS=()
for arg in "$@"; do
  if [[ "$arg" == "--install" ]]; then
    INSTALL_APP=1
  else
    if [[ "$arg" == "--bundles" || "$arg" == "-b" || "$arg" == --bundles=* ]]; then
      HAS_BUNDLES_FLAG=1
    fi
    TAURI_ARGS+=("$arg")
  fi
done

if [[ "$INSTALL_APP" -eq 1 && "$HAS_BUNDLES_FLAG" -eq 0 ]]; then
  TAURI_ARGS+=("--bundles" "app")
fi

resolve_signing_identity() {
  if [[ -n "${APPLE_SIGNING_IDENTITY:-}" ]]; then
    printf '%s' "$APPLE_SIGNING_IDENTITY"
    return
  fi

  local identities
  identities="$(security find-identity -v -p codesigning 2>/dev/null || true)"

  for pattern in '"Folio Local Dev"' '"Apple Development:' '"Developer ID Application:'; do
    local match
    match="$(printf '%s\n' "$identities" | grep -F "$pattern" | head -n 1 | sed -n 's/.*"\(.*\)".*/\1/p')"
    if [[ -n "$match" ]]; then
      printf '%s' "$match"
      return
    fi
  done

  printf '%s' "-"
}

SIGN_ID="$(resolve_signing_identity)"
echo "[build-macos] Using codesigning identity: $SIGN_ID"

if [[ ${#TAURI_ARGS[@]} -gt 0 ]]; then
  APPLE_SIGNING_IDENTITY="$SIGN_ID" npm run tauri build -- "${TAURI_ARGS[@]}"
else
  APPLE_SIGNING_IDENTITY="$SIGN_ID" npm run tauri build
fi

APP_PATH="$ROOT_DIR/src-tauri/target/release/bundle/macos/Folio by Za-Labs.app"
if [[ ! -d "$APP_PATH" ]]; then
  echo "[build-macos] ERROR: Built app bundle not found at $APP_PATH" >&2
  exit 1
fi

verify_app_signature() {
  codesign --verify --deep --strict --verbose=2 "$APP_PATH" >/dev/null 2>&1
}

if [[ ! -d "$APP_PATH/Contents/_CodeSignature" ]] || ! verify_app_signature; then
  echo "[build-macos] Applying codesign to $APP_PATH..."
  codesign --force --deep --sign "$SIGN_ID" \
    --entitlements "$ROOT_DIR/src-tauri/Entitlements.plist" \
    --identifier "com.folio.meetnotetaker" \
    "$APP_PATH"
fi

echo "[build-macos] Verifying bundle signature..."
codesign --verify --deep --strict --verbose=2 "$APP_PATH"
codesign -dvvv "$APP_PATH" 2>&1 | grep -E '^(Identifier|Signature|Info\.plist|TeamIdentifier|Authority)=' || true

if [[ "$INSTALL_APP" -eq 1 ]]; then
  DEST_APP="/Applications/Folio by Za-Labs.app"
  if [[ -w "/Applications" ]]; then
    echo "[build-macos] Installing to $DEST_APP..."
    rm -rf "$DEST_APP"
    ditto "$APP_PATH" "$DEST_APP"
  elif [[ -d "$DEST_APP" && -w "$DEST_APP" ]]; then
    echo "[build-macos] Updating existing $DEST_APP..."
    find "$DEST_APP" -mindepth 1 -maxdepth 1 -exec rm -rf {} +
    ditto "$APP_PATH" "$DEST_APP"
  else
    DEST_APP="$HOME/Applications/Folio by Za-Labs.app"
    mkdir -p "$HOME/Applications"
    echo "[build-macos] /Applications not writable; installing to $DEST_APP..."
    rm -rf "$DEST_APP"
    ditto "$APP_PATH" "$DEST_APP"
  fi
  codesign --verify --deep --strict --verbose=2 "$DEST_APP"
  echo "[build-macos] Installed and verified $DEST_APP"
fi
