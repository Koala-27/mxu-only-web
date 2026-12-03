# MXU 开发者与 AI 指南 (AGENTS.md)

本文档为 MXU 项目的开发规范与架构指南，旨在为人类开发者及 AI 辅助工具提供统一的代码理解与协作标准。

## 1. 项目概述

**MXU** 是一款基于 [MaaFramework ProjectInterface V2](https://github.com/MaaXYZ/MaaFramework/blob/main/docs/zh_cn/3.3-ProjectInterfaceV2协议.md) 协议的通用图形界面客户端。

- **核心目标**：实现对 MaaFramework 生态项目的零配置/低配置自动化支持。
- **技术选型**：
  - **Frontend**: React 19 + TypeScript + Vite + Tailwind CSS
  - **Backend**: Tauri 2 (Rust) + Axum (Web 服务)
  - **State Management**: Zustand
  - **Internationalization**: Custom i18n implementation

## 2. 目录架构索引

为了快速定位功能模块，请参考以下结构：

- `src/`：前端源代码
  - `components/`：UI 组件库，按功能领域划分（如 `connection/`, `settings/`, `ui/`）。
  - `services/`：核心业务逻辑层（配置管理、自动更新、Maa 服务封装）。
  - `stores/`：基于 Zustand 的全局状态存储。
  - `i18n/`：多语言定义与本地化资源。
  - `types/`：TypeScript 类型定义，包括 PI V2 协议相关定义（`interface.ts`）和 MXU 特殊任务系统（`specialTasks.ts`）。
  - `utils/`：通用工具函数（日志、路径处理、样式助手）。
- `src-tauri/`：Rust 后端逻辑
  - `src/commands/`：Tauri 指令集，处理文件 IO、网络下载、Maa FFI 调用等底层逻辑。
  - `capabilities/`：Tauri 权限配置文件。

## 3. 开发准则与最佳实践

### 3.1 代码质量与重构

- **DRY 原则**：优先复用 `src/components/ui/` 中的原子组件及 `src/utils/` 中的工具函数。
- **适度重构**：在修改功能时，若发现冗余代码，应在确保行为一致的前提下进行抽象，保持代码库整洁。

### 3.2 国际化 (i18n)

- **严禁硬编码**：所有面向用户的文本必须定义在 `src/i18n/locales/` 中。
- **多语言一致性**：新增文本需同步更新 `zh-CN`, `en-US` 等主流语言包。

### 3.3 安全性与鲁棒性

- **更新系统 (Update Service)**：涉及 `updateService.ts` 及 Rust 端下载指令的修改需极度审慎。更新逻辑的失效会导致用户无法通过常规手段修复软件。
- **权限管理**：涉及系统资源访问（如文件系统、网络）时，需检查 `src-tauri/capabilities/default.json` 是否配置了相应权限。
- **Win32 API**：涉及 Win32 API 的调用时，请尽量使用 WinSafe Nightly 中封装好的安全 API。

### 3.4 状态管理

- **单一事实来源**：业务状态应托管于 `src/stores/`，组件通过 Selector 消费状态，避免 Props 深度传递。

### 3.5 AI PR 提交规范

- 由 AI 编写或辅助编写的 PR，**创建 PR 前必须请用户明确提供**本次实际使用的 **Agent（AI 编程工具）、模型名称/版本和思考强度（reasoning effort）**。若用户已在当前对话中明确提供这三项信息，可直接使用；信息不全时，应等待用户补充后再创建 PR。
- 必须将 **用户提供的信息**填写在 **PR 描述的末尾**；AI 不得自行判断、推测或补全模型名称等字段。
- 多个 Agent 或模型参与时，应请用户逐一提供对应信息；「未知」或「不适用」也只能按用户明确提供的内容填写。

填写模板（使用用户提供的信息替换占位内容）：

```text
AI 使用信息：
- Agent：<用户提供的 Agent 名称>
- 模型：<用户提供的模型名称或版本>
- 思考强度：<用户提供的思考强度>
```

### 3.6 上游 PR 合并记录

在 `platform/windows-x64-v2.11.2` 分支成功合入上游 PR 后，将日期、PR 链接、上游提交和改动摘要追加到 [上游合并记录](docs/Upstream-Merger/windows-x64-v2.11.2.md)，并随本次合入提交。

### 3.7 依赖下载顺序

优先遵循软件自身已配置的源和代理（如 Git、Scoop）。未配置或下载失败时，依次使用直连国内镜像（若有）、直连默认源、代理 `http://127.0.0.1:20172`。为任务切换的镜像与代理仅对当前命令或会话生效。

### 3.8 Windows 本地构建后的运行验证

本机 Windows 构建默认使用 12 路 Cargo 并行（`CARGO_BUILD_JOBS=12`）。

在 `D:\.Database\Program_App_Data\Code\App-dev\MXU-dev-test` 验证成功构建的 MXU。将测试程序放入其 `mxu-dev` 子目录，通过该目录下的 `mxu.json` 使用相邻的 `MaaEnd-mxu-test` 资源包。验证时使用这套测试部署，保留正式部署供日常使用。

## 4. 开发手册

以下手册提供特定开发场景的详细指引，**按需读取**对应文档即可：

| 场景              | 文档                                                 | 何时阅读                                                      |
| ----------------- | ---------------------------------------------------- | ------------------------------------------------------------- |
| 新增 MXU 特殊任务 | [docs/add-special-task.md](docs/add-special-task.md) | 需要添加基于 Custom Action 的内置功能任务（如延迟、通知等）时 |

## 5. 相关资源

- [MaaFramework Core](https://github.com/MaaXYZ/MaaFramework)
- [ProjectInterface V2 协议文档](https://github.com/MaaXYZ/MaaFramework/blob/main/docs/zh_cn/3.3-ProjectInterfaceV2协议.md)
- [Tauri V2 Documentation](https://tauri.app/v2/)
- [Zustand Guide](https://zustand-demo.pmnd.rs/)
- [WinSafe Nightly Documentation](https://rodrigocfd.github.io/winsafe/winsafe/)
