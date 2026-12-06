import { describe, expect, it } from "vitest";
import { customCats } from "../lib/customCategories.svelte";
import { groupsFor, keyLabel, keyToCategory, keyToCustom, refLabel, refValue, ruleGroups } from "../lib/financeLabels";

describe("catégories personnalisées", () => {
  it("se rangent sous leur parent dans les listes et gardent leur nom", () => {
    customCats.list = [
      { id: 3, name: "Cantine", parent: { type: "depense", kind: "enfants" } },
      { id: 4, name: "Malt", parent: { type: "revenu", kind: "independant" } },
    ];
    const dep = ruleGroups()[0].choices.map((c) => c.value);
    expect(dep[dep.indexOf("depense:enfants") + 1]).toBe("perso:3");
    const rev = ruleGroups()[1].choices;
    expect(rev.find((c) => c.value === "perso:4")?.label).toBe("Revenu d'indépendant › Malt");
    expect(keyLabel("perso:3")).toBe("Cantine");
    expect(keyLabel("perso:99")).toBe("Catégorie supprimée");
    expect(keyToCategory("perso:3")).toEqual({ type: "depense", kind: "enfants" });
    expect(keyToCustom("perso:3")).toBe(3);
    expect(keyToCustom("depense:enfants")).toBeNull();
    expect(refValue({ type: "depense", kind: "enfants" }, 3)).toBe("perso:3");
    expect(refLabel({ type: "depense", kind: "enfants" }, null)).toBe("Enfants, garde");
    // Une entrée d'argent : les dépenses se lisent « remboursement », catégories perso comprises.
    const credit = groupsFor(100)[0];
    expect(credit.label).toBe("Remboursement d'une dépense");
    expect(credit.choices.some((c) => c.value === "perso:3")).toBe(true);
    customCats.list = [];
  });
});
