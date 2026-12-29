#!/usr/bin/env bash
# Only the disposable E2E stack owns this seed. Never replace an existing table.
set -euo pipefail
bash tests/e2e/guard.sh "${1:-}"
context=$1
k=(kubectl --context "$context")
"${k[@]}" -n polaris rollout status deployment/polaris-setup --timeout=600s
"${k[@]}" -n trino rollout status deployment/trino --timeout=600s
"${k[@]}" -n trino exec deployment/trino -- trino --execute "
  CREATE SCHEMA IF NOT EXISTS polaris.sales;
  CREATE TABLE polaris.sales.e2e_rows AS
    SELECT * FROM (VALUES (1, 'alpha'), (2, 'beta')) AS fixture(id, label)"
# Wait for the Spark driver TCP readiness probe before opening the forward.
"${k[@]}" -n spark-jobs wait --timeout=600s --for=create --for='jsonpath={.subsets[0].addresses[0].ip}' endpoints/spark-connect-aster
python3 tests/e2e/catalog/probe.py "$context"
