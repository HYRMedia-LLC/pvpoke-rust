#!/usr/bin/env bash
# Tests of scripts/lint/methods.sh against a small repository in a temporary directory.
set -euo pipefail
lint="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/methods.sh"
repo=$(mktemp -d "${TMPDIR:-/tmp}/methods-test.XXXXXX")
trap 'rm -rf "$repo"' EXIT
cd "${repo}"
git init -q
mkdir -p src/god src/other

# methods <prefix> <count>: the lines of that many methods.
methods() {
  for i in $(seq "$2"); do printf '    pub(crate) fn %s%s(&self) {\n    }\n' "$1" "${i}"; done
}
# expect <name> <output> <exit code>
expect() {
  local out code=0
  out=$("${lint}" 2>&1) || code=$?
  if [[ ${out} != "$2" || ${code} != "$3" ]]; then
    printf 'FAIL %s: exit %s\n%s\n' "$1" "${code}" "${out}" >&2
    exit 1
  fi
  echo "ok   $1"
}

{
  echo 'pub struct God<T>(T);'
  echo 'impl<T: Fn() -> u8> God<T> {'
  methods a 13
  echo '}'
} >src/god/mod.rs
{
  echo 'impl<T: Fn() -> u8> God<T> {'
  methods b 12
  echo '}'
  echo 'impl Act for God<u8> {'
  methods c 9
  echo '}'
} >src/god/b.rs
{
  echo 'struct God;'
  echo 'impl God {'
  methods d 20
  echo '}'
} >src/other/mod.rs
expect '25 methods pass: a trait impl and a type with the same name do not count' '' 0

message='Give a job of a type with too many methods its own type or free functions:'
printf 'impl crate::god::God<u8> {\n    pub async unsafe extern "C" fn more() {}\n}\n' >src/other/c.rs
expect '26 methods in three files fail' "${message}
src/god/mod.rs God: 26 methods, the limit is 25" 1

printf 'use crate::god::God;\n\nimpl God<u8> {\n    fn more() {}\n}\n' >src/other/c.rs
expect 'an import of a name that two types have fails' "${message}
src/other/c.rs God: move this impl to the file of its type" 1

printf 'use crate::{\n    god::God as Alias,\n};\n\nimpl Alias<u8> {\n    fn more() {}\n}\n' >src/other/c.rs
expect 'an alias fails' "${message}
src/other/c.rs Alias: move this impl to the file of its type" 1

printf 'use crate::god as other;\n\nstruct God;\n\nimpl other::God<u8> {\n    fn more() {}\n}\n' >src/other/c.rs
expect 'a renamed module next to a type with the same name fails' "${message}
src/other/c.rs other::God: move this impl to the file of its type" 1

{
  echo 'struct God;'
  echo 'impl God {'
  methods e 25
  echo '}'
} >src/lib.rs
printf 'impl crate::God {\n    fn more() {}\n}\n' >src/other/c.rs
expect 'a crate:: path names the type of lib.rs' "${message}
src/lib.rs God: 26 methods, the limit is 25" 1

printf 'pub mod inner;\npub use inner::God;\n' >src/again.rs
mkdir src/again
echo 'pub struct God;' >src/again/inner.rs
printf 'impl crate::again::God {\n    fn more() {}\n}\n' >src/other/c.rs
expect 'a crate:: path of a type from another file fails' "${message}
src/other/c.rs crate::again::God: move this impl to the file of its type" 1

rm -r src/lib.rs src/other/c.rs src/again src/again.rs
mkdir -p tests/api
echo 'struct Fixture;' >tests/api/main.rs
printf 'struct Fixture;\n\nimpl crate::Fixture {\n    fn more() {}\n}\n' >tests/api/support.rs
expect 'a crate:: path in a test fails when two types have the name' "${message}
tests/api/support.rs crate::Fixture: move this impl to the file of its type" 1
rm tests/api/support.rs
printf 'impl crate::Fixture {\n' >tests/api/support.rs
methods f 26 >>tests/api/support.rs
echo '}' >>tests/api/support.rs
expect 'a crate:: path in a test counts when one type has the name' "${message}
tests/api/main.rs Fixture: 26 methods, the limit is 25" 1
