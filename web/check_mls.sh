#!/usr/bin/env bash
# Browser check of the MLS switch: our delivery server on a local port, the
# engine built for the browser with `mls-active`, Chromium (Playwright) opens
# the page; prints "WEB OK (MLS): ..." on success.
# Needs: wasm-bindgen-cli 0.2.130, node + playwright.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'kill $(jobs -p) 2>/dev/null || true; rm -rf "$work"' EXIT
(cd "$root/mls" && cargo build --release -p burumy_ds -q)
(cd "$root" && cargo build -p burumy_web --release --target wasm32-unknown-unknown --features mls-active -q)
cp "$root/web/www/index.html" "$work/"
wasm-bindgen --target web --out-dir "$work/pkg" "$root/target/wasm32-unknown-unknown/release/burumy_web.wasm"
BURUMY_DS_ADDR=127.0.0.1:18790 BURUMY_DS_DB="$work/ds.db" "$root/mls/target/release/burumy-ds" >/dev/null 2>&1 &
(cd "$work" && exec python3 -m http.server 18080 --bind 127.0.0.1 >/dev/null 2>&1) &
for _ in $(seq 50); do curl -sf -o /dev/null http://127.0.0.1:18080/index.html && break; sleep 0.2; done
cat > "$work/run.js" <<'JS'
const { chromium } = require('playwright');
(async () => {
  const b = await chromium.launch();
  const p = await b.newPage();
  p.on('console', m => console.log(m.text()));
  const res = await p.goto('http://127.0.0.1:18080/index.html?hs=http://127.0.0.1:18790&token=');
  if (!res.ok()) { console.log('page', res.status()); process.exit(1); }
  await p.waitForFunction(() => document.getElementById('out')?.textContent !== 'running…', null, { timeout: 90000 });
  const out = await p.textContent('#out');
  console.log(out);
  await b.close();
  process.exit(out.startsWith('WEB OK') ? 0 : 1);
})();
JS
(cd "$work" && node run.js)
