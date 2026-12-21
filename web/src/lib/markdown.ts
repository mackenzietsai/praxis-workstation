import { marked } from 'marked';
import TurndownService from 'turndown';
import { gfm } from 'turndown-plugin-gfm';

marked.setOptions({ gfm: true, breaks: false });

const turndown = new TurndownService({
  headingStyle: 'atx',
  codeBlockStyle: 'fenced',
  bulletListMarker: '-',
});
turndown.use(gfm);

turndown.addRule('taskListItem', {
  filter(node) {
    return (
      node.nodeName === 'LI' &&
      node.getAttribute('data-type') === 'taskItem'
    );
  },
  replacement(content, node) {
    const el = node as HTMLElement;
    const checked = el.getAttribute('data-checked') === 'true';
    const clean = content.replace(/^\n+|\n+$/g, '').replace(/\n/g, '\n  ');
    return `- [${checked ? 'x' : ' '}] ${clean}\n`;
  },
});

turndown.addRule('calloutBlock', {
  filter(node) {
    return node.nodeName === 'DIV' && (node as HTMLElement).classList.contains('pw-callout');
  },
  replacement(content) {
    return `\n> ${content.trim().replace(/\n/g, '\n> ')}\n\n`;
  },
});

/** Escape raw LaTeX display blocks before marked parses so underscores/asterisks stay intact. */
function protectMathBlocks(md: string): { text: string; blocks: string[] } {
  const blocks: string[] = [];
  const text = md.replace(/\$\$\s*\n?([\s\S]*?)\n?\s*\$\$/g, (_m, tex: string) => {
    const idx = blocks.push(tex.trim()) - 1;
    return `\n\n<div data-math-block="${idx}"></div>\n\n`;
  });
  return { text, blocks };
}

export function markdownToHtml(md: string): { html: string; mathBlocks: string[] } {
  if (!md || !md.trim()) return { html: '<p></p>', mathBlocks: [] };
  const { text, blocks } = protectMathBlocks(md);
  let html = marked.parse(text, { async: false }) as string;
  // Convert GFM task list HTML into TipTap taskList structure
  html = html.replace(/<li><input\s+(checked=""\s+)?disabled=""\s+type="checkbox">\s*/g, (_m, checked) => {
    return `<li data-type="taskItem" data-checked="${checked ? 'true' : 'false'}">`;
  });
  html = html.replace(/<ul>\s*(<li data-type="taskItem")/g, '<ul data-type="taskList">$1');
  // Preserve wiki-links visually
  html = html.replace(/\[\[([^\]|]+)(?:\|([^\]]+))?\]\]/g, (_m, target: string, label?: string) => {
    const shown = label || target;
    return `<a class="pw-wikilink" data-wikilink="${target.replace(/"/g, '&quot;')}" href="#wikilink">${shown}</a>`;
  });
  return { html, mathBlocks: blocks };
}

export function htmlToMarkdown(html: string): string {
  // Restore wikilinks cleanly
  const pre = html.replace(
    /<a[^>]*data-wikilink="([^"]+)"[^>]*>([\s\S]*?)<\/a>/g,
    (_m, target: string, label: string) => (label === target ? `[[${target}]]` : `[[${target}|${label}]]`),
  );
  return turndown.turndown(pre).trim() + '\n';
}
