<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '../api';
  import type { SearchHit } from '../types';

  let {
    brainConfigured = false,
    onClose,
    onOpenPage,
  }: {
    brainConfigured?: boolean;
    onClose: () => void;
    onOpenPage: (id: string) => void;
  } = $props();

  let query = $state('');
  let semantic = $state(false);
  let hits = $state<SearchHit[]>([]);
  let inputEl: HTMLInputElement;
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function runSearch() {
    hits = await api.search(query, semantic).catch(() => []);
  }

  onMount(() => {
    inputEl?.focus();
    void runSearch();
  });

  function onInput() {
    clearTimeout(timer);
    timer = setTimeout(() => void runSearch(), 100);
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="pw-backdrop" onclick={onClose}>
  <div class="pw-modal" onclick={(e) => e.stopPropagation()}>
    <div class="sm-head">
      <input
        bind:this={inputEl}
        bind:value={query}
        oninput={onInput}
        placeholder="Search pages, formulas, tags…"
        onkeydown={(e) => {
          if (e.key === 'Escape') onClose();
          if (e.key === 'Enter' && hits[0]) {
            onOpenPage(hits[0].id);
            onClose();
          }
        }}
      />
      {#if brainConfigured}
        <label class="sm-sem">
          <input type="checkbox" bind:checked={semantic} onchange={() => void runSearch()} />
          Semantic
        </label>
      {/if}
    </div>
    <div class="sm-list">
      {#each hits as hit (hit.id + hit.source)}
        <button class="sm-row" onclick={() => { onOpenPage(hit.id); onClose(); }}>
          <span class="sm-ico">{hit.icon || '📄'}</span>
          <div class="sm-text">
            <div class="sm-title">
              {hit.title}
              <span class="sm-src">{hit.source}</span>
            </div>
            {#if hit.snippet}<div class="sm-snip">{hit.snippet}</div>{/if}
          </div>
        </button>
      {:else}
        <div class="sm-empty">No matching pages found</div>
      {/each}
    </div>
  </div>
</div>

<style>
  .sm-head {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 16px;
    border-bottom: 1px solid var(--border);
  }
  .sm-head input[type='text'], .sm-head > input {
    flex: 1;
    border: none;
    background: transparent;
    font-size: 15px;
    outline: none;
  }
  .sm-sem { font-size: 12px; color: var(--text-muted); display: flex; align-items: center; gap: 4px; white-space: nowrap; }
  .sm-list { overflow-y: auto; padding: 6px; max-height: 55vh; }
  .sm-row {
    width: 100%;
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    text-align: left;
  }
  .sm-row:hover { background: var(--bg-hover); }
  .sm-ico { font-size: 16px; margin-top: 2px; }
  .sm-text { min-width: 0; flex: 1; }
  .sm-title { font-size: 13.5px; font-weight: 500; display: flex; align-items: center; gap: 8px; }
  .sm-src {
    font-size: 10px;
    text-transform: uppercase;
    padding: 1px 5px;
    border-radius: 3px;
    background: var(--bg-input);
    color: var(--text-faint);
  }
  .sm-snip { font-size: 12px; color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sm-empty { padding: 24px; text-align: center; color: var(--text-faint); font-size: 13px; }
</style>
