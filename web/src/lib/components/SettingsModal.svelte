<script lang="ts">
  import type { ConfigInfo } from '../types';

  let {
    config,
    theme,
    onToggleTheme,
    onReindex,
    onClose,
  }: {
    config: ConfigInfo | null;
    theme: 'light' | 'dark';
    onToggleTheme: () => void;
    onReindex: () => void;
    onClose: () => void;
  } = $props();
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="pw-backdrop" onclick={onClose}>
  <div class="pw-modal" onclick={(e) => e.stopPropagation()}>
    <div class="st-head">
      <h3>Praxis Workstation Settings</h3>
      <button class="pw-icon-btn" onclick={onClose}>✕</button>
    </div>
    <div class="st-body">
      <div class="st-row">
        <div>
          <div class="st-label">Appearance</div>
          <div class="st-sub">Switch between light and dark theme</div>
        </div>
        <button class="pw-btn" onclick={onToggleTheme}>{theme === 'dark' ? 'Dark' : 'Light'}</button>
      </div>
      {#if config}
        <div class="st-row">
          <div>
            <div class="st-label">Vault Directory (Markdown SSOT)</div>
            <div class="st-sub mono">{config.vault_dir}</div>
          </div>
        </div>
        <div class="st-row">
          <div>
            <div class="st-label">Rebuild SQLite FTS5 Index</div>
            <div class="st-sub">{config.page_count} pages · {config.database_count} databases (never modifies .md files)</div>
          </div>
          <button class="pw-btn" onclick={onReindex}>Reindex</button>
        </div>
        <div class="st-row">
          <div>
            <div class="st-label">External-Managed Guard Prefixes</div>
            <div class="st-sub mono">{config.external_managed_prefixes.join(', ')}</div>
          </div>
        </div>
        <div class="st-row">
          <div>
            <div class="st-label">Optional Semantic Brain (`praxis-brain-d`)</div>
            <div class="st-sub mono">{config.brain_url || 'Not configured (start with --brain-url URL)'}</div>
          </div>
        </div>
        <div class="st-row">
          <div>
            <div class="st-label">Version & License</div>
            <div class="st-sub">v{config.version} · <strong>{config.license} License</strong> · Clean-room build</div>
          </div>
        </div>
      {/if}
    </div>
  </div>
</div>

<style>
  .st-head {
    padding: 14px 18px;
    border-bottom: 1px solid var(--border);
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .st-head h3 { margin: 0; font-size: 15px; }
  .st-body { padding: 12px 18px 20px; overflow-y: auto; }
  .st-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 11px 0;
    border-bottom: 1px solid var(--border);
  }
  .st-row:last-child { border-bottom: none; }
  .st-label { font-weight: 500; font-size: 13.5px; }
  .st-sub { font-size: 12px; color: var(--text-muted); margin-top: 2px; word-break: break-all; }
  .mono { font-family: var(--font-mono); font-size: 11.5px; }
</style>
