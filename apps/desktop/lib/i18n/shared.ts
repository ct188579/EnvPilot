export const en: Record<string, string> = {
  // 状态
  正常: 'OK',
  有隐患: 'Warning',
  故障: 'Error',
  未安装: 'Not installed',
  只读: 'Read-only',
  用户态写: 'User write',
  系统态写: 'System write',
  破坏性: 'Destructive',
  不可逆: 'Irreversible',
  '查看 {title}': 'View {title}',

  // 引擎状态
  '正在扫描环境…': 'Scanning environment…',
  '逐个探测 manifest 里的工具，只读，不改任何配置。':
    'Probing every tool in the manifests; read-only, no configuration changes.',
  没有连上引擎: 'Engine not connected',
  '当前页面不在桌面壳里运行':
    'This page is not running inside the desktop shell',
  '当前页面不在 EnvPilot 桌面壳里运行':
    'This page is not running inside the EnvPilot desktop shell',
  用: 'Use',
  '启动桌面壳后再看，这里只显示真实扫描结果。':
    'to start the desktop shell; this page only shows real scan results.',
  扫描失败: 'Scan failed',
  重试: 'Retry',

  // AI 环境
  可用: 'Ready',
  探测失败: 'Probe failed',
  证据: 'Evidence',
  '没跑任何命令，没有证据。': 'No commands were run, so there is no evidence.',
  版本: 'Version',
  探测用的解释器: 'Interpreter used for probing',
  '未找到 Python': 'Python not found',
  '不在 PATH': 'Not on PATH',
  解析路径: 'Resolved path',
  本机服务: 'Local daemon',
  连得上: 'Connected',
  连不上: 'Not reachable',
  '服务连得上，但本机还没有拉过模型。':
    'The daemon is reachable, but no models have been pulled yet.',
  '本机模型（{count}）': 'Local models ({count})',
  'GPU 加速': 'GPU acceleration',
  硬件: 'Hardware',
  探测不到: 'Not detected',
  'MPS（Apple 芯片）': 'MPS (Apple silicon)',
  '未探测（没装 PyTorch）': 'Not probed (PyTorch not installed)',
  不可用: 'Unavailable',
  硬件来自: 'Hardware comes from',
  '；加速能力由 PyTorch 真调':
    '; acceleration is determined by actually calling',
  与: 'and',
  '得到，只有版本号不算。': ', not by the version string.',

  // 模型读取错误
  '当前页面不在桌面壳里运行，读不到已保存的模型':
    'This page is not running inside the desktop shell, so saved models cannot be read',
  '当前页面不在桌面壳里运行，模型配置不会保存':
    'This page is not running inside the desktop shell, so model settings will not be saved',
  '当前页面不在桌面壳里运行，删不掉已保存的模型':
    'This page is not running inside the desktop shell, so saved models cannot be deleted',

  // 失败归因
  '当前页面不在桌面壳里运行，生成不了归因':
    'This page is not running inside the desktop shell, so failure attribution is unavailable',
  '正在归因…': 'Analyzing…',
  让模型归因: 'Ask the model',
  '模型没有从已审核的 playbook 里找到匹配：{reason}。这类长尾问题按日志人工处理。':
    'The model found no match among reviewed playbooks: {reason}. Handle this long-tail case manually from the logs.',
  '模型没有从已审核的 playbook 里找到匹配。这类长尾问题按日志人工处理。':
    'The model found no match among reviewed playbooks. Handle this long-tail case manually from the logs.',
  '模型选中 {playbook}：{reason}': 'Model selected {playbook}: {reason}',
  '模型选中 {playbook}': 'Model selected {playbook}',
  '原因：{cause}': 'Cause: {cause}',
  '修法：{fix}': 'Fix: {fix}',
  '按当前快照能出 {count} 步修复计划，执行前会展示命令和影响范围。':
    'The current snapshot supports a {count}-step repair plan; commands and impact will be shown before execution.',
  用这个修复计划: 'Use this repair plan',
  '现在出不了修复计划：{error}': 'No repair plan right now: {error}',
  '这条 playbook 没有声明可自动执行的修复，按上面的修法处理。':
    'This playbook declares no automatic repair; follow the fix above.',

  // 计划面板
  '卸载 {tool}': 'Uninstall {tool}',
  '按 playbook {playbook} 修复 {tool}': 'Repair {tool} with playbook {playbook}',
  '安装 {tool} {version}': 'Install {tool} {version}',
  '安装 {tool}': 'Install {tool}',
  '已用时 {seconds} 秒': 'Elapsed {seconds}s',
  '目标：{goal}。每条命令都由仓库里的 manifest 展开。':
    'Goal: {goal}. Every command is expanded from the repository manifests.',
  '补齐队列里还剩 {count} 个软件。': '{count} more tools remain in the fill queue.',
  正在回滚: 'Rolling back',
  正在执行: 'Running',
  '正在按当前快照生成计划…': 'Generating a plan from the current snapshot…',
  '正在按 journal 逆序回滚': 'Rolling back in reverse journal order',
  '第 {current} / {total} 步：{summary}': 'Step {current} / {total}: {summary}',
  '已完成 {done} / {total} 步': 'Completed {done} / {total} steps',
  当前命令的输出: 'Current command output',
  执行前需单独确认: 'Requires separate confirmation',
  '写入 {file}': 'Write {file}',
  '影响范围：{scope}': 'Impact: {scope}',
  '已确认，点此取消': 'Confirmed; click to undo',
  确认这一步: 'Confirm this step',
  执行: 'Run',
  '正在取消…': 'Cancelling…',
  取消执行: 'Cancel run',
  取消: 'Cancel',
  '已请求取消，正在等当前命令停下，再按 journal 逆序回滚。':
    'Cancellation requested; waiting for the current command to stop, then rolling back in reverse journal order.',
  '取消会先停掉正在跑的命令，再按 journal 逆序回滚已经做过的改动。':
    'Cancelling stops the running command first, then rolls back completed changes in reverse journal order.',
  '还有 {count} 步需要单独确认，没确认完不会执行任何命令。':
    '{count} steps still need separate confirmation; no command runs until they are confirmed.',
  '执行前会按当前快照重新生成计划，对不上就停下来。':
    'The plan is regenerated from the current snapshot before execution; if it no longer matches, nothing runs.',
  执行结果: 'Execution result',
  '这次执行没有写进任务记录：{error}':
    'This run was not written to task history: {error}',
  '计划里的 {count} 步全部成功。': 'All {count} steps succeeded.',
  '「{step}」是{risk}步骤，需要你单独确认影响范围（{scope}）。这次没有执行任何命令。':
    '"{step}" is a {risk} step; confirm its impact ({scope}) separately. No commands were run.',
  '「{step}」失败：{reason}。已按 journal 逆序回滚。':
    '"{step}" failed: {reason}. Rolled back in reverse journal order.',
  已撤销: 'Undone',
  '撤销失败：{error}': 'Undo failed: {error}',
  '「{step}」执行时收到取消，已按 journal 逆序回滚。':
    '"{step}" was cancelled while running; rolled back in reverse journal order.',
  '执行在步骤之间收到取消，已按 journal 逆序回滚。':
    'Cancelled between steps; rolled back in reverse journal order.',

  // 输入框
  '说说你想装什么，或者哪儿用不了…':
    'Describe what you want to install, or what is not working…',
  '最多附带 {count} 张图片': 'Up to {count} images',
  '最多 {count} 张，单张不超过 4 MB': 'Up to {count} images, each under 4 MB',
  '移除 {name}': 'Remove {name}',
  上传图片: 'Upload image',
  看看能问什么: 'See what you can ask',
  示例问题: 'Example questions',
  试试这些: 'Try these',
  未配置模型: 'No model',
  选择模型: 'Choose model',
  模型: 'Model',
  还没有模型: 'No models yet',
  '在设置里添加供应商与 API Key 后，这里就能选。':
    'Add a provider and API key in Settings to choose one here.',
  管理模型: 'Manage models',
  发送: 'Send',
  '还没有模型，发送前先去设置里添加一个。':
    'No models yet; add one in Settings before sending.',
  'Enter 发送 · Shift + Enter 换行': 'Enter to send · Shift + Enter for a new line',
}
