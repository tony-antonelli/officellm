#!/bin/sh
set -eu
: "${PLAN_EMAIL:?set PLAN_EMAIL}"
MB="${PLAN_MB:-1024}"
NAME="${PLAN_NAME:-pro}"
EMAIL=$(printf '%s' "$PLAN_EMAIL" | tr '[:upper:]' '[:lower:]' | tr -d "' ")
cd "$(dirname "$0")/.."
for ENV in ${PLAN_ENVS:-staging production}; do
  npx wrangler d1 execute "officellm-$ENV" --env "$ENV" --remote --command \
    "INSERT INTO plans (email, plan, project_mb, created_at) VALUES ('$EMAIL', '$NAME', $MB, unixepoch() * 1000) ON CONFLICT (email) DO UPDATE SET plan = excluded.plan, project_mb = excluded.project_mb; SELECT email, plan, project_mb FROM plans WHERE email = '$EMAIL';"
done
