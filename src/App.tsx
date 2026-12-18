import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef, useState } from "react";
import { getMessages, interpolate, type Locale, normalizeLocale } from "./i18n";

interface ShellState {
  locale: string;
  shortcut: string | null;
}

export default function App() {
  const [locale, setLocale] = useState<Locale>(() => normalizeLocale(navigator.language));
  const [shortcut, setShortcut] = useState<string | null>("Alt+Space");
  const [query, setQuery] = useState("");
  const inputRef = useRef<HTMLInputElement>(null);

  const t = getMessages(locale);

  useEffect(() => {
    document.documentElement.lang = locale;
  }, [locale]);

  useEffect(() => {
    let active = true;
    invoke<ShellState>("get_shell_state")
      .then((state) => {
        if (!active) return;
        setLocale(normalizeLocale(state.locale));
        setShortcut(state.shortcut);
      })
      .catch(() => {
        // Browser preview without Tauri runtime.
      });

    const unlistenPromises = [
      listen("launcher:shown", () => {
        requestAnimationFrame(() => inputRef.current?.focus());
      }),
      listen("launcher:hidden", () => {
        setQuery("");
      }),
      listen<string>("locale:changed", (event) => {
        setLocale(normalizeLocale(event.payload));
      }),
    ];

    inputRef.current?.focus();

    return () => {
      active = false;
      for (const promise of unlistenPromises) {
        promise.then((unlisten) => unlisten()).catch(() => {});
      }
    };
  }, []);

  const hideWindow = () => {
    invoke("hide_window").catch(() => {});
  };

  const toggleLocale = () => {
    const next: Locale = locale === "zh-CN" ? "en-US" : "zh-CN";
    setLocale(next);
    invoke("set_locale", { locale: next }).catch(() => {});
  };

  return (
    <div className="flex h-full flex-col bg-[var(--bg)] text-[var(--fg)] border border-[var(--border)]">
      {/* Search header */}
      <header className="flex items-center gap-2.5 border-b border-[var(--border)] bg-[var(--surface)] px-4 py-3">
        <svg
          data-tauri-drag-region
          className="h-4.5 w-4.5 shrink-0 text-[var(--fg-muted)] cursor-grab"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
        >
          <circle cx="11" cy="11" r="8" />
          <path d="m21 21-4.3-4.3" />
        </svg>

        <input
          ref={inputRef}
          type="text"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              if (query) {
                setQuery("");
              } else {
                hideWindow();
              }
            }
          }}
          placeholder={t.search.placeholder}
          className="min-w-0 flex-1 bg-transparent text-[15px] text-[var(--fg)] placeholder:text-[var(--fg-muted)] focus:outline-none"
        />

        {query && (
          <button
            type="button"
            onClick={() => {
              setQuery("");
              inputRef.current?.focus();
            }}
            className="rounded px-2 py-1 text-xs text-[var(--fg-muted)] hover:bg-[var(--surface-subtle)] hover:text-[var(--fg)] cursor-pointer"
          >
            {t.search.clear}
          </button>
        )}

        <div data-tauri-drag-region className="h-5 w-2 shrink-0" />

        <button
          type="button"
          onClick={toggleLocale}
          title={t.header.switchLanguage}
          className="rounded-md border border-[var(--border)] bg-[var(--surface-subtle)] px-2.5 py-1 text-xs font-medium text-[var(--fg)] hover:opacity-85 cursor-pointer"
        >
          {locale === "zh-CN" ? "EN" : "中文"}
        </button>

        <button
          type="button"
          onClick={hideWindow}
          title={t.header.hideWindow}
          aria-label={t.header.hideWindow}
          className="flex h-7 w-7 items-center justify-center rounded-md text-[var(--fg-muted)] hover:bg-[var(--surface-subtle)] hover:text-[var(--fg)] cursor-pointer"
        >
          <svg className="h-3.5 w-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
            <path d="M18 6 6 18M6 6l12 12" />
          </svg>
        </button>
      </header>

      {/* Main body */}
      <main className="flex-1 overflow-y-auto p-5">
        {query.trim() ? (
          <div className="flex h-full items-center justify-center text-sm text-[var(--fg-muted)]">
            {interpolate(t.search.pendingQuery, { query: query.trim() })}
          </div>
        ) : (
          <div className="mx-auto max-w-2xl space-y-5">
            <div className="flex items-center justify-between gap-3">
              <div className="flex items-center gap-2.5">
                <h1 className="text-base font-semibold tracking-tight">{t.app.name}</h1>
                <span className="rounded-full bg-[var(--accent-soft)] px-2.5 py-0.5 text-xs font-medium text-[var(--accent)]">
                  {t.shell.stageBadge}
                </span>
              </div>
              <span className="text-xs text-[var(--fg-muted)]">v2.0.0-alpha.1</span>
            </div>

            <div className="grid grid-cols-3 gap-3 text-xs">
              <div className="rounded-lg border border-[var(--border)] bg-[var(--surface)] p-3">
                <div className="text-[var(--fg-muted)]">{t.shell.shortcutLabel}</div>
                <div className="mt-1 font-mono text-sm font-medium text-[var(--fg)]">
                  {shortcut ?? t.shell.shortcutUnbound}
                </div>
              </div>
              <div className="rounded-lg border border-[var(--border)] bg-[var(--surface)] p-3">
                <div className="text-[var(--fg-muted)]">{t.shell.localeLabel}</div>
                <div className="mt-1 text-sm font-medium text-[var(--fg)]">{t.shell.localeName}</div>
              </div>
              <div className="rounded-lg border border-[var(--border)] bg-[var(--surface)] p-3">
                <div className="text-[var(--fg-muted)]">{t.shell.statusLabel}</div>
                <div className="mt-1 text-sm font-medium text-[var(--fg)]">{t.shell.statusReady}</div>
              </div>
            </div>

            <section className="rounded-lg border border-[var(--border)] bg-[var(--surface)] p-4">
              <h2 className="text-xs font-semibold uppercase tracking-wide text-[var(--fg-muted)]">
                {t.shell.nextTitle}
              </h2>
              <ul className="mt-2.5 space-y-2 text-sm text-[var(--fg)]">
                <li className="flex items-center gap-2">
                  <span className="h-1.5 w-1.5 rounded-full bg-[var(--accent)]" />
                  {t.shell.nextIndex}
                </li>
                <li className="flex items-center gap-2">
                  <span className="h-1.5 w-1.5 rounded-full bg-[var(--accent)]" />
                  {t.shell.nextEverything}
                </li>
                <li className="flex items-center gap-2">
                  <span className="h-1.5 w-1.5 rounded-full bg-[var(--accent)]" />
                  {t.shell.nextActions}
                </li>
                <li className="flex items-center gap-2">
                  <span className="h-1.5 w-1.5 rounded-full bg-[var(--accent)]" />
                  {t.shell.nextPins}
                </li>
              </ul>
            </section>
          </div>
        )}
      </main>

      {/* Footer hints */}
      <footer
        data-tauri-drag-region
        className="flex items-center justify-between border-t border-[var(--border)] bg-[var(--surface)] px-4 py-2 text-xs text-[var(--fg-muted)]"
      >
        <span>{t.search.emptyQueryHint}</span>
        <div className="flex items-center gap-3 shrink-0">
          {shortcut && (
            <span>
              <kbd className="rounded border border-[var(--border)] bg-[var(--surface-subtle)] px-1.5 py-0.5 font-mono text-[11px] text-[var(--fg)]">
                {shortcut}
              </kbd>{" "}
              {t.footer.toggleHint}
            </span>
          )}
          <span>{t.footer.escHint}</span>
        </div>
      </footer>
    </div>
  );
}
