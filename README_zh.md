<div align="center">

<img src="docs/public/baas-icon.webp" alt="BAAS Tauri" width="112" />

# BAAS Tauri

**《碧蓝档案》跨平台多配置档客户端**<br>
在 Windows、macOS、Linux 和 Android 上安排每日任务，查看运行日志，随时切换配置档。

[![GitHub stars](https://img.shields.io/github/stars/Kiramei/baas-tauri?style=for-the-badge&labelColor=1b2a3a&color=4aa8ff&logo=github)](https://github.com/Kiramei/baas-tauri/stargazers)
[![Release](https://img.shields.io/github/v/release/Kiramei/baas-tauri?style=for-the-badge&labelColor=1b2a3a&color=4aa8ff&filter=0.*)](https://github.com/Kiramei/baas-tauri/releases/latest)
[![BAASX](https://img.shields.io/npm/v/baasx-cli?style=for-the-badge&labelColor=1b2a3a&color=4aa8ff&label=baasx)](https://www.npmjs.com/package/baasx-cli)
[![License](https://img.shields.io/badge/license-GPL--3.0--only-4aa8ff?style=for-the-badge&labelColor=1b2a3a&color=4aa8ff)](LICENSE)

<p><a href="README.md"><kbd>English</kbd></a> <kbd><b>简体中文</b></kbd></p>
<p><a href="https://github.com/Kiramei/baas-tauri/releases/latest"><kbd>下载客户端</kbd></a> · <a href="https://baas.wiki/docs/zh/"><kbd>使用指南</kbd></a> · <a href="baasx/README_zh.md"><kbd>BAASX</kbd></a> · <a href="https://github.com/pur1fying/blue_archive_auto_script"><kbd>脚本后端</kbd></a> · <a href="PRIVACY_zh.md"><kbd>隐私政策</kbd></a></p>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/public/media/desktop/zh/scheduler-list.webp" />
  <img src="docs/public/media/desktop/zh/dark/scheduler-list.webp" alt="按配置档查看每日任务与下次运行时间" width="100%" />
</picture>

</div>

## 选择使用方式

三种客户端都连接 [Blue Archive Auto Script](https://github.com/pur1fying/blue_archive_auto_script)，由后端连接设备、识别画面并执行任务。

| 使用场景 | 从这里开始 |
| --- | --- |
| 电脑或安卓设备上管理日常任务 | [BAAS Tauri](https://github.com/Kiramei/baas-tauri/releases/latest) · [Android](https://baas.wiki/docs/zh/guide/android/) |
| 在终端里管理任务和日志 | [BAASX](baasx/README_zh.md) · `npx baasx-cli --demo` |
| 用浏览器连接已部署的服务 | [WebUI & Docker](https://baas.wiki/docs/zh/guide/webui/) |

## 🧭 它负责什么

| 区域        | 能做什么                                                                                                     |
| ----------- | ------------------------------------------------------------------------------------------------------------ |
| 🗂️ 配置档   | 隔离账号、区服、模拟器实例和任务策略。                                                                       |
| ▶️ 主页     | 启动/停止调度，查看执行中任务、下一个任务、队列、日志、资产和远程画面。                                      |
| 🗓️ 调度     | 启用任务、编辑下次执行时间、搜索、排序、设置间隔、每日重置、前置任务和后置任务。                             |
| 🧩 功能配置 | 配置服务器、模拟器、脚本、推图、扫荡、编队、咖啡厅、日程、商店、制造、战斗、维护和推送。                     |
| 🎛️ 偏好     | 调整主题、语言、背景图、UI 缩放、远程解码器、安全流、低性能模式、更新通道、更新源、MirrorC CDK 和 SHA 测试。 |
| 📚 文档     | 通过标题栏“帮助 → 文档”，使用系统默认浏览器打开文档站。                                                      |

## 🖼️ 截图

| 调度工作流                                                                                   | 功能配置                                                                              |
| -------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| <img src="docs/public/media/desktop/zh/dark/scheduler-workflow.webp" alt="任务依赖工作流" /> | <img src="docs/public/media/desktop/zh/dark/config-cafe.webp" alt="咖啡厅功能配置" /> |

| 运行与连接                                                                                 | 设置与更新                                                                           |
| ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------ |
| <img src="docs/public/media/desktop/zh/dark/settings-runtime.webp" alt="运行与连接设置" /> | <img src="docs/public/media/desktop/zh/dark/settings-updates.webp" alt="更新设置" /> |

## 📥 下载

安装包发布在 [GitHub Releases](https://github.com/Kiramei/baas-tauri/releases)。下载最新版时，请按你的操作系统和 CPU 架构选择对应文件。

| 系统                        | 安装包                                        |
| --------------------------- | --------------------------------------------- |
| Windows x64                 | `BAAS.Tauri_*_x64-setup.exe`                  |
| Windows ARM64               | `BAAS.Tauri_*_arm64-setup.exe`                |
| macOS Apple Silicon         | `BAAS.Tauri_*_aarch64.dmg`                    |
| macOS Intel                 | `BAAS.Tauri_*_x64.dmg`                        |
| Linux Debian/Ubuntu         | `BAAS.Tauri_*_amd64.deb` 或 `*_arm64.deb`     |
| Linux Fedora/RHEL           | `BAAS.Tauri_*_x86_64.rpm` 或 `*_aarch64.rpm`  |
| Linux x64 / ARM64 AppImage | `BAAS.Tauri_*_x86_64.AppImage` / `*_aarch64.AppImage` |
| Android ARM64 | `BAAS.Tauri_*_android_arm64-v8a.apk` |

文档站中也提供动态下载面板，会读取最新 GitHub Release 并展示可直接下载的安装包。

## 📚 文档站

[中文文档](https://baas.wiki/docs/zh/) · [English documentation](https://baas.wiki/docs/en/)

文档站源码位于 [`docs/`](docs/)，使用 Fumadocs 和 Next.js。本地预览：

```bash
cd docs
bun install --frozen-lockfile
bun run dev
```

本地路由：

| 语言    | 地址                             |
| ------- | -------------------------------- |
| 中文    | `http://localhost:3000/docs/zh/` |
| English | `http://localhost:3000/docs/en/` |

`bun run build` 将静态站点导出到 `docs/out`，字体子集构建需要 Python、
`fonttools` 和 `brotli`。GitHub Pages 从 `main` 发布。
构建与校验命令见 [`docs/README.md`](docs/README.md)。

自建部署可在构建时设置 `VITE_BAAS_DOCS_URL`；旧的 `VITE_BAAS_WIKI_URL` 仍作为回退配置保留。

## 🛠️ 开发

### BAASX

`baasx/` 包含 `baasx` 自动化终端，直接连接 BAAS 后端 Service，无需启动桌面端。支持配置档、任务与调度编辑、类型化配置、实时日志、本地环境安装与更新，以及独立指令包。安装后的命令名为 `baasx`，npm 包名为 `baasx-cli`，源码位于 `baasx/`。

```bash
bun install --frozen-lockfile
bun run baasx --demo       # 无后端体验终端
bun run baasx --help
bun run baasx:build        # Bun 可执行包
bun run baasx:binary       # 本机独立可执行程序
```

本机程序需要保留同目录的 `runtime/`。新版组件为 `runtime/baasx-runtime`，启动器也兼容旧的 `runtime/baas-cli-runtime` 名称。连接服务、配置编辑、自定义指令包和打包方式见 [baasx 中文说明](baasx/README_zh.md)（[English](baasx/README.md)）。共用协议位于 `baasx/packages/baas-client`，BAASX 配置和指令集独立于桌面端。

前置条件：

- Bun 1.3 或更高版本。
- 与当前 Vite 和 Next.js 工具链兼容的 Node.js。
- Rust 工具链和 Tauri 2 前置依赖。
- 完整运行交互需要 BAAS 后端服务。

```bash
bun install --frozen-lockfile
bun run tauri dev
bun run tauri build
```

| 命令                  | 作用                       |
| --------------------- | -------------------------- |
| `bun run tauri dev`   | 启动完整桌面应用。         |
| `bun run tauri build` | 构建完整桌面应用。         |
| `bun run dev:webui`   | 启动 WebUI 开发服务器。    |
| `bun run build:webui` | 构建 WebUI。               |
| `bun run dev:tauri`   | 以 Tauri 模式启动前端。    |
| `bun run build:tauri` | 构建 Tauri 模式前端资源。  |
| `bun run lint`        | 执行 ESLint 和 i18n 检查。 |
| `bun run i18n:check`  | 检查多语言键一致性。       |

### macOS 本地启动

```bash
bun install --frozen-lockfile
bun run tauri dev
```

`dev:tauri` 只启动前端；`tauri dev` 才启动完整桌面应用。macOS 支持共享内存
和 WebSocket，安装页不提供命名管道；已有的 WebSocket 选择会保留。
Apple Silicon 的托管 Python
明确选择 ARM64；旧的 `3.9.0` 配置使用同系列的可用 ARM64 补丁版本，
Intel Mac 继续选择 x86_64。

生成可以直接打开的本地调试应用（不要求发布签名密钥）：

```bash
bun run tauri build --debug --bundles app --no-sign --config '{"bundle":{"createUpdaterArtifacts":false}}'
open 'target/debug/bundle/macos/BAAS Tauri.app'
```

首次运行需要安装 BAAS 后端和 OCR 资源，之后复用安装目录内的 `.venv`。
连接 Android 手机或模拟器还需要 ADB，可通过
`brew install --cask android-platform-tools` 安装，并用 `adb devices -l` 检查连接。
桌面启动日志位于 `~/Library/Logs/io.github.kiramei.baas-tauri/baas-tauri.jsonl`，
后端日志位于安装目录的 `config/logs/baas-service.jsonl`。

## 🧱 项目结构

```text
baas-tauri/
├─ src/                    # React 客户端
├─ src-tauri/              # Tauri 2 Rust 外壳、命令、窗口和权限
├─ crates/                 # Android 桥接、更新器等 Rust 组件
├─ baasx/                  # 终端工作台与共享服务客户端
├─ public/locales/         # 应用 UI 多语言文件
├─ docs/                   # Fumadocs 文档站
└─ .github/workflows/      # 发布和文档部署工作流
```

## 分支与 Android

| 分支 | 用途 |
| --- | --- |
| [`main`](https://github.com/Kiramei/baas-tauri/tree/main) | 发版与线上文档。 |
| [`dev`](https://github.com/Kiramei/baas-tauri/tree/dev) | 桌面端、Android、WebUI、BAASX 和文档开发。 |

Android 客户端通过 Shizuku 截图和输入。原生桥接由 `crates/baas-android` 维护，Python 运行时代码由[后端](https://github.com/pur1fying/blue_archive_auto_script/tree/master/service/android/backend)提供。请先更新脚本，再按指南配置权限。

[Android 使用指南](https://baas.wiki/docs/zh/guide/android/)与
[故障排查](https://baas.wiki/docs/zh/reference/troubleshooting/)。

共用[插件工作区](https://baas.wiki/docs/zh/features/plugins/)提供囤体、自动推图、
装备规划、搜索棋盘计算器和按配置档编辑主页的工具。浏览器部署与登录 Key 管理见
[WebUI 与 Docker](https://baas.wiki/docs/zh/guide/webui/)。

## 许可证

本项目使用 GPL-3.0-only 协议。详见 [LICENSE](LICENSE)。
