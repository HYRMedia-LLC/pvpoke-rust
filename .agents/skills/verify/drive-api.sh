#!/usr/bin/env bash
# Call the library from programs outside the crate and compare the results with PvPoke's JavaScript and, with
# --base, with an older commit of the library.
# Usage: drive-api.sh [--base <commit>] [<cup>/<cp>...]. The formats are the ones that the JavaScript ranks.
set -euo pipefail
base=''
if [[ ${1:-} == --base ]]; then
  base=$(git rev-parse --verify "${2:?--base needs a commit}^{commit}")
  shift 2
fi
js_formats=("$@")
if [[ $# == 0 ]]; then js_formats=(fantasy/1500 little/500); fi
root=$(git rev-parse --show-toplevel)
cd "${root}"
skill="${root}/.agents/skills/verify"
"${root}/scripts/verify.sh" --doctor
command -v node

git_dir=$(git rev-parse --absolute-git-dir)
proof=$(mktemp -d "${git_dir}/verify-api.XXXXXX")
echo "Evidence: ${proof}"
work="${proof}/work"
mkdir -p "${work}" "${proof}/head"
trap 'echo "$?" >"${proof}/exit"; rm -rf "${work}"' EXIT
git rev-parse HEAD >"${proof}/commit"
git status --short >"${proof}/changes"
cp data/SOURCE.json "${proof}/"

# build <name> <checkout> <program>...: builds the programs as a crate that depends on the checkout by path.
build() {
  local name=$1 checkout=$2 program
  shift 2
  mkdir -p "${work}/${name}/src/bin"
  cp "${checkout}/Cargo.lock" "${checkout}/rust-toolchain.toml" "${work}/${name}/"
  for program in "$@"; do
    mkdir "${work}/${name}/src/bin/${program}"
    cp "${skill}/consumer/${program}.rs" "${work}/${name}/src/bin/${program}/main.rs"
    cp "${skill}/consumer/common.rs" "${work}/${name}/src/bin/${program}/"
  done
  cat >"${work}/${name}/Cargo.toml" <<MANIFEST
[package]
name = "consumer"
version = "0.0.0"
edition = "2024"

[dependencies]
pvpoke-rust = { path = "${checkout}" }

[workspace]
MANIFEST
  (cd "${work}/${name}" && cargo build --release --target-dir "${work}/target-${name}")
}

(
  set -x
  # The game data and the JavaScript of the recorded commit.
  sha=$(jq -er .commit data/SOURCE.json)
  pvpoke="${work}/pvpoke"
  git init --quiet "${pvpoke}"
  git -C "${pvpoke}" fetch --quiet --depth 1 --filter=blob:none https://github.com/pvpoke/pvpoke.git "${sha}"
  git -C "${pvpoke}" sparse-checkout set --no-cone /src/js/ /src/data/gamemaster.json /src/data/rankings/ /src/data/overrides/
  git -C "${pvpoke}" checkout --quiet FETCH_HEAD
  data="${pvpoke}/src/data"
  cmp data/gamemaster.json "${data}/gamemaster.json"
  # The formats with published rankings. PvPoke keeps the files of some cups that left the game master.
  known=$(jq -c '[.cups[].name]' data/gamemaster.json)
  paths=$(cd "${data}/rankings" && printf '%s\n' */overall/rankings-*.json)
  list=$(
    jq -Rr --argjson known "${known}" 'capture("^(?<cup>[^/]+)/overall/rankings-(?<cp>[0-9]+)")
      | select(.cup | IN($known[])) | "\(.cup)/\(.cp)"' <<<"${paths}"
  )
  formats=()
  while IFS= read -r format; do formats+=("${format}"); done <<<"${list}"

  build head "${root}" engine shared
  "${work}/target-head/release/shared" "${data}" "${proof}/head" "${formats[@]}" | tee "${proof}/shared.txt"
  "${work}/target-head/release/engine" "${data}" "${proof}/head" "${formats[@]}" | tee "${proof}/engine.txt"
  cmp "${proof}/head/battles.txt" "${proof}/head/shared-battles.txt"

  joined=$(
    IFS=,
    echo "${formats[*]}"
  )
  node "${skill}/pvpoke-reference.mjs" "${pvpoke}" "${proof}/js" "${joined}" "${js_formats[@]}" | tee "${proof}/js.txt"
  # Every file of the JavaScript run must be equal. The library writes the whole number 5 of a usage as 5.0, so Node.js
  # writes its ranking files again before the comparison.
  (cd "${proof}/js" && find . -type f | sort) >"${proof}/js-files"
  while IFS= read -r file; do
    got="${proof}/head/${file}"
    if [[ ${file} == *.json ]]; then
      node -e 'const fs = require("fs"); fs.writeFileSync(process.argv[2], JSON.stringify(JSON.parse(fs.readFileSync(process.argv[1]))))' \
        "${got}" "${work}/again.json"
      got="${work}/again.json"
    fi
    cmp "${proof}/js/${file}" "${got}"
  done <"${proof}/js-files"

  if [[ -n ${base} ]]; then
    mkdir "${work}/base-checkout"
    git archive "${base}" | tar -x -C "${work}/base-checkout"
    build base "${work}/base-checkout" engine
    mkdir "${proof}/base"
    "${work}/target-base/release/engine" "${data}" "${proof}/base" "${formats[@]}" >"${proof}/base-engine.txt"
    diff -rq --exclude=shared-battles.txt "${proof}/base" "${proof}/head"
  fi
  (cd "${proof}/head" && find . -type f -exec shasum -a 256 {} + | sort -k 2) >"${proof}/checksums"
) 2>&1 | tee "${proof}/trace"
rm -rf "${proof}/base" "${proof}/js"
count=$(wc -l <"${proof}/js-files")
echo "The library agrees with the JavaScript for $((count)) files${base:+ and with ${base} for all files}."
