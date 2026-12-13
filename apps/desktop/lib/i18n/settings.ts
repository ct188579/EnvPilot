export const en: Record<string, string> = {
  语言: 'Language',
  界面语言: 'Interface language',
  '切换后立即生效，选择会保存在本机。':
    'Takes effect immediately; the choice is saved on this device.',
  模型: 'Models',
  '还没有模型。添加后非密钥配置写进应用配置目录，API Key 存进系统钥匙串。':
    'No models yet. Non-secret settings are saved in the app config directory; the API key goes into the system keychain.',
  'Key 在系统钥匙串': 'Key in system keychain',
  '未配置 Key': 'No key configured',
  '删除 {label}': 'Delete {label}',
  添加模型: 'Add model',
  供应商: 'Provider',
  模型名称: 'Model name',
  '保存到系统钥匙串；不写日志、不上报。':
    'Stored in the system keychain; never logged or uploaded.',
  通义千问: 'Qwen',
  '智谱 GLM': 'Zhipu GLM',
  '本地 Ollama': 'Local Ollama',
  '自定义 OpenAI 兼容端点': 'Custom OpenAI-compatible endpoint',
  '已保存 {label}，Key 写入系统钥匙串':
    'Saved {label}; the key is in the system keychain',
  '已保存 {label}（未配置 Key）': 'Saved {label} (no key configured)',
  '保存失败：{reason}': 'Could not save: {reason}',
  '已删除 {label}': 'Deleted {label}',
  '删除失败：{reason}': 'Could not delete: {reason}',

  安装与首次打开: 'Install & first launch',
  'EnvPilot 分发的是未签名的 .dmg，macOS 第一次会拦下从网络下载的副本。打开「系统设置 → 隐私与安全性」，在「安全性」一栏点「仍要打开」，再确认一次即可；之后可以直接打开。':
    'EnvPilot ships as an unsigned .dmg, so macOS blocks copies downloaded from the internet the first time. Open System Settings → Privacy & Security, click "Open Anyway" under Security, and confirm once; after that it opens normally.',
  '如果「仍要打开」没有出现，先把 EnvPilot 拖进「应用程序」，再从那里打开一次。不做 Apple 开发者证书签名与公证是当前取舍：不引入付费证书，也不绕过 Gatekeeper。':
    'If "Open Anyway" does not appear, move EnvPilot into Applications first and open it from there. Signing and notarization with an Apple Developer certificate is intentionally out of scope: no paid certificate and no Gatekeeper bypass.',

  界面: 'Interface',
  新手提示: 'Beginner tips',
  '打开后，卡片会多一行解释，告诉你这个状态是怎么来的。':
    'When enabled, cards show an extra line explaining where each status comes from.',

  隐私与权限: 'Privacy & permissions',
  通用设置: 'General',
  离线优先: 'Offline first',
  '没有网络或未配置 Key 时，用本地 playbook 完成常见修复。':
    'Use local playbooks for common repairs when there is no network or API key.',
  日志脱敏: 'Redact logs',
  '发送诊断内容前移除用户名、路径中的个人信息、密钥和令牌。':
    'Remove usernames, personal paths, keys, and tokens before sending diagnostic content.',
  自动检查更新: 'Check for updates',
  '启动时检查新版本，只提示不自动安装。':
    'Check for a new version at startup; notify only, never auto-install.',
  哪些数据会离开本机: 'What leaves this machine',
  '环境快照：工具名、版本、解析路径、PATH 顺序':
    'Environment snapshot: tool names, versions, resolved paths, PATH order',
  '诊断时引用的命令输出与错误日志（已按规则脱敏）':
    'Command output and error logs referenced during diagnosis (redacted by rule)',
  '不会上传：API Key、文件内容、剪贴板、浏览器数据':
    'Never uploaded: API keys, file contents, clipboard, browser data',
}
