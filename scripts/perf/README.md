# Performance benchmarks

See the audit `audit-performances-v1.md` (project folder, `audits/`).

1. Large vault (8 years of history, ~11,000 transactions):
   `cargo run --release -p thunes-core --example demo_vault -- ~/.local/share/fr.thunes.app --large 8`
   (password: demo1234; replaces the main vault on this test machine).
2. Rust core alone (32 commands, median and first call):
   `THUNES_PERF_DIR=~/.local/share/fr.thunes.app cargo test --release -p thunes perf_bench -- --ignored --nocapture`
   (`THUNES_PERF_ONLY=monthly` for a single command, `THUNES_PERF_ITERS=20`).
3. Real app (WebKitGTK): `cargo install tauri-driver`, package `webkit2gtk-driver`,
   `pnpm tauri build --no-bundle`, then under a display (Xvfb + openbox):
   `tauri-driver &` and `node scripts/perf/bench-app.mjs target/release/thunes measurements.json 3`,
   `node scripts/perf/summarize.mjs measurements.json`.
4. JavaScript read at startup: `pnpm build && node scripts/perf/startup-bytes.mjs build`.

In the app, `localStorage.setItem("thunes.perf", "1")` then reload: every call
to the core is recorded in `window.__thunesPerf.calls`.
