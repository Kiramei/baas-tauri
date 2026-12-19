<div align="center">

<img src="https://baas.wiki/baas-icon.webp" width="88" alt="BAAS">

# BAASX

**Manage your Blue Archive routine from the terminal.**<br>
Open the workbench to manage profiles, schedules and logs, or get JSON from a single command.

[![npm](https://img.shields.io/npm/v/baasx-cli?style=for-the-badge&labelColor=163e40&color=13b7ad&logo=npm)](https://www.npmjs.com/package/baasx-cli)
[![Release](https://img.shields.io/github/v/release/Kiramei/baas-tauri?style=for-the-badge&labelColor=163e40&color=13b7ad&filter=baasx-*)](https://github.com/Kiramei/baas-tauri/releases?q=baasx)

<p><kbd><b>English</b></kbd> <a href="README_zh.md"><kbd>简体中文</kbd></a></p>
<p>
  <a href="https://baas.wiki/docs/en/baasx/"><kbd>Handbook</kbd></a>
  <a href="https://baas.wiki/docs/en/baasx/cli/"><kbd>CLI reference</kbd></a>
  <a href="https://baas.wiki/docs/en/baasx/troubleshooting/"><kbd>Troubleshooting</kbd></a>
  <a href="https://github.com/Kiramei/baas-tauri/blob/main/README.md"><kbd>BAAS Tauri</kbd></a>
</p>

<img src="https://baas.wiki/media/baasx/en/quickstart.webp" alt="BAASX command palette in demo mode" width="86%">

</div>

## 🚀 Try it first

With Node.js 20.3 or newer, use the first command for the interactive workbench or the second for machine-readable status.

```sh
npx baasx-cli --demo --lang en
npx baasx-cli --demo --json status
```

> [!TIP]
> Demo mode uses temporary sample data and never connects to a game. Press **/** to search commands, **Tab** to complete one and **Esc** to go back.

## Install

```sh
npm install -g baasx-cli
baasx --help
```

The npm package is `baasx-cli`. Run `baasx` after installation. For a standalone build, download an archive from [Releases](https://github.com/Kiramei/baas-tauri/releases?q=baasx) and keep the adjacent `runtime/` directory.

<details>
<summary><b>📦 Bun, pnpm, Yarn, cnpm and Deno</b></summary>

Install Node.js 20.3 or newer when using npm, Bun, pnpm, Yarn, or cnpm. Deno can run the package directly. Choose one installed tool:

```sh
# Bun
bun add -g baasx-cli

# pnpm
pnpm add -g baasx-cli

# Yarn 1 (Classic)
yarn global add baasx-cli

# cnpm
cnpm install -g baasx-cli

# Deno
deno install -g -A --name baasx npm:baasx-cli
```

</details>

<details>
<summary><b>🔧 Migrate from the old package and check PATH</b></summary>

If you installed the old npm package globally, run `npm uninstall -g @kiramei/baasx` and then `npm install -g baasx-cli`. Both packages provide the `baasx` command.

Run `baasx --help` or `baasx --demo --lang en` after installation. Ensure the chosen package manager's global executable directory is on PATH. If pnpm reports a missing global directory, run `pnpm setup` and reopen the terminal. Yarn 1 reports its executable directory with `yarn global bin`. Bun defaults to `~/.bun/bin`, which can be changed in its configuration.

Yarn 2 and newer do not have `yarn global`. To run temporarily:

```sh
yarn dlx --package baasx-cli baasx --help
```

cnpm uses an npm mirror by default. A new version may take time to appear there. If the package is unavailable, use the npm command above.

Deno's `-A` grants all permissions to the launcher. Ensure Deno and its global executable directory (by default `~/.deno/bin`) are on PATH. Deno 2.9 and newer wait 24 hours after publication by default. To install immediately, add `--min-dep-age=0` to the command on Deno 2.9 or newer.

</details>

<details>
<summary><b>🖥️ Platforms, ARM32 and local OCR</b></summary>

`baasx-cli` installs the JavaScript CLI. The package manager selects an exact-version optional runtime for your OS and CPU. Linux, macOS and Windows each have x64 and ARM64 CLI builds; Linux also supports ARMv7 hard-float from v0.1.5. `armv7l` and Debian `armhf` select the same `@kiramei/baasx-linux-arm` package, using npm's `arm` CPU value. The CLI is available on GitHub Packages as `@kiramei/baasx`.

For Linux ARM32, use npm with an ARM32 Node.js 20.3+ installation, or extract `baasx-<version>-Linux-ARMV7L.tar.gz`. The standalone archive bundles Node.js 22.23.5, the Node-compatible CLI, and the ARMv7 Rust helper; it needs no installed Node.js, Bun, or Rust. Preserve `baasx`, `dist/baasx-node.mjs`, and `runtime/` together, including `runtime/node` and `runtime/NODE_LICENSE`. Bun does not support ARM32. The `-Linux-ARMV7L-node.tgz` attachment uses your installed Node.js instead.

ARM32 distributions require GNU/Linux ARMv7 hard-float, glibc 2.35+, `libstdc++6`, and `libatomic1`. On a compatible Debian/Ubuntu system, install missing runtime libraries with `sudo apt install libstdc++6 libatomic1`. The `armhf` label alone does not establish the CPU minimum; some distributions use it for ARMv6. ARMv6, soft-float `armel`, and musl Linux are unsupported.

ARM32 supports the terminal workbench, remote service connections, configuration, task and scheduler control, logs, and demo mode. Managed local installation and local recognition are unavailable: upstream provides no ARM32 OCR prebuild, and the backend's Python/dependency/OCR stack has not been validated for ARM32. Connect to a compatible existing service with `--server` or `--pipe`. Local OCR currently supports Linux x64, macOS ARM64 and Windows x64.

</details>

> [!NOTE]
> BAASX and the desktop app share profiles when connected to the same backend. Use `baasx self update` for the terminal and `baasx update` for its managed backend.

## Getting started from source

Running from source requires Bun 1.4.4+, Rust 1.95+ with Cargo, and your platform's C/C++ build toolchain. Run these commands from the repository root:

```bash
bun install --frozen-lockfile
bun run baasx --demo
bun run baasx --help
```

Running without a command opens the terminal workbench. `--demo` uses clearly marked, in-memory data to explore tasks, profiles, configuration editing, logs, and command packs without connecting to a real device. Demo changes do not persist between processes.

`bun run baasx` incrementally builds the headless Rust installation helper from the current source. Source development requires a Bun-supported x64 or ARM64 machine. Release tarballs use the Node-compatible launcher and require Node.js 20.3+; standalone archives bundle their JavaScript runtime and require neither Bun nor Rust. See the distribution details below.

The workbench uses a growing and shrinking star, directional text sweeps while connecting or waiting, and a two-second color breath while executing. Effects share a clock and update only their small animation components. Selected long labels and the last visible long log line scroll horizontally. Set `BAAS_REDUCED_MOTION=1` to keep status indicators static; redirected output and `TERM=dumb` also disable motion. Narrow terminals place labels and details on separate lines; short terminals use a two-line header. Opening configuration without a selected profile first opens the profile picker, then returns to configuration automatically.

On startup the workbench checks for BAASX and managed backend updates in the background. The overview lists available updates. For BAASX, choose to update now, skip once, or skip that version. Run `baasx self update` to update the CLI through its package manager or replace the standalone executable and companion helper after verifying the release checksum. Quit with `/quit` and reopen to use the new version. Use `baasx update` for the managed backend.

The workbench has overview, tasks, scheduler, profiles, logs, and configuration pages. Use ↑/↓ to select, Enter to open or run, and Esc to go back. Shift+Tab switches pages; Ctrl+T opens tasks, Ctrl+P opens profiles, and Ctrl+L opens logs. Type `/` to search commands and Tab to complete them. Mouse clicks work on navigation, list entries, and confirmation buttons. The wheel scrolls the current list, logs, installation steps, or long confirmation details. Labels, descriptions, and log lines scroll horizontally when they exceed the available width, with display-width handling for Chinese text, combining characters, and emoji.

The BAASX brand and connection header keep the same layout across pages and only compact for smaller terminals. The footer uses the last terminal row without reserving a blank line below it.

Use `/reload` or Ctrl+R to reload the entire terminal interface, like the desktop client’s Reload action: reset page and input state, reread settings and command packs, reconnect, and return to the overview. The local backend and its running tasks stay alive. This reloads the workbench within the current executable; the one-shot `baasx reload` command still reloads command packs.

Interactive confirmations select Yes by default. Enter confirms; `n` or the arrow keys select Cancel; Esc cancels the current action. You can also click either button. Running a task opens its live logs. At terminal widths of at least 110 columns, a log pane can appear beside the workspace. Drag its vertical divider left or right to resize the panes; each side keeps a minimum width, and terminal resizing preserves the split ratio. Narrower terminals use the logs page. Scrolling upward pauses following, and returning to the bottom resumes it.

First launch lets you choose a language and a connection mode: install a local BAAS service environment or connect to an existing service. In the workbench, `/install` and `/local` manage the local environment, while `/connect` connects to an existing service. Use `/uninstall` to remove the local backend while keeping settings and user data. `/clear` clears displayed activity and logs without disconnecting or deleting backend data.

Local installation reuses the desktop installation core. New installations use the `stable` service backend by default. Run `/install dev` to choose the development channel. Reinstalling or updating an existing runtime keeps its selected channel. The environment defaults to `<CLI config directory>/runtime` and includes a private Python runtime, the BAAS backend, OCR, and runtime dependencies.

Installation requires confirmation in the interface, even with `--yes`. Local prebuilt OCR currently supports Windows x64, Linux x64, and macOS ARM64.

Installation and updates use a Docker BuildKit-style step view. Each step shows its number, state, elapsed time, and an available progress bar or transfer count. Running steps expand to show recent logs; completed steps collapse and can be clicked to reopen their log tail. Use the wheel to scroll steps and PageUp/PageDown to change pages. Esc cancels an active installation or update and returns to the workbench after completion. Step results remain visible when finished. Progress and download output refresh in place within the same step list.

The interface supports Chinese, English, Japanese, Korean, German, French, and Russian. Switch with `/language` or pass `--lang en`. `BAAS_LANG` and the system locale can also supply the default language. The terminal respects `NO_COLOR` / `--no-color`, handles Chinese text in narrow layouts, and sanitizes control sequences.

## Configuration and scheduling

`/config` first shows the configuration categories used by the desktop client, then their fields. Only fields both supplied by the current backend and editable in the desktop client appear. Internal caches, asset counters, and similar JSON data are excluded from generic editing. Field and option labels reuse the desktop's seven-language resources. Display labels are separate from the underlying values sent to the backend, so changing the interface language does not change server enum values.

Editors use switches, single-choice and multiple-choice selectors, numbers, text, lists, or row tables according to the field. Numeric fields validate ranges and integer requirements. Related fields, such as café invitations, crafting stages, emulator instances, and team modes, appear according to the current configuration. Student, item, and stage options come from backend catalog data; the server type remains read-only. Push-notification credentials are hidden, and redacted placeholders cannot be saved back into the configuration.

Crafting priorities and student preferences show the actual saved order with numbered entries; higher entries have higher priority. Select with ↑/↓ and reorder with ←/→ or the Move up/Move down buttons. Use Space or the row buttons to add/remove an item, `/` to search long lists, and Ctrl+S to save. The `<` / `>` shortcuts remain available.

Lesson counts and area-level priorities appear in separate tables, covering the backend's full area catalog even when an older profile has shorter arrays. New areas default to one lesson; existing zero counts and priority order are preserved. Click `[-]` / `[+]` or press `-` / `+` to adjust counts, or Enter to edit a value. Open a priority cell to reorder its levels. Shop configuration first asks which shop to edit; configuration search still finds individual goods directly. Numeric bounds use plain text, and fields supporting all/max counts offer those modes as selectable options.

Sweep and progression plans use rows for chapters, stages, counts, and related values. Allowlists support adding and removing entries; team attributes use the desktop client's existing editable cells. In ordinary row editors, use `+` to add a row and Backspace/Delete to remove one. Single-value editors save with Enter. Cancellation, validation errors, and concurrent-edit conflicts do not submit changes; failures retain the current draft. Command-line and command-pack `config_set` actions use the same field allowlist, types, options, and conditional validation.

For Gotify, update your script backend, then open `/config` → **Push**. Save the base URL (without `/message`) and application token separately, then enable error or completion notifications. Enter the token in the workbench to keep it out of shell history. See [Gotify configuration](https://baas.wiki/docs/en/baasx/configuration/#gotify).

Open One-off tasks from `/tasks`, or use `/oneoff`, to run normal/hard progression, main/group/mini stories, Event Recap, and current event stories, missions, and challenges. These operations use the existing single-task confirmation and are not added to the daily `/start` schedule. Use `/run start_event_recap_story` for past events and `/run start_explore_activity_story` for the current one.

`/scheduler` edits the current profile's actual task schedule. It also supports enabling or disabling all tasks, resetting execution times, and choosing the default state for newly added tasks: `on`, `off`, or `default`. Each task exposes these fields:

| Field                    | Meaning and input                                                                                                      |
| ------------------------ | ---------------------------------------------------------------------------------------------------------------------- |
| `enabled`                | Enable/disable switch                                                                                                  |
| `next_tick`              | Next execution time: local date and time, ISO date, Unix seconds, or `now`; `立即` also means ready to run immediately |
| `priority`               | Integer; lower values have higher priority                                                                             |
| `interval`               | Nonnegative integer seconds; `0` uses daily reset times                                                                |
| `daily_reset`            | Daily reset rows with hours, minutes, and seconds                                                                      |
| `disabled_time_range`    | Start and end of disabled periods; periods crossing midnight are split into two                                        |
| `pre_task` / `post_task` | Ordered prerequisite/follow-up tasks, selected from other existing tasks without duplicates                            |

Saving a schedule checks the field values read earlier and rejects overwriting concurrent changes. The task list and overview show the current task, waiting queue, enabled-task count, and next scheduled execution. Schedule data refreshes when a run ends.

## Updating the local environment

Upgrade the terminal itself with `npm update -g baasx-cli`, or replace the complete extracted standalone archive, including `runtime/` and ARM32's `dist/`. `/update` updates a supported CLI-managed backend/OCR environment; it does not upgrade BAASX. Downloads use `SHA256SUMS` for integrity and contain no `.sig` attachments.

Use `/update` in the workbench to check and update the environment. For scripts, `check-update` reads local backend and OCR repository versions, and `update` applies available updates:

```bash
bun run baasx --json check-update
bun run baasx --yes update
bun run baasx --dry-run update
```

Updates target a fully installed local environment managed by the CLI. Before updating, baasx checks every profile in the backend owned by this CLI instance. Any active task, scheduler, or waiting queue prevents the update. Once idle, the private backend stops, dependencies update, and the installation is checked again. If the workbench was connected to the local backend, it restarts and reconnects afterward. The installation lock also prevents replacement while another CLI instance holds a runtime lease.

External services selected by `--server` / `--pipe` are outside the local update target and are neither stopped nor modified. `check-update` only checks, `--dry-run update` only previews, and `--read-only` rejects applying updates.

## Local launch logs

Each workspace session or standalone command records updates, backend output and runtime logs. Reattaching to a session keeps its original file. The prefix `+00:01:05.008` means 1 minute, 5 seconds and 8 milliseconds since launch.

| System | Fixed directory |
| --- | --- |
| Linux | `~/.local/state/baasx/logs/launches/` |
| macOS | `~/Library/Logs/baasx/launches/` |
| Windows | `%USERPROFILE%\AppData\Local\baasx\logs\launches` |

`--config-home` leaves this location unchanged. The last 10 launches are retained. When a file would exceed 100 MB, baasx removes the oldest lines in that file to keep the newest output. Check for sensitive information before sharing logs.

## Connecting to an existing service

```bash
# Start a service from a backend checkout that supports Service mode.
python main.service.py --host 127.0.0.1 --port 8190

# Use /connect in the workbench to enter the service login key in a hidden prompt.
bun run baasx --server ws://127.0.0.1:8190
```

Scripts provide the service key through `BAAS_KEY`:

```bash
export BAAS_KEY='your-service-login-key'
bun run baasx --server ws://127.0.0.1:8190 profiles
bun run baasx --profile default_config tasks
bun run baasx --profile default_config --json status
```

The CLI shares the desktop app's pinned signing public key, authentication, and encrypted application channel. When connecting to an uninitialized service, the first key entered initializes that service. For a self-hosted service with a different signing public key, pass `--server-key <public-key>` or set `BAAS_SERVER_SIGN_PUBLIC_KEY` explicitly.

Local pipes to an existing backend are also supported. On Unix, use a socket accessible to the current user; on Windows, use a named-pipe path:

```bash
python main.service.py --host 127.0.0.1 --pipe-name /tmp/baasx.sock
bun run baasx --pipe /tmp/baasx.sock profiles
bun run baasx --pipe /tmp/baasx.sock --profile default_config status
```

## Script commands

| Command                                             | Purpose                                                  |
| --------------------------------------------------- | -------------------------------------------------------- |
| `profiles` / `use <ID-or-unique-name>`              | List and select profiles                                 |
| `status` / `tasks`                                  | Inspect runtime status, actual task names, and schedules |
| `run <task>`                                        | Submit a single task for the selected profile            |
| `start` / `stop`                                    | Start the scheduler / stop the current run               |
| `wait [run_id]`                                     | Wait for the current or specified run                    |
| `logs [count]` / `watch`                            | Read logs / continuously monitor status                  |
| `config get [/path]`                                | Read configuration using a JSON Pointer                  |
| `config set /path '<JSON>'`                         | Change an existing field in the editable allowlist       |
| `devices` / `doctor`                                | Detect ADB devices / check the service                   |
| `packs` / `pack <name>`                             | List and execute independent command packs               |
| `settings show` / `settings set` / `settings unset` | Manage nonsensitive preferences                          |
| `init` / `connect [URL]`                            | Save connection preferences / connect to a service       |
| `check-update` / `update`                           | Check / update the CLI-managed local environment         |

Piped or redirected input requires an explicit command. With no command, the CLI reports an error instead of interpreting the input text.

When connected to an external service, `start` / `run` normally only acknowledge that the backend accepted the request, returning `completed: false` and an available `run_id`. `--wait` waits for that same run to reach a terminal state; `--follow` displays its logs and waits for it to finish:

```bash
bun run baasx --profile default_config --yes --wait --follow run explore_normal_task
bun run baasx --profile default_config --wait-timeout 120 wait <run_id>
bun run baasx --profile default_config --follow logs 50
```

In local-installation mode, one-shot scripts automatically wait for runs initiated by `run`, `start`, or a command pack before stopping their private backend. The default wait is up to 24 hours and can be overridden with `--wait-timeout`. The default wait limit for an external service is 300 seconds. Use `/detach` to leave the workbench running. Run `baasx` or `baasx attach` to return to the same screen and tasks. One terminal can attach per config directory. Use `baasx attach -f` to detach the previous terminal and take over, or `/quit` to end the session.

When a run ends, the result has `completed: true`, and `succeeded` is determined by `exit_code`. Unverifiable outcomes are never reported as successful. `--wait-timeout` accepts 1–86400 seconds; a timeout exits with code `124`. Reconnection restores the connection and reads status or logs without replaying mutations. A task that is already running is not submitted again.

Ctrl+C cancels the current wait, request, or monitor; an idle workbench exits. Ending the workbench session, canceling a one-shot local wait, or timing out that wait stops the backend and child processes launched by that CLI instance. External services connected through `--server` / `--pipe` and their submitted tasks keep running. To keep a service running independently, start it yourself and connect the CLI to it. A successful health check does not establish successful authentication or device-task execution.

Direct `start` and `stop` (in the workbench, `/start` and `/stop`) submit immediately without confirmation or `--yes`. Other mutations and command packs ask for confirmation, with Yes selected by default in the workbench. `--yes` skips ordinary action confirmations and is required for other noninteractive mutation scripts. First installation still requires confirmation in the interface. `--read-only` applies to both direct commands and command packs. Configuration changes read a snapshot and check for conflicts instead of overwriting concurrent edits automatically.

`--dry-run` previews mutations and the complete command-pack plan without executing pack steps. Preflight checks may read actual profiles, tasks, and configuration fields:

```bash
bun run baasx --profile default_config --dry-run start
bun run baasx --profile default_config --dry-run pack daily-wait
```

`--json` emits machine-readable results; continuous monitoring emits individual JSON events. Ordinary commands emit one JSON document, with progress messages on stderr.

## Extensions and development

<details>
<summary><b>Independent command packs</b></summary>

Command packs are separate from desktop plugin packages. The built-in `briefing` reads status and tasks, `connection-check` checks the service and devices, `daily` starts the existing schedule, and `daily-wait` starts it and waits up to 120 seconds for that run.

Save custom packs to `<CLI config directory>/commands/*.json`, then run them with `/pack my-check` in the workbench or `pack my-check` in the CLI:

```json
{
  "id": "my-sensei",
  "name": "My Schale commands",
  "description": "Check the current profile",
  "version": 1,
  "commands": [
    {
      "name": "my-check",
      "description": "Read status and recent logs",
      "steps": [
        { "action": "status", "args": {} },
        { "action": "logs", "args": { "limit": 20 } }
      ]
    }
  ]
}
```

Allowed actions are `status`, `profiles`, `tasks`, `config_get`, `config_set`, `scheduler_start`, `scheduler_stop`, `task_run`, `devices`, `logs`, and `wait_run`. Profile-scoped steps accept `args.profile`. `wait_run` accepts `run_id` and `timeout_seconds`, an integer from 1 to 120.

The complete plan is checked before execution. An already active run, a rejected step, or a failed step stops subsequent execution. `--read-only` rejects a pack containing mutations before any of its steps run. Packs declare BAAS actions and do not execute JS, Python, or shell code. Duplicate commands, unknown arguments, and conflicts with built-in commands are errors. Use `packs/baas-core.json` as a reference, with distinct IDs and command names for your extensions.

</details>

<details>
<summary><b>Configuration and packaging</b></summary>

baasx keeps the existing CLI configuration directory and `BAAS_*` environment variables, so existing settings and local environments do not need migration. Preferences are separate from the desktop app and default to `$XDG_CONFIG_HOME/baas/settings.json` or `~/.config/baas/settings.json`. Override the directory with `BAAS_CLI_HOME` / `--config-home`. Preferences support the server address, pipe, profile, language, connection mode, and command-pack directory; they do not store the key.

Environment variables are `BAAS_SERVER`, `BAAS_PIPE`, `BAAS_PROFILE`, `BAAS_KEY`, `BAAS_SERVER_SIGN_PUBLIC_KEY`, `BAAS_LANG`, and `BAAS_CLI_HOME`. Connection precedence is command-line arguments, environment variables, then preferences. `use` saves the current profile; `--profile` affects only the current invocation. `BAASX_RUNTIME_HELPER` (or the legacy `BAAS_RUNTIME_HELPER`) explicitly selects a built installation-helper path. Distributed packages do not invoke Cargo automatically.

Replace `<version>` below with the version in `baasx/package.json`.

```bash
npm exec --yes --package=bun@1.4.4-canary.20261105.1 -- bun run baasx:build
bun baasx/bin/baasx.mjs --demo

# Pinned slim compiler; no system Bun replacement. Targets need neither Bun nor Rust.
npm exec --yes --package=bun@1.4.4-canary.20261105.1 -- bun run baasx:binary
./baasx/dist/baasx --demo

npm exec --yes --package=bun@1.4.4-canary.20261105.1 -- bun run baasx:pack
bun add -g "./baasx/dist/baas-baasx-<version>.tgz"
baasx --help
```

`baasx:build` builds the native Rust helper, `baasx/dist/baasx.js`, and the Node-compatible `baasx/dist/baasx-node.mjs`. `baasx:binary` also generates `baasx/dist/baasx` (`baasx.exe` on Windows). x64 and ARM64 builds run on their native OS and architecture.

Linux ARM32 is cross-compiled from a Bun-supported Linux host. Install the `armv7-unknown-linux-gnueabihf` Rust target and its hard-float C/C++ cross toolchain, then run `bun run baasx:binary --target=linux-arm`. `--target=linux-armv7l` and `--target=linux-armhf` are equivalent. This builds a real ARMv7 Rust helper and downloads the pinned, checksum-verified Node.js 22.23.5 ARMv7 runtime; it does not compile Bun for an unsupported target. CI uses `.github/actions/setup-linux-arm` for its cross toolchain and QEMU checks.

The JS bundles are minified. x64 and ARM64 executables use ESM with a shallow bytecode cache to reduce startup parsing. Their slim compiler is pinned in `baasx/package.json` to `bun@1.4.4-canary.20261105.1` (revision `b1007f117`); CI installs it in a temporary directory, and the build checks the full revision to reject other versions and floating canaries. Its [runtime trimming](https://bun.com/docs/compiler/size) is experimental: only unused build/test tools, image, database and related APIs are removed. JIT, WASM, Intl, networking, cryptography and process support remain; AOT is disabled. Tests exercise configuration and command packs in the compiled artifact. Stable Bun 1.4.4 does not support trimming, and upgrading alone does not guarantee a smaller executable. Use `bun run baasx:binary --no-trim` to fall back to the full runtime. ARM32 uses the Node bundle and does not apply Bun bytecode or trimming.

Both distribution formats must include the installation helper:

- JavaScript tarballs contain `bin/baasx.mjs`, `dist/baasx-node.mjs`, `runtime/baasx-runtime` (with `.exe` on Windows), command packs, and license files. Install the ARM32 `-node.tgz` attachment with `npm install -g ./baasx-<version>-Linux-ARMV7L-node.tgz` on ARMv7/armhf with Node.js 20.3+. Existing x64/ARM64 attachments retain their `-bun.tgz` names. `bun run baasx:pack` first runs the `prepack` build, then invokes `bun pm pack --ignore-scripts` to generate the `.tgz`.
- Native executable distributions keep `baasx` / `baasx.exe` beside `runtime/baasx-runtime` / `runtime/baasx-runtime.exe`. The older executable name `baas-cli-runtime` remains available in new packages. BAASX also recognizes that name in existing installs. Keep the `runtime` directory when copying the executable. The build script copies the helper into both `baasx/runtime` and `baasx/dist/runtime` for the two distribution formats.

CI checks and builds on Windows, Linux, and macOS. Uploaded artifacts contain a JavaScript `.tgz` package and standalone `.tar.gz` distribution for each target, each with its platform's helper, both README languages, and the license. ARM32 standalone archives additionally contain `dist/baasx-node.mjs`, `runtime/node`, and `runtime/NODE_LICENSE`. Preserve every directory and executable permission when extracting or upgrading. `SHA256SUMS` covers the distributions; BAASX publishes no `.sig` files. A Rust toolchain is unnecessary on the target machine. Managed local BAAS installation is supported only where its backend and OCR dependencies are available.

</details>

<details>
<summary><b>Development and verification</b></summary>

```bash
bun run baasx:check
bun run baasx:test
bunx eslint baasx/src baasx/tests baasx/packages/baas-client/src baasx/packages/baas-client/tests
```

`workspace-view.tsx` implements the terminal interface, `terminal.ts` handles terminal and mouse protocols, and `field-editor.tsx` supplies typed editors. `configuration.ts` and `scheduler.ts` define editable fields, validation, and serialization. `workspace.ts` controls the workbench, `index.ts` implements script commands, `actions.ts` defines the shared action boundary, and `monitor.ts` correlates runs and follows logs. `runtime.ts` wraps the local installation helper, `installation.ts` retains bounded step progress and logs, and `installation-view.tsx` presents per-step progress and log tails. `baasx/packages/baas-client` is the shared headless client.

Tests cover socket framing, signed and encrypted connections, confirmation and read-only behavior, command-pack preflight checks, run correlation, log recovery, configuration allowlists and types, schedule conflicts, seven-language text, mouse protocols, terminal sanitization, structured installation progress, and CLI subprocesses. Simulated checks do not replace acceptance testing of actual game tasks; connect a device and verify them with your intended configuration.

</details>

---

[Contributors](https://github.com/Kiramei/baas-tauri/graphs/contributors) · [GPL-3.0-only](https://github.com/Kiramei/baas-tauri/blob/main/LICENSE) · [Report a bug](https://github.com/Kiramei/baas-tauri/issues/new/choose)
