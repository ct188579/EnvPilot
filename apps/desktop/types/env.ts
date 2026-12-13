export type Health = 'ok' | 'warning' | 'error' | 'absent'

export type RiskLevel = '只读' | '用户态写' | '系统态写' | '破坏性' | '不可逆'

export type ToolCategory = 'language' | 'database' | 'tool' | 'ai'

/** PATH 或 search_dirs 里找到的一条同名二进制。 */
export interface Candidate {
  path: string
  /** 跟随符号链接后的真实文件；包管理器归属按它判断。 */
  realPath: string
  manager: string
  version: string | null
  onPath: boolean
  probeError: string | null
}

/** 一次扫描得到的规范化环境状态里，单个工具的记录。 */
export interface ToolSnapshot {
  id: string
  name: string
  /** 英文名，来自 manifest；前端按当前语言选择。 */
  nameEn: string
  category: ToolCategory
  version: string | null
  /** 真实解析路径：判断能不能用看它，不看是否安装。 */
  resolvedPath: string | null
  /** 解析路径跟随符号链接后的真实文件；切版本时用它认出现在生效的是哪个 formula。 */
  realPath: string | null
  manager: string | null
  onPath: boolean
  health: Health
  /** 阴影：被 PATH 中更靠前的同名二进制遮住时，这里写被谁遮住。 */
  shadowedBy: string | null
  note: string | null
  candidates: Candidate[]
}

export interface SystemInfo {
  os: string
  osVersion: string | null
  arch: string
  cpu: string | null
  gpu: string | null
  memoryBytes: number | null
  diskTotalBytes: number | null
  diskFreeBytes: number | null
  homebrewPrefix: string | null
}

export interface Snapshot {
  system: SystemInfo
  tools: ToolSnapshot[]
}

/** 软件市场里的一条：manifest 的静态信息 + 这次扫描的安装状态。 */
export interface CatalogItem {
  id: string
  name: string
  nameEn: string
  category: ToolCategory
  summary: string
  summaryEn: string
  manager: string
  installedManager: string | null
  versions: string[]
  installedVersion: string | null
  /** manifest 里现在生效的版本：PATH 上解析到的真实文件就来自它的 formula。 */
  activeVersion: string | null
  /** 能不能卸载：只有 Homebrew 装的才卸载，系统自带或官方安装包的不碰。 */
  removable: boolean
  /** 能不能切版本：只有 Homebrew 保留多版本；apt / dnf / winget 只有一个生效版本。 */
  switchable: boolean
  health: Health
}

/** 一套常见组合，tools 里是 manifest id，不重复描述软件。 */
export interface Stack {
  id: string
  name: string
  nameEn: string
  description: string
  descriptionEn: string
  tools: string[]
  /** 项目依赖 id，对应 Catalog.dependencies；EnvPilot 不安装这些。 */
  dependencies: string[]
}

/** 项目依赖的包生态，决定安装命令和标签。 */
export type Ecosystem =
  | 'maven'
  | 'gradle'
  | 'npm'
  | 'pnpm'
  | 'yarn'
  | 'pip'
  | 'uv'
  | 'cargo'
  | 'go'
  | 'composer'
  | 'bundler'
  | 'nuget'
  | 'pub'

/** 项目里的第三方依赖：只给声明片段和官网地址，EnvPilot 不安装。 */
export interface Dependency {
  id: string
  name: string
  nameEn: string
  ecosystem: Ecosystem
  /** 官网或官方依赖文档地址。 */
  url: string
  /** 复制到项目里的声明片段，原文展示。 */
  snippet: string
  note?: string
  noteEn?: string
}

/** EnvPilot 不安装的 AI 编程工具，只把用户带到官网；url 由仓库人工维护。 */
export interface AiTool {
  id: string
  name: string
  vendor: string
  vendorEn: string
  /** 形态：IDE / 终端 / 插件 / 办公 Agent。 */
  kind: string
  kindEn: string
  description: string
  descriptionEn: string
  url: string
  note?: string
  noteEn?: string
}

export interface Catalog {
  software: CatalogItem[]
  stacks: Stack[]
  /** 技术栈引用的项目依赖；只展示和复制声明。 */
  dependencies: Dependency[]
  aiTools: AiTool[]
}

export type ProbeState = 'absent' | 'ready' | 'error'

/** PyTorch 探测：能力结论只在装好 PyTorch 时才有，没装就是 null。 */
export interface PytorchProbe {
  state: ProbeState
  version: string | null
  cuda: boolean | null
  mps: boolean | null
  evidence: Evidence[]
  error: string | null
}

export interface OllamaProbe {
  state: ProbeState
  path: string | null
  onPath: boolean
  version: string | null
  daemon: boolean
  models: string[]
  evidence: Evidence[]
  error: string | null
}

export interface AiEnvironment {
  /** 跑 PyTorch 探测用的解释器：快照里 Python 的真实解析路径。 */
  python: string | null
  gpu: string | null
  pytorch: PytorchProbe
  ollama: OllamaProbe
}

/** 环境健康度：只看已安装的工具，正常记满分、有隐患记一半、故障记零分。 */
export interface HealthScore {
  /** 一个已安装的工具都没有时为 null，不编一个数字出来。 */
  score: number | null
  ok: number
  warning: number
  error: number
  absent: number
}

/** 一次扫描的历史记录，只存时间和当时评分。 */
export interface ScanRecord {
  /** 扫描时刻，Unix 毫秒。 */
  at: number
  score: number | null
}

export interface Environment {
  snapshot: Snapshot
  catalog: Catalog
  diagnoses: Diagnosis[]
  ai: AiEnvironment
  health: HealthScore
  history: ScanRecord[]
  /** 历史读写失败的原因；失败时 history 为空。 */
  historyError: string | null
}

export type Symptom = 'off-path' | 'shadowed' | 'probe-failed'

export type EvidenceKind = 'command-output' | 'file-contents' | 'snapshot'

/** 结论引用的一条证据；excerpt 已脱敏、已截断。 */
export interface Evidence {
  kind: EvidenceKind
  source: string
  excerpt: string
}

export interface Finding {
  conclusion: string
  evidence: Evidence[]
}

/** 后端从快照匹配 playbook 得到的诊断，原因和修法由仓库人工维护。 */
export interface Diagnosis {
  tool: string
  name: string
  symptom: Symptom
  playbook: string
  title: string
  titleEn: string
  cause: string
  causeEn: string
  fix: string
  fixEn: string
  /** 这条结论能不能自动修；null 表示只能按 fix 人工处理。 */
  repair: RepairKind | null
  finding: Finding
}

/** playbook 声明的、能由 planner 自动执行的修复方式。 */
export type RepairKind = 'path'

/** 模型选中并核对过的 playbook；repair 为空表示只能按 fix 人工处理。 */
export interface PlaybookDetail {
  title: string
  titleEn: string
  cause: string
  causeEn: string
  fix: string
  fixEn: string
  repair: RepairKind | null
}

/** 一次失败归因：模型只从已审核 playbook 里选一条，计划由 planner 出。 */
export interface FailureExplanation {
  /** 选中的 playbook；null 表示没有匹配，长尾留给人工。 */
  playbook: string | null
  /** 模型给的一句话依据。 */
  reason: string
  detail: PlaybookDetail | null
  /** 声明了自动修复时才可能有计划；出不来时看 planError。 */
  plan: PlanView | null
  planError: string | null
}

/** 问题卡显示用的一行：标题 + 证据 + 能不能自动修。 */
export interface Issue {
  id: string
  title: string
  severity: 'error' | 'warning'
  tool: string
  /** manifest 标识；生成修复计划时交给后端，模型和前端都不出命令。 */
  toolId: string
  playbook: string
  repair: RepairKind | null
  evidence: string
}

/** 计划里的一步；命令只从 manifest 展开，模型给不出命令、URL 或哈希。 */
export interface PlanStep {
  id: string
  summary: string
  risk: RiskLevel
  needsConfirmation: boolean
  scope: string
  program: string
  args: string[]
  /** 执行前会写好的文件；写文件同样先记 journal。 */
  files: string[]
}

export type PlanAction = 'install' | 'uninstall' | 'repair'

export interface PlanView {
  goal: {
    action: PlanAction
    tool: string
    version: string | null
    /** 修复用的 playbook 标识；安装和卸载为 null。 */
    playbook: string | null
  }
  steps: PlanStep[]
}

/** AI 救援里「检查环境」的一条结论：原因、修法和证据都来自人工审核的 playbook。 */
export interface DiagnosisIssue {
  id: string
  title: string
  titleEn: string
  /** 软件展示名。 */
  tool: string
  /** manifest 标识；生成修复计划时交给后端。 */
  toolId: string
  symptom: Symptom
  severity: 'error' | 'warning'
  playbook: string
  /** 声明了自动修复时才有值。 */
  repair: RepairKind | null
  cause: string
  causeEn: string
  fix: string
  fixEn: string
  evidence: string[]
}

/** 一句话的结果：能执行的计划，或者环境检测结论。 */
export type InterpretOutcome =
  | { kind: 'plan'; plan: PlanView }
  | { kind: 'diagnose'; summary: string | null; issues: DiagnosisIssue[] }

/** 用户对某一步的单独确认；scope 必须等于计划里这一步的影响范围。 */
export interface PlanApproval {
  id: string
  scope: string
}

export interface RollbackView {
  step: string
  ok: boolean
  error: string | null
}

export type ExecutionOutcome =
  | { status: 'succeeded' }
  | { status: 'needsConfirmation'; step: string; risk: RiskLevel; scope: string }
  | { status: 'failed'; step: string; reason: string; rollback: RollbackView[] }
  | { status: 'cancelled'; step: string | null; rollback: RollbackView[] }

/** 执行进度事件（`execution-progress`）的载荷。 */
export interface ExecutionProgress {
  total: number
  completed: number
  /** 正在跑（或正在回滚）的那一步的说明。 */
  current: string | null
  /** 当前命令最近几行输出，最新的在最后；只用于让用户看到命令还在动。 */
  output: string[]
  phase: 'running' | 'rollingBack'
}

export interface ExecutionView {
  /** 这次真正执行的计划；快照变了就会和之前展示的不同。 */
  plan: PlanView
  outcome: ExecutionOutcome
}

/** execute_plan 的返回：执行结果 + 这次尝试有没有写进任务记录。 */
export interface ExecuteOutput {
  execution: ExecutionView
  /** 记录写失败的原因；写失败不影响已经执行的结果。 */
  recordError: string | null
}

export interface RunRecord {
  id: number
  startedAt: number
  execution: ExecutionView
}
