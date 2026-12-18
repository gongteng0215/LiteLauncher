export type ItemType = "app" | "file" | "folder" | "web" | "command" | "plugin" | "window";

export interface LaunchItem {
  id: string;
  title: string;
  subtitle: string;
  target: string;
  itemType: ItemType;
  keywords: string;
  pinned: boolean;
  providerId: string;
  score: number;
  copyValue: string | null;
}

export type ActionKind =
  | "open"
  | "run_as_admin"
  | "open_location"
  | "copy_path"
  | "copy_value"
  | "pin"
  | "unpin";

export interface ActionOption {
  kind: ActionKind;
  label: string;
  shortcut?: string;
}

export interface ShellState {
  locale: string;
  shortcut: string | null;
  totalIndexed: number;
  indexing: boolean;
}

export interface HomeData {
  pinned: LaunchItem[];
  recent: LaunchItem[];
  totalIndexed: number;
  indexing: boolean;
}

export interface SearchResponse {
  requestId: number;
  cancelled: boolean;
  items: LaunchItem[];
  totalIndexed: number;
}

export interface ExecuteResponse {
  ok: boolean;
  hide: boolean;
  messageKey: string | null;
  messageDetail: string | null;
}
