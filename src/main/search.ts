import fs from "node:fs";
import path from "node:path";
import { spawn } from "node:child_process";

import { computeInitialItems, computeSearchItems } from "../shared/search-engine";
import { LaunchItem, SearchRequestOptions, SearchScope } from "../shared/types";
import { UsageStore } from "./usage-store";
import { buildWindowsStartAppItemId } from "./windows-startapp";

const DYNAMIC_COMMAND_CACHE = new Map<string, LaunchItem>();
// Dynamic PATH/WindowsApps probing is a convenience. It must never delay the
// catalog and plugin matches that users typed for, especially when Windows
// command discovery is slow or unavailable.
const DYNAMIC_COMMAND_WAIT_BUDGET_MS = 650;

function isSimpleCommandQuery(query: string): boolean {
  return /^[a-z0-9][a-z0-9._-]{1,63}$/i.test(query);
}

type CommandRunResult = {
  stdout: string;
  status: number | null;
};

/**
 * Async replacement for spawnSync: runs a short-lived helper process without
 * blocking the Electron main thread while the caller awaits the result.
 */
function runCommandAsync(
  command: string,
  args: string[],
  timeoutMs: number
): Promise<CommandRunResult> {
  return new Promise((resolve) => {
    let child;
    try {
      child = spawn(command, args, { windowsHide: true });
    } catch {
      resolve({ stdout: "", status: null });
      return;
    }

    let stdout = "";
    let settled = false;

    const timeoutHandle = setTimeout(() => {
      if (settled) {
        return;
      }
      settled = true;
      child.kill();
      resolve({ stdout, status: null });
    }, timeoutMs);

    child.stdout?.setEncoding("utf8");
    child.stdout?.on("data", (chunk: string) => {
      stdout += chunk;
    });

    child.once("error", () => {
      if (settled) {
        return;
      }
      settled = true;
      clearTimeout(timeoutHandle);
      resolve({ stdout, status: null });
    });

    child.once("close", (code) => {
      if (settled) {
        return;
      }
      settled = true;
      clearTimeout(timeoutHandle);
      resolve({ stdout, status: code });
    });
  });
}

function getWindowsWhereExecutable(): string {
  const windowsDir = process.env.WINDIR ?? "C:\\Windows";
  return path.join(windowsDir, "System32", "where.exe");
}

function getWindowsPowerShellExecutable(): string {
  const windowsDir = process.env.WINDIR ?? "C:\\Windows";
  return path.join(
    windowsDir,
    "System32",
    "WindowsPowerShell",
    "v1.0",
    "powershell.exe"
  );
}

async function resolveWindowsCommandPathViaPowerShell(
  commandName: string
): Promise<string | null> {
  try {
    const result = await runCommandAsync(
      getWindowsPowerShellExecutable(),
      [
        "-NoProfile",
        "-Command",
        `(Get-Command '${commandName.replace(/'/g, "''")}' -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source)`
      ],
      3000
    );
    if (result.status !== 0) {
      return null;
    }

    const resolved = result.stdout
      .split(/\r?\n/)
      .map((line) => line.trim())
      .find(Boolean);
    return resolved ?? null;
  } catch {
    return null;
  }
}

async function resolveCommandPath(query: string): Promise<string | null> {
  const normalized = query.trim();
  if (!normalized) {
    return null;
  }

  if (process.platform === "win32") {
    try {
      const result = await runCommandAsync(
        getWindowsWhereExecutable(),
        [normalized],
        2000
      );
      if (result.status === 0) {
        const candidates = result.stdout
          .split(/\r?\n/)
          .map((line) => line.trim())
          .filter(Boolean);
        const preferred =
          candidates.find((candidate) => candidate.toLowerCase().endsWith(".exe")) ??
          candidates[0];
        if (preferred) {
          return preferred;
        }
      }
    } catch {
      // Fallback to PowerShell below.
    }

    return resolveWindowsCommandPathViaPowerShell(normalized);
  }

  try {
    const result = await runCommandAsync("which", [normalized], 1200);
    if (result.status !== 0) {
      return null;
    }

    const resolved = result.stdout
      .split(/\r?\n/)
      .map((line) => line.trim())
      .find(Boolean);
    return resolved ?? null;
  } catch {
    return null;
  }
}

function formatResolvedCommandTitle(query: string, resolvedPath: string): string {
  const fallback =
    path.basename(resolvedPath, path.extname(resolvedPath)) ||
    path.basename(query, path.extname(query)) ||
    query.trim();
  if (!fallback) {
    return query.trim();
  }
  if (/^[a-z0-9._-]+$/i.test(fallback)) {
    return fallback.charAt(0).toUpperCase() + fallback.slice(1);
  }
  return fallback;
}

type WindowsAppsMetadata = {
  appId: string;
  title: string;
  iconPath?: string;
};

type WindowsStartAppEntry = {
  name: string;
  appId: string;
  installLocation?: string;
};

function resolveWindowsAppsMetadata(resolvedPath: string): WindowsAppsMetadata | null {
  if (process.platform !== "win32" || !resolvedPath.toLowerCase().includes("\\windowsapps\\")) {
    return null;
  }

  let packageRoot = path.dirname(resolvedPath);
  while (packageRoot && packageRoot !== path.dirname(packageRoot)) {
    const manifestPath = path.join(packageRoot, "AppxManifest.xml");
    if (fs.existsSync(manifestPath)) {
      try {
        const xml = fs.readFileSync(manifestPath, "utf8");
        const identityName = xml.match(/<Identity[^>]*Name="([^"]+)"/i)?.[1]?.trim();
        const displayName =
          xml.match(/<Properties>\s*<DisplayName>([^<]+)<\/DisplayName>/i)?.[1]?.trim() ??
          xml.match(/DisplayName="([^"]+)"/i)?.[1]?.trim();
        const appEntryId = xml.match(/<Application[^>]*Id="([^"]+)"/i)?.[1]?.trim();
        const logoRelative =
          xml.match(/Square44x44Logo="([^"]+)"/i)?.[1]?.trim() ??
          xml.match(/<Logo>([^<]+)<\/Logo>/i)?.[1]?.trim();
        const packageFolderName = path.basename(packageRoot);
        const publisherId = packageFolderName.split("__")[1]?.trim();
        if (!identityName || !appEntryId || !publisherId) {
          return null;
        }

        const logoPath = logoRelative
          ? path.join(packageRoot, logoRelative.replace(/[\\/]/g, path.sep))
          : undefined;

        return {
          appId: `${identityName}_${publisherId}!${appEntryId}`,
          title: displayName || formatResolvedCommandTitle(identityName, resolvedPath),
          iconPath: logoPath && fs.existsSync(logoPath) ? logoPath : undefined
        };
      } catch {
        return null;
      }
    }
    packageRoot = path.dirname(packageRoot);
  }

  return null;
}

async function resolveWindowsStartApp(
  commandName: string
): Promise<WindowsStartAppEntry | null> {
  if (process.platform !== "win32") {
    return null;
  }

  const normalized = commandName.trim();
  if (!normalized) {
    return null;
  }

  const escaped = normalized.replace(/'/g, "''");
  const script =
    `$start = Get-StartApps | Where-Object { $_.Name -ieq '${escaped}' -or $_.AppID -match '(?i)${escaped}' } | Select-Object -First 1 Name,AppID;` +
    `if (-not $start) { exit 0 }` +
    `$family = ($start.AppID -split '!')[0];` +
    `$pkg = Get-AppxPackage | Where-Object { $_.PackageFamilyName -eq $family } | Select-Object -First 1 InstallLocation;` +
    `[pscustomobject]@{ name = $start.Name; appId = $start.AppID; installLocation = $pkg.InstallLocation } | ConvertTo-Json -Compress`;

  try {
    const result = await runCommandAsync(
      getWindowsPowerShellExecutable(),
      ["-NoProfile", "-Command", script],
      5000
    );
    if (result.status !== 0) {
      return null;
    }

    const raw = result.stdout.trim();
    if (!raw) {
      return null;
    }

    const parsed = JSON.parse(raw) as {
      name?: unknown;
      appId?: unknown;
      installLocation?: unknown;
    };
    const name = typeof parsed.name === "string" ? parsed.name.trim() : "";
    const appId = typeof parsed.appId === "string" ? parsed.appId.trim() : "";
    const installLocation =
      typeof parsed.installLocation === "string" ? parsed.installLocation.trim() : "";
    if (!name || !appId) {
      return null;
    }

    return {
      name,
      appId,
      installLocation: installLocation || undefined
    };
  } catch {
    return null;
  }
}

const DYNAMIC_COMMAND_RESOLUTION_INFLIGHT = new Map<string, Promise<void>>();

export function hasExactIndexedApplicationMatch(query: string, items: LaunchItem[]): boolean {
  const normalized = query.trim().toLowerCase();
  if (!normalized) return false;
  return items.some(item => {
    if (item.type !== "application") return false;
    if (item.title.trim().replace(/\.(exe|app)$/i, "").toLowerCase() === normalized) return true;
    if (item.target.startsWith("command:")) return false;
    const name = item.target.split(/[\\/]/).pop()?.replace(/\.(exe|com|cmd|bat|lnk|app)$/i, "").toLowerCase();
    return name === normalized;
  });
}

function waitForDynamicCommandResolution(resolution: Promise<void>): Promise<boolean> {
  return new Promise((resolve) => {
    let settled = false;
    const complete = (didFinish: boolean) => {
      if (settled) {
        return;
      }
      settled = true;
      clearTimeout(timeout);
      resolve(didFinish);
    };
    const timeout = setTimeout(() => complete(false), DYNAMIC_COMMAND_WAIT_BUDGET_MS);
    resolution.then(
      () => complete(true),
      () => complete(true)
    );
  });
}

async function resolveDynamicCommandItem(
  cacheKey: string,
  normalized: string
): Promise<void> {
  const resolvedPath = await resolveCommandPath(normalized);
  if (resolvedPath) {
    const windowsApps = resolveWindowsAppsMetadata(resolvedPath);
    if (windowsApps) {
      DYNAMIC_COMMAND_CACHE.set(cacheKey, {
        id: buildWindowsStartAppItemId(cacheKey),
        type: "application",
        title: windowsApps.title,
        subtitle: resolvedPath,
        target: `command:apps-folder:${encodeURIComponent(windowsApps.appId)}`,
        iconPath: windowsApps.iconPath,
        keywords: [
          cacheKey,
          windowsApps.title.toLowerCase(),
          path.basename(resolvedPath).toLowerCase(),
          "command",
          "path",
          "alias",
          "windowsapps"
        ]
      });
    } else {
      const title = formatResolvedCommandTitle(normalized, resolvedPath);
      DYNAMIC_COMMAND_CACHE.set(cacheKey, {
        id: `app:path-alias:${cacheKey}`,
        type: "application",
        title,
        subtitle: resolvedPath,
        target: resolvedPath,
        keywords: [
          cacheKey,
          title.toLowerCase(),
          path.basename(resolvedPath).toLowerCase(),
          "command",
          "path",
          "alias"
        ]
      });
    }
    return;
  }

  const startApp = await resolveWindowsStartApp(normalized);
  if (startApp) {
    const metadata = startApp.installLocation
      ? resolveWindowsAppsMetadata(path.join(startApp.installLocation, "AppxManifest.xml"))
      : null;
    DYNAMIC_COMMAND_CACHE.set(cacheKey, {
      id: buildWindowsStartAppItemId(cacheKey),
      type: "application",
      title: metadata?.title || startApp.name,
      subtitle: startApp.installLocation || startApp.appId,
      target: `command:apps-folder:${encodeURIComponent(startApp.appId)}`,
      iconPath: metadata?.iconPath,
      keywords: [
        cacheKey,
        startApp.name.toLowerCase(),
        startApp.appId.toLowerCase(),
        startApp.installLocation?.toLowerCase() ?? "",
        "command",
        "startapps",
        "windowsapps"
      ].filter(Boolean)
    });
  }
}

export async function getDynamicSearchItems(
  query: string,
  scope: SearchScope = "all",
  options: { waitForResolution?: boolean } = {}
): Promise<LaunchItem[]> {
  if (scope !== "all" && scope !== "command") {
    return [];
  }

  const normalized = query.trim();
  if (!isSimpleCommandQuery(normalized)) {
    return [];
  }

  const cacheKey = normalized.toLowerCase();
  if (!DYNAMIC_COMMAND_CACHE.has(cacheKey)) {
    let resolution = DYNAMIC_COMMAND_RESOLUTION_INFLIGHT.get(cacheKey);
    if (!resolution) {
      resolution = resolveDynamicCommandItem(cacheKey, normalized).catch(() => {
        // Optional background discovery must not produce an unhandled rejection.
      }).finally(() => {
        DYNAMIC_COMMAND_RESOLUTION_INFLIGHT.delete(cacheKey);
      });
      DYNAMIC_COMMAND_RESOLUTION_INFLIGHT.set(cacheKey, resolution);
    }
    if (options.waitForResolution === false) return [];
    if (!(await waitForDynamicCommandResolution(resolution))) {
      return [];
    }
  }

  const item = DYNAMIC_COMMAND_CACHE.get(cacheKey);
  return item ? [item] : [];
}

export function getInitialItems(
  catalog: LaunchItem[],
  usageStore: UsageStore,
  limit = 10
): LaunchItem[] {
  return computeInitialItems(catalog, usageStore.toObject(), limit);
}

export function searchItems(
  query: string,
  catalog: LaunchItem[],
  usageStore: UsageStore,
  limit = 20,
  options?: SearchRequestOptions
): LaunchItem[] {
  return computeSearchItems(query, catalog, usageStore.toObject(), limit, options);
}


