export const en: Record<string, string> = {
  // 执行结果
  '全部成功': 'All steps succeeded',
  '未执行：待确认': 'Not executed: confirmation pending',
  '失败并已回滚': 'Failed and rolled back',
  '已取消并回滚': 'Cancelled and rolled back',

  // 页面状态
  '读不到执行记录': 'Could not read run records',
  '当前页面不在桌面壳里运行，读不到执行记录':
    'This page is not running inside the desktop shell, so run records are unavailable.',
  '正在读取执行记录…': 'Reading run records…',
  '还没有执行记录': 'No run records yet',
  '在 AI 救援里生成计划并执行后，每一步的命令、结果和回滚都会出现在这里。记录写在应用配置目录里，重启后还在，最多保留最近 50 条。':
    'Once you generate and execute a plan in AI Rescue, every step’s command, result, and rollback shows up here. Records live in the app config directory, survive restarts, and keep the latest 50 entries.',
  '共 {n} 条执行记录，最新的在最前面。记录写在应用配置目录里，重启后还在，最多保留最近 50 条。':
    '{n} run records, newest first. Records live in the app config directory, survive restarts, and keep the latest 50 entries.',

  // 目标动作
  '安装': 'Install',
  '卸载': 'Uninstall',
  '修复': 'Repair',

  // 步骤与结果明细
  '写入 {file}': 'Write {file}',
  '{step} 是{risk}步骤，没拿到确认，这次没有执行任何命令。':
    '{step} is a {risk} step; without confirmation, nothing was executed this time.',
  '{step} 失败：{reason}': '{step} failed: {reason}',
  '{step}：已撤销': '{step}: reverted',
  '{step}：撤销失败：{reason}': '{step}: rollback failed: {reason}',
  '{step} 执行时收到取消': '{step} was cancelled while running',
  '在步骤之间收到取消': 'Cancelled between steps',

  // 风险级（后端中文枚举）
  '只读': 'read-only',
  '用户态写': 'user-level write',
  '系统态写': 'system-level write',
  '破坏性': 'destructive',
  '不可逆': 'irreversible',
}
