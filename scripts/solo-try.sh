#!/usr/bin/env bash
# Runs the tests that the last commit names (see .github/workflows/solo-try.yml).
#   solo-try.sh named PART   prints any=yes when the commit names tests of that part
#   solo-try.sh run PART     runs them
set -euo pipefail
cd "$(dirname "$0")/.."
part=$2
read -r -a names <<< "$(git log -1 --format=%B | sed -n "s/^$part: *//p" | tr '\n' ' ')"

if [ "$1" = named ]; then
  [ "${#names[@]}" -gt 0 ] && echo any=yes || echo any=no
  exit
fi

case "$part" in
  Try)
    # The named files alone in a test target of their own: it links in a minute, a shard in ten.
    root=crates/engine/tests/integration/solo_try.rs
    {
      echo '#![recursion_limit = "512"]'
      echo '#![allow(dead_code, clippy::large_unopt_stack_frames)]'
      echo 'mod support;'
      echo '#[path = "../../src/source_census.rs"]'
      echo 'mod source_census;'
      for name in "${names[@]}"; do
        [[ $name =~ ^[a-z0-9_]+$ ]] || { echo "not a module name: $name" >&2; exit 1; }
        echo "mod $name;"
      done
    } > "$root"
    printf '\n[[test]]\nname = "solo_try"\npath = "tests/integration/solo_try.rs"\n' >> crates/engine/Cargo.toml
    cargo test --locked -p phase-engine --test solo_try -- loop_shortcut_self_multiplying:: mandatory_loop_draws::
    ;;
  Try-parser) for name in "${names[@]}"; do cargo test --locked -p phase-parser --lib -- "$name"; done ;;
  Try-engine) for name in "${names[@]}"; do cargo test --locked -p phase-engine --lib -- "$name"; done ;;
esac
