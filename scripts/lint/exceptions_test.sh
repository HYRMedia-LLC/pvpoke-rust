#!/usr/bin/env bash
# Tests of scripts/lint/exceptions.sh against a small repository in a temporary directory.
set -euo pipefail
lint="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/exceptions.sh"
repo=$(mktemp -d "${TMPDIR:-/tmp}/exceptions-test.XXXXXX")
trap 'rm -rf "$repo"' EXIT
cd "${repo}"
git init -q
mkdir src

# expect <name> <place, or nothing when the lint passes>
expect() {
  local out code=0
  out=$("${lint}" 2>&1) || code=$?
  if [[ -z $2 && ${code} != 0 ]] || [[ -n $2 && (${code} != 1 || ${out} != *"$2"*) ]]; then
    printf 'FAIL %s: exit %s\n%s\n' "$1" "${code}" "${out}" >&2
    exit 1
  fi
  echo "ok   $1"
}

printf 'fn a() {\n    b.expect("a value");\n}\n' >src/a.rs
expect 'a call of expect passes' ''
for attribute in '#[allow(dead_code)]' '#![allow(unsafe_code)]' '#[expect(' '#[cfg_attr(test, allow(dead_code))]' '#[rustfmt::skip]' '#[rustfmt :: skip]'; do
  printf 'fn a() {}\n%s\nfn b() {}\n' "${attribute}" >src/a.rs
  expect "${attribute} fails" 'src/a.rs:2'
done
for item in 'allow(dead_code)' rustfmt::skip; do
  printf 'fn a() {}\n#[cfg_attr(\n    test,\n    %s\n)]\nfn b() {}\n' "${item}" >src/a.rs
  expect "${item} in an attribute with more than one line fails" 'src/a.rs:2'
done
rm src/a.rs
for level in '"allow"' "'allow'" $'\t"allow"'; do
  printf '[lints.clippy]\ntype_complexity =%s\n' "${level}" >Cargo.toml
  expect "the level ${level} in Cargo.toml fails" 'Cargo.toml:2'
done
