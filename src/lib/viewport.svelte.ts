// Window width class, for the rare layouts CSS alone cannot adapt (a table
// colspan…). Same breakpoints as app.css: ≤ 640 px phone, ≤ 1100 px narrow.
export const viewport = $state({ phone: false, narrow: false });

if (typeof window !== "undefined" && typeof window.matchMedia === "function") {
  const phone = window.matchMedia("(max-width: 640px)");
  const narrow = window.matchMedia("(max-width: 1100px)");
  const sync = () => {
    viewport.phone = phone.matches;
    viewport.narrow = narrow.matches;
  };
  sync();
  phone.addEventListener?.("change", sync);
  narrow.addEventListener?.("change", sync);
}
