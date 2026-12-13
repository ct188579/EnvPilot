import { Card } from '@/components/app/card'
import { useModels } from '@/components/app/models'
import { useTips } from '@/components/app/tips'
import { Button } from '@/components/base/buttons/button'
import { Input } from '@/components/base/input/input'
import {
  SegmentedControl,
  SegmentedControlItem,
} from '@/components/base/segmented-control/segmented-control'
import { Select, SelectItem } from '@/components/base/select/select'
import { Switch } from '@/components/base/switch/switch'
import { toast } from '@/components/base/toast/toast'
import { useI18n } from '@/lib/i18n'
import { RiDeleteBinLine, RiKey2Line, RiLinksLine } from '@remixicon/react'
import { useState, type ReactNode } from 'react'

const providers = [
  { id: 'deepseek', label: 'DeepSeek', baseUrl: 'https://api.deepseek.com/v1' },
  { id: 'qwen', label: '通义千问', baseUrl: 'https://dashscope.aliyuncs.com/compatible-mode/v1' },
  { id: 'zhipu', label: '智谱 GLM', baseUrl: 'https://open.bigmodel.cn/api/paas/v4' },
  { id: 'ollama', label: '本地 Ollama', baseUrl: 'http://localhost:11434/v1' },
  { id: 'custom', label: '自定义 OpenAI 兼容端点', baseUrl: '' },
]

const dataLeavingMachine = [
  '环境快照：工具名、版本、解析路径、PATH 顺序',
  '诊断时引用的命令输出与错误日志（已按规则脱敏）',
  '不会上传：API Key、文件内容、剪贴板、浏览器数据',
]

function SettingRow({
  title,
  description,
  children,
}: {
  title: string
  description: string
  children: ReactNode
}) {
  return (
    <div className="flex items-center justify-between gap-4">
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="text-body-medium text-text-primary">{title}</span>
        <span className="text-body-regular text-text-tertiary">{description}</span>
      </div>
      {children}
    </div>
  )
}

export function SettingsPage() {
  const { t, locale, setLocale } = useI18n()
  const { models, error, addModel, removeModel } = useModels()
  const { enabled: tips, setEnabled: setTips } = useTips()
  const [provider, setProvider] = useState('deepseek')
  const [modelName, setModelName] = useState('')
  const [baseUrl, setBaseUrl] = useState(providers[0].baseUrl)
  const [apiKey, setApiKey] = useState('')
  const [offlineFirst, setOfflineFirst] = useState(true)
  const [redactLogs, setRedactLogs] = useState(true)
  const [autoUpdate, setAutoUpdate] = useState(false)

  function selectProvider(key: string) {
    setProvider(key)
    const found = providers.find((item) => item.id === key)
    if (found) setBaseUrl(found.baseUrl)
  }

  async function add() {
    const label = modelName.trim()
    if (!label) return

    try {
      const saved = await addModel({
        label,
        provider,
        baseUrl: baseUrl.trim(),
        name: label,
        apiKey: apiKey.trim() ? apiKey : undefined,
      })
      setModelName('')
      setApiKey('')
      toast.success(
        saved.hasKey
          ? t('已保存 {label}，Key 写入系统钥匙串', { label })
          : t('已保存 {label}（未配置 Key）', { label }),
      )
    } catch (reason) {
      toast.error(
        t('保存失败：{reason}', {
          reason: reason instanceof Error ? reason.message : String(reason),
        }),
      )
    }
  }

  async function remove(id: string, label: string) {
    try {
      await removeModel(id)
      toast.success(t('已删除 {label}', { label }))
    } catch (reason) {
      toast.error(
        t('删除失败：{reason}', {
          reason: reason instanceof Error ? reason.message : String(reason),
        }),
      )
    }
  }

  function providerLabel(id: string) {
    const found = providers.find((item) => item.id === id)
    return found ? t(found.label) : id
  }

  return (
    <div className="flex max-w-3xl flex-col gap-4">
      <Card className="flex flex-col gap-5 p-5">
        <h2 className="text-title-3-semibold text-text-primary">{t('语言')}</h2>

        <SettingRow
          title={t('界面语言')}
          description={t('切换后立即生效，选择会保存在本机。')}
        >
          <SegmentedControl
            aria-label={t('界面语言')}
            selectedKeys={[locale]}
            onSelectionChange={(keys) => {
              setLocale([...keys][0] === 'en' ? 'en' : 'zh')
            }}
          >
            <SegmentedControlItem id="zh">中文</SegmentedControlItem>
            <SegmentedControlItem id="en">English</SegmentedControlItem>
          </SegmentedControl>
        </SettingRow>
      </Card>

      <Card className="flex flex-col gap-4 p-5">
        <h2 className="text-title-3-semibold text-text-primary">{t('模型')}</h2>

        {models.length === 0 ? (
          <p className="text-body-regular text-text-tertiary">
            {t('还没有模型。添加后非密钥配置写进应用配置目录，API Key 存进系统钥匙串。')}
          </p>
        ) : (
          <ul className="flex flex-col gap-2">
            {models.map((model) => (
              <li
                key={model.id}
                className="noir-tile flex items-center justify-between gap-3 rounded-2xl p-3"
              >
                <div className="flex min-w-0 flex-col gap-1">
                  <span className="text-body-medium text-text-primary">{model.label}</span>
                  <span className="truncate text-caption-1-regular text-text-tertiary">
                    {providerLabel(model.provider)} · {model.name} ·{' '}
                    {model.hasKey ? t('Key 在系统钥匙串') : t('未配置 Key')}
                  </span>
                </div>
                <Button
                  variant="ghost"
                  size="xs"
                  iconOnly
                  leadingIcon={RiDeleteBinLine}
                  aria-label={t('删除 {label}', { label: model.label })}
                  onClick={() => void remove(model.id, model.label)}
                />
              </li>
            ))}
          </ul>
        )}

        {error && <p className="text-body-regular text-text-error-primary">{error}</p>}

        <div className="flex flex-col gap-4 border-t border-separator-border pt-4">
          <p className="text-caption-2-semibold tracking-wider text-text-tertiary uppercase">
            {t('添加模型')}
          </p>

          <Select
            label={t('供应商')}
            selectedKey={provider}
            onSelectionChange={(key) => selectProvider(String(key))}
          >
            {providers.map((item) => (
              <SelectItem key={item.id} id={item.id}>
                {t(item.label)}
              </SelectItem>
            ))}
          </Select>

          <Input
            label={t('模型名称')}
            value={modelName}
            onChange={setModelName}
            placeholder="deepseek-chat"
          />

          <Input
            label="Base URL"
            leadingIcon={RiLinksLine}
            value={baseUrl}
            onChange={setBaseUrl}
            placeholder="https://api.example.com/v1"
          />

          <Input
            label="API Key"
            type="password"
            leadingIcon={RiKey2Line}
            value={apiKey}
            onChange={setApiKey}
            placeholder="sk-..."
            hint={t('保存到系统钥匙串；不写日志、不上报。')}
          />

          <Button
            className="self-start"
            size="small"
            disabled={modelName.trim().length === 0 || baseUrl.trim().length === 0}
            onClick={() => void add()}
          >
            {t('添加模型')}
          </Button>
        </div>
      </Card>

      <Card className="flex flex-col gap-3 p-5">
        <h2 className="text-title-3-semibold text-text-primary">{t('安装与首次打开')}</h2>

        <p className="text-body-regular text-text-secondary">
          {t(
            'EnvPilot 分发的是未签名的 .dmg，macOS 第一次会拦下从网络下载的副本。打开「系统设置 → 隐私与安全性」，在「安全性」一栏点「仍要打开」，再确认一次即可；之后可以直接打开。',
          )}
        </p>
        <p className="text-caption-1-regular text-text-tertiary">
          {t(
            '如果「仍要打开」没有出现，先把 EnvPilot 拖进「应用程序」，再从那里打开一次。不做 Apple 开发者证书签名与公证是当前取舍：不引入付费证书，也不绕过 Gatekeeper。',
          )}
        </p>
      </Card>

      <Card className="flex flex-col gap-5 p-5">
        <h2 className="text-title-3-semibold text-text-primary">{t('界面')}</h2>

        <SettingRow
          title={t('新手提示')}
          description={t('打开后，卡片会多一行解释，告诉你这个状态是怎么来的。')}
        >
          <Switch isSelected={tips} onChange={setTips} aria-label={t('新手提示')} />
        </SettingRow>
      </Card>

      <Card className="flex flex-col gap-5 p-5">
        <h2 className="text-title-3-semibold text-text-primary">{t('隐私与权限')}</h2>

        <div className="flex flex-col gap-4">
          <p className="text-caption-2-semibold tracking-wider text-text-tertiary uppercase">
            {t('通用设置')}
          </p>

          <SettingRow
            title={t('离线优先')}
            description={t('没有网络或未配置 Key 时，用本地 playbook 完成常见修复。')}
          >
            <Switch
              isSelected={offlineFirst}
              onChange={setOfflineFirst}
              aria-label={t('离线优先')}
            />
          </SettingRow>

          <SettingRow
            title={t('日志脱敏')}
            description={t('发送诊断内容前移除用户名、路径中的个人信息、密钥和令牌。')}
          >
            <Switch
              isSelected={redactLogs}
              onChange={setRedactLogs}
              aria-label={t('日志脱敏')}
            />
          </SettingRow>

          <SettingRow
            title={t('自动检查更新')}
            description={t('启动时检查新版本，只提示不自动安装。')}
          >
            <Switch
              isSelected={autoUpdate}
              onChange={setAutoUpdate}
              aria-label={t('自动检查更新')}
            />
          </SettingRow>
        </div>

        <div className="flex flex-col gap-2">
          <p className="text-caption-2-semibold tracking-wider text-text-tertiary uppercase">
            {t('哪些数据会离开本机')}
          </p>
          <ul className="flex flex-col gap-1">
            {dataLeavingMachine.map((line) => (
              <li key={line} className="text-body-regular text-text-secondary">
                {t(line)}
              </li>
            ))}
          </ul>
        </div>
      </Card>
    </div>
  )
}
