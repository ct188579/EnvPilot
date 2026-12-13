export const en: Record<string, string> = {
  '这里只处理诊断出来的环境问题：原因和修法来自人工审核的 playbook，命令由 planner 从 manifest 展开，执行前逐条确认。':
    'Only diagnosed environment issues are handled here: causes and fixes come from reviewed playbooks, commands are expanded by the planner from manifests, and every step is confirmed before it runs.',
  '用 AI 救援描述问题': 'Describe it in AI Rescue',
  '这次扫描没有发现问题': 'This scan found no issues',
  '阴影、PATH 缺失和探测失败都会出现在这里；没有 playbook 覆盖的症状不会编一个原因出来。':
    'Shadowing, missing PATH entries, and failed probes all show up here; symptoms without a reviewed playbook never get an invented cause.',
  'PATH 缺失和阴影都能直接生成修复计划；探测失败只能按修法手动处理。':
    'A missing PATH entry and shadowing can both generate a repair plan; failed probes can only be handled manually following the fix.',
  原因: 'Cause',
  修法: 'Fix',
  证据: 'Evidence',
  '不在 PATH': 'Not on PATH',
  '被同名二进制遮住': 'Shadowed by a same-named binary',
  探测失败: 'Probe failed',
  '这条没有声明自动修复，按上面的修法手动处理。':
    'No automatic repair is declared for this one; follow the fix above manually.',
}
