#!/usr/bin/env bash
# Smoke-test the running adapter against /health and a one-shot completion.
# Reads $OPENHUMAN_COPILOT_API_KEY from the environment.
set -euo pipefail

HOST="${1:-http://127.0.0.1:9000}"

: "${OPENHUMAN_COPILOT_API_KEY:?set OPENHUMAN_COPILOT_API_KEY before running}"

echo "==> GET $HOST/health"
curl -sS -f "$HOST/health" | jq .
echo

echo "==> POST $HOST/v1/chat/completions (non-streaming)"
curl -sS -f "$HOST/v1/chat/completions" \
  -H "Authorization: Bearer $OPENHUMAN_COPILOT_API_KEY" \
  -H 'Content-Type: application/json' \
  -d '{
    "model": "gpt-4o",
    "messages": [
      {"role": "system", "content": "You are a terse assistant."},
      {"role": "user", "content": "Say PONG and only PONG."}
    ]
  }' | jq .
echo

echo "==> POST $HOST/v1/chat/completions (streaming)"
curl -sS -N "$HOST/v1/chat/completions" \
  -H "Authorization: Bearer $OPENHUMAN_COPILOT_API_KEY" \
  -H 'Content-Type: application/json' \
  -d '{
    "model": "gpt-4o",
    "stream": true,
    "messages": [{"role": "user", "content": "Count to three."}]
  }'
echo
