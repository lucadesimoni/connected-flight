#!/bin/sh
# Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
# Proprietary software, not open source. See LICENSE.
#
# The quality gate. CI runs exactly this script; run it before every
# commit. It stops at the first failure.   scripts/check.sh
set -eu
cd "$(dirname "$0")/.."
echo "== format"; cargo fmt --all -- --check
echo "== clippy"; cargo clippy --all-targets -q -- -D warnings
echo "== tests";  cargo test -q 2>&1 | tee /dev/stderr | grep -q "test result" || { echo "no tests ran"; exit 1; }
if cargo test -q 2>&1 | grep -qE "FAILED|panicked"; then echo "TEST FAILURE"; exit 1; fi
echo "== consistency"; python3 scripts/doccheck.py
cargo build --release -q
B=./target/release/cfbd
echo "== simulations (generic builds)"
for c in "config/cfb.toml" "config/cfb.toml --hard-landing" "config/cfb-minimal.toml" \
         "config/cfb-turboprop-example.toml --apps config/apps/turboprop" \
         "config/cfb-jet-example.toml --apps config/apps/jet"; do
  # shellcheck disable=SC2086
  $B --config $c --simulate > /dev/null
done
echo "== aircraft type profiles: compatibility check + simulated flight"
# profile:app-dir. Keep in step with crates/cfb-core/tests/aircraft_types.rs.
for p in pilatus-pc12-ng-ngx:pc12 pilatus-pc12-pro:pc12 pilatus-pc24:pc24; do
  cfg="config/types/${p%%:*}.toml"; apps="config/apps/${p#*:}"
  $B --config "$cfg" --apps "$apps" --check | tail -1
  out=$($B --config "$cfg" --apps "$apps" --simulate)
  echo "$out" | grep -q "EDGE .*SUM" || { echo "$cfg: no flight summary"; exit 1; }
done
echo "== all checks passed"
