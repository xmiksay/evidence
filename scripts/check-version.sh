#!/usr/bin/env bash
# Checks that the versions in Cargo.toml, Cargo.lock, web/package.json and
# web/package-lock.json agree and are calendar versions YYYY.M.N (e.g. 2026.11.1).
# With an argument (a git tag) the version must also equal it:
#   scripts/check-version.sh            # CI on every push / PR
#   scripts/check-version.sh 2026.11.1  # release of a tag
set -euo pipefail
cd "$(dirname "$0")/.."

cargo_toml=$(awk -F'"' '/^\[package\]/ { p = 1; next } /^\[/ { p = 0 } p && /^version *=/ { print $2; exit }' Cargo.toml)
cargo_lock=$(awk -F'"' '/^name = "evidence"$/ { getline; print $2; exit }' Cargo.lock)
npm_json=$(jq -r .version web/package.json)
npm_lock=$(jq -r .version web/package-lock.json)

status=0
report() { echo "::error::$*" >&2; status=1; }

[[ "$cargo_toml" =~ ^[0-9]{4}\.(1[0-2]|[1-9])\.[1-9][0-9]*$ ]] \
    || report "Cargo.toml version '$cargo_toml' is not YYYY.M.N"
for pair in "Cargo.lock:$cargo_lock" "web/package.json:$npm_json" "web/package-lock.json:$npm_lock"; do
    [[ "${pair#*:}" == "$cargo_toml" ]] || report "${pair%%:*} has version '${pair#*:}', Cargo.toml has '$cargo_toml'"
done
if [[ $# -gt 0 && "$1" != "$cargo_toml" ]]; then
    report "tag '$1' does not match the version '$cargo_toml' in Cargo.toml / web/package.json"
fi

[[ $status -eq 0 ]] && echo "version $cargo_toml OK${1:+ (tag $1)}"
exit $status
