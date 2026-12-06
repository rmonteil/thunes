<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";

  /** Lien vers la source officielle des taux de change : la page des taux de référence de la BCE. */
  const ECB_RATES_URL =
    "https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/html/index.fr.html";
</script>

<button
  type="button"
  class="srclink"
  title="Taux de référence de l'euro publiés par la Banque centrale européenne"
  onclick={(e) => {
    e.preventDefault();
    e.stopPropagation();
    openUrl(ECB_RATES_URL).catch(() => {});
  }}>Source : ecb.europa.eu ↗</button>

<style>
  .srclink {
    background: none;
    border: none;
    padding: 0;
    margin-left: 4px;
    color: var(--link);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .srclink:hover { text-decoration: underline; }
  .srclink:focus-visible { outline: 2px solid var(--link); outline-offset: 2px; }
</style>
