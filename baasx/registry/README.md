# BAASX

A terminal workbench for Blue Archive Auto Script. Switch profiles, schedule daily tasks, and follow live logs from your terminal. Scripts can use the same CLI to read status as JSON.

[Guide and workbench screenshots](https://baas.wiki/docs/en/baasx/) · [CLI reference](https://baas.wiki/docs/en/baasx/cli/) · [Standalone downloads](https://github.com/Kiramei/baas-tauri/releases?q=baasx-) · [中文指南](https://baas.wiki/docs/zh/baasx/)

## Install and try the demo

Use Node.js 20.3 or later. Install the npm package `baasx-cli`, then start the `baasx` command.

```sh
npm install -g baasx-cli
baasx --demo --lang en
```

Demo mode opens an in-memory workspace with sample profiles and tasks. To try it before installing globally, run `npx baasx-cli --demo --lang en`.

[![BAASX demo workbench showing three daily tasks and their scheduled times](https://raw.githubusercontent.com/Kiramei/baas-tauri/main/baasx/docs/npm-workbench.png)](https://baas.wiki/docs/en/baasx/)

## Migrate from the old npm package

If you installed `@kiramei/baasx` globally, run these commands in order so the new package takes ownership of the `baasx` command.

```sh
npm uninstall -g @kiramei/baasx
npm install -g baasx-cli
```

For future releases, run `baasx self update` to check for and install a CLI update.

## Connect to your BAAS service

Replace the address below with your backend’s WebSocket URL. The workbench prompts for the login key.

```sh
baasx --server ws://127.0.0.1:8190 --lang en
```

| In the workbench | What you can do |
| --- | --- |
| `/profiles` | Select the profile you want to manage. |
| `/config` | [Set up Gotify](https://baas.wiki/docs/en/baasx/configuration/#gotify) for errors or completion on a compatible backend. |
| `/oneoff` | Run Event Recap without adding it to the daily schedule. |
| `/tasks` | Browse daily tasks and open the one-off task list. |
| `/scheduler` | Set task priorities, enable tasks, and edit execution times. |
| `/logs` | Follow runtime logs for the selected profile. |

For a script-friendly example, run `baasx --demo --json status` to print sample profile states. [Installation and connection guide](https://baas.wiki/docs/en/baasx/installation/)

## 中文快速开始

使用 `npm install -g baasx-cli` 安装，然后运行 `baasx --demo --lang zh` 体验中文工作台。若已全局安装旧包，请先运行 `npm uninstall -g @kiramei/baasx`。安装后仍通过 `baasx` 启动。

[中文安装与连接指南](https://baas.wiki/docs/zh/baasx/installation/) · [Gotify 通知配置](https://baas.wiki/docs/zh/baasx/configuration/#gotify) · [中文命令参考](https://baas.wiki/docs/zh/baasx/cli/)
