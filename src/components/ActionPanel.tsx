import type { Messages } from "../i18n";
import type { ActionKind, ActionOption, LaunchItem } from "../types";

export function buildActionsForItem(item: LaunchItem, t: Messages): ActionOption[] {
  const options: ActionOption[] = [];

  if (item.copyValue !== null) {
    options.push({ kind: "copy_value", label: t.actions.copyValue, shortcut: "Enter" });
    return options;
  }

  if (item.itemType === "window") {
    options.push({ kind: "open", label: t.actions.focusWindow, shortcut: "Enter" });
    options.push({ kind: "close_window", label: t.actions.closeWindow });
    return options;
  }

  options.push({ kind: "open", label: t.actions.open, shortcut: "Enter" });

  const isFilesystem =
    (item.itemType === "app" || item.itemType === "file" || item.itemType === "folder") &&
    !item.target.startsWith("command:");

  if (item.itemType === "app" && isFilesystem) {
    options.push({ kind: "run_as_admin", label: t.actions.runAsAdmin });
  }
  if (isFilesystem) {
    options.push({ kind: "open_location", label: t.actions.openLocation });
  }
  if (isFilesystem || item.itemType === "web") {
    options.push({ kind: "copy_path", label: t.actions.copyPath });
  }
  if (!item.id.startsWith("plugin:")) {
    options.push({
      kind: item.pinned ? "unpin" : "pin",
      label: item.pinned ? t.actions.unpin : t.actions.pin,
    });
  }
  return options;
}

interface ActionPanelProps {
  item: LaunchItem;
  actions: ActionOption[];
  selectedIndex: number;
  title: string;
  anchor: { x: number; y: number } | null;
  onHover: (idx: number) => void;
  onSelect: (kind: ActionKind) => void;
  onClose: () => void;
}

export function ActionPanel({
  item,
  actions,
  selectedIndex,
  title,
  anchor,
  onHover,
  onSelect,
  onClose,
}: ActionPanelProps) {
  const menuW = 240;
  const estH = 54 + actions.length * 36;
  const panelStyle: React.CSSProperties | undefined = anchor
    ? (() => {
        const margin = 8;
        const maxLeft = Math.max(margin, window.innerWidth - menuW - margin);
        const maxTop = Math.max(margin, window.innerHeight - estH - margin);
        const left =
          anchor.x + menuW + margin <= window.innerWidth
            ? Math.max(margin, anchor.x)
            : Math.max(margin, Math.min(maxLeft, anchor.x - menuW));
        const top =
          anchor.y + estH + margin <= window.innerHeight
            ? Math.max(margin, anchor.y)
            : Math.max(margin, Math.min(maxTop, anchor.y - estH));
        return { left, top, width: menuW };
      })()
    : undefined;

  return (
    <div
      className="fixed inset-0 z-40"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      onContextMenu={(e) => {
        e.preventDefault();
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        className={
          anchor
            ? "fixed overflow-hidden rounded-xl border border-[var(--border)] bg-[var(--surface)] shadow-xl"
            : "absolute right-4 bottom-11 w-64 overflow-hidden rounded-xl border border-[var(--border)] bg-[var(--surface)] shadow-xl"
        }
        style={panelStyle}
      >
        <div className="border-b border-[var(--border)] px-3 py-2">
          <div className="text-[11px] font-medium uppercase tracking-wide text-[var(--fg-muted)]">
            {title}
          </div>
          <div className="truncate text-xs font-semibold text-[var(--fg)]">{item.title}</div>
        </div>
        <div className="p-1">
          {actions.map((action, idx) => {
            const active = idx === selectedIndex;
            return (
              <button
                key={action.kind}
                type="button"
                onMouseEnter={() => onHover(idx)}
                onClick={() => onSelect(action.kind)}
                className={`flex w-full items-center justify-between rounded-lg px-2.5 py-2 text-left text-xs cursor-pointer ${
                  active
                    ? "bg-[var(--accent-soft)] text-[var(--accent)] font-medium"
                    : "text-[var(--fg)] hover:bg-[var(--surface-subtle)]"
                }`}
              >
                <span>{action.label}</span>
                {action.shortcut && (
                  <kbd className="rounded border border-[var(--border)] bg-[var(--surface-subtle)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--fg-muted)]">
                    {action.shortcut}
                  </kbd>
                )}
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
}
