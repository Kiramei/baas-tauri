<div align="center">

<h1><img src="docs/public/baas-tauri.webp" width="100%" alt="BAAS Tauri · Blue Archive Auto Script"></h1>

**给《蔚蓝档案》的每个账号，安排一份自己的日程。**<br>
按配置档切换区服和模拟器，编排任务，在同一页查看设备画面与实时日志。

[![GitHub Stars](https://img.shields.io/github/stars/Kiramei/baas-tauri?style=for-the-badge&color=13b7ad&labelColor=163e40&logo=github&logoColor=white)](https://github.com/Kiramei/baas-tauri/stargazers)
[![Release](https://img.shields.io/github/v/release/Kiramei/baas-tauri?style=for-the-badge&color=13b7ad&filter=0.*&label=app&labelColor=163e40)](https://github.com/Kiramei/baas-tauri/releases/latest)
[![BAASX](https://img.shields.io/npm/v/baasx-cli?style=for-the-badge&color=13b7ad&label=baasx&labelColor=163e40&logo=npm&logoColor=white)](https://www.npmjs.com/package/baasx-cli)
[![License](https://img.shields.io/badge/license-GPL--3.0--only-13b7ad?style=for-the-badge&color=13b7ad&labelColor=163e40)](LICENSE)

<p>
  <a href="README.md"><kbd>English</kbd></a>
  <kbd><b>简体中文</b></kbd>
</p>

<p>
  <a href="#-快速开始"><kbd>下载与安装</kbd></a>
  <a href="#-功能一览"><kbd>功能一览</kbd></a>
  <a href="https://baas.wiki/docs/zh/"><kbd>使用手册</kbd></a>
  <a href="baasx/README_zh.md"><kbd>BAASX</kbd></a>
  <a href="#-问题反馈"><kbd>问题反馈</kbd></a>
  <a href="#-参与开发"><kbd>参与开发</kbd></a>
</p>

</div>

---

**BAAS Tauri** 是 [Blue Archive Auto Script](https://github.com/pur1fying/blue_archive_auto_script) 的图形客户端。你可以在电脑或 Android 设备上管理日常任务，也可以用浏览器连接自己的服务。后端负责连接设备、识别游戏画面和执行任务。

## 🚀 快速开始

<div align="center">

[![下载客户端](https://img.shields.io/badge/%E4%B8%8B%E8%BD%BD-BAAS%20Tauri-13b7ad?style=for-the-badge&color=13b7ad&labelColor=163e40&logo=github&logoColor=white)](https://github.com/Kiramei/baas-tauri/releases/latest)
[![安装指南](https://img.shields.io/badge/%E9%98%85%E8%AF%BB-%E5%AE%89%E8%A3%85%E6%8C%87%E5%8D%97-13b7ad?style=for-the-badge&color=13b7ad&labelColor=163e40&logo=gitbook&logoColor=white)](https://baas.wiki/docs/zh/guide/install/)

![Windows](https://img.shields.io/badge/Windows-1871bd?style=flat-square)
![macOS](https://img.shields.io/badge/macOS-24292f?style=flat-square&logo=apple&logoColor=white)
![Linux](https://img.shields.io/badge/Linux-FCC624?style=flat-square&logo=linux&logoColor=black)
![Android](https://img.shields.io/badge/Android-3DDC84?style=flat-square&logo=android&logoColor=black)

</div>

1. **安装客户端**。在电脑上打开安装向导，选择可写的目录，等后端和 OCR 资源准备完成。手机用户请先看 [Android 使用指南](https://baas.wiki/docs/zh/guide/android/)。
2. **新建配置档**。选择区服，绑定模拟器或手机。打开主页预览，确认显示的是目标账号的游戏画面。
3. **跑一次日常**。在调度页先启用一项简单任务，例如领取邮件。回到主页启动调度，检查日志和下次执行时间，再加入其他任务。

> [!TIP]
> 还没准备好游戏设备？在装有 Node.js 20.3+ 的终端运行 `npx baasx-cli --demo`，就能用示例配置体验 [BAASX 工作台](baasx/README_zh.md)。演示模式不会连接游戏。

<details>
<summary><b>📦 安装包这么多，该下载哪个？</b></summary>

[下载面板](https://baas.wiki/docs/zh/guide/install/#download)会列出最新版本。按系统和处理器选一项，首次安装无需下载签名文件。

| 平台 | 安装包文件名末尾 |
| --- | --- |
| Windows | `x64-setup.exe` 或 `arm64-setup.exe`，便携版选对应架构的 `_portable.exe` |
| macOS | Apple Silicon 选 `aarch64.dmg`，Intel 选 `x64.dmg` |
| Debian · Ubuntu | `amd64.deb` 或 `arm64.deb` |
| Fedora · RHEL | `x86_64.rpm` 或 `aarch64.rpm` |
| Linux AppImage | `x86_64.AppImage` 或 `aarch64.AppImage`，运行前授予执行权限 |
| Android | `android_arm64-v8a.apk`，先确认设备支持 ARM64 |

</details>

<details>
<summary><b>📱 直接在 Android 上运行</b></summary>

1. 安装 APK，首次启动时保持联网，按提示下载后端并等待模型校验完成。
2. 单独安装并启动 [Shizuku](https://shizuku.rikka.app/download/)，回到 BAAS 允许访问。授权成功后，再次点按刚才的启动按钮。
3. 打开后台游戏并检查预览。原生采集需要 Android 8.0 或更高版本，设备还需支持特权显示。

[安装与准备](https://baas.wiki/docs/zh/android/install/) · [授权排查](https://baas.wiki/docs/zh/android/shizuku/) · [设备兼容性](https://baas.wiki/docs/zh/android/compatibility/)

</details>

<details>
<summary><b>🖥️ 在浏览器中使用 WebUI，或在终端中使用 BAASX</b></summary>

**WebUI** 适合从浏览器管理一台常开主机。主机需要能连接游戏设备。在仓库根目录启动服务后，打开 `http://127.0.0.1:8191`，按提示设置登录 Key。

```sh
docker compose -f scripts/docker/docker-compose.yml up -d
```

更新容器前备份 `scripts/docker/app/`。其他镜像来源、登录和部署方式见 [WebUI 与 Docker](https://baas.wiki/docs/zh/guide/webui/)。

**BAASX** 可独立安装本地环境或连接已有服务。多个客户端连接同一后端时，共用该服务的配置档。终端的连接偏好单独保存。

```sh
npm install -g baasx-cli
baasx --demo --lang zh
baasx --demo --json status
```

[工作台快捷键](https://baas.wiki/docs/zh/baasx/workbench/) · [脚本命令](https://baas.wiki/docs/zh/baasx/cli/) · [命令包](https://baas.wiki/docs/zh/baasx/command-packs/)

</details>

<details>
<summary><b>🗂️ 从旧版迁移或为另一台模拟器复制配置</b></summary>

支持迁移的旧版客户端可以先导出设置。首次启动 BAAS Tauri 时按提示迁移。已有配置档也可以从配置档菜单导出 ZIP，在新建配置档时导入。

复制配置档后请核对设备序列号、模拟器实例和推送设置。复制操作会带入已有任务设置，但不会创建新的模拟器实例。详见[配置档管理](https://baas.wiki/docs/zh/features/profile/)。

</details>

## 🎯 功能一览

<p align="center">
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/public/media/desktop/zh/scheduler-list.webp">
  <img src="docs/public/media/desktop/zh/dark/scheduler-list.webp" alt="选中配置档的任务开关、优先级和下次执行时间" width="94%">
</picture>
<br><sub>调度列表 · 每个配置档有自己的任务开关和执行时间</sub>
</p>

| | 工作区 | 可以做什么 |
| :-: | --- | --- |
| 🗂️ | **[配置档](https://baas.wiki/docs/zh/features/profile/)** | 为不同区服和设备保存各自的任务清单，复制配置或导入 ZIP。 |
| 🗓️ | **[调度与工作流](https://baas.wiki/docs/zh/guide/scheduler/)** | 按优先级或下次执行时间排序，设置间隔、每日重置和前后置任务。 |
| 📺 | **[主页与日志](https://baas.wiki/docs/zh/features/home-runtime/)** | 查看当前任务、等待队列、设备画面和实时日志，导出本次运行记录。 |
| ☕ | **[咖啡厅](https://baas.wiki/docs/zh/features/cafe/)** | 设置邀请对象和摸头偏好，安排收益领取。 |
| ⚡ | **[扫荡](https://baas.wiki/docs/zh/features/sweeps/)** | 按关卡与次数安排体力，分别设置普通、困难和活动任务。 |
| 🛒 | **[商店](https://baas.wiki/docs/zh/features/shop/)** | 核对普通商店和竞技场商店清单。目录变化时保留旧选择，等你确认后再购买。 |
| 🧩 | **[插件工作区](https://baas.wiki/docs/zh/features/plugins/)** | 打开装备规划、自动推图、囤体和搜索棋盘计算器。 |
| 🔄 | **[更新](https://baas.wiki/docs/zh/features/update/)** | 在偏好中分别检查客户端和脚本版本，查看来源和更新进度。 |

> [!NOTE]
> 切换配置档不会停止原来正在运行的调度。要让某个账号停下来，请回到对应配置档，在主页点「停止」。

## 🖼️ 界面预览

<table>
<tr>
<td width="50%" align="center">
  <b>任务工作流</b><br><sub>连接前置与后置任务</sub><br><br>
  <picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/public/media/desktop/zh/scheduler-workflow.webp">
  <img src="docs/public/media/desktop/zh/dark/scheduler-workflow.webp" alt="连接前置与后置任务" width="100%">
</picture>
</td>
<td width="50%" align="center">
  <b>咖啡厅</b><br><sub>为当前配置档安排邀请</sub><br><br>
  <picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/public/media/desktop/zh/config-cafe.webp">
  <img src="docs/public/media/desktop/zh/dark/config-cafe.webp" alt="为当前配置档安排邀请" width="100%">
</picture>
</td>
</tr>
<tr>
<td width="50%" align="center">
  <b>运行与连接</b><br><sub>检查后端与连接方式</sub><br><br>
  <picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/public/media/desktop/zh/settings-runtime.webp">
  <img src="docs/public/media/desktop/zh/dark/settings-runtime.webp" alt="检查后端与连接方式" width="100%">
</picture>
</td>
<td width="50%" align="center">
  <b>更新</b><br><sub>分别管理应用与脚本更新</sub><br><br>
  <picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/public/media/desktop/zh/settings-updates.webp">
  <img src="docs/public/media/desktop/zh/dark/settings-updates.webp" alt="分别管理应用与脚本更新" width="100%">
</picture>
</td>
</tr>
</table>

继续了解 · [日程](https://baas.wiki/docs/zh/features/lesson/) · [制造](https://baas.wiki/docs/zh/features/crafting/) · [编队](https://baas.wiki/docs/zh/features/team/) · [推送通知](https://baas.wiki/docs/zh/reference/telegram-push-guide/) · [版本历史](https://baas.wiki/docs/zh/reference/release-history/)

## 💡 常见问题

<details>
<summary><b>游戏连上了，为什么任务还没开始？</b></summary>

先看主页上正在运行的任务和等待队列，再到调度页核对开关、下次执行时间和前置任务。下次执行时间是任务最早可以开始的时间。前面的任务没有完成时，它仍会等待。

</details>

<details>
<summary><b>游戏更新后，商店任务为什么跳过购买？</b></summary>

普通商店和竞技场商店会分别记录商品目录。游戏更新后，请打开[商店配置](https://baas.wiki/docs/zh/features/shop/)，按商品名称核对清单，再确认。新增商品默认不会勾选。

</details>

<details>
<summary><b>启动卡在准备页，在哪里看日志？</b></summary>

展开当前步骤，记录最先出错的阶段和时间。Android 可以全屏查看并复制启动日志。桌面端进入偏好的系统日志区域查看启动记录。日志中的 `+00:01:05.008` 表示距本次启动过去了 1 分 5 秒 8 毫秒。

</details>

<details>
<summary><b>客户端、脚本和 BAASX 需要分别更新吗？</b></summary>

在「偏好 → 更新」中分别检查客户端和脚本。Android 的 APK 内含 Python 解释器，脚本和 Android 适配代码随后端提供。BAASX 使用 `baasx self update` 更新终端，使用 `baasx update` 更新托管的本地后端。容器用户更新 WebUI 时需要拉取新镜像。

</details>

## 🐞 问题反馈

先查看[故障排查](https://baas.wiki/docs/zh/reference/troubleshooting/)和[已有问题](https://github.com/Kiramei/baas-tauri/issues)。提交时附上以下信息，方便维护者复现。

- [ ] 客户端与脚本版本、操作系统、区服、设备型号或模拟器版本。
- [ ] 从哪一步开始、预期看到什么、实际停在哪里，以及发生时间。
- [ ] 对应那次运行的日志。画面识别问题请附原始截图，必要时补充录屏。

> [!IMPORTANT]
> 公开上传前，请遮挡账号标识，移除登录 Key、Cookie、推送令牌等敏感内容。

[客户端问题](https://github.com/Kiramei/baas-tauri/issues/new?template=1-bug.yml) · [功能建议](https://github.com/Kiramei/baas-tauri/issues/new?template=2-feature.yml) · [文档纠错](https://github.com/Kiramei/baas-tauri/issues/new?template=3-docs.yml) · [脚本识别与执行](https://github.com/pur1fying/blue_archive_auto_script/issues)

## 🤝 参与开发

客户端、BAASX 和文档的 PR 请提交到 [dev](https://github.com/Kiramei/baas-tauri/tree/dev)。[main](https://github.com/Kiramei/baas-tauri/tree/main) 用于发布和线上文档。游戏识别与执行逻辑请提交到[后端仓库](https://github.com/pur1fying/blue_archive_auto_script)。

<details>
<summary><b>🛠️ 从源码启动和构建</b></summary>

准备 Bun、Node.js、Rust 和 Tauri 2 的平台依赖。在仓库根目录运行以下命令。完整联调需要 BAAS 后端。

```sh
bun install --frozen-lockfile
bun run tauri dev
```

| 命令 | 用途 |
| --- | --- |
| `bun run tauri build` | 构建桌面应用 |
| `bun run dev:tauri` | 只启动 Tauri 前端 |
| `bun run dev:webui` | 启动浏览器开发服务器 |
| `bun run build:webui` | 构建 WebUI |
| `bun run tauri:android:dev` | 启动 Android 调试构建 |
| `bun run baasx --demo` | 用示例数据打开终端 |
| `bun run baasx:test` | 运行终端和共享客户端测试 |
| `bun run lint` | 执行 ESLint 和多语言检查 |

[开发指南](https://baas.wiki/docs/zh/reference/development/) · [客户端架构](https://baas.wiki/docs/zh/reference/client-architecture/) · [BAASX](baasx/README_zh.md)

</details>

<details>
<summary><b>📂 项目结构与 Android 分工</b></summary>

```text
baas-tauri/
├── src/                      React 客户端与 WebUI
├── src-tauri/                Tauri 窗口、命令、权限与打包
├── crates/baas-android/      Android 原生桥接
├── baasx/                    终端工作台、脚本命令与运行时管理
├── baasx/packages/baas-client/  共享服务客户端
├── public/locales/           界面翻译
└── docs/                     文档站与客户端发布说明
```

Android 适配器与配套 Python 测试由上游 [service/android](https://github.com/pur1fying/blue_archive_auto_script/tree/master/service/android) 统一维护。

[客户端发布说明](docs/release-notes/) · [BAASX](baasx/docs/release-notes/)

</details>

<details>
<summary><b>📚 本地预览文档</b></summary>

```sh
cd docs
bun install --frozen-lockfile
bun run dev
```

打开 `http://localhost:3000/docs/zh/` 或 `http://localhost:3000/docs/en/`。字体构建需要 Python、fonttools 和 brotli。校验与部署步骤见[文档站说明](docs/README.md)。

</details>

<details>
<summary><b>🍎 在 macOS 上调试完整应用</b></summary>

用 `bun run tauri dev` 启动桌面窗口。macOS 支持共享内存和 WebSocket。若要生成可直接打开的本地调试包，可在仓库根目录执行以下命令。

```sh
bun run tauri build --debug --bundles app --no-sign --config '{"bundle":{"createUpdaterArtifacts":false}}'
open 'target/debug/bundle/macos/BAAS Tauri.app'
```

连接 Android 设备时可用 `adb devices -l` 核对序列号。详见 [USB 与 ADB 指南](https://baas.wiki/docs/zh/reference/usb-android-adb/)。

</details>

## 💬 社区与支持

[中文文档](https://baas.wiki/docs/zh/) · [English documentation](https://baas.wiki/docs/en/) · [提问](https://github.com/Kiramei/baas-tauri/issues/new?template=4-question.yml) · [社区规范](https://baas.wiki/docs/zh/reference/community/)

QQ 交流一群 `658302636`　·　交流二群 `1027430247`　·　总力战专用群 `1029563121`

## 💖 贡献者与致谢

感谢参与客户端开发、翻译、测试和问题反馈的每一位老师。

<p align="center">
  <a href="https://github.com/Kiramei"><img src="https://avatars.githubusercontent.com/u/54705837?s=112&amp;v=4" alt="Kiramei" width="56" height="56"></a>&nbsp;&nbsp;<a href="https://github.com/pur1fying"><img src="https://avatars.githubusercontent.com/u/139786997?s=112&amp;v=4" alt="pur1fying" width="56" height="56"></a>&nbsp;&nbsp;<a href="https://github.com/saki3525"><img src="https://avatars.githubusercontent.com/u/47911458?s=112&amp;v=4" alt="saki3525" width="56" height="56"></a>
</p>

<p align="center">
  <a href="https://github.com/Kiramei">Kiramei</a> · <a href="https://github.com/pur1fying">pur1fying</a> · <a href="https://github.com/saki3525">saki3525</a>
</p>

<p align="center">
  <a href="https://github.com/Kiramei/baas-tauri/graphs/contributors">全部客户端贡献者</a> ·
  <a href="https://baas.wiki/docs/zh/reference/credits/">BAAS 项目致谢名单</a> ·
  <a href="https://github.com/pur1fying/blue_archive_auto_script/graphs/contributors">后端贡献者</a>
</p>

---

<div align="center">
  <sub><a href="LICENSE">GPL-3.0-only</a> · <a href="PRIVACY_zh.md">隐私政策</a> · <a href="docs/assets/baas-tauri.svg">横幅矢量源文件</a></sub>
</div>
