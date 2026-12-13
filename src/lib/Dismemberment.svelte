<script lang="ts">
  // Démembrement (split ownership) of an account or asset: who holds the usufruit, what the
  // nue-propriété (bare ownership) is worth today (art. 669 scale), when it will gain
  // value, and what happens when the usufruct holder dies.
  import type { Dismemberment } from "./api";
  import Avatar from "./Avatar.svelte";
  import { date, money0, shareOf, signedMoney } from "./format";
  import { go, openGift } from "./nav.svelte";
  import { RIGHT_LABELS, people, personById } from "./scope.svelte";

  let {
    dm,
    fullValueCents,
    accountId,
    hasDonation = true,
  }: { dm: Dismemberment; fullValueCents: number; accountId: number; hasDonation?: boolean } = $props();

  const me = $derived(people.list.find((p) => p.relation === "moi"));
  const shareOfPerson = (id: number) => dm.shares.find(([p]) => p === id)?.[1] ?? 0;
  /** Share of nue-propriété held by « Moi » (0..1), otherwise by all bare owners. */
  const myBare = $derived.by(() => {
    const mine = shareOfPerson(me?.id ?? -1);
    if (mine > 0 && dm.bare_rate > 0) return mine / dm.bare_rate;
    return 0;
  });
  const holders = $derived(dm.shares.filter(([, s]) => s > 0));
  const names = (ids: number[]) => ids.map((id) => personById(id)?.name ?? "?").join(" et ");
  const usufructNames = $derived(names(dm.usufructuaries.map((u) => u.person_id)));
</script>

<section class="dm">
  <h3>Démembrement</h3>

  {#if dm.ended_on}
    <p class="lead">
      Usufruit éteint le {date(dm.ended_on)}, au décès de {usufructNames}. Les nus-propriétaires sont pleins
      propriétaires, sans droits de succession sur cette réunion (art. 1133 du CGI).
    </p>
  {:else}
    <div class="rates">
      <div>
        <span class="muted small">Usufruit · {usufructNames}{dm.usufructuaries.length === 1 && dm.usufructuaries[0].age !== null ? `, ${dm.usufructuaries[0].age} ans` : ""}</span>
        <b class="num">{shareOf(dm.usufruct_rate)}</b>
      </div>
      <div>
        <span class="muted small">Nue-propriété</span>
        <b class="num">{shareOf(dm.bare_rate)}</b>
      </div>
    </div>
    <div class="bar" aria-hidden="true"><span style:width="{dm.bare_rate * 100}%"></span></div>
  {/if}

  {#each holders as [id, s] (id)}
    {@const p = personById(id)}
    {@const right = dm.usufructuaries.some((u) => u.person_id === id) ? "usufruit" : dm.ended_on ? "pleine_propriete" : "nue_propriete"}
    <div class="kv">
      <span class="who"><Avatar person={p} size={20} /> {p?.name ?? "?"} <span class="muted small">· {RIGHT_LABELS[right].toLowerCase()} · {shareOf(s)}</span></span>
      <span class="num">{money0(fullValueCents * s)}</span>
    </div>
  {/each}

  {#if dm.missing_birth_date}
    <p class="warn small">
      Date de naissance de l'usufruitier manquante : l'usufruit est compté à 50 %.
      <button class="link" onclick={() => go("famille", "foyer")}>Renseigner dans Famille › Mon foyer</button>
    </p>
  {/if}

  {#if !dm.ended_on && dm.next_steps.length}
    <h4>Ce qui va changer</h4>
    <ul class="steps">
      {#each dm.next_steps as st (st.date + st.person_id)}
        {@const prev = dm.next_steps[dm.next_steps.indexOf(st) - 1]?.bare_rate ?? dm.bare_rate}
        <li>
          <span class="muted">{date(st.date)}</span>
          <span>
            {#if st.age === null}
              Décès de {personById(st.person_id)?.name} : pleine propriété
            {:else}
              {personById(st.person_id)?.name}, {st.age} ans : nue-propriété {shareOf(st.bare_rate)}
            {/if}
          </span>
          {#if myBare > 0}
            <span class="num good">{signedMoney(fullValueCents * myBare * (st.bare_rate - prev))}</span>
          {/if}
        </li>
      {/each}
    </ul>
    <p class="muted small">
      {myBare > 0 ? "Montants pour ta part, à valeur du bien constante. " : ""}La nue-propriété prend de la valeur à chaque
      tranche d'âge de l'usufruitier (barème de l'art. 669 du CGI), puis devient pleine propriété à son décès, sans
      droits de succession (art. 1133), si la donation a été faite plus de 3 mois avant (art. 751).
      Indique la date de décès dans Personnes le moment venu : la valeur suivra.
    </p>
  {/if}

  {#if !hasDonation && !dm.ended_on}
    <p class="note small">
      La donation qui a démembré ce bien n'est pas enregistrée : sans elle, l'abattement déjà consommé et le
      rappel fiscal de 15 ans ne sont pas suivis.
      <button class="link" onclick={() => openGift(accountId)}>Enregistrer la donation</button>
    </p>
  {/if}
</section>

<style>
  .dm { display: flex; flex-direction: column; gap: 8px; font-size: 13px; }
  h3 { font-size: 12px; font-weight: 500; color: var(--text-secondary); margin: 0; }
  .lead { margin: 0; line-height: 1.5; }
  .rates { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 12px; }
  .rates div { display: flex; flex-direction: column; gap: 2px; }
  .rates b { font-size: 17px; }
  .bar { height: 6px; border-radius: 3px; background: var(--surface-3); overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--accent); }
  .kv { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  .who { display: inline-flex; align-items: center; gap: 6px; }
  h4 { margin: 6px 0 0; font-size: 12px; font-weight: 600; color: var(--text-secondary); }
  .steps { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 4px; font-size: 13px; }
  .steps li { display: grid; grid-template-columns: 96px minmax(0, 1fr) auto; gap: 8px; }
  .good { color: var(--good); }
  .warn { color: var(--bad); margin: 0; }
  .note { margin: 0; padding: 8px 10px; border-radius: var(--radius-sm); background: var(--surface-2); line-height: 1.5; }
  .link { background: none; border: none; padding: 0; color: var(--link); cursor: pointer; font: inherit; }
  p.muted { margin: 0; line-height: 1.5; font-size: 12px; }
  /* Narrow window (audit audit-ux-ecrans): one column. */
  @media (max-width: 640px) {
    .rates { grid-template-columns: minmax(0, 1fr); }
  }
</style>
