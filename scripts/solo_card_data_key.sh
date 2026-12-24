#!/usr/bin/env bash
# Prints a hash of everything that can change the generated card data, so that
# Solo build makes it anew only when one of these has changed:
#   - the engine with its parser and card database, the crates it is made of,
#     what is compiled into them, and how they are compiled
#   - the scripts that download MTGJSON and run the generator, and its other data
#   - every downloaded MTGJSON file, by its content
#   - which sets are held back until their release, and then also the date
# Rather too much than too little: a needless change of the hash costs minutes,
# a missing one gives the player cards from an older engine.
#
# Tracked files count as they are in git's index, which is the commit in a fresh
# checkout. Run it when data/mtgjson is complete.
set -euo pipefail
cd "$(dirname "$0")/.."

paths=(
  crates/engine
  crates/phase-ast
  crates/phase-parser
  client/src/data/formatRegistry.ts
  data
  Cargo.toml
  Cargo.lock
  rust-toolchain.toml
  .cargo
  scripts/gen-card-data.sh
  scripts/fetch-token-sets.sh
  scripts/lib
  scripts/solo_card_data_key.sh
)
# One by one, so that a renamed path stops the build and is not left out in silence.
for path in "${paths[@]}"; do
  if [ -z "$(git ls-files -- "$path")" ]; then
    echo "ERROR: $path matches no tracked file: correct the list in $0" >&2
    exit 1
  fi
done
if [ ! -s data/mtgjson/AtomicCards.json ]; then
  echo "ERROR: data/mtgjson has no card list yet" >&2
  exit 1
fi

{
  git ls-files -s -- "${paths[@]}" ':(exclude)crates/engine/tests'
  [ -z "${GATED_SETS:-}" ] || echo "gated: $GATED_SETS as of ${GATED_SETS_AS_OF:-$(date -u +%Y-%m-%d)}"
  # The stamp says when the files were looked at last, not what is in them.
  find data/mtgjson -type f ! -name .refresh-week -print0 | LC_ALL=C sort -z | xargs -0 sha256sum
} | sha256sum | cut -d ' ' -f 1
