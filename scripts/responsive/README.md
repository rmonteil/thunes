# Multi-size check (responsive)

Opens every page of the real app at 360, 412, 768, 1024, 1366 and 1920 px and
reports what does not fit: page wider than the screen, element outside it, text
squeezed into a column of a few words, small touch targets. Run it before each
release that touches the interface (audit `audit-v18-responsive`).

## Layout rules it checks

- ≤ 640 px (phone): bottom bar (`BottomNav.svelte`), the menu is a drawer.
- 641-1100 px (tablet, small window): rail of section icons (`Sidebar.svelte`),
  the pages of the section are tabs under the title (`SubNav.svelte`).
- > 1100 px: full menu; ≥ 1800 px content centred at 1600 px.
- Shared building blocks in `src/app.css`: `.l-grid`, `.kpis`, `.l-split`,
  `.l-cluster`, `.l-row`, `.cq`; `use:cardsPhone` turns a wide table into cards
  when its block is narrow. Static guards: `src/tests/screens.test.ts`.

## Run (Ubuntu)

```sh
sudo apt install xvfb openbox webkit2gtk-driver
cargo install tauri-driver --locked
cargo run -p thunes-core --example demo_vault -- /tmp/xdg/fr.thunes.app   # password demo1234
CI=true pnpm tauri build --debug --no-bundle
Xvfb :99 -screen 0 2560x1600x24 & DISPLAY=:99 openbox &
DISPLAY=:99 XDG_DATA_HOME=/tmp/xdg tauri-driver --port 4444 &
python3 scripts/responsive/audit.py --app target/debug/thunes --shots /tmp/shots
DISPLAY=:99 python3 scripts/responsive/wheel.py --app target/debug/thunes   # real mouse wheel, needs xdotool
```

Faster loop while editing styles: `pnpm dev --port 1420` and `cargo build -p thunes`
(a debug binary built without bundling loads the Vite server, changes apply live).
