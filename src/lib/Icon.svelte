<script lang="ts">
  // Menu icons: thin strokes, text color. A single source for all of them.
  import type { IconName } from "./pages";
  let { name, size = 16 }: { name: IconName; size?: number } = $props();
  const PATHS: Record<IconName, string> = {
    home: "M3 9.5 10 4l7 5.5V17h-4.5v-4h-5v4H3z",
    patrimoine: "M10 3a7 7 0 1 0 7 7h-7z M12 2.5V8h5.5A5.5 5.5 0 0 0 12 2.5z",
    budget: "M6 16V4M3 7l3-3 3 3M14 4v12M11 13l3 3 3-3",
    revenus: "M4 4h9l3 3v9H4z M7 9h6M7 12h6M7 15h3",
    objectifs: "M10 3a7 7 0 1 0 0 14a7 7 0 1 0 0-14z M10 6.5a3.5 3.5 0 1 0 0 7a3.5 3.5 0 1 0 0-7z M10 9.4v1.2",
    famille: "M7.5 4.2a2.8 2.8 0 1 0 0 5.6a2.8 2.8 0 1 0 0-5.6z M2.5 17c0-3 2.2-5 5-5s5 2 5 5 M14.5 5.8a2.2 2.2 0 1 0 0 4.4 M13.5 12.2c2.4.2 4 2 4 4.8",
    reglages: "M3 6h9M15 6h2M3 14h2M8 14h9 M13.5 4.2a1.8 1.8 0 1 0 0 3.6a1.8 1.8 0 1 0 0-3.6z M6.5 12.2a1.8 1.8 0 1 0 0 3.6a1.8 1.8 0 1 0 0-3.6z",
    import: "M10 3v9M6.5 8.5 10 12l3.5-3.5M4 14v3h12v-3",
    lock: "M5.5 9h9a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1h-9a1 1 0 0 1-1-1v-6a1 1 0 0 1 1-1z M7 9V6.5a3 3 0 0 1 6 0V9",
    plus: "M10 4v12M4 10h12",
    back: "M12 4 6 10l6 6",
    sync: "M16 10a6 6 0 0 1-10.5 4M4 10a6 6 0 0 1 10.5-4M14.5 2.5V6H11M5.5 17.5V14H9",
    search: "M9 4a5 5 0 1 0 0 10a5 5 0 1 0 0-10z M13 13l4 4",
    // Speech bubble.
    assistant: "M4 5h12a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1H9l-4 3v-3H4a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1z M7 9.5h.01M10 9.5h.01M13 9.5h.01",
    eye: "M2 10s3-5.5 8-5.5S18 10 18 10s-3 5.5-8 5.5S2 10 2 10z M10 7.5a2.5 2.5 0 1 0 0 5a2.5 2.5 0 1 0 0-5z",
    menu: "M3 5.5h14M3 10h14M3 14.5h14",
    close: "M5 5l10 10M15 5 5 15",
    // Clock with a back arrow: past conversations.
    history: "M3.5 10a6.5 6.5 0 1 0 2-4.7 M3 3.5v3h3 M10 6.5V10l2.5 1.5",
    edit: "M12.5 4.5l3 3L7 16H4v-3z",
    trash: "M4 6h12M8 6V4h4v2M5.5 6l.8 10h7.4l.8-10",
    // Phone and computer: other devices (synced copy).
    phone: "M7 2.5h6a1 1 0 0 1 1 1v13a1 1 0 0 1-1 1H7a1 1 0 0 1-1-1v-13a1 1 0 0 1 1-1z M9.5 15h1",
    computer: "M3.5 4h13a1 1 0 0 1 1 1v8a1 1 0 0 1-1 1h-13a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1z M7 17h6M10 14v3",
    "eye-off": "M2 10s3-5.5 8-5.5c1.6 0 3 .6 4.2 1.3 M18 10s-3 5.5-8 5.5c-1.6 0-3-.6-4.2-1.3 M8.2 11.8a2.5 2.5 0 0 1 3.6-3.6 M3 17 17 3",
  };
</script>

<svg width={size} height={size} viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6"
  stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={PATHS[name]} /></svg>
