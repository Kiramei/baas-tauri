<div align="center">

<img src="docs/public/baas-icon.webp" alt="BAAS Tauri" width="112" />

# BAAS Tauri

**Cross-platform client for managing multiple Blue Archive profiles**<br>
Schedule daily tasks, review logs and switch profiles on Windows, macOS, Linux and Android.

[![GitHub stars](https://img.shields.io/github/stars/Kiramei/baas-tauri?style=for-the-badge&labelColor=1b2a3a&color=4aa8ff&logo=github)](https://github.com/Kiramei/baas-tauri/stargazers)
[![Release](https://img.shields.io/github/v/release/Kiramei/baas-tauri?style=for-the-badge&labelColor=1b2a3a&color=4aa8ff&filter=0.*)](https://github.com/Kiramei/baas-tauri/releases/latest)
[![BAASX](https://img.shields.io/npm/v/baasx-cli?style=for-the-badge&labelColor=1b2a3a&color=4aa8ff&label=baasx)](https://www.npmjs.com/package/baasx-cli)
[![License](https://img.shields.io/badge/license-GPL--3.0--only-4aa8ff?style=for-the-badge&labelColor=1b2a3a&color=4aa8ff)](LICENSE)

<p><kbd><b>English</b></kbd> <a href="README_zh.md"><kbd>简体中文</kbd></a></p>
<p><a href="https://github.com/Kiramei/baas-tauri/releases/latest"><kbd>Download</kbd></a> · <a href="https://baas.wiki/docs/en/"><kbd>Guide</kbd></a> · <a href="baasx/README.md"><kbd>BAASX</kbd></a> · <a href="https://github.com/pur1fying/blue_archive_auto_script"><kbd>Backend</kbd></a> · <a href="PRIVACY.md"><kbd>Privacy</kbd></a></p>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/public/media/desktop/en/scheduler-list.webp" />
  <img src="docs/public/media/desktop/en/dark/scheduler-list.webp" alt="Scheduled tasks and next run times for a profile" width="100%" />
</picture>

</div>

## Choose your client

All three clients connect to [Blue Archive Auto Script](https://github.com/pur1fying/blue_archive_auto_script), which connects to your device, reads the game screen and runs tasks.

| Use case | Get started |
| --- | --- |
| Manage daily tasks on desktop or Android | [BAAS Tauri](https://github.com/Kiramei/baas-tauri/releases/latest) · [Android](https://baas.wiki/docs/en/guide/android/) |
| Manage tasks and logs from a terminal | [BAASX](baasx/README.md) · `npx baasx-cli --demo` |
| Connect to a running service in your browser | [WebUI & Docker](https://baas.wiki/docs/en/guide/webui/) |

## 🧩 What It Controls

| Area             | What You Can Do                                                                                                                                    |
| ---------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| 🗂️ Profiles      | Separate accounts, servers, emulator instances, and task strategies.                                                                               |
| ▶️ Home          | Start or stop scheduling, inspect the running task, next task, queue, logs, assets, and remote display.                                            |
| 🗓️ Scheduler     | Enable tasks, edit next run time, search, sort, set intervals, daily reset windows, pre-tasks, and post-tasks.                                     |
| 🧩 Configuration | Configure server, emulator, script, stages, sweeps, teams, cafe, lessons, shop, crafting, combat, maintenance, push, and more.                     |
| 🎛️ Preferences      | Tune theme, language, background, UI scale, remote decoder, safe stream, low performance mode, update channel, source, MirrorC CDK, and SHA tests. |
| 📚 Docs          | Open the documentation site in your system's default browser from Help → Documentation.                                                            |

## 🖼️ Screenshots

| Scheduler Workflow                                                                                     | Feature Configuration                                                                             |
| ------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------- |
| <img src="docs/public/media/desktop/en/dark/scheduler-workflow.webp" alt="Task dependency workflow" /> | <img src="docs/public/media/desktop/en/dark/config-cafe.webp" alt="Cafe feature configuration" /> |

| Runtime and Transport                                                                                       | Preferences and Updates                                                                        |
| ----------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| <img src="docs/public/media/desktop/en/dark/settings-runtime.webp" alt="Runtime and connection settings" /> | <img src="docs/public/media/desktop/en/dark/settings-updates.webp" alt="Update settings" /> |

## 📥 Download

Installers are published on [GitHub Releases](https://github.com/Kiramei/baas-tauri/releases). Use the latest Release and choose the package that matches your operating system and CPU architecture.

| System                       | Package                                       |
| ---------------------------- | --------------------------------------------- |
| Windows x64                  | `BAAS.Tauri_*_x64-setup.exe`                  |
| Windows ARM64                | `BAAS.Tauri_*_arm64-setup.exe`                |
| macOS Apple Silicon          | `BAAS.Tauri_*_aarch64.dmg`                    |
| macOS Intel                  | `BAAS.Tauri_*_x64.dmg`                        |
| Linux Debian/Ubuntu          | `BAAS.Tauri_*_amd64.deb` or `*_arm64.deb`     |
| Linux Fedora/RHEL            | `BAAS.Tauri_*_x86_64.rpm` or `*_aarch64.rpm`  |
| Linux x64 / ARM64 AppImage | `BAAS.Tauri_*_x86_64.AppImage` / `*_aarch64.AppImage` |
| Android ARM64 | `BAAS.Tauri_*_android_arm64-v8a.apk` |
| Android ARM64 | `BAAS.Tauri_*_android_arm64-v8a.apk` |

The documentation site also includes a dynamic download panel that reads the latest GitHub Release and lists direct installer links.

## 📦 Tech Stack

| Category      | Tools                                         | Notes                                                                                   |
| ------------- | --------------------------------------------- | --------------------------------------------------------------------------------------- |
| Desktop Shell | Tauri 2, Rust                                 | Native windowing, commands, capabilities, and packaging.                                |
| Frontend      | React 19.2, Vite 8, TypeScript                | Fast UI iteration and typed client code.                                                |
| Styling       | Tailwind CSS 4, CSS variables                 | Dark/light themes, accent color, background image, zoom, and responsive layout.         |
| State & Data  | Zustand, React Context, localStorage          | Profile state, config snapshots, UI preferences, and runtime state.                     |
| Realtime      | Shared memory, Pipe, WebSocket                | Native transport selection depends on the platform; WebUI uses authenticated WebSocket. |
| UX            | Framer Motion, Radix UI, Sonner, lucide-react | Motion, accessible primitives, toast notifications, and icon controls.                  |
| Documentation | Fumadocs, Next.js, MDX, Mermaid, Blueaka      | Web docs, diagrams, bilingual content, GitHub Pages deployment, and font subsetting.    |

## 📚 Documentation Site

[English documentation](https://baas.wiki/docs/en/) · [中文文档](https://baas.wiki/docs/zh/)

The Fumadocs/Next.js site is maintained in [`docs/`](docs/). For a local preview:

```bash
cd docs
bun install --frozen-lockfile
bun run dev
```

| Language | Local URL                        |
| -------- | -------------------------------- |
| Chinese  | `http://localhost:3000/docs/zh/` |
| English  | `http://localhost:3000/docs/en/` |

`bun run build` exports the site to `docs/out`; font subsetting requires Python
with `fonttools` and `brotli`. GitHub Pages publishes from `main`. See
[`docs/README.md`](docs/README.md) for build and validation commands.

Custom deployments can set `VITE_BAAS_DOCS_URL` at build time.
`VITE_BAAS_WIKI_URL` remains the legacy fallback.

## 🛠️ Development

Prerequisites:

- Bun 1.3 or later.
- A Node.js version compatible with the current Vite and Next.js toolchain.
- Rust toolchain and Tauri 2 prerequisites.
- A BAAS backend service for full runtime interaction.

### Quick Start

```bash
bun install --frozen-lockfile

# Development
bun run tauri dev

# Release build
bun run tauri build
```

### Command List

```bash
# Web UI
bun run dev:webui
bun run build:webui

# Tauri frontend assets
bun run dev:tauri
bun run build:tauri

# Full Tauri app
bun run tauri dev
bun run tauri build

# Target-specific Tauri build
bun run tauri dev --target <TARGET>
bun run tauri build --target <TARGET>

# Checks and formatting
bun run lint
bun run format
bun run i18n:check
```

| Command               | Purpose                                           |
| --------------------- | ------------------------------------------------- |
| `bun run dev:webui`   | Start the Vite development server in Web UI mode. |
| `bun run dev:tauri`   | Start the frontend in Tauri mode.                 |
| `bun run build:webui` | Build Web UI assets.                              |
| `bun run build:tauri` | Build Tauri-mode frontend assets.                 |
| `bun run tauri dev`   | Run the full Tauri app in development mode.       |
| `bun run tauri build` | Build the full Tauri app.                         |
| `bun run lint`        | Run ESLint and i18n checks.                       |
| `bun run i18n:check`  | Verify locale key consistency.                    |

### BAASX

BAASX is a standalone terminal interface for managing BAAS profiles, tasks, schedules, devices, and logs. It connects directly to the BAAS backend without starting the desktop client.

The installed command is `baasx`, available from npm as `baasx-cli`, with source in `baasx/`. Run `baasx --demo` after installation, or use the development scripts:

```bash
bun run baasx --demo
bun run baasx:build
bun baasx/bin/baasx.mjs --help
bun run baasx:binary
./baasx/dist/baasx --demo
bun run baasx:pack
```

Keep the native executable together with its `runtime/` directory. New packages use `runtime/baasx-runtime`; the launcher also recognizes the legacy `runtime/baas-cli-runtime` name. Existing `baas` configuration and `BAAS_*` environment variables remain supported. See [BAASX setup and packaging](baasx/README.md) for platform archives and Bun package installation.

## 🧱 Project Layout

```text
baas-tauri/
|-- src/                    # React client
|-- src-tauri/              # Tauri 2 Rust shell, commands, windows, capabilities
|-- crates/                 # Android bridge, updater and shared Rust crates
|-- baasx/                  # terminal workbench and shared service client
|-- crates/                 # Android bridge, updater and shared Rust crates
|-- baasx/                  # terminal workbench and shared service client
|-- public/                 # application assets, fonts and locales
|-- docs/                   # Fumadocs documentation site
|-- scripts/                # packaging, updater, font, and maintenance scripts
`-- .github/workflows/      # release and documentation deployment workflows
```

## Branches and Android

| Branch | Purpose |
| --- | --- |
| [`main`](https://github.com/Kiramei/baas-tauri/tree/main) | Releases and published documentation. |
| [`dev`](https://github.com/Kiramei/baas-tauri/tree/dev) | Desktop, Android, WebUI, BAASX and documentation development. |

Android uses Shizuku for screen capture and input. The native bridge lives in `crates/baas-android`. The [backend](https://github.com/pur1fying/blue_archive_auto_script/tree/master/service/android/backend) supplies the Python runtime code. Update the scripts before configuring permissions.

[Android guide](https://baas.wiki/docs/en/guide/android/) and
[troubleshooting](https://baas.wiki/docs/en/reference/troubleshooting/).

The shared [plugin workspace](https://baas.wiki/docs/en/features/plugins/)
includes AP hoarding, auto push, equipment planning, a search-board calculator,
and per-profile Home editing. For browser deployment and login Key management,
see [WebUI and Docker](https://baas.wiki/docs/en/guide/webui/).

## License

Licensed only under the **GNU General Public License v3.0 (GPLv3)**. See [LICENSE](LICENSE).
