export const en: Record<string, string> = {
  // 示例
  装个MySQL: 'Install MySQL',
  '装个 MySQL': 'Install MySQL',
  '帮我装一个 MySQL': 'Install MySQL for me',
  '装 Python 3.14': 'Install Python 3.14',
  '安装 Python 3.14': 'Install Python 3.14',
  检查环境: 'Check environment',
  '帮我检查一下开发环境有没有问题': 'Check whether my dev environment has any problems',
  '修一下 MySQL 的 PATH': 'Fix MySQL PATH',
  'MySQL 装了但命令找不到，帮我修一下':
    'MySQL is installed but the command is missing; please fix it',
  卸载Redis: 'Uninstall Redis',
  '卸载 Redis': 'Uninstall Redis',
  '把 Redis 卸载掉': 'Uninstall Redis',

  // 三步说明
  说一句话: 'Describe it',
  '模型只认 manifest 里的软件与版本，不自己编命令。':
    'The model only picks tools and versions from the manifests; it never invents commands.',
  先看计划: 'Review the plan',
  '每一步的命令、风险与影响范围都摊开给你看。':
    'Every command, risk level, and impact is laid out for you.',
  确认再执行: 'Confirm, then run',
  '需要确认的步骤逐条放行，失败按 journal 逆序回滚。':
    'Approve sensitive steps one by one; failures roll back in reverse journal order.',

  // 页面
  '有证据 · 有计划 · 可回滚': 'Evidence · Plan · Rollback',
  '哪里不对劲？': 'What is not working?',
  '用一句话说说你想装什么，或者哪儿用不了。模型只负责听懂目标，命令、版本和下载地址都来自仓库；执行前先给你看计划。':
    'Describe what you want to install, or what is not working. The model only maps your intent; commands, versions, and download URLs come from the repository, and you always review the plan before anything runs.',
  执行计划: 'Execution plan',
  '先确认，再执行': 'Review first, then run',
  换个问题: 'Ask something else',
  '当前页面不在桌面壳里运行，生成不了计划':
    'This page is not running inside the desktop shell, so a plan cannot be generated',
  '先在设置里添加并选一个模型': 'Add and select a model in Settings first',
  '浏览器预览：界面可以看，生成计划需要在 EnvPilot 桌面应用里操作。':
    'Browser preview: you can inspect the UI here; generating a plan requires the EnvPilot desktop app.',
  '截图会和问题一起发给模型；命令、版本与下载地址仍来自仓库 manifest。':
    'Screenshots are sent to the model with your question; commands, versions, and download URLs still come from the repository manifests.',

  // 环境检测结果
  环境检测结果: 'Environment check',
  '发现 {n} 个待处理问题': '{n} issues found',
  '阴影、PATH 缺失和探测失败都没有出现；没装的东西不参与诊断。':
    'No shadowing, missing PATH entries, or failed probes; tools that are not installed are left out.',
  '原因：{value}': 'Cause: {value}',
  '修法：{value}': 'Fix: {value}',
  '原因、修法和证据都来自人工审核的 playbook；修复计划由 planner 从 manifest 展开，执行前要你逐条确认。':
    'Causes, fixes, and evidence all come from reviewed playbooks; repair plans are expanded by the planner from manifests and every step waits for your confirmation.',
}
