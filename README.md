# MXU

**MXU** 是一个基于 [MaaFramework PI V2](https://github.com/MaaXYZ/MaaFramework/blob/main/docs/zh_cn/3.3-ProjectInterfaceV2%E5%8D%8F%E8%AE%AE.md) 协议的通用 GUI 客户端，使用 Tauri + React + TypeScript 构建。

它可以解析任何符合 PI V2 标准的 `interface.json` 文件，为 MaaFramework 生态中的自动化项目提供开箱即用的图形界面。

## ✨ 特性

> [!TIP]
>
> MXU 已适配 PI v2.11.0 协议，包括多条公告、预设控制器过滤、文件 / 文件夹输入和 Agent 用户数据目录环境变量，并补全多选子选项、截图缩放、前置任务和 focus 展示渠道。

- 📋 **任务管理** - 可视化配置任务列表，支持拖拽排序
- 🔧 **多实例支持** - 同时管理多个独立运行的实例（标签页多开）
- 🎮 **多控制器类型** - 支持 Adb、Win32、MacOS、Linux、PlayCover、Gamepad
- 🌍 **国际化** - 界面内置多种语言，自动加载 `interface.json` 中的翻译
- 🎨 **明暗主题** - 支持 Light/Dark 主题切换
- 📱 **实时截图** - 显示设备实时画面，可自定义帧率
- 📝 **运行日志** - 查看任务执行日志和 Agent 输出
- ⏰ **定时任务** - 支持配置定时执行策略
- 🤖 **Agent 支持** - 支持 MaaAgentClient 实现自定义识别器和动作

## 🚀 快速开始

### 依赖文件

[MXU Releases](https://github.com/MistEO/MXU/releases) 中提供了 Windows/Linux 单可执行文件和 macOS 应用包（`mxu.app`），您需要配置以下依赖：

- [MaaFramework](https://github.com/MaaXYZ/MaaFramework/releases) 运行库 ( >= `v5.12.1` ) ，将压缩包中的 `bin` 文件夹内容解压到 `maafw` 文件夹中
- [interface.json](https://github.com/MaaXYZ/MaaFramework/blob/main/sample/interface.json) 及相关资源文件，请参考 [PI 协议文档](https://github.com/MaaXYZ/MaaFramework/blob/main/docs/zh_cn/3.3-ProjectInterfaceV2%E5%8D%8F%E8%AE%AE.md) 编写

目录结构如下

```text
your-project/
├── mxu.exe (Windows) / mxu (Linux)
├── mxu.app (macOS)
├── maafw/
│   ├── MaaFramework.dll (Windows)
│   ├── MaaToolkit.dll
│   └── ... 其他依赖库
├── interface.json
└── resource/
```

随后运行 `mxu.exe`（Windows）、`./mxu`（Linux）或双击 `mxu.app`（macOS）即可！~

> [!IMPORTANT]
> macOS 请将 `mxu.app` 放在项目目录中，与 `interface.json`、`maafw` 和 `resource` 并列，而不要单独移动到“应用程序”目录。`mxu.app` 需要保持这个目录结构才能找到项目资源并发送系统通知；如果使用多个项目，请为每个项目目录各放一份。

### Windows 外部资源包

可以将 `mxu.exe` 单独放在 `D:\.Database\Program_App_Data\Code\App\Stable-Channels\MXU`，在同目录的 `mxu.json` 中配置 MaaEnd 资源包：

```json
{
  "projectPath": "D:\\.Database\\Program_App_Data\\Code\\App\\Stable-Channels\\MaaEnd-win-Stable"
}
```

`projectPath` 指向包含 `interface.json`、`maafw` 和项目资源的目录。相对路径以 `mxu.exe` 所在目录为基准。修改后重启 MXU。未设置 `projectPath` 时，MXU 继续从可执行文件所在目录加载资源。

用户配置（`config`）和日志（`debug`）仍保存在 MaaEnd 资源包内。原来同目录部署时的配置可直接沿用。

### 命令行参数

MXU 支持以下启动参数：

| 参数                                  | 功能                   | 说明                                                                                                                                                        |
| ------------------------------------- | ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `-h` / `--help`                       | 显示帮助信息           | 输出 MXU 当前支持的命令行参数说明并退出，不启动图形界面。                                                                                                   |
| `--autostart`                         | 标记为“开机自启动”启动 | 进入开机自启动模式，并触发自动执行逻辑。该参数主要由 MXU 创建的系统自启动任务自动传入，通常无需手动设置。                                                   |
| `-i <实例名>` / `--instance <实例名>` | 指定要自动启动的实例   | 仅在 `--autostart` 模式下生效。若指定的实例名存在，则优先使用该实例，而不是设置中配置的默认自动执行实例。也支持 `-i=<实例名>`、`--instance=<实例名>` 写法。 |
| `-q` / `--quit-after-run`             | 自动执行完成后退出程序 | 当本次启动实际触发了自动执行后，等待任务结束并自动关闭 MXU，适合配合自启动场景做“一次性后台执行”。                                                          |

示例：

```bash
# 查看命令行帮助
mxu.exe --help

# macOS 命令行启动时直接调用应用包内的可执行文件
./mxu.app/Contents/MacOS/mxu --help

# 使用系统自启动模式，并指定自动执行的实例名
mxu.exe --autostart --instance "日常任务"

# 自动执行完成后自动退出
mxu.exe --autostart -i "日常任务" --quit-after-run
```

### Webhook

从「添加任务 → Webhook」可以发送 GET 或 POST。请求头填写 JSON 对象，POST 请求体按原文发送。任务默认使用 GET，可选择失败后继续。

单次请求超时可设为 1–120 秒，最大尝试次数可设为 1–10 次（包含第一次请求）。普通 Webhook 任务在任务选项中配置，默认每次 15 秒、尝试 1 次。

### Auto Webhook

从「添加任务 → Auto Webhook」添加，拖动卡片调整执行位置。展开任务卡片，设置动作（`start` 或 `end`）、WebhookUrl、WebhookToken、失败后是否继续、单次请求超时和最大尝试次数。配置保存在各自的任务卡片中，随标签页配置保存。

每个 Auto Webhook 按所在位置发出一个独立动作。只有收到成功 HTTP 状态和 `{"accepted":true}` 才算确认。同一动作重试时复用事件 ID，默认单次超时 15 秒、最多尝试 3 次，重试间隔 2 秒。关闭「失败或未获确认后继续」时，最终失败会停止当前标签页的队列；开启时继续执行下一项。

### 用户文件

用户配置保存在 `config` 文件夹中，调试日志保存在 `debug` 文件夹中。亦可在 设置 - 调试 中直接打开文件夹。

在「设置 → 定时计划」中指定触发时间、重复星期、标签页顺序和步骤间休息时间。到点但设备任务尚未完成的计划会排队，直到前一个任务或计划收尾。计划文件 `mxu-schedule.json` 保存在 MXU 可执行文件同目录，标签页内的任务配置仍保存在资源包的 `config` 目录。

开启单条计划的日志归档选项后，每个标签页完成即在资源包的 `debug_exports` 导出日志。目录沿用标签页命名，ZIP 分卷按项目名称、项目版本和导出时间命名。导出成功后清理 `debug`，仅保留 `record` 文件夹及其内容。正在写入的 `mxu-tauri.log` 会清空后继续记录。

## 📖 开发调试

### 🧭 开发说明

MXU 在很大程度上属于 **vibe coding**：开发与产品决策主要由维护者的直觉、审美与真实使用场景驱动，在主观判断下保持体验一致，而不是先锁定一份长期冻结的技术蓝图或与外部共识逐条对齐。由此，仓库整体是**产品导向**而非技术导向——优先级放在**用户体验**与**运行稳定性**上；实现方式、工程「潮流」或技术细节并非讨论焦点。

关于贡献与合并预期，请事先了解：

- **缺陷修复**：欢迎直接提交 Pull Request；聚焦问题、范围清晰的修复通常更易审阅与合入。
- **新功能、重构或行为/交互层面的较大改动**：维护者会按产品方向与一致性独立判断，**不保证接受**。若未经事先沟通就投入大量开发，存在合入被拒的可能。
- **小众与极客向功能**：仅服务于极少数场景、或需要大量背景知识才能理解的价值主张，**大概率不会通过**。维护者优先面向大多数用户保持界面清晰；每多一个入口、开关或选项，都会抬高学习与决策成本，因此会刻意控制功能暴露面。
- **建议流程**：若计划增加能力或调整架构/交互，请先提交 **Issue** 说明动机、用户场景与拟定方案，与维护者对齐设计后再实现，以减少无效劳动与预期落差。

_说白了就是：怎么写、合什么，主要看维护者顺不顺眼、普通用户会不会多背一层菜单；不是堆技术秀肌肉，也没法照单全收所有点子。想上大改动先开个 Issue 对一下，比闷头做完被拒省心。_

感谢配合与理解。

### 安装依赖

**Node.js** (>= 18)

```bash
# macOS (Homebrew)
brew install node

# Windows (winget)
winget install OpenJS.NodeJS
```

**pnpm** (>= 8)

```bash
npm install -g pnpm
```

**Rust** (>= 1.70)

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source $HOME/.cargo/env
```

<!-- markdownlint-disable MD036 -->

**项目依赖**

<!-- markdownlint-enable MD036 -->

```bash
pnpm install
```

### 开发调试

```bash
pnpm tauri dev
```

启动前端开发服务器和 Tauri 桌面应用，支持热重载。

### 生产构建

```bash
pnpm tauri build
```

构建产物位于 `src-tauri/target/release/` 目录；macOS 应用包位于 `src-tauri/target/release/bundle/macos/mxu.app`。

## 🤝 相关项目

- [MaaFramework](https://github.com/MaaXYZ/MaaFramework) - 基于图像识别的自动化黑盒测试框架

## 📄 License

[GNU Affero General Public License v3.0](LICENSE)

## ❤️ 鸣谢

感谢以下开发者对 MXU 作出的贡献：

[![贡献者](https://contrib.rocks/image?repo=MistEO/MXU&max=1000)](https://github.com/MistEO/MXU/graphs/contributors)

## ☕ 赞助

<!-- markdownlint-disable MD033 MD045 -->
<a href="https://afdian.com/a/misteo">
  <img width="200" src="https://pic1.afdiancdn.com/static/img/welcome/button-sponsorme.png">
</a>
<!-- markdownlint-enable MD033 MD045 -->
