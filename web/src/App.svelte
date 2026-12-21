<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from './lib/api';
  import type { ConfigInfo, DatabaseSchema, PageFull, PageMeta, TabItem } from './lib/types';
  import Icon from './lib/components/Icon.svelte';
  import Sidebar from './lib/components/Sidebar.svelte';
  import PageHeader from './lib/components/PageHeader.svelte';
  import Editor from './lib/components/Editor.svelte';
  import DatabaseView from './lib/components/DatabaseView.svelte';
  import SearchModal from './lib/components/SearchModal.svelte';
  import SettingsModal from './lib/components/SettingsModal.svelte';

  let pages = $state<PageMeta[]>([]);
  let databases = $state<DatabaseSchema[]>([]);
  let config = $state<ConfigInfo | null>(null);
  let activePage = $state<PageFull | null>(null);
  let tabs = $state<TabItem[]>([]);
  let activeTab = $state<TabItem | null>(null);
  let sidebarOpen = $state(true);
  let searchOpen = $state(false);
  let settingsOpen = $state(false);
  let theme = $state<'light' | 'dark'>(
    (localStorage.getItem('pw-theme') as 'light' | 'dark') || 'light',
  );
  let toast = $state<string | null>(null);
  let toastTimer: ReturnType<typeof setTimeout> | undefined;

  function showToast(msg: string) {
    toast = msg;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = null), 2200);
  }

  $effect(() => {
    document.documentElement.dataset.theme = theme;
    localStorage.setItem('pw-theme', theme);
  });

  async function refreshAll() {
    const [p, d, c] = await Promise.all([api.listPages(), api.listDatabases(), api.config()]);
    pages = p;
    databases = d;
    config = c;
  }

  async function openPage(id: string) {
    const full = await api.getPage(id);
    activePage = full;
    const item: TabItem = { kind: 'page', id };
    if (!tabs.some((t) => t.kind === 'page' && t.id === id)) {
      tabs = [...tabs, item];
    }
    activeTab = item;
    history.replaceState(null, '', `/p/${encodeURIComponent(id)}`);
  }

  function openDb(id: string) {
    activePage = null;
    const item: TabItem = { kind: 'database', id };
    if (!tabs.some((t) => t.kind === 'database' && t.id === id)) {
      tabs = [...tabs, item];
    }
    activeTab = item;
    history.replaceState(null, '', `/db/${encodeURIComponent(id)}`);
  }

  function closeTab(item: TabItem) {
    const idx = tabs.findIndex((t) => t.kind === item.kind && t.id === item.id);
    tabs = tabs.filter((_, i) => i !== idx);
    if (activeTab?.kind === item.kind && activeTab?.id === item.id) {
      const next = tabs[Math.max(0, idx - 1)] ?? null;
      if (next) {
        if (next.kind === 'page') void openPage(next.id);
        else openDb(next.id);
      } else {
        activeTab = null;
        activePage = null;
      }
    }
  }

  function tabLabel(t: TabItem): string {
    if (t.kind === 'page') {
      const p = pages.find((x) => x.id === t.id);
      return p ? `${p.icon ? p.icon + ' ' : ''}${p.title}` : 'Page';
    }
    const d = databases.find((x) => x.id === t.id);
    return d ? `${d.icon ? d.icon + ' ' : ''}${d.title}` : 'Database';
  }

  async function handleNewPage(parentId: string | null = null) {
    const created = await api.createPage({
      title: 'Untitled',
      parent_id: parentId,
      body: '',
    });
    await refreshAll();
    await openPage(created.id);
  }

  async function handleNewDb() {
    const name = prompt('New database name:', 'Tasks');
    if (!name?.trim()) return;
    const created = await api.createDatabase({ title: name.trim(), icon: '🗂️' });
    await refreshAll();
    openDb(created.id);
  }

  async function handleUpdatePage(patch: Partial<PageMeta> & { body?: string }) {
    if (!activePage) return;
    const updated = await api.updatePage(activePage.id, patch);
    activePage = updated;
    await refreshAll();
  }

  async function handleDeleteCurrent() {
    if (!activePage || activePage.external_managed) return;
    if (!confirm(`Delete "${activePage.title}"? This removes the .md file from disk.`)) return;
    const id = activePage.id;
    await api.deletePage(id);
    await refreshAll();
    closeTab({ kind: 'page', id });
    showToast('Page deleted');
  }

  async function handleNewRow(extraProps?: Record<string, unknown>) {
    if (activeTab?.kind !== 'database') return;
    const created = await api.createPage({
      title: 'New item',
      database_id: activeTab.id,
      properties: extraProps ?? {},
      body: '',
    });
    await refreshAll();
    await openPage(created.id);
  }

  async function handleUpdateRow(id: string, props: Record<string, unknown>) {
    await api.updatePage(id, { properties: props });
    await refreshAll();
  }

  function handleWikilink(target: string) {
    const t = target.trim().toLowerCase();
    const db = databases.find((d) => d.title.toLowerCase() === t);
    if (db) {
      openDb(db.id);
      return;
    }
    const p = pages.find(
      (x) =>
        x.title.toLowerCase() === t ||
        x.rel_path.toLowerCase().endsWith(`/${t}.md`) ||
        x.rel_path.toLowerCase() === `${t}.md`,
    );
    if (p) {
      void openPage(p.id);
    } else {
      showToast(`Link not found: ${target}`);
    }
  }

  async function copyLink() {
    const url = window.location.href;
    await navigator.clipboard.writeText(url).catch(() => {});
    showToast('Link copied');
  }

  async function copyPath() {
    if (!activePage) return;
    await navigator.clipboard.writeText(activePage.abs_path).catch(() => {});
    showToast('File path copied');
  }

  async function handleReindex() {
    const r = await api.reindex();
    await refreshAll();
    showToast(`Reindexed ${r.pages} pages, ${r.databases} DBs`);
  }

  onMount(() => {
    void (async () => {
      await refreshAll();
      const path = window.location.pathname;
      const pm = path.match(/^\/p\/([^/]+)/);
      const dm = path.match(/^\/db\/([^/]+)/);
      if (pm) {
        await openPage(decodeURIComponent(pm[1])).catch(() => {});
      } else if (dm) {
        openDb(decodeURIComponent(dm[1]));
      } else {
        const first = pages.find((p) => p.favorite && !p.database_id) ?? pages.find((p) => !p.database_id);
        if (first) await openPage(first.id);
      }
    })();

    const es = new EventSource('/api/events');
    es.onmessage = () => {
      void refreshAll();
    };

    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        searchOpen = !searchOpen;
      }
    };
    window.addEventListener('keydown', onKey);
    return () => {
      es.close();
      window.removeEventListener('keydown', onKey);
    };
  });

  const activeDb = $derived(
    activeTab?.kind === 'database' ? databases.find((d) => d.id === activeTab?.id) ?? null : null,
  );
  const activeDbRows = $derived(
    activeDb ? pages.filter((p) => p.database_id === activeDb.id) : [],
  );
</script>

<div class="pw-app">
  {#if sidebarOpen}
    <Sidebar
      {pages}
      {databases}
      activeKind={activeTab?.kind ?? null}
      activeId={activeTab?.id ?? null}
      onSelectPage={(id) => void openPage(id)}
      onSelectDb={openDb}
      onNewPage={(parentId) => void handleNewPage(parentId)}
      onNewDb={() => void handleNewDb()}
      onOpenSearch={() => (searchOpen = true)}
      onToggleSidebar={() => (sidebarOpen = false)}
    />
  {/if}

  <main class="pw-main">
    <header class="pw-topbar">
      <div class="pw-tabs">
        {#if !sidebarOpen}
          <button class="pw-icon-btn" onclick={() => (sidebarOpen = true)} title="Show sidebar">
            <Icon name="sidebar" size={15} />
          </button>
        {/if}
        {#each tabs as t (`${t.kind}:${t.id}`)}
          <div class="pw-tab" class:active={activeTab?.kind === t.kind && activeTab?.id === t.id}>
            <button
              class="pw-tab-title"
              onclick={() => (t.kind === 'page' ? void openPage(t.id) : openDb(t.id))}
            >
              {tabLabel(t)}
            </button>
            <button class="pw-tab-close" onclick={() => closeTab(t)} aria-label="Close tab">×</button>
          </div>
        {/each}
        <button class="pw-icon-btn" onclick={() => void handleNewPage(null)} title="New page">
          <Icon name="plus" size={14} />
        </button>
      </div>
      <div class="pw-topbar-actions">
        {#if activePage}
          <button class="pw-icon-btn" onclick={() => void copyLink()} title="Copy deep link"><Icon name="link" size={14} /></button>
          <button class="pw-icon-btn" onclick={() => void copyPath()} title="Copy local .md path"><Icon name="folder" size={14} /></button>
          <button
            class="pw-icon-btn"
            onclick={() => void handleUpdatePage({ favorite: !activePage?.favorite })}
            title={activePage.favorite ? 'Remove from favorites' : 'Favorite'}
          >
            <Icon name="star" size={14} />
          </button>
          {#if !activePage.external_managed}
            <button class="pw-icon-btn" onclick={() => void handleDeleteCurrent()} title="Delete page">
              <Icon name="trash" size={14} />
            </button>
          {/if}
        {/if}
        <button
          class="pw-icon-btn"
          onclick={() => (theme = theme === 'dark' ? 'light' : 'dark')}
          title="Toggle theme"
        >
          <Icon name={theme === 'dark' ? 'sun' : 'moon'} size={15} />
        </button>
        <button class="pw-icon-btn" onclick={() => (settingsOpen = true)} title="Settings">
          <Icon name="settings" size={15} />
        </button>
      </div>
    </header>

    <div class="pw-scroll">
      {#if activeTab?.kind === 'database' && activeDb}
        <DatabaseView
          database={activeDb}
          rows={activeDbRows}
          onOpenRow={(id) => void openPage(id)}
          onNewRow={(extra) => void handleNewRow(extra)}
          onUpdateRow={(id, props) => void handleUpdateRow(id, props)}
        />
      {:else if activePage}
        <div class="pw-page-wrap" class:full={activePage.full_width}>
          {#key activePage.id}
            <PageHeader
              page={activePage}
              onUpdate={(patch) => void handleUpdatePage(patch)}
              onOpenPage={(id) => void openPage(id)}
            />
            <Editor
              page={activePage}
              onSaveBody={(body) => void handleUpdatePage({ body })}
              onOpenWikilink={handleWikilink}
            />
          {/key}
        </div>
      {:else}
        <div class="pw-empty">
          <h2>Praxis Workstation</h2>
          <p>Local-first Markdown single source of truth · MIT License</p>
          <button class="pw-btn primary" onclick={() => void handleNewPage(null)}>+ Create a page</button>
        </div>
      {/if}
    </div>
  </main>
</div>

{#if searchOpen}
  <SearchModal
    brainConfigured={Boolean(config?.brain_url)}
    onClose={() => (searchOpen = false)}
    onOpenPage={(id) => void openPage(id)}
  />
{/if}

{#if settingsOpen}
  <SettingsModal
    {config}
    {theme}
    onToggleTheme={() => (theme = theme === 'dark' ? 'light' : 'dark')}
    onReindex={() => void handleReindex()}
    onClose={() => (settingsOpen = false)}
  />
{/if}

{#if toast}
  <div class="pw-toast">{toast}</div>
{/if}

<style>
  .pw-empty {
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    color: var(--text-muted);
  }
  .pw-empty h2 { margin: 0; color: var(--text); }
  .pw-empty p { margin: 0 0 8px; }
</style>
