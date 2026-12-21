<script lang="ts">
  import Icon from './Icon.svelte';
  import type { DatabaseSchema, PageMeta } from '../types';

  let {
    pages,
    databases,
    activeKind,
    activeId,
    onSelectPage,
    onSelectDb,
    onNewPage,
    onNewDb,
    onOpenSearch,
    onToggleSidebar,
  }: {
    pages: PageMeta[];
    databases: DatabaseSchema[];
    activeKind: 'page' | 'database' | null;
    activeId: string | null;
    onSelectPage: (id: string) => void;
    onSelectDb: (id: string) => void;
    onNewPage: (parentId?: string | null) => void;
    onNewDb: () => void;
    onOpenSearch: () => void;
    onToggleSidebar: () => void;
  } = $props();

  let expanded = $state<Record<string, boolean>>({});
  const nonRowPages = $derived(pages.filter((p) => !p.database_id));
  const favorites = $derived(nonRowPages.filter((p) => p.favorite));
  const rootPages = $derived(
    nonRowPages.filter((p) => !p.parent_id || !nonRowPages.some((x) => x.id === p.parent_id)),
  );

  function childrenOf(parentId: string): PageMeta[] {
    return nonRowPages.filter((p) => p.parent_id === parentId);
  }
</script>

<aside class="pw-sidebar">
  <div class="sb-head">
    <div class="sb-brand">
      <span class="sb-mark">P</span>
      <span class="sb-name">Praxis Workstation</span>
    </div>
    <div class="sb-head-btns">
      <button class="pw-icon-btn" onclick={onToggleSidebar} title="Hide sidebar"><Icon name="sidebar" size={15} /></button>
      <button class="pw-icon-btn" onclick={() => onNewPage(null)} title="New page"><Icon name="plus" size={15} /></button>
    </div>
  </div>

  <button class="sb-search" onclick={onOpenSearch}>
    <Icon name="search" size={14} />
    <span>Search</span>
    <kbd>⌘K</kbd>
  </button>

  <div class="sb-scroll">
    {#if favorites.length > 0}
      <div class="sb-section">
        <div class="sb-label">Favorites</div>
        {#each favorites as p (p.id)}
          <button class="sb-row" class:active={activeKind === 'page' && activeId === p.id} onclick={() => onSelectPage(p.id)}>
            <span class="sb-ico">{p.icon || '📄'}</span>
            <span class="sb-title">{p.title}</span>
          </button>
        {/each}
      </div>
    {/if}

    <div class="sb-section">
      <div class="sb-section-head">
        <span class="sb-label">Databases</span>
        <button class="sb-mini-add" onclick={onNewDb} title="New database"><Icon name="plus" size={13} /></button>
      </div>
      {#each databases as db (db.id)}
        <button class="sb-row" class:active={activeKind === 'database' && activeId === db.id} onclick={() => onSelectDb(db.id)}>
          <span class="sb-ico">{db.icon || '🗂️'}</span>
          <span class="sb-title">{db.title}</span>
        </button>
      {:else}
        <div class="sb-empty">No databases yet</div>
      {/each}
    </div>

    <div class="sb-section">
      <div class="sb-section-head">
        <span class="sb-label">Pages</span>
        <button class="sb-mini-add" onclick={() => onNewPage(null)} title="New page"><Icon name="plus" size={13} /></button>
      </div>
      {#each rootPages as p (p.id)}
        {@const kids = childrenOf(p.id)}
        {@const isOpen = expanded[p.id] ?? true}
        <div class="sb-node">
          <div class="sb-row" class:active={activeKind === 'page' && activeId === p.id}>
            {#if kids.length > 0}
              <button class="sb-caret" onclick={() => (expanded[p.id] = !isOpen)} aria-label="Toggle children">
                <Icon name={isOpen ? 'chevron-down' : 'chevron-right'} size={12} />
              </button>
            {:else}
              <span class="sb-caret-spacer"></span>
            {/if}
            <button class="sb-row-btn" onclick={() => onSelectPage(p.id)}>
              <span class="sb-ico">{p.icon || '📄'}</span>
              <span class="sb-title">{p.title}</span>
              {#if p.external_managed}<span class="sb-lock" title="Externally managed (read-safe guard)"><Icon name="lock" size={11} /></span>{/if}
            </button>
          </div>
          {#if kids.length > 0 && isOpen}
            <div class="sb-kids">
              {#each kids as kid (kid.id)}
                <button class="sb-row kid" class:active={activeKind === 'page' && activeId === kid.id} onclick={() => onSelectPage(kid.id)}>
                  <span class="sb-ico">{kid.icon || '📄'}</span>
                  <span class="sb-title">{kid.title}</span>
                </button>
              {/each}
            </div>
          {/if}
        </div>
      {:else}
        <div class="sb-empty">Click + to create your first page</div>
      {/each}
    </div>
  </div>

  <div class="sb-foot">
    <span class="sb-badge">MIT</span>
    <span class="sb-meta">{nonRowPages.length} pages · {databases.length} DBs</span>
  </div>
</aside>

<style>
  .pw-sidebar {
    width: var(--sidebar-w);
    flex: none;
    height: 100%;
    background: var(--bg-sidebar);
    border-right: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    user-select: none;
  }
  .sb-head {
    height: 44px;
    padding: 0 10px 0 12px;
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .sb-brand {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .sb-mark {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    background: linear-gradient(135deg, #0f766e, #2563eb);
    color: #fff;
    font-weight: 700;
    font-size: 13px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
  }
  .sb-name {
    font-weight: 600;
    font-size: 13.5px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sb-head-btns {
    display: flex;
    gap: 2px;
  }
  .sb-search {
    margin: 4px 10px 8px;
    padding: 6px 10px;
    border-radius: var(--radius-sm);
    background: var(--bg-input);
    color: var(--text-muted);
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
  }
  .sb-search:hover { background: var(--bg-hover); color: var(--text); }
  .sb-search kbd {
    margin-left: auto;
    font-size: 11px;
    color: var(--text-faint);
    font-family: var(--font-mono);
  }
  .sb-scroll {
    flex: 1;
    overflow-y: auto;
    padding: 4px 6px 16px;
  }
  .sb-section { margin-bottom: 14px; }
  .sb-section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-right: 6px;
  }
  .sb-label {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-faint);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    padding: 4px 8px;
  }
  .sb-mini-add {
    width: 20px;
    height: 20px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border-radius: 4px;
    color: var(--text-faint);
  }
  .sb-mini-add:hover { background: var(--bg-hover); color: var(--text); }
  .sb-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 4px 8px;
    border-radius: var(--radius-sm);
    font-size: 13px;
    color: var(--text-muted);
    text-align: left;
    min-height: 28px;
  }
  .sb-row:hover { background: var(--bg-hover); color: var(--text); }
  .sb-row.active { background: var(--bg-active); color: var(--text); font-weight: 500; }
  .sb-row-btn {
    display: flex;
    align-items: center;
    gap: 6px;
    flex: 1;
    min-width: 0;
    text-align: left;
    padding: 0;
  }
  .sb-caret {
    width: 16px;
    height: 16px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border-radius: 3px;
    color: var(--text-faint);
    flex: none;
  }
  .sb-caret:hover { background: var(--bg-hover); color: var(--text); }
  .sb-caret-spacer { width: 16px; flex: none; }
  .sb-ico { font-size: 14px; flex: none; line-height: 1; }
  .sb-title { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; flex: 1; }
  .sb-lock { color: var(--text-faint); flex: none; }
  .sb-kids { padding-left: 18px; }
  .sb-empty { padding: 4px 10px; font-size: 12px; color: var(--text-faint); }
  .sb-foot {
    padding: 8px 12px;
    border-top: 1px solid var(--border);
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 11px;
    color: var(--text-faint);
  }
  .sb-badge {
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--accent-bg);
    color: var(--accent);
    font-weight: 600;
  }
</style>
