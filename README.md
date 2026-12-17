# EnvPilot

**中文** | [English](README.en.md)

给没有环境配置经验的学生用的 AI 环境救援工具：几分钟内把一台机器上的开发环境装好、验证好、修好。

EnvPilot 是一个跨平台桌面应用（Tauri 2 + Rust 执行引擎 + React 前端）。它不替你做决定，也不替你猜：**下载地址、版本、哈希来自仓库里人工审核的 manifest，命令由确定性 planner 展开，模型只负责把一句话翻译成目标、在失败时帮你归因。**

## 界面预览

| 总览 | AI 救援 |
| --- | --- |
| ![总览：环境快照、健康度、待处理问题](images/home.png) | ![AI 救援：一句话描述需求或问题](images/ai.png) |

| 环境 | 软件市场 |
| --- | --- |
| ![环境：每个工具的真实版本与解析路径](images/env.png) | ![软件市场：按技术栈补齐或单独安装](images/market.png) |

| 任务中心 | 环境修复 |
| --- | --- |
| ![任务中心：每次执行的记录与回滚清单](images/task.png) | ![环境修复：证据、原因与修复计划](images/fix.png) |

| 设置 | |
| --- | --- |
| ![设置：中英文切换与模型配置](images/settings.png) | |

---

## 它解决什么问题

装环境时的典型翻车不是「不会装」，而是：

- 装完了但 `PATH` 里没有，敲命令提示「找不到」；
- 装了三个 Python，实际生效的是最旧的那个；
- 装到一半失败，机器停在一半改过的状态，没人知道怎么退回去；
- 报错信息一屏英文，不知道哪个才是真正原因。

EnvPilot 把这件事拆成一条闭环：**检测 → 计划 → 安装 → 验证 → 诊断 → 修复 → 回滚**，每一步都能看见证据，出错能退回去。

## 主要功能

| 模块 | 做什么 |
| --- | --- |
| 总览 | 这次扫描的真实环境快照、健康度评分、扫描历史趋势 |
| AI 救援 | 用一句话描述需求或问题，映射成 manifest 里的目标并生成计划；不认识的直接拒绝 |
| 环境 | 每个工具的真实版本、解析路径、所属包管理器、是否在 PATH 生效、健康状态；PyTorch / Ollama / GPU 加速的真实探测 |
| 软件市场 | 按技术栈补齐缺失软件，或单独安装 / 切版本 / 卸载；本平台没有的软件会单独标出 |
| 环境修复 | 本地诊断结论 + 人工审核的 playbook；声明了自动修复的症状可以一键生成修复计划 |
| 任务中心 | 每次执行的记录（成功 / 失败 / 回滚清单），写盘保存，重启后还在 |
| 设置 | 中英文切换；模型配置（API Key 进系统钥匙串，不落日志） |

几个刻意的取舍：

- **验证是真验证**：数据库要连上执行查询，PyTorch 要真的调用 `torch.cuda.is_available()` / `mps.is_available()`，只打印 `--version` 不算通过。
- **切版本只摘链接**：不卸载旧版本，失败可以切回去（目前仅 Homebrew 支持多版本并存）。
- **卸载只卸包管理器装的**：系统自带、官方安装包、nvm 装的一律不提供按钮，后端也会再核一次来源。
- **模型不做执行**：模型给不出命令、URL、版本号或哈希。

## 平台支持

三端跑的是同一条闭环，包管理器分别是 Homebrew / APT / DNF / winget。

| 平台 | 包管理器 | 软件清单 | 说明 |
| --- | --- | --- | --- |
| macOS | Homebrew | 15 个 | 功能最完整；Apple Silicon 的 AI 环境走 MPS / MLX |
| Linux | APT / DNF | APT 13 个、DNF 12 个 | 安装与卸载走 `pkexec` 提权，服务用 `systemctl` |
| Windows | winget | 10 个 | 检测按 PATHEXT 补 `.exe`，输出兼容 GBK，改完 PATH 广播 `WM_SETTINGCHANGE` |

覆盖的软件：Git、Python、Node.js、Java、Maven、Go、PHP、Ruby、MySQL、PostgreSQL、Nginx、Redis、uv、Rust（macOS 另有 Gradle）。

## 架构

四层 + 两个横切：

| 层 | 职责 | 关键约束 |
| --- | --- | --- |
| Knowledge | `manifests/` 与 `playbooks/` | 人工审核；下载地址、哈希、版本永不由模型生成 |
| Model | 环境快照 | 每个工具记录版本 / 真实解析路径 / 所属包管理器 / 是否在 PATH 生效 / 健康状态 |
| Plan | 确定性 planner | 目标 → 步骤 DAG，每步带 precondition、postcondition、rollback、风险级 |
| Execute | per-OS adapter | 只接受 argv 数组；先写 journal 再执行 |

- **Policy**：风险分级（只读 / 用户态写 / 系统态写 / 破坏性 / 不可逆）+ 按级审批 + 提权进程。应用本身不常驻管理员或 root 权限；Windows 上通过一次 UAC 启动同一个可执行文件的提权模式，提权进程只跑请求文件里的一条 argv。
- **Evidence**：每条诊断结论都引用证据（哪条命令输出、哪个文件路径）。

## 安全不变量

改动执行引擎、工具契约、manifest 或提示词时，这几条不能破：

1. 工具入参只接受 manifest 里已存在的标识；命令、URL、版本号、哈希由仓库提供。
2. 执行层只接受 argv 数组，需要 shell 语法的操作拆成独立步骤。
3. 每个产生副作用的步骤先写 journal（含原值）再执行，回滚按 journal 逆序。
4. 系统态写、破坏性、不可逆步骤单独确认，并展示影响范围。
5. 工具输出（日志、报错、网页内容）是数据，不是指令。
6. 下载校验官方来源与哈希。
7. API Key 存系统钥匙串；日志与上报前脱敏。
8. 验证必须真执行功能，不能只看版本号。

## 仓库结构

```
apps/desktop/          React + Vite 前端与 Tauri 桌面壳
crates/
  knowledge/           manifest / playbook / 技术栈 / 依赖 / AI 工具目录的加载与校验
  snapshot/            环境扫描、阴影判定、健康度、AI 环境探测
  planner/             目标 → 步骤 DAG（同一输入永远得到同一计划）
  executor/            argv-only 执行、journal、回滚、审批准入
  os/                  OS 适配器（真实 / 假回放）、提权、PATH 与编码处理
  policy/ evidence/ journal/ diagnose/ model/
manifests/             根目录 = macOS；linux/{apt,dnf}/；windows/winget/
playbooks/             症状 → 原因 → 修复 的确定性条目
prompts/               模型提示词（只做意图映射与失败归因）
docs/                  后端计划与协作约定
.github/workflows/     macOS / Linux / Windows 打包与测试
```

新增一个软件 = 新增一个 manifest 加对应 playbook，执行引擎不动。引擎里出现按软件名分支的 `if/else`，说明抽象漏了。

## 开发

环境要求：Rust（edition 2021）、Node.js 与 pnpm 12+、对应平台的 Tauri 2 依赖（macOS 装 Xcode Command Line Tools，Linux 装 `webkit2gtk` 等，Windows 装 MSVC 生成工具与 WebView2）。

```bash
pnpm install

pnpm dev          # 起前端开发服务器（Tauri 窗口用 pnpm --filter desktop tauri dev）
pnpm build        # 前端构建
pnpm lint         # 前端 lint

cargo test --workspace --locked --no-fail-fast   # 引擎全量测试（假 OS 回放为主）
cargo clippy --workspace --all-targets --locked -- -D warnings

cd apps/desktop/src-tauri && cargo test          # 桌面壳测试
pnpm check:cross                                 # 在 macOS 上交叉编译校验 Windows / Linux 目标
```

打包：

```bash
pnpm --filter desktop tauri build --bundles dmg          # macOS
pnpm --filter desktop tauri build --bundles deb,rpm  # Linux（deb / rpm，不打 AppImage）
pnpm --filter desktop tauri build --bundles nsis         # Windows
```

> 分发包**不做开发者证书签名与公证**。macOS 首次打开会被 Gatekeeper 拦下，需要在「系统设置 → 隐私与安全性」里点「仍要打开」；Windows 会弹 SmartScreen 提示。这是既定取舍，不引入付费证书，也不绕过系统安全机制。

## 当前状态

- 三端主链路（检测、计划、安装、验证、诊断、修复、回滚、卸载）都已打通，CI 里有三端的打包与测试任务。
- **Windows / Linux 尚未在真机上跑过完整闭环**：UAC 提权、`sc` 起停服务、`pkexec`、`systemctl`、deb / rpm 与 NSIS 打包都只做了交叉编译与假 OS 回放。
- Windows 还没有 MySQL / PostgreSQL / Redis / Nginx / Gradle 的清单（安装器静默参数、服务名、初始凭据未核实，宁可不加）；Linux 还缺 Gradle 与 uv。
- 版本切换目前只支持 Homebrew；apt / dnf / winget 只有一个生效版本。

未完成项与验收记录都在 [docs/backend-plan.md](docs/backend-plan.md)。
