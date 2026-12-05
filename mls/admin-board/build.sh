#!/bin/bash
# Build the 관리자 연습판 into admin-board/dist (static files).
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build -p burumy_admin_board --target wasm32-unknown-unknown --release
rm -rf admin-board/dist && mkdir -p admin-board/dist
wasm-bindgen --target web --no-typescript --out-dir admin-board/dist target/wasm32-unknown-unknown/release/burumy_admin_board.wasm
cp admin-board/www/* admin-board/dist/
ls -la admin-board/dist
