// Side sheets close on a click beside them, never on a click inside them or
// inside another layer, and shake instead when something typed is unsaved.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { sheetCanClose, sidePanel } from "../lib/sidePanel";
import page from "../routes/+page.svelte?raw";
import accountPanel from "../lib/AccountPanel.svelte?raw";
import propertyPanel from "../lib/PropertyPanel.svelte?raw";

function press(el: Element, button = 0) {
  el.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true, button }));
  el.dispatchEvent(new MouseEvent("pointerup", { bubbles: true, button }));
}

describe("side sheet closed by a click beside it", () => {
  let sheet: HTMLElement;
  let page_: HTMLElement;
  let onClose: ReturnType<typeof vi.fn<() => void>>;
  let action: ReturnType<typeof sidePanel>;
  beforeEach(() => {
    vi.useFakeTimers();
    document.body.innerHTML = `<main><button id="row">Livret A</button></main><aside id="sheet"><input id="amount" /><button id="save" class="primary">Enregistrer</button></aside>`;
    sheet = document.getElementById("sheet")!;
    page_ = document.getElementById("row")!;
    onClose = vi.fn<() => void>();
    action = sidePanel(sheet, onClose);
    vi.advanceTimersByTime(1);
  });
  afterEach(() => {
    action.destroy();
    vi.useRealTimers();
    document.body.innerHTML = "";
  });

  it("closes on a click beside, not inside", () => {
    press(sheet.querySelector("input")!);
    expect(onClose).not.toHaveBeenCalled();
    press(page_);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("ignores a press started inside and released beside (text selection)", () => {
    sheet.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
    page_.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
    expect(onClose).not.toHaveBeenCalled();
  });

  it("ignores right clicks and clicks while another layer is open", () => {
    press(page_, 2);
    const help = document.body.appendChild(document.createElement("div"));
    help.setAttribute("role", "dialog");
    press(page_);
    expect(onClose).not.toHaveBeenCalled();
    help.remove();
    press(page_);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("shakes instead of closing when something typed is unsaved, and closes once saved", () => {
    const input = sheet.querySelector("input")!;
    input.dispatchEvent(new FocusEvent("focusin", { bubbles: true }));
    input.value = "1200";
    press(page_);
    expect(onClose).not.toHaveBeenCalled();
    expect(sheet.classList.contains("nudge")).toBe(true);
    expect(sheetCanClose()).toBe(false);
    sheet.querySelector<HTMLButtonElement>("#save")!.click();
    vi.advanceTimersByTime(1);
    expect(sheetCanClose()).toBe(true);
    press(page_);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("is used by every side sheet, and Escape goes through the same guard", () => {
    expect(accountPanel).toContain("use:sidePanel={onClose}");
    expect(propertyPanel).toContain("use:sidePanel={onClose}");
    expect(page).toContain("sheetCanClose()");
  });
});
