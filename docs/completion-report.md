# EnvPilot 功能完成总结报告

日期：2026-12-12。范围：macOS。依据：仓库现状、`cargo test` / `cargo clippy` / `pnpm build` / `pnpm lint` 实跑结果、浏览器验证。

## 结论

**检测 → 安装 / 切换版本 / 卸载 → 验证 → 诊断 → 修复 → 回滚** 这条主链路在 macOS 上已经打通，失败时也能让模型从已审核 playbook 里归因，并有自动化测试和浏览器验证。

还没做的是：**阴影 / 探测失败的自动修复**、以及**在本机真实执行一次安装、卸载或修复**。

## 一、已完成的功能

### 知识层（`crates/knowledge`、`manifests/`）

- 9 个软件 manifest：git、go、java、maven、mysql、node、python、redis、uv（AGENTS.md 要求的 8 个都在，多了 maven）。
- 每个 manifest 声明：detect（binaries / search_dirs / probe / parse）、install（Homebrew argv、多版本、keg-only 的 bin_dir、可选 service）、verify（真验证）、uninstall。
- 3 份预留配置：`_managers.toml`（包管理器归属规则）、`_stacks.toml`（3 套技术栈）、`_ai-tools.toml`（只给官网入口，EnvPilot 不代装）。
- schema 校验在 `cargo test` 阶段就拦住：未知字段、未知占位符、shell 程序、keg-only 缺 bin_dir、verify 只跑版本参数、service 命令不引用 `{formula}`。
- 35 个测试。

### 快照层（`crates/snapshot`）

- 扫描：PATH 顺序、阴影（被更靠前的同名二进制遮住）、装了但不在 PATH（search_dirs）、探测失败、版本解析失败。
- 包管理器归属跟随符号链接后的真实文件；指向同一个真实文件的多条 PATH 命中只算一条，不误报阴影。
- 系统信息（CPU / GPU / 内存 / 磁盘 / Homebrew 前缀）、健康度评分、扫描历史（最多 60 条）。
- AI 环境探测（PyTorch 能力、Ollama），每条结论带证据，没装就写「未安装」。
- 软件目录，含「现在生效的是 manifest 里的哪个版本」（`activeVersion`）和「能不能卸载」（`removable`：只有 Homebrew 装的才为真）。
- 登录 shell PATH：从 Finder 启动的 app 继承的是 launchd 的最小 PATH，看不到 nvm 装的 Node 和 Homebrew 的 `brew`。扫描前只读地跑一次 `$SHELL -lic` 取终端 PATH（只认 zsh / bash，5 秒超时，输出只当数据），与进程 PATH 合并后缓存 30 秒；`which` 与后续子进程都使用合并后的 PATH。只读时模拟 `PATH=/usr/bin:/bin`，`brew_prefix` 仍是 `/opt/homebrew`，Node 识别为 nvm 的 24.22.3、`onPath = true`、健康 ok。
- golden fixture 回放真实命令输出：7 个软件有 fixture，go / redis 还没有。
- 34 个测试。

### 计划层（`crates/planner`）

- 目标 → 步骤 DAG，确定性：同样的输入永远得到同样的计划。
- 安装与切版本走同一条链路：装目标 formula（Homebrew 里已有就跳过）→ 摘掉当前生效 formula 的链接 → 链接目标 formula（keg-only 才加 `--force`）→ 服务启停（按 `brew services list` 的事实规划，系统态写需单独确认）→ 真验证（跑刚链接进前缀的那条二进制）。
- 切版本只摘链接、不卸载旧版本；回滚把链接和服务都还回去。
- 卸载只针对 Homebrew 装的软件：有服务且在跑先停服务（系统态写）→ `brew uninstall <formula>`（破坏性，需单独确认）；回滚只重新安装，影响范围写明「不恢复数据目录」。
- 修复只做 playbook 里声明过的自动方式，目前是 off-path 的 PATH 修复：把二进制所在目录追加到 shell 配置（zsh 写 `~/.zshrc`、bash 写 `~/.bash_profile`），再用 `grep -Fxq` 确认这一行真的写进去了；写文件前先记 journal，回滚把文件恢复原样。
- 拒绝：未知工具、未知版本、没装 Homebrew、已装且没指定版本、现在生效的就是目标版本、卸载没装的软件、卸载不是 Homebrew 装的软件、修复用的 playbook 不存在 / 不适用于这个软件 / 没声明自动修复 / 症状已经不成立 / 配置里已经有这一行 / 认不出 shell。
- 20 个测试。

### 执行层与两个横切（`crates/executor`、`policy`、`journal`、`evidence`）

- 只接受 argv 数组（拒绝 shell 解释器）；每个有副作用的步骤先写 journal 再执行；失败按 journal 逆序回滚。
- 风险分级（只读 / 用户态写 / 系统态写 / 破坏性 / 不可逆）；系统态写及以上必须单独确认，审批绑定「步骤 id + 影响范围」，计划对不上就一条命令都不跑。
- 诊断结论引用的证据在输出前脱敏。
- 执行可以取消：命令通过临时文件捕获输出（不会因管道写满卡死），每 25ms 检查一次取消令牌；取消时先 TERM、再 KILL 整个进程组并返回没有退出码的输出，步骤之间也会检查。取消和失败一样按 journal 逆序回滚，结果标记为 `cancelled`。杀整个进程组是因为 brew 会拉起 `curl` 下载，只杀 brew 会把 curl 留成孤儿继续跑。
- 子进程环境跟随登录 shell：从 Finder 启动时只有 launchd 的最小环境，因此除 PATH 外，还把白名单里的 `HOMEBREW_API_DOMAIN`、`HOMEBREW_BOTTLE_DOMAIN`、`HOMEBREW_NO_*` 与大小写代理变量从登录 shell 带进子进程。只有名单里的名字会被采纳，值只当环境变量、不拼进命令；终端里走阿里云镜像，应用里的 brew 就走同一个镜像。
- 执行器按步骤发出 `RunEvent`（开始 / 结束 / 实时输出 / 开始回滚）：命令运行期间按增量读取临时文件，把最新一行去掉 ANSI 与控制字符、截到 160 字符后作为 `StepOutput` 上报；Tauri 层折叠成 `{ total, completed, current, output, phase }` 推给前端。同一时间只允许一个计划在执行，取消令牌只对当前这次执行有效。
- 测试：executor 9、policy 3、journal 3、evidence 5、os 22。

### 诊断（`crates/diagnose`、`playbooks/`）

- 4 条 playbook：`off-path`、`probe-failed`、`shadowed-binary`（通用）加 `mysql-off-path`（MySQL 专属优先）。
- 每条结论引用快照证据；playbook 只能引用已有的 manifest。
- `off-path` 与 `mysql-off-path` 声明了可自动执行的修复（`repair = "path"`），诊断结果里带出来；`path` 只允许用在 off-path 症状上，写错在测试阶段就失败。
- 11 个测试。

### 模型（`crates/model`、`prompts/`）

- OpenAI 兼容客户端；自然语言 → manifest 标识（多余字段、未知工具、未知版本一律拒绝，模型给不出命令 / URL / 哈希）。
- 意图有三种：安装（可带版本）、卸载（只写 tool）、以及失败时从已审核 playbook 里选条目（`suggest_playbook`）。后者经 `explain_failure` 接进了应用：模型只给 playbook 标识与一句话依据，修复计划仍由 planner 按当前快照生成，执行仍要逐条确认。
- API key 存系统钥匙串，日志里不出现 key。
- 14 个测试。

### 桌面壳与前端（`apps/desktop`）

- 10 个 Tauri 命令：`read_environment`、`read_models`、`save_model`、`delete_model`、`interpret_request`、`explain_failure`、`plan_goal`、`execute_plan`、`cancel_execution`、`read_runs`。
- 6 个页面：总览、环境、AI 救援、软件市场、任务中心、设置。
- 前端不写任何 mock 数据：数据全部来自后端；没装显示「未安装」，没连上引擎显示诚实错误。
- 市场页：版本可选；按钮按状态显示「安装 / 切换到此版本 / 已是该版本」；Homebrew 装的软件多一个「卸载」；计划弹窗逐条确认影响范围后才放开「执行」。
- 总览页的问题卡：声明了自动修复的诊断多一个「生成修复计划」，点开是同一个计划面板（展示命令、会写入的文件和影响范围），执行后重新扫描。
- 执行失败时（三个用到计划面板的页面都有）出现「让模型归因」：显示模型选中的已审核 playbook、一句话依据、真实原因与修法；playbook 声明了自动修复时再显示「按当前快照能出 N 步修复计划」和「用这个修复计划」，点了才替换当前计划，执行仍要走原来的审批。找不到匹配时如实显示 null 的长尾提示。
- 执行时计划面板显示进度条（第几步 / 共几步、当前步骤说明），进度来自执行器事件而不是前端自己估；进度条下面再显示命令最新一行输出与「已用时 N 秒」秒表，长命令（例如 brew 下载索引）不再是停在 0% 的黑盒。执行中「取消执行」可用，点击后按钮变「正在取消…」，取消与执行结果都如实展示：取消时说明是在哪一步或步骤之间收到取消、按 journal 逆序回滚了哪几项、每项成功与否。
- 软件市场的「AI 编程工具」卡片在桌面壳里点击时阻止 WebView 导航，用 `tauri-plugin-opener` 交给系统浏览器；capability 只放开 http/https/mailto/tel。
- 任务记录写应用配置目录的 `runs.json`，最多保留 50 条，重启后还在；写不进去时如实显示「这次执行没有写进任务记录」，不掩盖已经执行的结果。
- 42 个壳测试 + 1 个手动跑过的钥匙串往返（标记为 ignored）。
- 打包：`bundle.active = true`、`targets: ["dmg"]`，图标由 `pnpm tauri icon` 生成；`pnpm tauri build --bundles dmg` 产出 `apps/desktop/src-tauri/target/release/bundle/dmg/EnvPilot_0.1.0_aarch64.dmg`（5.0 MiB / 5,240,939 字节，二进制里能查到 `cancel_execution`、`execution-progress`、`ENVPILOT_LOGIN_ENV` 与 `plugin:opener|open_url`）。`hdiutil verify` 校验和 VALID；只读挂载后含 `EnvPilot.app` 与 `Applications` 链接，`CFBundleShortVersionString` 0.1.0、`CFBundleIdentifier` dev.envpilot.desktop、`CFBundleIconFile` icon.icns；`codesign -dv` 显示 adhoc，即未签名。设置页「安装与首次打开」写明首次打开要在「系统设置 → 隐私与安全性」点「仍要打开」。`.github/workflows/build-dmg.yml` 已写（tag 或手动触发，`CI=true` 跳过 Finder 排版并上传 dmg），但没有推送，Workflow 未在 Actions 上实跑。

## 二、验证情况

| 项 | 结果 |
| --- | --- |
| `cargo test --workspace`（引擎） | 154 通过，0 失败 |
| Finder 式 PATH 扫描（`PATH=/usr/bin:/bin`） | `brew_prefix` `/opt/homebrew`；Node 24.22.3（nvm）、`onPath = true`；MySQL 仍报「已安装但不在 PATH」 |
| 最小环境登录 shell 探测（`env -i HOME=… SHELL=/bin/zsh PATH=/usr/bin:/bin`） | 输出里有阿里云 `HOMEBREW_API_DOMAIN` / `HOMEBREW_BOTTLE_DOMAIN`，应用会把这些变量交给子进程 |
| 取消清理进程树 | 单测：直接子进程退出后，同组孙进程也会被 KILL；现场遗留的孤儿 curl 已清理 |
| `cargo test`（桌面壳） | 42 通过，1 ignored |
| `cargo clippy --all-targets -- -D warnings`（两个 workspace） | 无告警 |
| `pnpm build` | 通过 |
| `pnpm tauri build --bundles dmg` | 通过，产出 5.0 MiB（5,240,939 字节）的 `EnvPilot_0.1.0_aarch64.dmg`（含实时输出、取消、登录 shell 环境传递与外链 opener，二进制里能查到 `cancel_execution` / `execution-progress` / `ENVPILOT_LOGIN_ENV` / `plugin:opener|open_url`）；`hdiutil verify` 校验和 VALID；`CI=true` 构建 |
| `pnpm lint` | 0 error（46 warnings；新增 1 条 `lib/execution.ts` 的 `react(set-state-in-effect)`） |
| 浏览器验证 | 临时 IPC stub 注入（结构按真实 payload，执行事件按真实事件形状推送），验证后 stub 与 dev server 已删除；外链点击验证了 `plugin:opener|open_url` 被调用且页面不跳转 |

浏览器里确认过的行为：

- Python 卡片默认选中生效版本 3.15.2 时按钮为「已是该版本」且禁用；选 3.14.10 后变「切换到此版本」；点开计划标题为「切换 Python」，步骤是 install python@3.14 → unlink python@3.15（影响范围写明「python@3.15 本身保留」）→ link python@3.14 → 3 条只读验证。
- MySQL（官方安装包、不在 PATH）计划标题为「安装 MySQL」；起服务步骤标「系统态写 / 执行前需单独确认」，没确认时「执行」禁用，确认后放开。
- Go / Redis 显示「未安装」+「安装」；Go 计划为 install go → link go → `/opt/homebrew/bin/go run <tmp>/main.go`。
- `plan_goal` 报错时弹窗只显示错误、不出计划。
- 卸载：本机只有 Python（3.15.2）和 uv（0.13.13）显示「卸载」，MySQL 官方安装包与 git / java / maven / node 不显示；卸载计划标题为「卸载 Python」，步骤 `brew uninstall python@3.15` 标「破坏性 / 执行前需单独确认」，没确认时「执行」禁用，确认后放开；前端发出的 `execute_plan` 入参带 `action: 'uninstall'`、`version: null` 与已确认步骤的 `id + 影响范围`。
- 任务中心渲染落盘的记录（「卸载 python / 未执行：待确认」），记录来自 `runs.json`。
- 修复：本机真实诊断「MySQL 已安装但不在 PATH」带「生成修复计划」；计划标题「修复 MySQL」，目标行「按 playbook mysql-off-path 修复 mysql」，一步 `path-mysql`（用户态写）：`grep -Fxq 'export PATH="/usr/local/mysql/bin:$PATH"' /Users/chentao/.zshrc`、「写入 /Users/chentao/.zshrc」、影响范围写明「回滚把文件恢复成原样。新开的终端窗口才生效」；前端发出的 `plan_goal` 与 `execute_plan` 入参都带 `action: 'repair'` 与 `playbook: 'mysql-off-path'`；执行结果面板显示「计划里的 1 步全部成功。」，关掉弹窗触发重新扫描；任务中心渲染「修复 mysql / 全部成功」并显示写入的文件。
- 失败归因：执行结果里点「让模型归因」，显示「模型选中 mysql-off-path：命令不在 PATH」、playbook 的真实原因与修法、「按当前快照能出 1 步修复计划」；前端发出的 `explain_failure` 入参为 `{ tool: 'mysql', step: '<失败步骤说明>', reason: '命令退出码 1 …' }`；点「用这个修复计划」后计划被替换成后端按当前快照生成的真实修复计划（`path-mysql`、`grep -Fxq … ~/.zshrc`、写入文件与影响范围），执行结果区清空；弹窗关掉后重新扫描。归因的模型回复用固定 JSON 驱动，计划与原因文本来自仓库与真实 planner。
- 执行进度与取消：Redis 安装计划共 4 步，执行时进度条依次显示「已完成 0 / 4 步」→「已完成 1 / 4 步」……直到 100%；执行中点「取消执行」后按钮变「正在取消…」、进度显示「正在回滚 1 项改动」，结果块显示「执行时收到取消，已按 journal 逆序回滚」并列出「install-redis：已撤销」；重新执行时清空上一次的进度与结果，不再残留旧面板。
- 实时输出与秒表：安装 Git 的执行过程中，进度条下方出现「已用时 N 秒」，并随事件依次显示 `==> Downloading …`、`==> Pouring git--2.51.0.arm64_sequoia.bottle.tar.gz`；输出行不带 ANSI 颜色码，执行结束后清空，结果区显示「计划里的 2 步全部成功」。
- 外链跳转：软件市场切到「AI 编程工具」，点 Claude Code 卡片后页面仍停在本地，stub 记录到的调用是 `plugin:opener|open_url`，参数为 `https://claude.com/product/claude-code`。

本机真实扫描结果（未执行任何安装、卸载或修复）：7 / 9 个目标工具已装；MySQL 识别为「已安装但不在 PATH」（官方安装包 9.7.4）；Python 由 Homebrew 装的 3.15.2 生效；Go、Redis 未安装；可卸载的只有 Homebrew 装的 Python 和 uv；`~/.zshrc` 未被改动。

关于「本机应该有 Redis 但没检测到」：逐项核对过，PATH（含登录 shell 合并后的 PATH）、Homebrew 前缀 / Cellar、6379 端口、运行中的进程与 Spotlight 里都没有 Redis 可执行文件；机器上的 `Docker.app` 存在但 daemon 未运行，当前范围也不检测容器。因此「未安装」是如实结果，不是误报。

## 三、没完成的部分（按影响排序）

1. **阴影与探测失败没有自动修复。** 只有 off-path 的 PATH 修复能自动执行；`shadowed-binary` 与 `probe-failed` 没有声明自动修复方式，只能按 playbook 的人工修法处理。AGENTS.md 要求每个软件有 repair，目前只有 off-path 这一种。
2. **没有在本机真实执行过安装、切版本、卸载或修复。** 计划、审批、回滚都在假 OS 适配器上回放；第一次真跑需要用户在场确认。
3. **go / redis 的版本解析正则没在真机回放过。** 装好之前，快照可能如实报「无法从探测输出里解析版本」；装好后要补 golden fixture。
4. **模型没有用真实厂商 key 端到端跑过。** 安装意图与失败归因都只用假 Chat / 固定模型回复验证过；真实端点的时延、拒答与格式偏差尚未观察。
5. **GitHub Actions 发布流程没实跑。** 已写 `.github/workflows/build-dmg.yml`（tag 或手动触发，`CI=true` 跳过 Finder 排版并上传 dmg），本地用同一命令验证过 dmg；但没有推送，Workflow 本身尚未在 Actions 上运行。
6. **playbook 只有 4 条。** 覆盖 off-path、probe-failed、shadowed 和 MySQL 专属；其它软件与症状没有条目。
7. **Windows / Linux 没开始**（当前范围之外）。

## 四、与 AGENTS.md 范围的对照

| 软件 | detect | install | verify | repair | uninstall（用户入口） |
| --- | --- | --- | --- | --- | --- |
| git / go / java / maven / mysql / node / python / redis / uv | ✅ | ✅ | ✅ | ✅（仅 off-path 的 PATH 修复） | ✅（只卸 Homebrew 装的，其它来源拒绝） |

安全不变量里，第 6 条（下载校验官方来源与哈希）目前没有对应环节：v1 安装器只用 Homebrew formula，没有直连下载；这是已定取舍，不是遗漏。
