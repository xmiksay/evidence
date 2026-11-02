#!/usr/bin/env bash
# Initialises the development Garage from docker-compose (idempotent): single-node layout,
# bucket `evidence` and a key with the fixed credentials from .env.example.
set -euo pipefail

BUCKET=${EVIDENCE_S3_BUCKET:-evidence}
KEY_ID=${EVIDENCE_S3_ACCESS_KEY_ID:-GK0123456789abcdef01234567}
SECRET=${EVIDENCE_S3_SECRET_ACCESS_KEY:-0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef}
garage() { docker compose exec -T garage /garage "$@"; }

for _ in $(seq 30); do garage status >/dev/null 2>&1 && break; sleep 1; done
node=$(garage node id -q | cut -d@ -f1)
if ! garage layout show | grep -q "${node:0:16}"; then
  garage layout assign -z dev -c 1G "$node"
  garage layout apply --version 1
fi
garage bucket info "$BUCKET" >/dev/null 2>&1 || garage bucket create "$BUCKET"
garage key info "$KEY_ID" >/dev/null 2>&1 || garage key import --yes -n evidence-dev "$KEY_ID" "$SECRET"
garage bucket allow --read --write --owner "$BUCKET" --key "$KEY_ID"
echo "garage ready: bucket $BUCKET, key $KEY_ID"
