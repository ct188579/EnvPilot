export const en: Record<string, string> = {
  // 统计卡片
  '已装工具': 'Installed',
  '共 {n} 个目标': '{n} targets tracked',
  '有隐患': 'Needs attention',
  '能用但不干净': 'Works, but not clean',
  '故障': 'Broken',
  '需要修复': 'Needs repair',
  '未安装': 'Not installed',
  '可从软件市场安装': 'Installable from the marketplace',

  // 分类与搜索
  '全部': 'All',
  '数据库': 'Databases',
  '工具': 'Tools',
  'AI 开发环境': 'AI environment',
  '搜索已安装软件': 'Search installed software',
  '搜索名称或路径': 'Search name or path',

  // 表格
  '已安装软件': 'Installed software',
  '软件': 'Software',
  '版本': 'Version',
  '解析路径': 'Resolved path',
  '包管理器': 'Package manager',
  '状态': 'Status',
  '没有匹配的工具': 'No matching tools',
  '解析不出版本': 'Version unreadable',
  '被遮住': 'Shadowed',
  '判断能不能用看解析路径，不看是否安装：被 PATH 里更靠前的同名二进制遮住时，版本号会骗人。':
    'Judge by resolved path, not by whether it is installed: when a same-named binary earlier in PATH shadows it, the version number lies.',

  // 包管理器（后端中文枚举）
  '官方安装包': 'Official installer',
  'Homebrew': 'Homebrew',
  '官方安装脚本': 'Official install script',
  '系统自带': 'System built-in',
  '手动安装': 'Manual install',
  'nvm': 'nvm',
  'Volta': 'Volta',
  'asdf': 'asdf',
  'mise': 'mise',
}
