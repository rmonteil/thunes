<script lang="ts">
  // How the expenses of a joint account are counted for the people selected:
  // by what each person puts in that month (engine `thunes_core::funding`).
  import { api, type Account, type JointSplit } from "./api";
  import { money0, shareOf } from "./format";
  import { go } from "./nav.svelte";
  import { people, scope } from "./scope.svelte";

  let { splits }: { splits: JointSplit[] | undefined } = $props();

  let accounts = $state<Account[]>([]);
  $effect(() => {
    if (splits?.length && !accounts.length) api.listAccounts().then((a) => (accounts = a ?? [])).catch(() => {});
  });
  const accountName = (id: number) => accounts.find((a) => a.id === id)?.name ?? "Compte commun";
  const personName = (id: number) => people.list.find((p) => p.id === id)?.name ?? "?";
  const monthName = (m: string) => new Date(m + "-01T00:00:00").toLocaleDateString("fr-FR", { month: "long", year: "numeric" });
  const who = $derived(scope.persons.length === 1 ? personName(scope.persons[0]) : "la sélection");

  function basis(s: JointSplit): string {
    switch (s.basis) {
      case "observed":
        return `D'après vos versements pour ${monthName(s.month)} : ce que chacun a mis sur le compte, moins ce qu'il en a repris.`;
      case "planned":
        return `Les versements pour ${monthName(s.month)} sont incomplets dans tes relevés : c'est la répartition prévue dans Compte commun qui sert.`;
      case "usual":
        return `Les versements pour ${monthName(s.month)} sont incomplets dans tes relevés : c'est votre répartition habituelle qui sert.`;
      case "ownership":
        return "Thunes ne reconnaît aucun versement sur ce compte : c'est la part de chacun dans la propriété du compte qui sert.";
    }
  }
</script>

{#each splits ?? [] as s (s.account_id)}
  <details class="more">
    <summary>{accountName(s.account_id)} : dépenses de {monthName(s.month)} comptées à {shareOf(s.weight)} pour {who}{s.basis === "observed" ? "" : " (estimation)"}</summary>
    <p>{s.shares.map((x) => `${personName(x.person_id)} ${shareOf(x.share)}${x.paid_cents > 0 ? ` (${money0(x.paid_cents)} versés)` : ""}`).join(" · ")}</p>
    <p>{basis(s)} Un versement fait à partir du 20 compte pour le mois suivant. La proportion est recalculée chaque mois ; ton patrimoine, lui, suit toujours les titulaires du compte.</p>
    {#if s.basis !== "observed"}<p><button class="bridge" onclick={() => go("budget", "commun")}>Voir le compte commun</button></p>{/if}
  </details>
{/each}
