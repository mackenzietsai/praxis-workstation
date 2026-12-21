export interface PageMeta {
  id: string;
  title: string;
  rel_path: string;
  abs_path: string;
  icon: string;
  cover: string;
  parent_id: string | null;
  database_id: string | null;
  sort_key: string;
  tags: string[];
  favorite: boolean;
  full_width: boolean;
  external_managed: boolean;
  created_at: number;
  updated_at: number;
  properties: Record<string, unknown>;
  word_count: number;
}

export interface BacklinkItem {
  id: string;
  title: string;
  icon: string;
  rel_path: string;
}

export interface PageFull extends PageMeta {
  body: string;
  backlinks: BacklinkItem[];
}

export interface PropertyOption {
  id: string;
  name: string;
  color: string;
}

export interface PropertyDef {
  id: string;
  name: string;
  type: 'select' | 'multiSelect' | 'date' | 'checkbox' | 'text' | 'number' | 'url' | string;
  options?: PropertyOption[];
  target_database?: string;
}

export interface DbViewDef {
  id: string;
  name: string;
  type: 'table' | 'gallery' | 'board' | 'list' | 'calendar' | string;
  sort_by?: string | null;
  sort_dir?: string | null;
  group_by?: string | null;
  date_prop?: string | null;
  filter_prop?: string | null;
  filter_value?: string | null;
}

export interface DatabaseSchema {
  id: string;
  title: string;
  icon: string;
  cover: string;
  description: string;
  properties: PropertyDef[];
  views: DbViewDef[];
  rel_path: string;
}

export interface SearchHit {
  id: string;
  title: string;
  icon: string;
  rel_path: string;
  snippet: string;
  source: string;
  score: number;
}

export interface ConfigInfo {
  version: string;
  license: string;
  vault_dir: string;
  brain_url: string | null;
  external_managed_prefixes: string[];
  page_count: number;
  database_count: number;
}

export interface TabItem {
  kind: 'page' | 'database';
  id: string;
}
