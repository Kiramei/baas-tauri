<div align="center">

<h1><img src="docs/public/baas-tauri.webp" width="100%" alt="BAAS Tauri · Blue Archive Auto Script"></h1>

**Give each Blue Archive account its own daily routine.**<br>
Switch between profiles, schedule tasks and follow the game screen alongside live logs.

[![GitHub Stars](https://img.shields.io/github/stars/Kiramei/baas-tauri?style=for-the-badge&color=13b7ad&labelColor=163e40&logo=github&logoColor=white)](https://github.com/Kiramei/baas-tauri/stargazers)
[![Release](https://img.shields.io/github/v/release/Kiramei/baas-tauri?style=for-the-badge&color=13b7ad&filter=0.*&label=app&labelColor=163e40)](https://github.com/Kiramei/baas-tauri/releases/latest)
[![BAASX](https://img.shields.io/npm/v/baasx-cli?style=for-the-badge&color=13b7ad&label=baasx&labelColor=163e40&logo=npm&logoColor=white)](https://www.npmjs.com/package/baasx-cli)
[![License](https://img.shields.io/badge/license-GPL--3.0--only-13b7ad?style=for-the-badge&color=13b7ad&labelColor=163e40)](LICENSE)

<p>
  <kbd><b>English</b></kbd>
  <a href="README_zh.md"><kbd>简体中文</kbd></a>
</p>

<p>
  <a href="#-get-started"><kbd>Download</kbd></a>
  <a href="#-features"><kbd>Features</kbd></a>
  <a href="https://baas.wiki/docs/en/"><kbd>Docs</kbd></a>
  <a href="baasx/README.md"><kbd>BAASX</kbd></a>
  <a href="#-report-a-bug"><kbd>Report a bug</kbd></a>
  <a href="#-contributing"><kbd>Contribute</kbd></a>
</p>

</div>

---

**BAAS Tauri** is the graphical client for [Blue Archive Auto Script](https://github.com/pur1fying/blue_archive_auto_script). Manage your routine on desktop or Android, or connect to your own service from a browser. The backend connects to your device, reads the game screen and runs tasks.

## 🚀 Get started

<div align="center">

[![Download](https://img.shields.io/badge/Download-BAAS%20Tauri-13b7ad?style=for-the-badge&color=13b7ad&labelColor=163e40&logo=github&logoColor=white)](https://github.com/Kiramei/baas-tauri/releases/latest)
[![Install guide](https://img.shields.io/badge/Read-Install%20guide-13b7ad?style=for-the-badge&color=13b7ad&labelColor=163e40&logo=gitbook&logoColor=white)](https://baas.wiki/docs/en/guide/install/)

![Windows](https://img.shields.io/badge/Windows-1871bd?style=flat-square)
![macOS](https://img.shields.io/badge/macOS-24292f?style=flat-square&logo=apple&logoColor=white)
![Linux](https://img.shields.io/badge/Linux-FCC624?style=flat-square&logo=linux&logoColor=black)
![Android](https://img.shields.io/badge/Android-3DDC84?style=flat-square&logo=android&logoColor=black)

</div>

1. **Install the client.** On desktop, pick a writable folder in the setup wizard and let it prepare the backend and OCR resources. On a phone, start with the [Android guide](https://baas.wiki/docs/en/guide/android/).
2. **Create a profile.** Choose a game server and connect your emulator or phone. Check the preview on Home to make sure you have the right device and account.
3. **Try one task.** Enable a simple task such as collecting mail in Scheduler. Start the schedule from Home and check the logs and next run time before adding more tasks.

> [!TIP]
> Want to explore without a game device? Run `npx baasx-cli --demo` with Node.js 20.3+ to try the [BAASX workbench](baasx/README.md) with sample data. Demo mode never connects to the game.

<details>
<summary><b>📦 Which file should I download?</b></summary>

The [download panel](https://baas.wiki/docs/en/guide/install/#download) lists the latest packages. Match your OS and processor to one file below. You can skip the signature files for a first install.

| Platform | Filename ending |
| --- | --- |
| Windows | `x64-setup.exe` or `arm64-setup.exe`. Choose the matching `_portable.exe` for a portable installation. |
| macOS | `aarch64.dmg` for Apple Silicon or `x64.dmg` for Intel |
| Debian · Ubuntu | `amd64.deb` or `arm64.deb` |
| Fedora · RHEL | `x86_64.rpm` or `aarch64.rpm` |
| Linux AppImage | `x86_64.AppImage` or `aarch64.AppImage`. Make the file executable before launching it. |
| Android | `android_arm64-v8a.apk` for devices that support ARM64 |

</details>

<details>
<summary><b>📱 Run directly on Android</b></summary>

1. Install the APK. Stay online during the first launch while BAAS downloads the backend and verifies the models.
2. Install and start [Shizuku](https://shizuku.rikka.app/), then return to BAAS and grant access. Repeat the action that prompted the permission request.
3. Launch the background game and check the preview. Native capture requires Android 8.0 or later and support for privileged displays.

[Setup](https://baas.wiki/docs/en/android/install/) · [Shizuku permissions](https://baas.wiki/docs/en/android/shizuku/) · [Device compatibility](https://baas.wiki/docs/en/android/compatibility/)

</details>

<details>
<summary><b>🖥️ Connect from a browser or terminal</b></summary>

**WebUI** lets you manage an always-on host from a browser. The host needs access to the game device. Run this from the repository root, open `http://127.0.0.1:8191` and set a login key.

```sh
docker compose -f scripts/docker/docker-compose.yml up -d
```

Back up `scripts/docker/app/` before updating the container. See [WebUI and Docker](https://baas.wiki/docs/en/guide/webui/) for image sources, sign-in and deployment options.

**BAASX** can manage a local installation or connect to an existing service. Clients on the same backend share profiles. The terminal keeps its own connection preferences.

```sh
npm install -g baasx-cli
baasx --demo --lang en
baasx --demo --json status
```

[Keyboard shortcuts](https://baas.wiki/docs/en/baasx/workbench/) · [CLI reference](https://baas.wiki/docs/en/baasx/cli/) · [Command packs](https://baas.wiki/docs/en/baasx/command-packs/)

</details>

<details>
<summary><b>🗂️ Migrate from the legacy client or copy a profile</b></summary>

If your previous client supports migration, export its settings first and follow the prompts during initial setup. You can also export a profile as a ZIP from its menu and import it when creating a profile.

After copying a profile, check the device serial, emulator instance and notification settings. The copy inherits task settings. It still points to the same emulator until you select another one. See [Profiles](https://baas.wiki/docs/en/features/profile/).

</details>

## 🎯 Features

<p align="center">
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/public/media/desktop/en/scheduler-list.webp">
  <img src="docs/public/media/desktop/en/dark/scheduler-list.webp" alt="Task switches, priority and next run times for the selected profile" width="94%">
</picture>
<br><sub>Scheduler · Each profile has its own tasks and run times</sub>
</p>

| | Workspace | What you can do |
| :-: | --- | --- |
| 🗂️ | **[Profiles](https://baas.wiki/docs/en/features/profile/)** | Keep separate routines for different servers and devices. Copy a profile or import a ZIP. |
| 🗓️ | **[Scheduling](https://baas.wiki/docs/en/guide/scheduler/)** | Sort by priority or next run. Set intervals, daily resets and task dependencies. |
| 📺 | **[Home and logs](https://baas.wiki/docs/en/features/home-runtime/)** | Follow the current task, queue, screen and live logs. Export a run for troubleshooting. |
| ☕ | **[Café](https://baas.wiki/docs/en/features/cafe/)** | Choose whom to invite and prioritize for interactions, and schedule earnings collection. |
| ⚡ | **[Sweeps](https://baas.wiki/docs/en/features/sweeps/)** | Plan stamina by stage and run count for normal, hard and event missions. |
| 🛒 | **[Shop](https://baas.wiki/docs/en/features/shop/)** | Review normal and tactical challenge shop selections. A catalog change pauses purchases until you confirm the list. |
| 🧩 | **[Plugins](https://baas.wiki/docs/en/features/plugins/)** | Open the equipment planner, stage automation, AP hoarding and board search tools. |
| 🔄 | **[Updates](https://baas.wiki/docs/en/features/update/)** | Check app and script versions separately and follow update progress in Preferences. |

> [!NOTE]
> Switching profiles leaves the previous schedule running. To stop it, return to that profile and select **Stop** on Home.

## 🖼️ Screenshots

<table>
<tr>
<td width="50%" align="center">
  <b>Task workflow</b><br><sub>Link tasks in execution order</sub><br><br>
  <picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/public/media/desktop/en/scheduler-workflow.webp">
  <img src="docs/public/media/desktop/en/dark/scheduler-workflow.webp" alt="Link tasks in execution order" width="100%">
</picture>
</td>
<td width="50%" align="center">
  <b>Café</b><br><sub>Choose whom to invite for this profile</sub><br><br>
  <picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/public/media/desktop/en/config-cafe.webp">
  <img src="docs/public/media/desktop/en/dark/config-cafe.webp" alt="Choose whom to invite for this profile" width="100%">
</picture>
</td>
</tr>
<tr>
<td width="50%" align="center">
  <b>Runtime</b><br><sub>Check the backend and connection method</sub><br><br>
  <picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/public/media/desktop/en/settings-runtime.webp">
  <img src="docs/public/media/desktop/en/dark/settings-runtime.webp" alt="Check the backend and connection method" width="100%">
</picture>
</td>
<td width="50%" align="center">
  <b>Updates</b><br><sub>Manage client and script updates separately</sub><br><br>
  <picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/public/media/desktop/en/settings-updates.webp">
  <img src="docs/public/media/desktop/en/dark/settings-updates.webp" alt="Manage client and script updates separately" width="100%">
</picture>
</td>
</tr>
</table>

Explore more · [Lessons](https://baas.wiki/docs/en/features/lesson/) · [Crafting](https://baas.wiki/docs/en/features/crafting/) · [Teams](https://baas.wiki/docs/en/features/team/) · [Notifications](https://baas.wiki/docs/en/reference/telegram-push-guide/) · [Release history](https://baas.wiki/docs/en/reference/release-history/)

## 💡 FAQ

<details>
<summary><b>Why is a task waiting after I connect?</b></summary>

Check the running task and queue on Home. In Scheduler, check the task switch, next run time and prerequisites. The next run time is the earliest a task can start. It may still need to wait for earlier tasks.

</details>

<details>
<summary><b>Why did the shop skip a purchase after a game update?</b></summary>

The two shops track their catalogs separately. Open [Shop settings](https://baas.wiki/docs/en/features/shop/), check each selected item by name and confirm the list. New items start unchecked.

</details>

<details>
<summary><b>Where do I find logs if setup stalls?</b></summary>

Expand the current step and note the first error and its timestamp. On Android you can view the startup log full screen and copy it. On desktop, open the system logs in Preferences. A timestamp such as `+00:01:05.008` means 1 minute, 5 seconds and 8 milliseconds since launch.

</details>

<details>
<summary><b>How do app, backend and terminal updates differ?</b></summary>

Check the client and scripts separately in Preferences → Updates. The Android APK includes the Python interpreter. The backend supplies scripts and Android adapters. Run `baasx self update` for the terminal and `baasx update` for its managed backend. For WebUI in Docker, pull a new image.

</details>

## 🐞 Report a bug

Check [troubleshooting](https://baas.wiki/docs/en/reference/troubleshooting/) and [open issues](https://github.com/Kiramei/baas-tauri/issues) first. Include these details so a maintainer can reproduce the problem.

- [ ] App and script versions, OS, game server and device or emulator version.
- [ ] Starting state, steps, expected result, what happened and when.
- [ ] Logs from that run. For recognition issues, include an original screenshot and, if useful, a recording.

> [!IMPORTANT]
> Before posting, hide account identifiers and remove login keys, cookies and notification tokens.

[Client bug](https://github.com/Kiramei/baas-tauri/issues/new?template=1-bug.yml) · [Feature request](https://github.com/Kiramei/baas-tauri/issues/new?template=2-feature.yml) · [Docs correction](https://github.com/Kiramei/baas-tauri/issues/new?template=3-docs.yml) · [Recognition and execution](https://github.com/pur1fying/blue_archive_auto_script/issues)

## 🤝 Contributing

Target [dev](https://github.com/Kiramei/baas-tauri/tree/dev) for client, BAASX and documentation pull requests. [main](https://github.com/Kiramei/baas-tauri/tree/main) publishes releases and the live docs. Submit game recognition and task logic to the [backend repository](https://github.com/pur1fying/blue_archive_auto_script).

<details>
<summary><b>🛠️ Run and build from source</b></summary>

Install Bun, Node.js, Rust and the Tauri 2 prerequisites for your platform. Run these commands from the repository root. A live BAAS backend is required for full integration testing.

```sh
bun install --frozen-lockfile
bun run tauri dev
```

| Command | Purpose |
| --- | --- |
| `bun run tauri build` | Build the desktop application |
| `bun run dev:tauri` | Start just the Tauri frontend |
| `bun run dev:webui` | Run the WebUI development server |
| `bun run build:webui` | Build the WebUI |
| `bun run tauri:android:dev` | Run an Android development build |
| `bun run baasx --demo` | Open the terminal with sample data |
| `bun run baasx:test` | Test the terminal and the shared service client |
| `bun run lint` | Run ESLint and localization checks |

[Development guide](https://baas.wiki/docs/en/reference/development/) · [Client architecture](https://baas.wiki/docs/en/reference/client-architecture/) · [BAASX](baasx/README.md)

</details>

<details>
<summary><b>📂 Repository layout and Android runtime</b></summary>

```text
baas-tauri/
├── src/                      React client and WebUI
├── src-tauri/                Tauri windows, commands and packaging
├── crates/baas-android/      Native Android bridge
├── baasx/                    Terminal, CLI and runtime management
├── baasx/packages/baas-client/  Shared service client
├── public/locales/           Interface translations
└── docs/                     Documentation and app release notes
```

The upstream [service/android](https://github.com/pur1fying/blue_archive_auto_script/tree/master/service/android) directory contains the Python adapters and their tests.

[App release notes](docs/release-notes/) · [BAASX](baasx/docs/release-notes/)

</details>

<details>
<summary><b>📚 Preview the documentation</b></summary>

```sh
cd docs
bun install --frozen-lockfile
bun run dev
```

Open `http://localhost:3000/docs/en/` or `http://localhost:3000/docs/zh/`. Font builds require Python, fonttools and brotli. See the [docs README](docs/README.md) for checks and deployment.

</details>

<details>
<summary><b>🍎 Debug the desktop app on macOS</b></summary>

Use `bun run tauri dev` to launch the desktop window. macOS supports shared memory and WebSocket connections. To build and open a local debug bundle, run these commands from the repository root.

```sh
bun run tauri build --debug --bundles app --no-sign --config '{"bundle":{"createUpdaterArtifacts":false}}'
open 'target/debug/bundle/macos/BAAS Tauri.app'
```

For Android devices, check the serial with `adb devices -l`. See the [USB and ADB guide](https://baas.wiki/docs/en/reference/usb-android-adb/).

</details>

## 💬 Community

[中文文档](https://baas.wiki/docs/zh/) · [English documentation](https://baas.wiki/docs/en/) · [Ask a question](https://github.com/Kiramei/baas-tauri/issues/new?template=4-question.yml) · [Community guidelines](https://baas.wiki/docs/en/reference/community/)

QQ groups · `658302636` and `1027430247` for general discussion · `1029563121` for Total Assault

## 💖 Contributors and credits

Thank you to everyone who contributes code, translations, tests and bug reports.

<p align="center">
  <a href="https://github.com/Kiramei"><img src="https://avatars.githubusercontent.com/u/54705837?s=112&amp;v=4" alt="Kiramei" width="56" height="56"></a>&nbsp;&nbsp;<a href="https://github.com/pur1fying"><img src="https://avatars.githubusercontent.com/u/139786997?s=112&amp;v=4" alt="pur1fying" width="56" height="56"></a>&nbsp;&nbsp;<a href="https://github.com/saki3525"><img src="https://avatars.githubusercontent.com/u/47911458?s=112&amp;v=4" alt="saki3525" width="56" height="56"></a>
</p>

<p align="center">
  <a href="https://github.com/Kiramei">Kiramei</a> · <a href="https://github.com/pur1fying">pur1fying</a> · <a href="https://github.com/saki3525">saki3525</a>
</p>

<p align="center">
  <a href="https://github.com/Kiramei/baas-tauri/graphs/contributors">All client contributors</a> ·
  <a href="https://baas.wiki/docs/en/reference/credits/">BAAS project credits</a> ·
  <a href="https://github.com/pur1fying/blue_archive_auto_script/graphs/contributors">Backend contributors</a>
</p>

---

<div align="center">
  <sub><a href="LICENSE">GPL-3.0-only</a> · <a href="PRIVACY.md">Privacy policy</a> · <a href="docs/assets/baas-tauri.svg">Banner artwork</a></sub>
</div>
