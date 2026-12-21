// Minimal MIT-licensed KaTeX lazy loader & renderer for Praxis Workstation mathBlock/inlineMath.
type Katex = typeof import('katex').default;

let katexInstance: Katex | null = null;
let loadPromise: Promise<Katex> | null = null;

export function loadKatex(): Promise<Katex> {
  if (!loadPromise) {
    loadPromise = Promise.all([import('katex'), import('katex/dist/katex.min.css')])
      .then(async ([mod]) => {
        await import('katex/contrib/mhchem');
        katexInstance = mod.default;
        return katexInstance;
      })
      .catch((err) => {
        loadPromise = null;
        throw err;
      });
  }
  return loadPromise;
}

const BASE_OPTS = {
  throwOnError: false,
  strict: 'ignore' as const,
  trust: false,
  output: 'htmlAndMathml' as const,
  maxExpand: 500,
  maxSize: 20,
  errorColor: 'var(--c-red)',
};

export function renderMath(el: HTMLElement, latex: string, display: boolean): void {
  if (katexInstance) {
    try {
      katexInstance.render(latex, el, { ...BASE_OPTS, displayMode: display });
    } catch {
      el.textContent = latex;
    }
    return;
  }
  el.textContent = latex;
  el.dataset.pending = latex;
  void loadKatex().then((k) => {
    if (el.dataset.pending === latex) {
      delete el.dataset.pending;
      try {
        k.render(latex, el, { ...BASE_OPTS, displayMode: display });
      } catch {
        el.textContent = latex;
      }
    }
  });
}

export function mathError(latex: string, display: boolean): string | null {
  if (!katexInstance || !latex.trim()) return null;
  try {
    katexInstance.renderToString(latex, { ...BASE_OPTS, throwOnError: true, displayMode: display });
    return null;
  } catch (err) {
    return String((err as Error).message ?? err)
      .replace(/^KaTeX parse error:\s*/, '')
      .replace(/\s*at (position \d+|end of input):.*$/s, '');
  }
}

export function mathHTML(latex: string): string {
  if (!katexInstance) return '';
  try {
    return katexInstance.renderToString(latex, { ...BASE_OPTS, displayMode: false, output: 'html' });
  } catch {
    return '';
  }
}

export const katexLoaded = (): boolean => katexInstance !== null;
