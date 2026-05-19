#!/usr/bin/env bash
# Install openhuman-copilot on a headless Raspberry Pi (aarch64).
# Run as root on the Pi after `scp openhuman-copilot deploy/* pi:/tmp/install/`.
set -euo pipefail

PREFIX=/opt/openhuman-copilot
STATE=/var/lib/openhuman-copilot
ETC=/etc/openhuman-copilot

if ! id openhuman >/dev/null 2>&1; then
  useradd --system --home "$STATE" --shell /usr/sbin/nologin openhuman
fi

install -d -o openhuman -g openhuman -m 0755 "$PREFIX" "$STATE"
install -d -o root      -g openhuman -m 0750 "$ETC"

install -o root -g root -m 0755 "${1:-./openhuman-copilot}" "$PREFIX/openhuman-copilot"
install -o root -g root -m 0644 deploy/openhuman-copilot.service /etc/systemd/system/

if [ ! -f "$ETC/openhuman-copilot.env" ]; then
  install -o root -g openhuman -m 0640 deploy/openhuman-copilot.env.example "$ETC/openhuman-copilot.env"
  echo "WARN: edit $ETC/openhuman-copilot.env and set OPENHUMAN_COPILOT_API_KEY before enabling the service."
fi

# Ensure the SDK can find the Copilot CLI auth state.
install -d -o openhuman -g openhuman -m 0700 "$STATE/.copilot"

systemctl daemon-reload
echo "Run as the 'openhuman' user once to sign in:"
echo "  sudo -u openhuman HOME=$STATE copilot   # then /login"
echo "Then start the service:"
echo "  sudo systemctl enable --now openhuman-copilot.service"
