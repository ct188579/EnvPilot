export const en: Record<string, string> = {
  欢迎回来: 'Welcome back',
  你的环境: 'Your environment',
  重新扫描: 'Rescan',
  重新扫描环境: 'Rescan environment',
  查看环境明细: 'View environment details',
  安装新软件: 'Install new software',
  '打开 AI 救援': 'Open AI rescue',
  快速操作: 'Quick actions',
  执行前都会先生成计划: 'A plan is always generated before anything runs',

  系统: 'System',
  架构: 'Architecture',
  内存: 'Memory',
  硬件: 'Hardware',
  'Homebrew 前缀': 'Homebrew prefix',
  '未安装 Homebrew': 'Homebrew not installed',
  探测不到: 'Could not detect',
  全部设置: 'All settings',
  上次扫描: 'Last scan',

  环境健康度: 'Environment health',
  '正常 {ok} · 有隐患 {warning} · 故障 {error}':
    'Healthy {ok} · At risk {warning} · Broken {error}',
  给不出分: 'Not scored',
  状态良好: 'Looking good',
  有隐患: 'At risk',
  需要修复: 'Needs repair',
  分: 'pts',
  '只看已安装的工具能不能用：正常记满分，有隐患记一半，故障记零分；未安装不参与评分。':
    'Only counts installed tools and whether they work: healthy scores full, at risk scores half, broken scores zero; not installed is left out.',
  健康度趋势: 'Health trend',
  '每次扫描记一条，只存在本机': 'One entry per scan, stored only on this device',
  '最近 {n} 次': 'Last {n} scans',
  '历史读写失败：{reason}': 'Could not read or write history: {reason}',
  '读不出历史，所以画不出趋势。': 'History cannot be read, so no trend can be drawn.',
  '至少扫描两次、而且两次都有分，才画得出趋势。':
    'A trend needs at least two scans, and both must have a score.',

  已装工具: 'Installed tools',
  '共 {n} 个目标工具': '{n} target tools in total',
  '{installed} / {total} 个目标工具': '{installed} / {total} target tools',
  全部就绪: 'All ready',
  '{n} 个未安装': '{n} not installed',
  '/ {n} 个': '/ {n}',
  '是否安装不等于能不能用：被 PATH 里更靠前的同名二进制遮住时，版本号会骗人。':
    'Installed does not mean working: when a same-named binary earlier in PATH shadows it, the version number lies.',

  待处理问题: 'Open issues',
  每条结论都引用了证据: 'Every conclusion cites its evidence',
  没有发现问题: 'Nothing found',
  '{n} 个待处理': '{n} open',
  '{n} 个 · {broken} 个工具故障': '{n} open · {broken} tools broken',
  '这次扫描没有发现阴影、PATH 缺失或探测失败。':
    'This scan found no shadowing, missing PATH entries, or failed probes.',
  '阴影、PATH 缺失、探测失败': 'Shadowing, missing PATH entries, failed probes',
  '证据：{value}': 'Evidence: {value}',
  生成修复计划: 'Generate repair plan',
  个问题: 'issues',
  '每条结论都引用快照里的证据：解析路径、探测输出、PATH 顺序。':
    'Every conclusion cites evidence from the snapshot: resolved paths, probe output, PATH order.',
  '修复计划由 planner 从 manifest 生成；执行前会展示每一步的命令和影响范围。':
    'The planner builds the repair plan from manifests; every command and its scope is shown before execution.',

  磁盘: 'Disk',
  '剩余 {free} / 共 {total}': '{free} free / {total} total',
  已用: 'Used',
  '已用 {percent}%': '{percent}% used',
  未知: 'Unknown',
  总容量: 'Total capacity',
  'macOS 会尽量把内存拿去做缓存，这里只报总容量，不报占用。':
    'macOS uses memory for caching as much as it can, so only the total is reported here, not usage.',

  任务: 'Tasks',
  空闲: 'Idle',
  查看任务中心: 'View task center',
  '还没有执行记录。在 AI 救援里执行计划后，每一步的命令、结果和回滚会出现在任务中心。':
    'No runs yet. After you execute a plan in AI rescue, each command, result, and rollback shows up in the task center.',

  '修复 {tool}': 'Repair {tool}',
  '正在出计划…': 'Building the plan…',
  '当前页面不在桌面壳里运行，生成不了计划':
    'This page is not running inside the desktop shell, so a plan cannot be generated',
  '修复方式由 playbook 声明，命令由仓库展开；执行前会按当前快照重新生成计划。':
    'The playbook declares how to repair and the repository expands the commands; the plan is regenerated from the current snapshot before execution.',
}
