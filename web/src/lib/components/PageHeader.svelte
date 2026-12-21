<script lang="ts">
  import type { BacklinkItem, PageFull } from '../types';

  const EMOJIS = ['📄', '👋', '🧠', '🗂️', '∑', '🏗️', '✅', '🚀', '📚', '💡', '🔥', '🎯', '📝', '⚙️', '🌐', '🧪'];
  const COVERS = [
    '',
    'linear-gradient(135deg, #1e293b 0%, #334155 50%, #475569 100%)',
    'linear-gradient(135deg, #0f172a 0%, #1d4ed8 100%)',
    'linear-gradient(135deg, #0f766e 0%, #14b8a6 100%)',
    'linear-gradient(135deg, #4c1d95 0%, #7c3aed 100%)',
    'linear-gradient(135deg, #9a3412 0%, #ea580c 100%)',
    'linear-gradient(135deg, #1f2937 0%, #374151 100%)',
  ];

  let {
    page,
    onUpdate,
    onOpenPage,
  }: {
    page: PageFull;
    onUpdate: (patch: { title?: string; icon?: string; cover?: string; tags?: string[]; favorite?: boolean }) => void;
    onOpenPage: (id: string) => void;
  } = $props();

  let showIconPicker = $state(false);
  let showCoverPicker = $state(false);
  let showBacklinks = $state(false);
  let tagInput = $state('');
  let addingTag = $state(false);

  function addTag() {
    const clean = tagInput.trim().replace(/^#/, '');
    if (clean && !page.tags.includes(clean)) {
      onUpdate({ tags: [...page.tags, clean] });
    }
    tagInput = '';
    addingTag = false;
  }

  function removeTag(t: string) {
    onUpdate({ tags: page.tags.filter((x) => x !== t) });
  }
</script>

{#if page.cover}
  <div
    class="pw-cover"
    style:background={page.cover.startsWith('linear-gradient') || page.cover.startsWith('#') ? page.cover : `url('${page.cover}') center/cover`}
  >
    <div class="pw-cover-actions">
      <button class="pw-cover-btn" onclick={() => (showCoverPicker = !showCoverPicker)}>Change cover</button>
      <button class="pw-cover-btn" onclick={() => onUpdate({ cover: '' })}>Remove</button>
    </div>
  </div>
{/if}

<div class="pw-header">
  <div class="pw-header-meta">
    {#if page.icon}
      <button class="pw-page-icon" onclick={() => (showIconPicker = !showIconPicker)} title="Change icon">{page.icon}</button>
    {/if}

    <div class="pw-header-actions">
      {#if !page.external_managed}
        <button class="pw-mini-btn" onclick={() => (showIconPicker = !showIconPicker)}>{page.icon ? 'Icon' : 'Add icon'}</button>
        <button class="pw-mini-btn" onclick={() => (showCoverPicker = !showCoverPicker)}>{page.cover ? 'Cover' : 'Add cover'}</button>
        <button class="pw-mini-btn" onclick={() => (addingTag = !addingTag)}>Add tag</button>
      {/if}
      {#if page.backlinks?.length > 0}
        <button class="pw-mini-btn bl-btn" onclick={() => (showBacklinks = !showBacklinks)}>
          {page.backlinks.length} backlink{page.backlinks.length === 1 ? '' : 's'}
        </button>
      {/if}
      {#if page.external_managed}
        <span class="pw-ext-badge">External-managed guard active</span>
      {/if}
    </div>

    {#if showIconPicker}
      <div class="pw-popover">
        <div class="pw-emoji-grid">
          {#each EMOJIS as e}
            <button class="pw-emoji" onclick={() => { onUpdate({ icon: e }); showIconPicker = false; }}>{e}</button>
          {/each}
          <button class="pw-emoji clear" onclick={() => { onUpdate({ icon: '' }); showIconPicker = false; }}>✕</button>
        </div>
      </div>
    {/if}

    {#if showCoverPicker}
      <div class="pw-popover">
        <div class="pw-cover-grid">
          {#each COVERS as c}
            <button
              class="pw-cover-swatch"
              style:background={c || 'var(--bg-input)'}
              onclick={() => { onUpdate({ cover: c }); showCoverPicker = false; }}
            >{c ? '' : 'None'}</button>
          {/each}
        </div>
      </div>
    {/if}

    {#if showBacklinks && page.backlinks?.length > 0}
      <div class="pw-popover">
        <div class="pw-pop-title">Linked to this page</div>
        {#each page.backlinks as bl (bl.id)}
          <button class="pw-bl-item" onclick={() => { showBacklinks = false; onOpenPage(bl.id); }}>
            <span>{bl.icon || '📄'}</span>
            <span>{bl.title}</span>
          </button>
        {/each}
      </div>
    {/if}
  </div>

  {#if page.tags.length > 0 || addingTag}
    <div class="pw-tags">
      {#each page.tags as tag}
        <span class="pw-pill pw-pill-slate">
          #{tag}
          {#if !page.external_managed}
            <button class="pw-tag-x" onclick={() => removeTag(tag)}>×</button>
          {/if}
        </span>
      {/each}
      {#if addingTag}
        <input
          class="pw-tag-input"
          bind:value={tagInput}
          placeholder="tag name..."
          onkeydown={(e) => {
            if (e.key === 'Enter') addTag();
            if (e.key === 'Escape') addingTag = false;
          }}
        />
      {/if}
    </div>
  {/if}

  <input
    class="pw-title-input"
    value={page.title}
    disabled={page.external_managed}
    placeholder="Untitled"
    onchange={(e) => onUpdate({ title: (e.currentTarget as HTMLInputElement).value })}
  />
</div>

<style>
  .pw-cover {
    height: 180px;
    width: 100%;
    position: relative;
  }
  .pw-cover-actions {
    position: absolute;
    right: 16px;
    bottom: 12px;
    display: flex;
    gap: 6px;
    opacity: 0;
    transition: opacity 0.15s;
  }
  .pw-cover:hover .pw-cover-actions { opacity: 1; }
  .pw-cover-btn {
    padding: 4px 10px;
    border-radius: var(--radius-sm);
    background: rgba(0, 0, 0, 0.55);
    color: #fff;
    font-size: 12px;
  }
  .pw-header { position: relative; margin-bottom: 14px; }
  .pw-header-meta { position: relative; }
  .pw-page-icon {
    font-size: 48px;
    line-height: 1.1;
    margin-bottom: 8px;
    display: inline-block;
    padding: 2px 6px;
    border-radius: var(--radius-md);
  }
  .pw-page-icon:hover { background: var(--bg-hover); }
  .pw-header-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    margin-bottom: 8px;
  }
  .pw-mini-btn {
    font-size: 12px;
    color: var(--text-faint);
    padding: 3px 8px;
    border-radius: var(--radius-sm);
  }
  .pw-mini-btn:hover { background: var(--bg-hover); color: var(--text); }
  .bl-btn { background: var(--bg-hover); color: var(--text-muted); font-weight: 500; }
  .pw-ext-badge {
    font-size: 11px;
    padding: 2px 8px;
    border-radius: 99px;
    background: var(--accent-bg);
    color: var(--accent);
    font-weight: 500;
  }
  .pw-popover {
    position: absolute;
    z-index: 40;
    background: var(--bg-elevated);
    box-shadow: var(--shadow-md);
    border-radius: var(--radius-md);
    padding: 10px;
    min-width: 240px;
  }
  .pw-emoji-grid {
    display: grid;
    grid-template-columns: repeat(8, 1fr);
    gap: 4px;
  }
  .pw-emoji { font-size: 18px; padding: 4px; border-radius: 4px; }
  .pw-emoji:hover { background: var(--bg-hover); }
  .pw-emoji.clear { font-size: 12px; color: var(--text-faint); }
  .pw-cover-grid {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 6px;
  }
  .pw-cover-swatch {
    height: 36px;
    border-radius: 5px;
    border: 1px solid var(--border);
    font-size: 11px;
    color: var(--text-muted);
  }
  .pw-pop-title { font-size: 11px; color: var(--text-faint); font-weight: 600; margin-bottom: 6px; }
  .pw-bl-item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 8px;
    border-radius: var(--radius-sm);
    font-size: 13px;
    text-align: left;
  }
  .pw-bl-item:hover { background: var(--bg-hover); }
  .pw-tags { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; margin-bottom: 8px; }
  .pw-tag-x { margin-left: 4px; opacity: 0.6; font-size: 12px; }
  .pw-tag-x:hover { opacity: 1; }
  .pw-tag-input {
    border: 1px solid var(--border);
    background: var(--bg-input);
    padding: 2px 8px;
    border-radius: 4px;
    font-size: 12px;
    width: 120px;
  }
  .pw-title-input {
    width: 100%;
    border: none;
    background: transparent;
    font-size: 34px;
    font-weight: 700;
    line-height: 1.2;
    outline: none;
    padding: 2px 0;
  }
  .pw-title-input:disabled { opacity: 0.9; cursor: default; }
</style>
