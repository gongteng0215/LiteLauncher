# LiteLauncher Air Plugin SDK v1

LiteLauncher Air ships with **zero pre-installed tool plugins**. Users install plugins on demand from the GitHub Plugin Marketplace (or load local folders for development).

Every official and third-party plugin uses the exact same open format: a folder containing `plugin.json` + `index.html` (and any optional extra files).

## 1. Directory Structure

```text
com.yourname.my-plugin/
├── plugin.json
└── index.html
```

## 2. `plugin.json` Manifest Specification

```json
{
  "apiVersion": "1.0",
  "id": "com.yourname.my-plugin",
  "name": { "zh-CN": "我的插件", "en-US": "My Plugin" },
  "description": { "zh-CN": "一句简短描述", "en-US": "Short description" },
  "version": "1.0.0",
  "author": "Your Name",
  "category": "utility",
  "keywords": ["my", "tool", "关键词"],
  "icon": "puzzle",
  "entry": "index.html",
  "files": ["index.html"],
  "permissions": ["clipboard.write", "storage"]
}
```

### Supported Permissions

| Permission | SDK Method | Description |
| --- | --- | --- |
| `clipboard.write` | `LiteAir.clipboard.writeText(text)` | Copy text to system clipboard |
| `clipboard.read` | `LiteAir.clipboard.readText()` | Read text from system clipboard |
| `storage` | `LiteAir.storage.get / set / remove` | Per-plugin isolated SQLite key-value storage |
| `openUrl` | `LiteAir.system.openUrl(url)` | Open `http://` or `https://` URL in default browser |
| `system.ports` | `LiteAir.system.listPorts / killProcess` | Inspect local listening ports & terminate process |
| `system.hardware` | `LiteAir.system.getHardwareInfo()` | Read local CPU, RAM, GPU, OS, and disk stats |
| `system.fileHash` | `LiteAir.system.pickFile / hashFile` | Pick a local file & compute MD5/SHA1/SHA256/SHA512 |

## 3. Host SDK (`window.LiteAir`) & Theme Variables

The host automatically injects `window.LiteAir` and live CSS variables (`--bg`, `--surface`, `--surface-subtle`, `--border`, `--fg`, `--fg-muted`, `--accent`, `--accent-soft`, `--success`, `--danger`) into your plugin's sandboxed iframe.

- `LiteAir.locale` -> `"zh-CN"` or `"en-US"`
- `LiteAir.ui.toast(msg)` -> Show a host toast message
- `LiteAir.ui.close()` -> Return to main launcher search

## 4. Local Development & Publishing

1. Click **Plugin Marketplace -> SDK Template** inside LiteLauncher Air to export a working starter plugin.
2. Edit `index.html` and click **+ Local** to load your folder directly into `%APPDATA%\com.litelauncher.air\plugins\<id>`.
3. Submit a PR adding your plugin folder + entry in `plugins/registry.json` (or host your own `registry.json` and add it as a Custom Source).
