#!/bin/sh
# Полная проверка DigiPot Studio без железа: версии, фронтенд, Rust, diff.
set -eu
cd "${1:-.}"
test -f crates/digipot-core/src/diag.rs && grep -q '"digipot-core"\|crates/digipot-core' Cargo.toml || {
    echo 'Укажите каталог DigiPot-Studio первым аргументом.' >&2
    exit 2
}
for tool in cargo python3 npm; do
    command -v "$tool" >/dev/null || { echo "Не найден $tool" >&2; exit 2; }
done
python3 tools/update_version.py status
test -d node_modules || npm ci
npm run build
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p digipot-core -p digipot-egui
cargo check -p digipot-server -p digipot-studio -p digipot-egui
git -c core.whitespace=cr-at-eol diff --check
echo 'verify: OK'
