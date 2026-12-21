import type { ConfigInfo, DatabaseSchema, PageFull, PageMeta, SearchHit } from './types';

async function req<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, {
    headers: { 'Content-Type': 'application/json', ...(init?.headers ?? {}) },
    ...init,
  });
  if (!res.ok) {
    const msg = await res.text().catch(() => res.statusText);
    throw new Error(`${res.status}: ${msg}`);
  }
  return res.json() as Promise<T>;
}

export const api = {
  config: () => req<ConfigInfo>('/api/config'),
  listPages: () => req<PageMeta[]>('/api/pages'),
  getPage: (id: string) => req<PageFull>(`/api/pages/${encodeURIComponent(id)}`),
  createPage: (body: Partial<PageMeta> & { body?: string }) =>
    req<PageFull>('/api/pages', { method: 'POST', body: JSON.stringify(body) }),
  updatePage: (id: string, body: Partial<PageMeta> & { body?: string }) =>
    req<PageFull>(`/api/pages/${encodeURIComponent(id)}`, {
      method: 'PATCH',
      body: JSON.stringify(body),
    }),
  deletePage: (id: string) =>
    req<{ deleted: string }>(`/api/pages/${encodeURIComponent(id)}`, { method: 'DELETE' }),
  listDatabases: () => req<DatabaseSchema[]>('/api/databases'),
  createDatabase: (body: { title: string; icon?: string; description?: string }) =>
    req<DatabaseSchema>('/api/databases', { method: 'POST', body: JSON.stringify(body) }),
  updateDatabase: (id: string, schema: DatabaseSchema) =>
    req<DatabaseSchema>(`/api/databases/${encodeURIComponent(id)}`, {
      method: 'PUT',
      body: JSON.stringify(schema),
    }),
  search: (q: string, semantic = false) =>
    req<SearchHit[]>(`/api/search?q=${encodeURIComponent(q)}&semantic=${semantic}`),
  reindex: () => req<{ ok: boolean; pages: number; databases: number }>('/api/reindex', { method: 'POST' }),
};
