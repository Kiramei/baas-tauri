# 发布版本

发布前由维护者指定版本；准备工具只修改本地文件，不创建或推送标签，也不发布 Release。

公开版本只使用以下格式，数字按数值比较：

- 正式版：`0.0.9`
- 候选版：`0.0.9.rc0`、`0.0.9.rc1`
- 正式版后的修订：`0.0.9.post0`、`0.0.9.post2`

BAAS Tauri 新标签使用公开版本，例如 `0.0.11` 或 `0.0.11.rc1`。BAASX 使用 `baasx-X.Y.Z`，例如 `baasx-0.1.6`。两个产品的新标签都省略 `v`，历史标签仍兼容读取。

顺序是先比较 `major`、`minor`、`patch`，再比较同一基准的 `rcN < 正式版 < postN`；`N` 也按数值比较。因此 `rc10 > rc2`，`0.0.9.post2 > 0.0.9`，但 `0.0.9.post2 < 0.0.10.rc0`。

## 准备文件

先预览维护者选择的版本，例如：

```sh
node scripts/set-release-version.mjs 0.0.9.post2 --dry-run
```

确认后运行同一命令并去掉 `--dry-run`，检查、测试并提交生成的版本文件。工具同步 `package.json.releaseVersion`、`package.json.version`、Tauri、Cargo、Cargo.lock 和原生安装包版本。`UPDATE.md` 的新章节使用公开格式，例如 `## 0.0.9.post2`。

以下命令会在打标签前核对版本清单，并确认 `UPDATE.md` 中有该版本的非空更新说明。

```sh
node scripts/check-release-version.mjs 0.0.9.post2
```

如果已构建的草稿缺少该版本的英文说明，请先在 `main` 补齐 `UPDATE.md`，再使用 Release App 的 `publish-existing` 恢复流程。恢复时优先使用标签中的原文，缺失时只读取 `main` 中同一版本的章节。此操作保留原安装包，包内的离线版本记录也保持原样。

BAAS Tauri 的 QQ 中文摘要放在 `docs/release-notes/<公开版本>.md`。QQ 最多展示三条含中文的列表项，每条最多 65 个字符。没有对应摘要时，QQ 使用默认发版提示。

BAASX 的版本写入 `baasx/package.json`，并同步 `bun.lock` 的工作区版本。发行说明放在 `baasx/docs/release-notes/<版本>.md`。

## 合并与发布

仅发布一个产品时，只准备该产品的版本和说明。两个产品一起发布时可共用准备 PR 和同一个 `main` 提交，但仍分别创建标签、验证产物。

1. 从最新 `dev` 准备改动。分别对比上次客户端和 BAASX 标签，确认新增功能所依赖的脚本后端已提供相应字段或任务。更新版本历史（[中文](../content/docs/zh/reference/release-history.mdx)、[英文](../content/docs/en/reference/release-history.mdx)）和受影响的使用指南。
2. 按[分支规范](BRANCHES.md)提交准备 PR，质量和文档检查通过后 squash 到 `dev`。再由本仓库的 `dev` 向 `main` 提交 PR，使用合并提交。由 Source Dispatch 在条件满足时快进 `dev`，不要手动强推。
3. 核对合并提交的文件树和版本清单。先检查远端标签、GitHub Releases（包括草稿），BAASX 还要检查 npm 上的 `baasx-cli`。如有同版本记录，先核实已有发布进度，不要移动标签或覆盖资产。
4. 在已核对的 `main` 提交上创建并推送所需标签。只推本次标签，不用 `git push --tags`。正常标签推送会自动触发构建，无需再手动启动工作流。

| 标签示例 | 触发的发布 | 正式版核验 |
| --- | --- | --- |
| `0.0.14` | Release App、Release WebUI Docker Image | 客户端为 GitHub Latest；检查各平台安装包、签名、稳定通道 `updater/update.json` 和 Docker 版本标签 |
| `baasx-0.1.9` | Release baasx | 检查平台包与 `SHA256SUMS`、npm 的 `baasx-cli`、GitHub Packages；BAASX 不替换客户端 Latest |

还要确认 CNB 同步、通知入队和涉及的 Wiki 部署结果。发布只完成一部分时，先查明失败环节，再按 [CI 恢复说明](CI.md)处理。

### 仅补同步 WebUI 镜像

如果 Docker Hub 和 GHCR 都已推送成功，但后续缓存导出失败导致 CNB 同步被跳过，先核对两个仓库的版本标签、镜像摘要和提交。确认一致后，从 `main` 启动 **Release WebUI Docker Image**，填写原标签并勾选 `mirror-only`，例如：

```sh
gh workflow run release-docker.yml --ref main -f release-tag=0.0.14 -f mirror-only=true
```

此模式跳过构建，按 Docker Hub 的摘要复制所有架构。版本或提交不符、CNB 已有同名但摘要不同的版本时会停止。只有正式版或修订版的摘要仍与 Docker Hub 的 `latest` 一致时才同步 `latest`。完成后核对 CNB 的摘要。若仅 CNB 任务失败，直接重试原工作流的失败任务即可。

## 原生版本与公开版本

`.rcN`、`.postN` 不是 SemVer，所以原生清单与公开名称分开保存：

| 公开版本      | Cargo / Tauri / updater 的 SemVer |
| ------------- | --------------------------------- |
| `0.0.9.rc1`   | `0.0.9-rc.1`                      |
| `0.0.9`       | `0.0.9`                           |
| `0.0.9.post2` | `0.0.10-0.post.2`                 |

post 使用下一 patch 的低优先级预发布空间，因此它高于原正式版，又低于下一 patch 的候选版。不能改成 `0.0.9-post.2`（它低于正式版）或 `0.0.9+post.2`（构建元数据不参与 SemVer 排序）。

updater JSON 的 `version` 写原生 SemVer，`release_version` 写公开名称。不要再同时写 `name`，因为 Tauri 将它作为 `version` 的别名，会报告重复字段。RC 走预览通道；正式版和 post 走稳定通道，预览用户也能升级到后续正式版。

Android `versionName` 使用公开名称，`versionCode` 使用含阶段的整数。默认布局支持基准数字 `0–99` 和 rc/post 计数 `0–498`；超出时需要显式指定 `BAAS_ANDROID_VERSION_CODE`。同一公开版本重新构建应保留同一码，后续发布必须递增。

Windows NSIS 将公开名称写到版本展示字段，将原生 SemVer 单独写到 `BAASInternalVersion` 注册表字段用于升级比较。读取老安装时回退原有 `DisplayVersion`。四段数字版本使用 `base.phase`，其中 rc 为计数、正式为 500、post 为 501 加计数；默认计数上限为 498，超过容量时设置递增的 `BAAS_WINDOWS_BUNDLE_VERSION`。

macOS 的短版本保留三个数字的基准版本；构建号将有序整数转换成三个数字段，满足 4/2/2 位的保守范围，完整公开名称另存 `BAASReleaseVersion`。容量不足时设置 `BAAS_MAC_BUNDLE_VERSION`，格式为 `1–9999.0–99.0–99`。原生构建号在同一发布序列中必须递增。Apple 要求这些键使用数字格式：[CFBundleVersion](https://developer.apple.com/documentation/bundleresources/information-property-list/cfbundleversion)、[CFBundleShortVersionString](https://developer.apple.com/documentation/bundleresources/information-property-list/cfbundleshortversionstring)。

## 发布渠道

RC 不成为 GitHub/Docker 的稳定 latest，也会跳过 WinGet。post 可以成为稳定 latest。

CNB 同步成功后，所有正式版和 post 版本（包括 `0.x`）都会进入 WinGet 发布流程。工作流确认 `Kiramei.BAASTauri` 已在 `microsoft/winget-pkgs` 注册后，才会提交 Windows x64 和 ARM64 安装包的清单更新。

## QQ 发版通知

发布任务通过原有的 CNB、Winget 或包仓库检查后，用 `QQ_RELEASE_WEBHOOK_SECRET` 签名通知，并写入 CNB 的 `qq-release-notifications` 分支。国内通知服务器每分钟读取这个分支，将校验过的事件送进现有的 QQ 队列。队列使用 GitHub Release ID 去重，保留发送失败后的重试。

维护通知服务器时，将 `scripts/qq-release-notify/transport.py` 安装到 `/opt/qq-release-notify/transport.py`，将同目录的两个 systemd 单元安装到 `/etc/systemd/system/`，重载 systemd 并启用 `qq-release-cnb.timer`。服务沿用现有通知服务的签名配置和状态目录。

补发已完成发布的版本时，在 `main` 上运行 **Source Dispatch**，选择 `qq-notification` 并填写 `tag-name`。该任务记录通知进入 CNB 的结果，实际发送回执见服务器的 `qq-release-notify.service` 日志。
