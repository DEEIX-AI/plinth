#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT_DIR="${PLINTH_WASM_OUT_DIR:-$ROOT/target/wasm-dist}"

usage() {
  cat <<'EOF'
Usage: bash scripts/build-web.sh [--out-dir <dir> | <dir>]

Build plinth-web for wasm32-unknown-unknown and write the JS/TS/WASM bundle to <dir>.
Defaults to $PLINTH_WASM_OUT_DIR or target/wasm-dist.
EOF
}

while (( $# > 0 )); do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    --out-dir)
      if (( $# < 2 )); then
        echo "Missing directory after --out-dir" >&2
        exit 2
      fi
      OUT_DIR="$2"
      shift 2
      ;;
    -*)
      echo "Unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
    *)
      OUT_DIR="$1"
      shift
      ;;
  esac
done

cd "$ROOT"
mkdir -p "$OUT_DIR"

echo "==> Building plinth-web (wasm32-unknown-unknown release)..."
cargo build \
  --manifest-path "$ROOT/Cargo.toml" \
  --locked \
  -p plinth-web \
  --target wasm32-unknown-unknown \
  --release

WASM_IN="${CARGO_TARGET_DIR:-$ROOT/target}/wasm32-unknown-unknown/release/plinth_web.wasm"

echo "==> Generating JS/TS bindings via wasm-bindgen..."
wasm-bindgen \
  "$WASM_IN" \
  --target web \
  --out-dir "$OUT_DIR"

WASM_OUT="$OUT_DIR/plinth_web_bg.wasm"
if command -v wasm-opt >/dev/null 2>&1; then
  echo "==> Optimizing Wasm binary with wasm-opt -Os..."
  wasm-opt -Os --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext "$WASM_OUT" -o "$WASM_OUT"
fi

echo "==> Built Wasm assets in $OUT_DIR:"
ls -lh \
  "$OUT_DIR/plinth_web.js" \
  "$OUT_DIR/plinth_web.d.ts" \
  "$OUT_DIR/plinth_web_bg.wasm" \
  "$OUT_DIR/plinth_web_bg.wasm.d.ts"