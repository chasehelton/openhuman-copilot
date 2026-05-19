#!/usr/bin/env bash
# Cross-compile openhuman-copilot for the Raspberry Pi (aarch64) using `cross`.
# Usage:  ./scripts/build-aarch64.sh [--embedded-cli VERSION]
set -euo pipefail

TARGET=aarch64-unknown-linux-gnu
FEATURES=""
EXTRA_ENV=()

while [ $# -gt 0 ]; do
  case "$1" in
    --embedded-cli)
      shift
      VERSION="${1:?embedded-cli flag requires a Copilot CLI version}"
      FEATURES="--features embedded-cli"
      EXTRA_ENV+=("COPILOT_CLI_VERSION=$VERSION")
      shift
      ;;
    *)
      echo "unknown arg: $1" >&2
      exit 2
      ;;
  esac
done

if ! command -v cross >/dev/null 2>&1; then
  echo "Installing 'cross'..."
  cargo install cross --git https://github.com/cross-rs/cross --rev main
fi

env "${EXTRA_ENV[@]}" cross build --release --target "$TARGET" $FEATURES

OUT="target/$TARGET/release/openhuman-copilot"
echo "Built: $OUT ($(du -h "$OUT" | cut -f1))"
echo
echo "Copy to the Pi with:  scp $OUT pi@<host>:/tmp/openhuman-copilot"
