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
  iconPath: string | null;
}

export type ActionKind =
  | "open"
  | "run_as_admin"
  | "open_location"
  | "copy_path"
  | "copy_value"
  | "pin"
  | "unpin"
  | "close_window";

export interface ActionOption {
  kind: ActionKind;
  label: string;
  shortcut?: string;
}

export type ThemeMode = "system" | "light" | "dark";

export interface AppSettings {
  locale: string;
  theme: ThemeMode;
  accent: string;
  resultLimit: number;
  recentLimit: number;
  enableEverything: boolean;
  enableWindowSwitch: boolean;
  scanPortableProgramFiles: boolean;
  customScanDirs: string[];
  disabledPlugins: string[];
  autostart: boolean;
}

export interface ShellState {
  appVersion: string;
  locale: string;
  shortcut: string | null;
  captureShortcut: string | null;
  pinShortcut: string | null;
  selectionShortcut: string | null;
  clipboardShortcut: string | null;
  totalIndexed: number;
  indexing: boolean;
  everythingRunning: boolean;
  isDebugBuild: boolean;
  settings: AppSettings;
}

export interface LiteSnapStatus {
  pinCount: number;
  pinsVisible: boolean;
  clickThrough: boolean;
  ocrLanguages: string[];
  saveDir: string;
  captureShortcut: string | null;
  pinShortcut: string | null;
}

export interface SnapHistoryEntry {
  id: number;
  filePath: string;
  width: number;
  height: number;
  kind: string;
  createdAt: number;
  thumbnailDataUrl: string | null;
}

export interface TranslateConfig {
  provider: string;
  deeplApiKey: string;
  baiduAppId: string;
  baiduSecret: string;
  llmApiUrl: string;
  llmApiKey: string;
  llmModel: string;
  targetLang: string;
}

export interface TranslateResult {
  sourceText: string;
  translatedText: string;
  provider: string;
  targetLang: string;
}

export interface ClipboardEntry {
  id: number;
  kind: "text" | "url" | "code" | "color" | "image" | string;
  content: string;
  preview: string;
  imageWidth: number;
  imageHeight: number;
  charCount: number;
  pinned: boolean;
  createdAt: number;
  updatedAt: number;
  thumbnailDataUrl: string | null;
}

export interface ClipboardStatus {
  paused: boolean;
  totalCount: number;
  pinnedCount: number;
  shortcut: string | null;
}

export interface UpdateCheckResult {
  currentVersion: string;
  latestVersion: string;
  hasUpdate: boolean;
  tagName: string;
  releaseName: string;
  releaseNotes: string;
  downloadUrl: string | null;
  assetName: string | null;
  releaseUrl: string;
  publishedAt: string;
}

export interface UpdateDownloadProgress {
  phase: string;
  percent: number;
  downloadedMb: number;
  totalMb: number;
  message: string;
}

export interface HomeData {
  pinned: LaunchItem[];
  recent: LaunchItem[];
  searchHistory: string[];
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
  openSettings: boolean;
  openMarketplace: boolean;
  openDictionary: boolean;
  openDictionaryQuery: string | null;
  openClipboard: boolean;
  openPluginId: string | null;
  messageKey: string | null;
  messageDetail: string | null;
}

export interface LocalizedText {
  "zh-CN": string;
  "en-US": string;
}

export interface PluginManifest {
  apiVersion: string;
  id: string;
  name: LocalizedText;
  description: LocalizedText;
  version: string;
  author: string;
  category: string;
  keywords: string[];
  icon: string;
  entry: string;
  files: string[];
  permissions: string[];
  homepage?: string | null;
}

export interface InstalledPluginInfo {
  manifest: PluginManifest;
  dir: string;
  source: string;
}

export interface MarketplacePluginItem {
  id: string;
  name: LocalizedText;
  description: LocalizedText;
  version: string;
  author: string;
  category: string;
  keywords: string[];
  icon: string;
  permissions: string[];
  installed: boolean;
  installedVersion: string | null;
  updateAvailable: boolean;
}

export interface MarketplaceResponse {
  sourceUsed: string;
  plugins: MarketplacePluginItem[];
}

export interface PluginBundle {
  manifest: PluginManifest;
  html: string;
}

export interface ErrorLogEntry {
  id: number;
  source: string;
  message: string;
  detail: string | null;
  createdAt: number;
}
