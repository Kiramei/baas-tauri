# BAASX

Blue Archive Auto Script 的终端工作台。在同一个界面里切换配置档、安排日常任务、查看实时日志，也可以通过命令行读取 JSON 状态。

[中文指南与在线演示](https://baas.wiki/docs/zh/baasx/) · [English guide & demo](https://baas.wiki/docs/en/baasx/) · [独立版下载](https://github.com/Kiramei/baas-tauri/releases?q=baasx-)

## 安装与试用

使用 Node.js 20.3 或更新版本。npm 包名是 `baasx-cli`，安装后的命令是 `baasx`。

```sh
npm install -g baasx-cli
baasx --demo --lang zh
```

演示模式使用内存中的示例配置档，可以直接体验任务列表和调度编辑。也可以用 `npx baasx-cli --demo --lang zh` 临时启动。

[![BAASX 中文演示工作台，任务页展示了收取奖励、咖啡厅和邮件的调度时间](https://raw.githubusercontent.com/Kiramei/baas-tauri/main/baasx/docs/npm-workbench.png)](https://baas.wiki/docs/zh/baasx/)

## 从旧 npm 包迁移

如果之前全局安装了 `@kiramei/baasx`，请依次运行下面两条命令，让新包接管 `baasx` 入口。

```sh
npm uninstall -g @kiramei/baasx
npm install -g baasx-cli
```

之后可运行 `baasx self update` 检查并安装终端更新。

## 连接自己的 BAAS 服务

已有后端时，将地址替换为自己的服务地址，按终端提示输入登录 Key。

```sh
baasx --server ws://127.0.0.1:8190 --lang zh
```

| 在工作台中输入 | 可以做什么 |
| --- | --- |
| `/profiles` | 选择要操作的配置档 |
| `/tasks` | 查看日常任务或打开一次性任务列表 |
| `/scheduler` | 调整任务顺序、启用状态和执行时间 |
| `/logs` | 查看当前配置档的运行日志 |

脚本可以直接读取结构化结果。先用 `baasx --demo --json status` 查看示例输出。[命令行参考](https://baas.wiki/docs/zh/baasx/cli/) · [本地安装与连接指南](https://baas.wiki/docs/zh/baasx/installation/)

## English quick start

BAASX is a terminal workbench for Blue Archive Auto Script. Install with `npm install -g baasx-cli`, then run `baasx --demo --lang en` to explore a sample workspace. If you previously installed `@kiramei/baasx` globally, uninstall it before installing `baasx-cli`.

[Installation and connection](https://baas.wiki/docs/en/baasx/installation/) · [CLI reference](https://baas.wiki/docs/en/baasx/cli/)
