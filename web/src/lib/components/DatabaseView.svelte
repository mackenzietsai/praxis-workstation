<script lang="ts">
  import Icon from './Icon.svelte';
  import type { DatabaseSchema, PageMeta, PropertyDef } from '../types';

  let {
    database,
    rows,
    onOpenRow,
    onNewRow,
    onUpdateRow,
  }: {
    database: DatabaseSchema;
    rows: PageMeta[];
    onOpenRow: (id: string) => void;
    onNewRow: (extraProps?: Record<string, unknown>) => void;
    onUpdateRow: (id: string, props: Record<string, unknown>) => void;
  } = $props();

  let activeView = $state<string>(database.views[0]?.type || 'table');
  let filterText = $state('');
  let sortProp = $state<string>('__title');
  let sortAsc = $state(true);

  $effect(() => {
    if (!database.views.some((v) => v.type === activeView)) {
      activeView = database.views[0]?.type || 'table';
    }
  });

  const filtered = $derived.by(() => {
    const q = filterText.trim().toLowerCase();
    let list = rows.filter((r) => {
      if (!q) return true;
      return r.title.toLowerCase().includes(q) || JSON.stringify(r.properties).toLowerCase().includes(q);
    });
    list = [...list].sort((a, b) => {
      const av = sortProp === '__title' ? a.title : String(a.properties[sortProp] ?? '');
      const bv = sortProp === '__title' ? b.title : String(b.properties[sortProp] ?? '');
      return sortAsc ? av.localeCompare(bv) : bv.localeCompare(av);
    });
    return list;
  });

  function colorOf(prop: PropertyDef, value: unknown): string {
    const opt = prop.options?.find((o) => o.name === value || o.id === value);
    return opt?.color || 'slate';
  }

  function labelOf(prop: PropertyDef, value: unknown): string {
    if (value === undefined || value === null || value === '') return '';
    const opt = prop.options?.find((o) => o.name === value || o.id === value);
    return opt?.name || String(value);
  }

  const groupProp = $derived(
    database.properties.find((p) => p.type === 'select') ?? database.properties[0],
  );
  const dateProp = $derived(database.properties.find((p) => p.type === 'date'));

  const boardGroups = $derived.by(() => {
    if (!groupProp) return [{ key: 'All', color: 'slate', items: filtered }];
    const opts = groupProp.options ?? [];
    const groups = opts.map((o) => ({
      key: o.name,
      color: o.color,
      items: filtered.filter((r) => labelOf(groupProp, r.properties[groupProp.id]) === o.name),
    }));
    const ungrouped = filtered.filter((r) => !labelOf(groupProp, r.properties[groupProp.id]));
    if (ungrouped.length > 0) groups.push({ key: 'No value', color: 'slate', items: ungrouped });
    return groups;
  });

  function toggleSort(propId: string) {
    if (sortProp === propId) sortAsc = !sortAsc;
    else {
      sortProp = propId;
      sortAsc = true;
    }
  }
</script>

<div class="db-wrap">
  <div class="db-head">
    <div class="db-title-row">
      <span class="db-ico">{database.icon || '🗂️'}</span>
      <h1>{database.title}</h1>
    </div>
    {#if database.description}<p class="db-desc">{database.description}</p>{/if}
  </div>

  <div class="db-bar">
    <div class="db-views">
      {#each database.views as v (v.id)}
        <button class="db-vtab" class:active={activeView === v.type} onclick={() => (activeView = v.type)}>
          <Icon name={v.type} size={14} />
          <span>{v.name}</span>
        </button>
      {/each}
    </div>
    <div class="db-controls">
      <input class="db-filter" bind:value={filterText} placeholder="Filter rows…" />
      <button class="pw-btn primary" onclick={() => onNewRow()}><Icon name="plus" size={14} /> New</button>
    </div>
  </div>

  {#if activeView === 'table'}
    <div class="db-table-wrap">
      <table class="db-table">
        <thead>
          <tr>
            <th><button onclick={() => toggleSort('__title')}>Name {sortProp === '__title' ? (sortAsc ? '↑' : '↓') : ''}</button></th>
            {#each database.properties as p (p.id)}
              <th><button onclick={() => toggleSort(p.id)}>{p.name} {sortProp === p.id ? (sortAsc ? '↑' : '↓') : ''}</button></th>
            {/each}
          </tr>
        </thead>
        <tbody>
          {#each filtered as row (row.id)}
            <tr>
              <td class="db-name-cell">
                <button class="db-row-link" onclick={() => onOpenRow(row.id)}>
                  <span>{row.icon || '📄'}</span>
                  <span>{row.title}</span>
                </button>
              </td>
              {#each database.properties as p (p.id)}
                {@const val = row.properties[p.id]}
                <td>
                  {#if p.type === 'checkbox'}
                    <input
                      type="checkbox"
                      checked={Boolean(val)}
                      onchange={(e) => onUpdateRow(row.id, { [p.id]: (e.currentTarget as HTMLInputElement).checked })}
                    />
                  {:else if p.type === 'select'}
                    <select
                      class="db-select pw-pill pw-pill-{colorOf(p, val)}"
                      value={labelOf(p, val)}
                      onchange={(e) => onUpdateRow(row.id, { [p.id]: (e.currentTarget as HTMLSelectElement).value })}
                    >
                      <option value="">—</option>
                      {#each p.options ?? [] as opt}
                        <option value={opt.name}>{opt.name}</option>
                      {/each}
                    </select>
                  {:else if p.type === 'multiSelect'}
                    <div class="db-multi">
                      {#each Array.isArray(val) ? val : [] as item}
                        <span class="pw-pill pw-pill-{colorOf(p, item)}">{item}</span>
                      {/each}
                    </div>
                  {:else if p.type === 'date'}
                    <input
                      type="date"
                      class="db-inline-input"
                      value={String(val ?? '')}
                      onchange={(e) => onUpdateRow(row.id, { [p.id]: (e.currentTarget as HTMLInputElement).value })}
                    />
                  {:else if p.type === 'url'}
                    <input
                      type="url"
                      class="db-inline-input"
                      value={String(val ?? '')}
                      placeholder="https://…"
                      onchange={(e) => onUpdateRow(row.id, { [p.id]: (e.currentTarget as HTMLInputElement).value })}
                    />
                  {:else}
                    <input
                      type="text"
                      class="db-inline-input"
                      value={String(val ?? '')}
                      onchange={(e) => onUpdateRow(row.id, { [p.id]: (e.currentTarget as HTMLInputElement).value })}
                    />
                  {/if}
                </td>
              {/each}
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {:else if activeView === 'gallery'}
    <div class="db-gallery">
      {#each filtered as row (row.id)}
        <button class="db-card" onclick={() => onOpenRow(row.id)}>
          <div
            class="db-card-cover"
            style:background={row.cover || 'linear-gradient(135deg, rgba(155,154,151,0.18), rgba(155,154,151,0.08))'}
          >
            {#if !row.cover}<span class="db-card-ico">{row.icon || '📄'}</span>{/if}
          </div>
          <div class="db-card-body">
            <div class="db-card-title">{row.icon ? `${row.icon} ` : ''}{row.title}</div>
            <div class="db-card-props">
              {#each database.properties.slice(0, 3) as p (p.id)}
                {@const v = row.properties[p.id]}
                {#if v !== undefined && v !== null && v !== '' && !(Array.isArray(v) && v.length === 0)}
                  {#if p.type === 'select'}
                    <span class="pw-pill pw-pill-{colorOf(p, v)}">{labelOf(p, v)}</span>
                  {:else if p.type === 'multiSelect' && Array.isArray(v)}
                    {#each v.slice(0, 2) as item}<span class="pw-pill pw-pill-{colorOf(p, item)}">{item}</span>{/each}
                  {:else if p.type !== 'checkbox'}
                    <span class="db-card-meta">{String(v)}</span>
                  {/if}
                {/if}
              {/each}
            </div>
          </div>
        </button>
      {/each}
    </div>
  {:else if activeView === 'board'}
    <div class="db-board">
      {#each boardGroups as col (col.key)}
        <div class="db-col">
          <div class="db-col-head">
            <span class="pw-pill pw-pill-{col.color}">{col.key}</span>
            <span class="db-col-cnt">{col.items.length}</span>
          </div>
          {#each col.items as row (row.id)}
            <button class="db-bcard" onclick={() => onOpenRow(row.id)}>
              <div class="db-bcard-title">{row.icon ? `${row.icon} ` : ''}{row.title}</div>
              {#if dateProp && row.properties[dateProp.id]}
                <div class="db-card-meta">{String(row.properties[dateProp.id])}</div>
              {/if}
            </button>
          {/each}
          <button
            class="db-col-add"
            onclick={() => onNewRow(groupProp && col.key !== 'No value' ? { [groupProp.id]: col.key } : {})}
          >+ New</button>
        </div>
      {/each}
    </div>
  {:else if activeView === 'list'}
    <div class="db-list">
      {#each filtered as row (row.id)}
        <button class="db-list-row" onclick={() => onOpenRow(row.id)}>
          <span class="db-list-left">
            <span>{row.icon || '📄'}</span>
            <strong>{row.title}</strong>
          </span>
          <span class="db-list-right">
            {#if groupProp && row.properties[groupProp.id]}
              <span class="pw-pill pw-pill-{colorOf(groupProp, row.properties[groupProp.id])}">{labelOf(groupProp, row.properties[groupProp.id])}</span>
            {/if}
            {#if dateProp && row.properties[dateProp.id]}
              <span class="db-card-meta">{String(row.properties[dateProp.id])}</span>
            {/if}
          </span>
        </button>
      {/each}
    </div>
  {:else if activeView === 'calendar'}
    <div class="db-cal-list">
      {#each filtered.filter((r) => dateProp && r.properties[dateProp.id]) as row (row.id)}
        <button class="db-list-row" onclick={() => onOpenRow(row.id)}>
          <span class="db-list-left">
            <span class="pw-pill pw-pill-blue">{String(row.properties[dateProp!.id])}</span>
            <span>{row.icon || '📄'} {row.title}</span>
          </span>
          {#if groupProp && row.properties[groupProp.id]}
            <span class="pw-pill pw-pill-{colorOf(groupProp, row.properties[groupProp.id])}">{labelOf(groupProp, row.properties[groupProp.id])}</span>
          {/if}
        </button>
      {:else}
        <div class="db-empty">No dated rows yet</div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .db-wrap { padding: 24px 36px 80px; }
  .db-title-row { display: flex; align-items: center; gap: 10px; }
  .db-ico { font-size: 30px; }
  .db-head h1 { margin: 0; font-size: 28px; font-weight: 700; }
  .db-desc { color: var(--text-muted); margin: 4px 0 0; font-size: 13.5px; }
  .db-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    border-bottom: 1px solid var(--border);
    padding: 14px 0 8px;
    margin-bottom: 14px;
    flex-wrap: wrap;
  }
  .db-views { display: flex; gap: 4px; flex-wrap: wrap; }
  .db-vtab {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 5px 10px;
    border-radius: var(--radius-sm);
    font-size: 13px;
    color: var(--text-muted);
  }
  .db-vtab:hover { background: var(--bg-hover); color: var(--text); }
  .db-vtab.active { background: var(--bg-active); color: var(--text); font-weight: 600; }
  .db-controls { display: flex; align-items: center; gap: 8px; }
  .db-filter {
    padding: 5px 10px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--bg-input);
    font-size: 13px;
    width: 180px;
  }
  .db-table-wrap { overflow-x: auto; }
  .db-table { width: 100%; border-collapse: collapse; font-size: 13px; }
  .db-table th, .db-table td {
    border-bottom: 1px solid var(--border);
    border-right: 1px solid var(--border);
    padding: 7px 10px;
    text-align: left;
  }
  .db-table th { color: var(--text-muted); font-weight: 500; }
  .db-table th button { font-weight: 500; color: inherit; }
  .db-row-link { display: flex; align-items: center; gap: 6px; font-weight: 500; text-align: left; }
  .db-row-link:hover { color: var(--accent); }
  .db-select { border: none; cursor: pointer; font-size: 12px; padding: 2px 6px; }
  .db-inline-input { border: none; background: transparent; font-size: 12.5px; width: 100%; outline: none; }
  .db-multi { display: flex; flex-wrap: wrap; gap: 4px; }
  .db-gallery { display: grid; grid-template-columns: repeat(auto-fill, minmax(230px, 1fr)); gap: 14px; }
  .db-card {
    text-align: left;
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    background: var(--bg-elevated);
    overflow: hidden;
    display: flex;
    flex-direction: column;
    transition: transform 0.12s, box-shadow 0.12s;
  }
  .db-card:hover { transform: translateY(-1px); box-shadow: var(--shadow-sm); }
  .db-card-cover { height: 110px; display: flex; align-items: center; justify-content: center; }
  .db-card-ico { font-size: 32px; }
  .db-card-body { padding: 10px 12px; }
  .db-card-title { font-weight: 600; font-size: 13.5px; margin-bottom: 6px; }
  .db-card-props { display: flex; flex-wrap: wrap; gap: 5px; align-items: center; }
  .db-card-meta { font-size: 12px; color: var(--text-muted); }
  .db-board { display: flex; gap: 14px; overflow-x: auto; align-items: flex-start; padding-bottom: 12px; }
  .db-col {
    min-width: 240px;
    max-width: 280px;
    background: var(--bg-hover);
    border-radius: var(--radius-md);
    padding: 10px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .db-col-head { display: flex; align-items: center; gap: 8px; }
  .db-col-cnt { font-size: 12px; color: var(--text-faint); }
  .db-bcard {
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    padding: 9px 10px;
    text-align: left;
  }
  .db-bcard:hover { background: var(--bg-hover); }
  .db-bcard-title { font-weight: 500; font-size: 13px; margin-bottom: 4px; }
  .db-col-add { font-size: 12px; color: var(--text-faint); padding: 4px 6px; text-align: left; border-radius: var(--radius-sm); }
  .db-col-add:hover { background: var(--bg-hover); color: var(--text); }
  .db-list, .db-cal-list { display: flex; flex-direction: column; }
  .db-list-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 10px;
    border-bottom: 1px solid var(--border);
    text-align: left;
  }
  .db-list-row:hover { background: var(--bg-hover); }
  .db-list-left, .db-list-right { display: flex; align-items: center; gap: 8px; }
  .db-empty { padding: 24px; color: var(--text-faint); text-align: center; }
</style>
