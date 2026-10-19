import { app, BrowserWindow, clipboard, shell } from "electron";
import { execFile, spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

import { IPC_CHANNELS } from "../shared/channels";
import { ExecuteResult, LaunchItem } from "../shared/types";
import { executePluginCommand } from "./plugins";

const SAFE_CALC_EXPRESSION = /^[\d+\-*/().%\s]+$/;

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

const POWERSHELL_UTF8 = "[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false);";
const SYSTEM_OPEN_TIMEOUT_MS = 8000;

function runPowerShell(command: string, timeoutMs: number): Promise<{ stdout: string; stderr: string }> {
  return new Promise((resolve, reject) => {
    execFile(getWindowsPowerShellExecutable(), ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", POWERSHELL_UTF8 + command], {
      encoding: "utf8", windowsHide: true, timeout: timeoutMs, maxBuffer: 256 * 1024
    }, (error, stdout, stderr) => {
      if (error) { reject(new Error(stderr.trim() || error.message)); return; }
      resolve({ stdout, stderr });
    });
  });
}

async function resolveWindowsCommandPath(commandName: string): Promise<string | null> {
  const normalized = commandName.trim();
  if (!normalized) {
    return null;
  }

  const command =
    `(Get-Command '${normalized.replace(/'/g, "''")}' -ErrorAction SilentlyContinue | ` +
    "Select-Object -ExpandProperty Source)";

  try {
    const result = await runPowerShell(command, 3000);

    return (
      String(result.stdout ?? "")
        .split(/\r?\n/)
        .map((line) => line.trim())
        .find(Boolean) ?? null
    );
  } catch {
    return null;
  }
}

async function withSystemOpenDeadline(operation: () => Promise<ExecuteResult>): Promise<ExecuteResult> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    return await Promise.race([
      Promise.resolve().then(operation),
      new Promise<ExecuteResult>(resolve => { timer = setTimeout(() => resolve({
        ok: false, keepOpen: true, message: "打开应用超时，已停止等待，可继续搜索。目标应用仍可能稍后启动，请避免连续重复点击。"
      }), SYSTEM_OPEN_TIMEOUT_MS); })
    ]);
  } finally { clearTimeout(timer); }
}

async function openWithSystem(target: string): Promise<ExecuteResult> {
  return withSystemOpenDeadline(async () => {
    const openError = await shell.openPath(target);
    if (openError) {
      return { ok: false, message: openError };
    }

    return { ok: true };
  });
}

async function openSystemCalculator(): Promise<ExecuteResult> {
  if (process.platform !== "win32") {
    return { ok: false, message: "系统计算器仅支持 Windows" };
  }

  const windowsDir = process.env.WINDIR ?? "C:\\Windows";
  const candidates = [
    path.join(windowsDir, "System32", "calc.exe"),
    path.join(windowsDir, "SysWOW64", "calc.exe")
  ];

  for (const candidate of candidates) {
    try {
      if (!fs.existsSync(candidate)) {
        continue;
      }
    } catch {
      continue;
    }

    const result = await openWithSystem(candidate);
    if (result.ok) {
      return result;
    }
  }

  try {
    return await withSystemOpenDeadline(async () => {
      await shell.openExternal("ms-calculator:");
      return { ok: true };
    });
  } catch (error) {
    const reason =
      error instanceof Error && error.message ? error.message : "未知错误";
    return {
      ok: false,
      message: `打开系统计算器失败：${reason}`
    };
  }
}

async function runPathAlias(alias: string): Promise<ExecuteResult> {
  const normalized = alias.trim();
  if (!normalized) {
    return { ok: false, message: "命令为空，无法启动" };
  }

  const executable =
    path.isAbsolute(normalized) || process.platform !== "win32"
      ? normalized
      : (await resolveWindowsCommandPath(normalized)) ?? normalized;

  return new Promise((resolve) => {
    let settled = false;
    const finish = (result: ExecuteResult): void => {
      if (settled) {
        return;
      }
      settled = true;
      clearTimeout(timeout);
      resolve(result);
    };

    const timeout = setTimeout(() => finish({ ok: false, keepOpen: true, message: `启动命令超时：${normalized}` }), SYSTEM_OPEN_TIMEOUT_MS);

    try {
      const child = spawn(executable, [], {
        detached: true,
        stdio: "ignore",
        windowsHide: true
      });

      child.once("error", (error) => {
        const reason =
          error instanceof Error && error.message ? error.message : "未知错误";
        finish({ ok: false, message: `启动命令失败：${reason}` });
      });

      child.once("spawn", () => {
        child.unref();
        finish({
          ok: true,
          keepOpen: true,
          message: `已启动命令：${normalized}`
        });
      });
    } catch (error) {
      const reason =
        error instanceof Error && error.message ? error.message : "未知错误";
      finish({ ok: false, message: `启动命令失败：${reason}` });
    }
  });
}

async function openAppsFolderApp(appId: string): Promise<ExecuteResult> {
  const normalized = appId.trim();
  if (!normalized) {
    return { ok: false, message: "应用标识为空，无法启动" };
  }

  if (process.platform !== "win32") {
    return { ok: false, message: "AppsFolder 启动仅支持 Windows" };
  }

  const shellTarget = `shell:AppsFolder\\${normalized}`;
  const escapedShellTarget = escapeForPowerShellSingleQuote(shellTarget);
  const escapedAppId = escapeForPowerShellSingleQuote(normalized);
  const command =
    `$ErrorActionPreference = 'Stop';` +
    `try {` +
    `  Start-Process -FilePath '${escapedShellTarget}' -ErrorAction Stop | Out-Null;` +
    `  exit 0;` +
    `} catch {` +
    `  try {` +
    `    $apps = (New-Object -ComObject Shell.Application).Namespace('shell:AppsFolder');` +
    `    $item = $apps.ParseName('${escapedAppId}');` +
    `    if (-not $item) { throw 'AppsFolder item not found'; }` +
    `    $item.InvokeVerb('open');` +
    `    exit 0;` +
    `  } catch {` +
    `    Write-Error $_.Exception.Message;` +
    `    exit 1;` +
    `  }` +
    `}`;

  try {
    await runPowerShell(command, 5000);

    return {
      ok: true,
      keepOpen: false,
      message: `已启动应用：${normalized}`
    };
  } catch (error) {
    const reason =
      error instanceof Error && error.message ? error.message : "未知错误";
    return { ok: false, message: `启动应用失败：${reason}` };
  }
}
function escapeForPowerShellSingleQuote(value: string): string {
  return value.replace(/'/g, "''");
}

const RUN_AS_ADMIN_TIMEOUT_MS = 60_000;

async function runAsAdmin(target: string): Promise<ExecuteResult> {
  const normalized = target.trim();
  if (!normalized) {
    return { ok: false, message: "管理员运行失败：目标为空" };
  }

  if (process.platform !== "win32") {
    return { ok: false, message: "管理员运行仅支持 Windows" };
  }

  const safeTarget = escapeForPowerShellSingleQuote(normalized);
  const successMarker = "__LL_RUNAS_OK__";
  const cancelMarker = "__LL_RUNAS_CANCEL__";
  const command =
    `$ErrorActionPreference = 'Stop';` +
    `try {` +
    `  $process = Start-Process -FilePath '${safeTarget}' -Verb RunAs -PassThru -ErrorAction Stop;` +
    `  Write-Output '${successMarker}:' + $process.Id;` +
    `  exit 0;` +
    `} catch {` +
    `  $message = $_.Exception.Message;` +
    `  $cancelled = $false; $exception = $_.Exception;` +
    `  while ($exception) {` +
    `    if ($exception.NativeErrorCode -eq 1223 -or ($exception.HResult -band 65535) -eq 1223) { $cancelled = $true; break; }` +
    `    $exception = $exception.InnerException;` +
    `  }` +
    `  if ($cancelled) {` +
    `    Write-Output '${cancelMarker}';` +
    `    exit 2;` +
    `  }` +
    `  Write-Error $message;` +
    `  exit 1;` +
    `}`;

  return new Promise((resolve) => {
    let stdout = "";
    let stderr = "";
    let settled = false;
    const title = path.basename(normalized) || normalized;

    const finish = (result: ExecuteResult): void => {
      if (settled) {
        return;
      }
      settled = true;
      clearTimeout(timeoutHandle);
      resolve(result);
    };

    let killChild = (): void => undefined;

    // If the user leaves the UAC prompt unattended, `Start-Process -Verb
    // RunAs` keeps the PowerShell helper (and this IPC call) waiting
    // indefinitely. Give up after a while instead of hanging forever.
    const timeoutHandle = setTimeout(() => {
      if (settled) {
        return;
      }
      killChild();
      finish({
        ok: false,
        keepOpen: true,
        message: `等待管理员授权超时，请重试：${title}`
      });
    }, RUN_AS_ADMIN_TIMEOUT_MS);

    try {
      const child = spawn(
        getWindowsPowerShellExecutable(),
        [
          "-NoProfile",
          "-NonInteractive",
          "-ExecutionPolicy",
          "Bypass",
          "-Command",
          POWERSHELL_UTF8 + command
        ],
        {
          windowsHide: true,
          stdio: ["ignore", "pipe", "pipe"]
        }
      );
      killChild = () => child.kill();

      child.stdout.on("data", (chunk) => {
        stdout += chunk.toString("utf8");
      });

      child.stderr.on("data", (chunk) => {
        stderr += chunk.toString("utf8");
      });

      child.once("error", (error) => {
        const reason =
          error instanceof Error && error.message ? error.message : "未知错误";
        finish({
          ok: false,
          keepOpen: true,
          message: `管理员运行失败：${reason}`
        });
      });

      child.once("close", (code) => {
        const combined = `${stdout}\n${stderr}`.trim();
        if (combined.includes(cancelMarker) || code === 2) {
          finish({
            ok: false,
            keepOpen: true,
            message: `已取消管理员授权：${title}`
          });
          return;
        }

        if (combined.includes(successMarker) && code === 0) {
          finish({
            ok: true,
            keepOpen: true,
            message: `已弹出管理员授权：${title}`
          });
          return;
        }

        const reason = combined || "未能启动提权进程";
        finish({
          ok: false,
          keepOpen: true,
          message: `管理员运行失败：${reason}`
        });
      });
    } catch (error) {
      const reason =
        error instanceof Error && error.message ? error.message : "未知错误";
      finish({
        ok: false,
        keepOpen: true,
        message: `管理员运行失败：${reason}`
      });
    }
  });
}

function revealInFolder(target: string): ExecuteResult {
  const normalized = target.trim();
  if (!normalized) {
    return { ok: false, message: "打开所在位置失败：目标为空" };
  }

  if (!fs.existsSync(normalized)) {
    return { ok: false, message: "打开所在位置失败：路径不存在" };
  }

  try {
    shell.showItemInFolder(normalized);
    const title = path.basename(normalized) || normalized;
    return { ok: true, keepOpen: true, message: `已打开所在位置：${title}` };
  } catch (error) {
    const reason =
      error instanceof Error && error.message ? error.message : "未知错误";
    return { ok: false, message: `打开所在位置失败：${reason}` };
  }
}

function evaluateCalcExpression(expression: string): ExecuteResult {
  if (!expression || !SAFE_CALC_EXPRESSION.test(expression)) {
    return { ok: false, message: "表达式不合法" };
  }

  let result: unknown;
  try {
    // The regex above limits expression characters to arithmetic symbols.
    result = Function(`"use strict"; return (${expression});`)();
  } catch {
    return { ok: false, message: "表达式计算失败" };
  }

  if (typeof result !== "number" || !Number.isFinite(result)) {
    return { ok: false, message: "计算结果无效" };
  }

  clipboard.writeText(String(result));
  return { ok: true, message: `已复制结果：${result}` };
}

function parseCommandTarget(target: string): { command: string; arg?: string } {
  const [prefix, command, ...rest] = target.split(":");
  if (prefix !== "command") {
    return { command: target };
  }

  return {
    command,
    arg: rest.length ? rest.join(":") : undefined
  };
}

async function handleCommand(
  target: string,
  window: BrowserWindow,
  item: LaunchItem
): Promise<ExecuteResult> {
  const { command, arg } = parseCommandTarget(target);

  if (command === "calc") {
    return evaluateCalcExpression(arg ?? "");
  }

  if (command === "calculator") {
    return openSystemCalculator();
  }

  if (command === "clip") {
    window.webContents.send(IPC_CHANNELS.openPanel, "clip");
    return { ok: true, keepOpen: true };
  }

  if (command === "settings") {
    window.webContents.send(IPC_CHANNELS.openPanel, "settings");
    return { ok: true, keepOpen: true };
  }

  if (command === "exit") {
    app.quit();
    return { ok: true };
  }

  if (command === "plugin") {
    return executePluginCommand(arg, window, item);
  }

  if (command === "runas") {
    const rawTarget = arg ?? "";
    let decodedTarget = rawTarget;
    try {
      decodedTarget = decodeURIComponent(rawTarget);
    } catch {
      decodedTarget = rawTarget;
    }
    return runAsAdmin(decodedTarget);
  }

  if (command === "reveal") {
    const rawTarget = arg ?? "";
    let decodedTarget = rawTarget;
    try {
      decodedTarget = decodeURIComponent(rawTarget);
    } catch {
      decodedTarget = rawTarget;
    }
    return revealInFolder(decodedTarget);
  }

  if (command === "path-alias") {
    const rawTarget = arg ?? "";
    let decodedTarget = rawTarget;
    try {
      decodedTarget = decodeURIComponent(rawTarget);
    } catch {
      decodedTarget = rawTarget;
    }
    return runPathAlias(decodedTarget);
  }

  if (command === "apps-folder") {
    const rawTarget = arg ?? "";
    let decodedTarget = rawTarget;
    try {
      decodedTarget = decodeURIComponent(rawTarget);
    } catch {
      decodedTarget = rawTarget;
    }
    return openAppsFolderApp(decodedTarget);
  }

  return { ok: false, message: `未知命令：${command}` };
}

export async function executeItem(
  item: LaunchItem,
  window: BrowserWindow
): Promise<ExecuteResult> {
  if (item.target.trim().toLowerCase().startsWith("command:")) {
    return handleCommand(item.target, window, item);
  }

  if (
    item.type === "application" ||
    item.type === "file" ||
    item.type === "folder"
  ) {
    return openWithSystem(item.target);
  }

  if (item.type === "web") {
    return withSystemOpenDeadline(async () => {
      await shell.openExternal(item.target);
      return { ok: true };
    });
  }

  if (item.type === "command") {
    return handleCommand(item.target, window, item);
  }

  return { ok: false, message: `不支持的项目类型：${item.type}` };
}




