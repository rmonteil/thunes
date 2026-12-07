# Bancs de mesure des performances

Voir l'audit `audit-performances-v1.md` (dossier du projet, `audits/`).

1. Coffre volumineux (8 ans d'historique, ~11 000 opérations) :
   `cargo run --release -p thunes-core --example demo_vault -- ~/.local/share/fr.thunes.app --large 8`
   (mot de passe : demo1234 ; remplace le coffre principal de cette machine de test).
2. Cœur Rust seul (32 commandes, médiane et premier appel) :
   `THUNES_PERF_DIR=~/.local/share/fr.thunes.app cargo test --release -p thunes perf_bench -- --ignored --nocapture`
   (`THUNES_PERF_ONLY=monthly` pour une seule commande, `THUNES_PERF_ITERS=20`).
3. App réelle (WebKitGTK) : `cargo install tauri-driver`, paquet `webkit2gtk-driver`,
   `pnpm tauri build --no-bundle`, puis sous un affichage (Xvfb + openbox) :
   `tauri-driver &` et `node scripts/perf/bench-app.mjs target/release/thunes mesures.json 3`,
   `node scripts/perf/summarize.mjs mesures.json`.
4. JavaScript lu au démarrage : `pnpm build && node scripts/perf/startup-bytes.mjs build`.

Dans l'app, `localStorage.setItem("thunes.perf", "1")` puis recharger : chaque appel
au cœur est noté dans `window.__thunesPerf.calls`.
