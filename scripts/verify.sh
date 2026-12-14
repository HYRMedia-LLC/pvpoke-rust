#!/usr/bin/env bash
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
proof=$(mktemp -d "$(git rev-parse --absolute-git-dir)/verify.XXXXXX")
echo "Evidence: $proof"
mkdir "$proof/run"
trap 'rm -rf "$proof/target"; rmdir "$proof/run" 2>/dev/null || true' EXIT
export CARGO_TARGET_DIR="$proof/target"

cargo test --locked --color never | tee "$proof/tests"
grep -Fxq 'test battle::dp_queue::tests::bounded_queue_order ... ok' "$proof/tests" || {
  echo 'The queue order test did not run. Check the test name and filters.' >&2
  exit 1
}

(set -x; cargo build --locked --example battle) 2>&1 | tee "$proof/build.log"
code=0
(cd "$proof/run" && set -x && "$proof/target/debug/examples/battle") >"$proof/stdout" 2>"$proof/trace" || code=$?
echo "$code" >"$proof/exit"
ls -A "$proof/run" >"$proof/files"
cat "$proof/stdout"
if [ "$code" -ne 0 ] || [ -s "$proof/files" ]; then
  cat "$proof/trace" "$proof/files" >&2
  echo "Expected exit 0 and no files in $proof/run. Got exit $code." >&2
  exit 1
fi
diff -u - "$proof/stdout" <<'EXPECTED'
Loaded 2 species and 5 moves
Cinderkin won with 75 HP
closers #1 Cinderkin (644)
closers #2 Bramblebud (355)
EXPECTED
