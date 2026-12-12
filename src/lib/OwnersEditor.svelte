<script lang="ts">
  import Help from "./Help.svelte";
  // Holders of an account or property: who owns what, and with which right.
  import Avatar from "./Avatar.svelte";
  import DateField from "./DateField.svelte";
  import { api, errorMessage, type OwnerPeriod } from "./api";
  import { date as fmtDate, shareOf, today } from "./format";
  import {
    RIGHT_LABELS, ageOf, people, personById, rowsToOwners, usufructRate, type OwnerRow,
  } from "./scope.svelte";

  let {
    rows = $bindable(),
    allowDismemberment = true,
    reversion = $bindable(false),
    accountId = null,
    since = $bindable(""),
  }: {
    rows: OwnerRow[];
    allowDismemberment?: boolean;
    reversion?: boolean;
    /** Existing account: earlier holders are shown, and a change can take a date. */
    accountId?: number | null;
    /** Date from which the holders entered apply (empty: always). */
    since?: string;
  } = $props();

  let periods = $state<OwnerPeriod[]>([]);
  let periodError = $state("");
  /** Holders when the form opened: a change can then be dated. */
  let initial = $state<string | null>(null);
  $effect(() => {
    if (initial === null && rows.length) initial = JSON.stringify(rows);
  });
  const changed = $derived(initial !== null && JSON.stringify(rows) !== initial);
  async function loadPeriods() {
    if (!accountId) return;
    try {
      periods = await api.ownerPeriods(accountId);
    } catch (e) {
      periodError = errorMessage(e);
    }
  }
  $effect(() => {
    void accountId;
    loadPeriods();
  });
  async function forget(until: string) {
    if (!accountId) return;
    try {
      await api.deleteOwnerPeriod(accountId, until);
      await loadPeriods();
    } catch (e) {
      periodError = errorMessage(e);
    }
  }
  const describe = (p: OwnerPeriod) =>
    p.owners
      .map((o) => `${personById(o.person_id)?.name ?? "?"} ${shareOf(o.share_bp / 10_000)}${o.right === "pleine_propriete" ? "" : ` (${RIGHT_LABELS[o.right].toLowerCase()})`}`)
      .join(", ");

  const active = $derived(people.list.filter((p) => !p.archived || rows.some((r) => r.person_id === p.id)));
  const me = $derived(people.list.find((p) => p.relation === "moi"));
  const dismembered = $derived(rows.some((r) => r.right !== "pleine_propriete"));
  const parsed = $derived(rowsToOwners(rows));
  const error = $derived(typeof parsed === "string" ? parsed : "");
  const usufructCount = $derived(rows.filter((r) => r.right === "usufruit").length);

  /** Economic share of each row (usufruct valued according to the usufructuary's age, extinguished at their death). */
  const economic = $derived.by(() => {
    if (typeof parsed === "string") return null;
    const dead = (id: number) => {
      const d = personById(id)?.death_date;
      return !!d && d <= today();
    };
    const us = parsed.filter((o) => o.right === "usufruit");
    const usTotal = us.reduce((s, o) => s + o.share_bp, 0);
    const alive = us.filter((o) => !dead(o.person_id));
    const aliveTotal = alive.reduce((s, o) => s + o.share_bp, 0);
    let missingAge = false;
    const rate = aliveTotal
      ? alive.reduce((s, o) => {
          const age = ageOf(personById(o.person_id)?.birth_date ?? null);
          if (age === null) missingAge = true;
          return s + (age === null ? 0.5 : usufructRate(age)) * o.share_bp;
        }, 0) / aliveTotal
      : usTotal ? 0 : 0.5;
    // reversion clause: the survivors take the dead usufructuary's part
    const reverts = reversion && usufructCount >= 2 && aliveTotal > 0;
    const aliveFraction = reverts ? 1 : usTotal ? aliveTotal / usTotal : 1;
    const reverted = reverts ? usTotal / aliveTotal : 1;
    const shares = parsed.map((o) => {
      const f =
        o.right === "pleine_propriete" ? 1
        : o.right === "usufruit" ? (dead(o.person_id) ? 0 : rate * reverted)
        : 1 - rate * aliveFraction;
      return (o.share_bp / 10_000) * f;
    });
    const total = shares.reduce((a, b) => a + b, 0);
    return { rate, shares, total, missingAge, ended: usTotal > 0 && aliveTotal === 0 };
  });

  function add() {
    const used = new Set(rows.map((r) => r.person_id));
    const next = active.find((p) => !used.has(p.id)) ?? active[0];
    if (next) rows = [...rows, { person_id: next.id, pct: "50", right: "pleine_propriete" }];
  }

  const parents = $derived(active.filter((p) => p.relation === "parent"));

  function preset(kind: "moi" | "joint" | "demembrement" | "recu") {
    if (!me) return;
    const others = active.filter((p) => p.id !== me.id);
    if (kind === "moi") rows = [{ person_id: me.id, pct: "100", right: "pleine_propriete" }];
    if (kind === "joint") {
      const partner = others.find((p) => p.relation === "conjoint") ?? others[0];
      if (partner)
        rows = [
          { person_id: me.id, pct: "50", right: "pleine_propriete" },
          { person_id: partner.id, pct: "50", right: "pleine_propriete" },
        ];
    }
    if (kind === "recu") {
      // gift from the parents with reservation of usufruct: bare ownership (nue-propriété) for me and my siblings
      const heirs = [me, ...others.filter((p) => p.relation === "frere_soeur")];
      const pct = String(Math.round((100 / heirs.length) * 100) / 100).replace(".", ",");
      rows = [
        ...parents.map((p) => ({
          person_id: p.id,
          pct: String(Math.round((100 / parents.length) * 100) / 100).replace(".", ","),
          right: "usufruit" as const,
        })),
        ...heirs.map((h) => ({ person_id: h.id, pct, right: "nue_propriete" as const })),
      ];
    }
    if (kind === "demembrement") {
      const kids = others.filter((p) => p.relation === "enfant");
      const pct = kids.length ? String(Math.round((100 / kids.length) * 100) / 100).replace(".", ",") : "100";
      rows = [
        { person_id: me.id, pct: "100", right: "usufruit" },
        ...(kids.length ? kids : others.slice(0, 1)).map((k) => ({ person_id: k.id, pct, right: "nue_propriete" as const })),
      ];
    }
  }
</script>

<div class="owners">
  <div class="head">
    <span class="title">Titulaires <Help topic="owners" /></span>
    <div class="presets">
      <button type="button" class="link" onclick={() => preset("moi")}>Moi seul</button>
      {#if active.length > 1}
        <button type="button" class="link" onclick={() => preset("joint")}>Compte joint 50/50</button>
        {#if allowDismemberment}
          <button type="button" class="link" onclick={() => preset("demembrement")}
            title="Je garde l'usufruit, les enfants reçoivent la nue-propriété">Je donne la nue-propriété</button>
          {#if parents.length}
            <button type="button" class="link" onclick={() => preset("recu")}
              title="Mes parents gardent l'usufruit, ma fratrie et moi recevons la nue-propriété">Nue-propriété reçue de mes parents</button>
          {/if}
        {/if}
      {/if}
    </div>
  </div>

  {#each rows as row, i}
    <div class="line">
      <Avatar person={personById(row.person_id)} size={26} />
      <select class="input" bind:value={row.person_id}>
        {#each active as p}<option value={p.id}>{p.name}{p.in_household ? "" : " (hors foyer)"}</option>{/each}
      </select>
      {#if allowDismemberment}
        <select class="input right" bind:value={row.right}>
          {#each Object.entries(RIGHT_LABELS) as [k, label]}<option value={k}>{label}</option>{/each}
        </select>
      {/if}
      <div class="pct">
        <input class="input num" bind:value={row.pct} inputmode="decimal" aria-label="Quote-part" />
        <span class="muted">%</span>
      </div>
      {#if economic && dismembered}
        <span class="eco num muted" title="Part économique (barème fiscal de l'usufruit)">≈ {shareOf(economic.shares[i])}</span>
      {/if}
      <button type="button" class="x" onclick={() => (rows = rows.filter((_, j) => j !== i))} aria-label="Retirer">×</button>
    </div>
  {/each}

  {#if active.length <= 1}
    <p class="muted small">Compte joint, livret d'un enfant, donation ? Ajoute d'abord les personnes concernées : bouton « + » à côté des filtres en haut de l'écran, ou Famille › Mon foyer.</p>
  {/if}
  <div class="foot">
    <button type="button" class="link" onclick={add}>+ Ajouter un titulaire</button>
    {#if economic && economic.total < 0.9999}
      <span class="muted small">Le reste ({shareOf(1 - economic.total)}) appartient à quelqu'un qui n'est pas suivi.</span>
    {/if}
  </div>
  {#if accountId && changed}
    <label class="field small since">
      <span>Ces titulaires depuis le <Help topic="owners_since" /></span>
      <DateField bind:value={since} max={today()} />
    </label>
  {/if}
  {#if periods.length}
    <ul class="earlier small">
      {#each periods as p, i (p.until)}
        <li>
          {i === 0 ? "Avant" : `Du ${fmtDate(periods[i - 1].until)} au`} {fmtDate(p.until)} : {describe(p)}
          <button type="button" class="link" onclick={() => forget(p.until)}>Oublier</button>
        </li>
      {/each}
    </ul>
  {/if}
  {#if periodError}<p class="error small">{periodError}</p>{/if}
  {#if allowDismemberment && usufructCount >= 2}
    <label class="check small">
      <input type="checkbox" bind:checked={reversion} />
      <span>
        Clause de réversion d'usufruit <Help topic="usufruct_reversion" /> : au premier décès, l'autre usufruitier garde
        tout l'usufruit, les nus-propriétaires ne récupèrent rien avant le second décès.
      </span>
    </label>
  {/if}
  {#if economic && dismembered && economic.ended}
    <p class="muted small">
      L'usufruit s'est éteint au décès de l'usufruitier : les nus-propriétaires sont désormais pleins propriétaires
      (sans droits de succession). Tu peux passer leurs lignes en pleine propriété et retirer l'usufruit.
    </p>
  {:else if economic && dismembered}
    <p class="muted small">
      Usufruit valorisé à {shareOf(economic.rate)} de la pleine propriété (barème fiscal, selon l'âge de
      l'usufruitier){economic.missingAge ? " — renseigne sa date de naissance dans Personnes pour un calcul exact" : ""}.
    </p>
  {/if}
  {#if error}<p class="error small">{error}</p>{/if}
</div>

<style>
  .owners { display: flex; flex-direction: column; gap: 8px; }
  .head { display: flex; justify-content: space-between; align-items: baseline; gap: 8px; flex-wrap: wrap; }
  .title { color: var(--text-secondary); font-size: 12px; }
  .presets { display: flex; gap: 10px; flex-wrap: wrap; }
  .link { border: none; background: none; color: var(--link); cursor: pointer; font-size: 12px; padding: 0; }
  .line { display: flex; gap: 8px; align-items: center; }
  .line select { flex: 1; min-width: 0; }
  .line select.right { flex: 0 0 150px; }
  .pct { display: flex; align-items: center; gap: 4px; flex: 0 0 86px; }
  .pct input { text-align: right; padding: 0 8px; }
  .eco { font-size: 12px; min-width: 56px; text-align: right; }
  .x { border: none; background: none; color: var(--text-muted); cursor: pointer; font-size: 18px; width: 24px; }
  .x:hover { color: var(--bad); }
  .foot { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  .small { font-size: 12px; margin: 0; line-height: 1.5; }
  .check { display: flex; gap: 8px; align-items: flex-start; }
  .since { display: flex; flex-direction: column; gap: 4px; max-width: 220px; color: var(--text-secondary); }
  .earlier { margin: 0; padding-left: 18px; color: var(--text-secondary); display: flex; flex-direction: column; gap: 2px; }
</style>
