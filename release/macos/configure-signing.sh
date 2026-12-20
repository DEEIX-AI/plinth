#!/usr/bin/env bash
# Select one Apple signing provider and export only the values later packaging steps use.
set -euo pipefail

: "${GITHUB_ENV:?GITHUB_ENV is required}"
script_dir="$(cd "$(dirname "$0")" && pwd)"

remote_count=0
for name in SIGN_AND_NOTARIZE_SCRIPT_URL SIGN_AND_NOTARIZE_BASE_URL SIGN_AND_NOTARIZE_API_TOKEN SIGN_AND_NOTARIZE_HELPER_URL; do
  [[ -z "${!name:-}" ]] || remote_count=$((remote_count + 1))
done
if ((remote_count > 0 && remote_count < 4)); then
  echo "::error::External signing is partly configured; set all four SIGN_AND_NOTARIZE_* secrets."
  exit 1
fi
if ((remote_count == 4)); then
  # The remote service signs the final app. The build only supplies an ad-hoc app,
  # even when local Apple credentials also exist, so it is not notarized twice.
  printf '%s\n' 'SIGNING_MODE=external' 'APPLE_SIGNING_IDENTITY=-' >> "$GITHUB_ENV"
  exit 0
fi

# Match signing-identity.sh and pass on only the selected certificate source.
certificate=APPLE_CERTIFICATE
if [[ -n "${APPLE_CERTIFICATE_PATH:-}" ]]; then
  certificate=APPLE_CERTIFICATE_PATH
  [[ "$APPLE_CERTIFICATE_PATH" == /* ]] || APPLE_CERTIFICATE_PATH="$PWD/$APPLE_CERTIFICATE_PATH"
fi
inputs=("$certificate" APPLE_CERTIFICATE_PASSWORD APPLE_ID APPLE_PASSWORD)
present=0
missing=()
for name in "${inputs[@]}"; do
  if [[ -n "${!name:-}" ]]; then
    present=$((present + 1))
  elif [[ "$name" != APPLE_CERTIFICATE_PASSWORD ]]; then
    missing+=("$name")
  fi
done
if ((present == 0)); then
  printf '%s\n' 'SIGNING_MODE=adhoc' 'APPLE_SIGNING_IDENTITY=-' >> "$GITHUB_ENV"
  echo "::warning::No Apple signing provider configured; building an ad-hoc signed app."
  exit 0
fi
if ((${#missing[@]} > 0)); then
  echo "::error::Apple signing is partly configured; missing ${missing[*]}."
  exit 1
fi

identity="$(bash "$script_dir/signing-identity.sh")"
echo 'SIGNING_MODE=apple' >> "$GITHUB_ENV"
for name in "${inputs[@]}"; do
  delimiter=__SIGNING__
  while [[ "${!name:-}" == *"$delimiter"* ]]; do delimiter+=_; done
  printf '%s<<%s\n%s\n%s\n' "$name" "$delimiter" "${!name:-}" "$delimiter" >> "$GITHUB_ENV"
done
printf '%s\n' "$identity" >> "$GITHUB_ENV"
