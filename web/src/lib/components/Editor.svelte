<script lang="ts">
  import { Editor } from '@tiptap/core';
  import StarterKit from '@tiptap/starter-kit';
  import Placeholder from '@tiptap/extension-placeholder';
  import TaskList from '@tiptap/extension-task-list';
  import TaskItem from '@tiptap/extension-task-item';
  import Highlight from '@tiptap/extension-highlight';
  import Link from '@tiptap/extension-link';
  import Image from '@tiptap/extension-image';
  import { Table } from '@tiptap/extension-table';
  import { TableRow } from '@tiptap/extension-table-row';
  import { TableHeader } from '@tiptap/extension-table-header';
  import { TableCell } from '@tiptap/extension-table-cell';
  import { onMount } from 'svelte';
  import { htmlToMarkdown, markdownToHtml } from '../markdown';
  import { loadKatex, mathHTML } from '../katex';
  import type { PageFull } from '../types';

  let {
    page,
    onSaveBody,
    onOpenWikilink,
  }: {
    page: PageFull;
    onSaveBody: (body: string) => void;
    onOpenWikilink: (target: string) => void;
  } = $props();

  let editorEl: HTMLDivElement;
  let editor = $state<Editor | null>(null);
  let mathBlocks = $state<string[]>([]);
  let renderedMath = $state<string[]>([]);
  let mermaidBlocks = $state<string[]>([]);
  let mermaidSvgs = $state<string[]>([]);
  let showRaw = $state(false);
  let rawText = $state(page.body);
  let slashOpen = $state(false);
  let saveTimer: ReturnType<typeof setTimeout> | undefined;

  async function renderExtras(md: string) {
    // Extract display $$...$$ math blocks
    const maths: string[] = [];
    const mathRe = /\$\$\s*\n?([\s\S]*?)\n?\s*\$\$/g;
    let m: RegExpExecArray | null;
    while ((m = mathRe.exec(md)) !== null) {
      maths.push(m[1].trim());
    }
    mathBlocks = maths;
    if (maths.length > 0) {
      await loadKatex();
      renderedMath = maths.map((tex) => mathHTML(tex, true));
    } else {
      renderedMath = [];
    }

    // Extract mermaid fenced blocks
    const merms: string[] = [];
    const mermRe = /```mermaid\s*\n([\s\S]*?)```/g;
    while ((m = mermRe.exec(md)) !== null) {
      merms.push(m[1].trim());
    }
    mermaidBlocks = merms;
    if (merms.length > 0) {
      try {
        const mermaid = (await import('mermaid')).default;
        const dark = document.documentElement.dataset.theme === 'dark';
        mermaid.initialize({ startOnLoad: false, theme: dark ? 'dark' : 'default' });
        const out: string[] = [];
        for (let i = 0; i < merms.length; i++) {
          const { svg } = await mermaid.render(`pw-m-${Date.now()}-${i}`, merms[i]);
          out.push(svg);
        }
        mermaidSvgs = out;
      } catch {
        mermaidSvgs = [];
      }
    } else {
      mermaidSvgs = [];
    }
  }

  function composeMarkdown(editorHtml: string): string {
    let md = htmlToMarkdown(editorHtml);
    // Keep extracted math blocks appended/restored in place where placeholders exist
    mathBlocks.forEach((tex, idx) => {
      const marker = `<div data-math-block="${idx}"></div>`;
      const block = `\n$$\n${tex}\n$$\n`;
      if (md.includes(marker)) {
        md = md.replace(marker, block);
      } else if (!md.includes(tex)) {
        md = md.trimEnd() + `\n\n$$\n${tex}\n$$\n`;
      }
    });
    return md;
  }

  function scheduleSave(md: string) {
    rawText = md;
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => onSaveBody(md), 500);
  }

  onMount(() => {
    const { html, mathBlocks: mb } = markdownToHtml(page.body);
    mathBlocks = mb;
    void renderExtras(page.body);

    const ed = new Editor({
      element: editorEl,
      content: html,
      extensions: [
        StarterKit.configure({ heading: { levels: [1, 2, 3] } }),
        Placeholder.configure({ placeholder: 'Write something, or press "/" for blocks…' }),
        TaskList,
        TaskItem.configure({ nested: true }),
        Highlight,
        Link.configure({ openOnClick: false }),
        Image,
        Table.configure({ resizable: true }),
        TableRow,
        TableHeader,
        TableCell,
      ],
      editorProps: {
        attributes: {
          class: 'pw-prose',
          spellcheck: 'true',
        },
        handleClick(_view, _pos, event) {
          const target = event.target as HTMLElement | null;
          const wl = target?.closest('a[data-wikilink]') as HTMLElement | null;
          if (wl) {
            event.preventDefault();
            onOpenWikilink(wl.dataset.wikilink || wl.textContent || '');
            return true;
          }
          return false;
        },
      },
      onUpdate: ({ editor: e }) => {
        const md = composeMarkdown(e.getHTML());
        scheduleSave(md);
      },
    });
    editor = ed;

    return () => {
      clearTimeout(saveTimer);
      ed.destroy();
    };
  });

  function insertCmd(kind: string) {
    slashOpen = false;
    if (!editor) return;
    const ch = editor.chain().focus();
    if (kind === 'h1') ch.toggleHeading({ level: 1 }).run();
    else if (kind === 'h2') ch.toggleHeading({ level: 2 }).run();
    else if (kind === 'h3') ch.toggleHeading({ level: 3 }).run();
    else if (kind === 'bullet') ch.toggleBulletList().run();
    else if (kind === 'ordered') ch.toggleOrderedList().run();
    else if (kind === 'todo') ch.toggleTaskList().run();
    else if (kind === 'quote') ch.toggleBlockquote().run();
    else if (kind === 'code') ch.toggleCodeBlock().run();
    else if (kind === 'divider') ch.setHorizontalRule().run();
    else if (kind === 'table') ch.insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run();
    else if (kind === 'math') {
      const next = rawText.trimEnd() + '\n\n$$\nE = mc^2\n$$\n';
      rawText = next;
      onSaveBody(next);
      void renderExtras(next);
    }
  }
</script>

<div class="ed-toolbar">
  <div class="ed-tools">
    <button class="pw-icon-btn" onclick={() => (slashOpen = !slashOpen)}>+ Block</button>
    <button class="pw-icon-btn" onclick={() => editor?.chain().focus().toggleBold().run()}><strong>B</strong></button>
    <button class="pw-icon-btn" onclick={() => editor?.chain().focus().toggleItalic().run()}><em>I</em></button>
    <button class="pw-icon-btn" onclick={() => editor?.chain().focus().toggleCode().run()}><code>{'<>'}</code></button>
    <button class="pw-icon-btn" onclick={() => editor?.chain().focus().toggleHighlight().run()}>Highlight</button>
    <button class="pw-icon-btn" onclick={() => insertCmd('todo')}>To-do</button>
    <button class="pw-icon-btn" onclick={() => insertCmd('math')}>∑ Math</button>
  </div>
  <button class="pw-icon-btn" onclick={() => { showRaw = !showRaw; if (!showRaw) void renderExtras(rawText); }}>
    {showRaw ? 'Rich View' : 'Markdown'}
  </button>
</div>

{#if slashOpen}
  <div class="ed-slash">
    <button onclick={() => insertCmd('h1')}>H1 Heading 1</button>
    <button onclick={() => insertCmd('h2')}>H2 Heading 2</button>
    <button onclick={() => insertCmd('h3')}>H3 Heading 3</button>
    <button onclick={() => insertCmd('todo')}>☑ To-do List</button>
    <button onclick={() => insertCmd('bullet')}>• Bullet List</button>
    <button onclick={() => insertCmd('ordered')}>1. Numbered List</button>
    <button onclick={() => insertCmd('quote')}>❝ Callout / Quote</button>
    <button onclick={() => insertCmd('code')}>{'{}'} Code Block</button>
    <button onclick={() => insertCmd('table')}>⊞ Table 3×3</button>
    <button onclick={() => insertCmd('math')}>∑ Math Formula (KaTeX)</button>
    <button onclick={() => insertCmd('divider')}>― Divider</button>
  </div>
{/if}

{#if showRaw}
  <textarea
    class="ed-raw"
    bind:value={rawText}
    oninput={() => scheduleSave(rawText)}
    spellcheck="false"
  ></textarea>
{:else}
  <div bind:this={editorEl}></div>
{/if}

{#if renderedMath.length > 0}
  <div class="ed-rendered-extras">
    <div class="ed-extras-label">Rendered Math (KaTeX · MIT)</div>
    {#each renderedMath as html}
      <div class="pw-math-block">{@html html}</div>
    {/each}
  </div>
{/if}

{#if mermaidSvgs.length > 0}
  <div class="ed-rendered-extras">
    <div class="ed-extras-label">Rendered Diagrams (Mermaid · MIT)</div>
    {#each mermaidSvgs as svg}
      <div class="pw-mermaid-block">{@html svg}</div>
    {/each}
  </div>
{/if}

<style>
  .ed-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 4px 0 8px;
    margin-bottom: 10px;
    border-bottom: 1px solid var(--border);
    gap: 8px;
    flex-wrap: wrap;
  }
  .ed-tools { display: flex; align-items: center; gap: 2px; flex-wrap: wrap; }
  .ed-slash {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(170px, 1fr));
    gap: 4px;
    padding: 8px;
    margin-bottom: 12px;
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-sm);
  }
  .ed-slash button {
    text-align: left;
    padding: 5px 9px;
    border-radius: var(--radius-sm);
    font-size: 12.5px;
    color: var(--text-muted);
  }
  .ed-slash button:hover { background: var(--bg-hover); color: var(--text); }
  .ed-raw {
    width: 100%;
    min-height: 420px;
    font-family: var(--font-mono);
    font-size: 13px;
    line-height: 1.6;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius-md);
    padding: 14px;
    outline: none;
    resize: vertical;
  }
  .ed-rendered-extras { margin-top: 22px; padding-top: 12px; border-top: 1px dashed var(--border); }
  .ed-extras-label {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-faint);
    margin-bottom: 8px;
  }
</style>
