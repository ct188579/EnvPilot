import { Card } from '@/components/app/card'
import { EngineStatus } from '@/components/app/engine-status'
import { StatusLine } from '@/components/app/metrics'
import { PlanPanel } from '@/components/app/plan-panel'
import { Hint } from '@/components/app/tips'
import { Chip } from '@/components/base/badges/chip'
import { Button } from '@/components/base/buttons/button'
import { Modal, ModalBody, ModalHeader } from '@/components/base/modal/modal'
import { SearchField } from '@/components/base/search-field/search-field'
import { Select, SelectItem } from '@/components/base/select/select'
import { Tab, TabList, Tabs } from '@/components/base/tabs/tabs'
import { inDesktopShell } from '@/lib/desktop'
import { useEngine } from '@/lib/engine'
import { cancelExecution, useExecutionProgress } from '@/lib/execution'
import { localized, useI18n } from '@/lib/i18n'
import type {
  AiTool,
  CatalogItem,
  Dependency,
  ExecuteOutput,
  ExecutionView,
  PlanAction,
  PlanApproval,
  PlanView,
  Stack,
} from '@/types/env'
import {
  RiArrowRightLine,
  RiCheckLine,
  RiDeleteBinLine,
  RiDownload2Line,
  RiExternalLinkLine,
  RiFileCopyLine,
} from '@remixicon/react'
import { invoke } from '@tauri-apps/api/core'
import { openUrl } from '@tauri-apps/plugin-opener'
import { useState } from 'react'

const sections = [
  {
    id: 'software',
    label: '软件',
    description: '单个软件安装或切版本，下载地址、版本和哈希来自人工审核的 manifest。',
  },
  { id: 'ai-tool', label: 'AI 编程工具', description: '点击卡片跳到官网，地址由仓库人工维护，模型不生成。' },
  { id: 'stack', label: '技术栈', description: '一套常见组合，缺的软件一次补齐。' },
] as const

type SectionId = (typeof sections)[number]['id']

const categories = [
  { id: 'all', label: '全部' },
  { id: 'language', label: '语言' },
  { id: 'database', label: '数据库' },
  { id: 'tool', label: '工具' },
] as const

/** 一次目标：只带动作、manifest 标识和版本，命令由后端从 manifest 展开。 */
interface GoalInput {
  action: PlanAction
  tool: string
  version: string | null
}

/** 按首字母排：拉丁字母按 A–Z，中文按拼音，混排时拉丁在前。 */
function byName<T extends { name: string }>(list: T[]) {
  const collator = new Intl.Collator('zh-Hans-CN')
  const group = (name: string) => (/^\p{Script=Latin}/u.test(name) ? 0 : 1)
  return [...list].sort(
    (a, b) => group(a.name) - group(b.name) || collator.compare(a.name, b.name),
  )
}

/** 技术栈只写 manifest id，清单按平台分发：本平台没有的软件在这里单独列出来。 */
function splitStack(stack: Stack, software: CatalogItem[]) {
  const items = stack.tools
    .map((id) => software.find((item) => item.id === id))
    .filter((item): item is CatalogItem => Boolean(item))
  return {
    items: byName(items),
    unsupported: stack.tools.filter((id) => !software.some((item) => item.id === id)),
    missing: items.filter((item) => item.health === 'absent'),
  }
}

function installedLabel(
  item: CatalogItem,
  t: (text: string, vars?: Record<string, string | number>) => string,
): string {
  if (item.health === 'absent') return t('未安装')
  return item.installedVersion
    ? t('已装 {version}', { version: item.installedVersion })
    : t('已装，版本未知')
}

/** 官网地址交给系统浏览器：桌面壳的 WebView 不能直接开新窗口。 */
function openSite(url: string) {
  if (inDesktopShell()) void openUrl(url)
  else window.open(url, '_blank', 'noopener,noreferrer')
}

function StackCard({
  stack,
  software,
  busy,
  onOpen,
  onFill,
}: {
  stack: Stack
  software: CatalogItem[]
  busy: boolean
  onOpen: (stack: Stack) => void
  onFill: (goals: GoalInput[]) => void
}) {
  const { t, locale } = useI18n()
  const name = localized(locale, stack.name, stack.nameEn)
  const description = localized(locale, stack.description, stack.descriptionEn)
  const { items, unsupported, missing } = splitStack(stack, software)

  return (
    <Card className="flex flex-col gap-4 p-5">
      <div className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-1">
          <h3 className="text-title-3-semibold text-text-primary">{name}</h3>
          <p className="text-body-regular text-text-tertiary">{description}</p>
        </div>
        {/* 缺的能装，本平台没有的装不了：两种都要说出来，不能报「已就绪」。 */}
        {missing.length > 0 ? (
          <Chip color="yellow" variant="subtle">
            {t('缺 {n} 个', { n: missing.length })}
          </Chip>
        ) : unsupported.length > 0 ? (
          <Chip color="neutral" variant="subtle">
            {t('本平台没有 {n} 项', { n: unsupported.length })}
          </Chip>
        ) : (
          <Chip color="lime" variant="subtle">
            {t('已就绪')}
          </Chip>
        )}
      </div>

      <ul className="flex flex-col gap-2">
        {items.map((item) => (
          <li
            key={item.id}
            className="noir-tile flex items-center justify-between gap-3 rounded-xl px-3 py-2"
          >
            <span className="text-body-medium text-text-primary">
              {localized(locale, item.name, item.nameEn)}
            </span>
            <span className="text-caption-1-regular text-text-tertiary">
              {installedLabel(item, t)}
            </span>
          </li>
        ))}
        {unsupported.map((id) => (
          <li
            key={id}
            className="noir-tile flex items-center justify-between gap-3 rounded-xl px-3 py-2"
          >
            <span className="text-body-medium text-text-tertiary">{id}</span>
            <span className="text-caption-1-regular text-text-tertiary">{t('本平台没有')}</span>
          </li>
        ))}
      </ul>

      <Hint>{t('技术栈只决定装哪些软件；每一步仍然单独确认，随时可以回滚。')}</Hint>

      <div className="flex flex-wrap items-end justify-between gap-3">
        <div className="flex flex-col gap-0.5">
          <span className="text-caption-1-regular text-text-tertiary">
            {unsupported.length > 0
              ? t('{ready}/{total} 已就绪 · 本平台没有 {n} 项', {
                  ready: items.length - missing.length,
                  total: items.length,
                  n: unsupported.length,
                })
              : t('{ready}/{total} 已就绪', {
                  ready: items.length - missing.length,
                  total: items.length,
                })}
          </span>
          <span className="text-caption-1-regular text-text-tertiary">
            {t('外加 {n} 个项目依赖', { n: stack.dependencies.length })}
          </span>
        </div>
        <div className="flex items-center gap-2">
          <Button
            size="small"
            variant="ghost"
            trailingIcon={RiArrowRightLine}
            onClick={() => onOpen(stack)}
          >
            {t('查看详情')}
          </Button>
          <Button
            size="small"
            variant={missing.length === 0 ? 'secondary' : 'primary'}
            leadingIcon={RiDownload2Line}
            disabled={busy || missing.length === 0}
            onClick={() =>
              onFill(
                missing.map((item) => ({
                  action: 'install',
                  tool: item.id,
                  version: item.versions[0],
                })),
              )
            }
          >
            {missing.length === 0
              ? unsupported.length === 0
                ? t('全部就绪')
                : t('没有可装的软件')
              : t('补齐缺失')}
          </Button>
        </div>
      </div>
    </Card>
  )
}

/** 技术栈详情：上面是 EnvPilot 能装的软件，下面是项目里要自己加的依赖。 */
function StackDetail({
  stack,
  software,
  dependencies,
  busy,
  onFill,
}: {
  stack: Stack
  software: CatalogItem[]
  dependencies: Dependency[]
  busy: boolean
  onFill: (goals: GoalInput[]) => void
}) {
  const { t, locale } = useI18n()
  const [copied, setCopied] = useState<string | null>(null)
  const { items, unsupported, missing } = splitStack(stack, software)
  const linked = stack.dependencies
    .map((id) => dependencies.find((item) => item.id === id))
    .filter((item): item is Dependency => Boolean(item))

  async function copy(dependency: Dependency) {
    try {
      await navigator.clipboard.writeText(dependency.snippet)
      setCopied(dependency.id)
      window.setTimeout(
        () => setCopied((current) => (current === dependency.id ? null : current)),
        2000,
      )
    } catch {
      // 剪贴板不可用时保持按钮原样，用户还能手动选中上面的片段。
      setCopied(null)
    }
  }

  return (
    <div className="flex flex-col gap-6">
      <section className="flex flex-col gap-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h4 className="text-title-4-semibold text-text-primary">
            {t('EnvPilot 要装的软件')}
          </h4>
          <span className="text-caption-1-regular text-text-tertiary">
            {unsupported.length > 0
              ? t('{ready}/{total} 已就绪 · 本平台没有 {n} 项', {
                  ready: items.length - missing.length,
                  total: items.length,
                  n: unsupported.length,
                })
              : t('{ready}/{total} 已就绪', {
                  ready: items.length - missing.length,
                  total: items.length,
                })}
          </span>
        </div>

        <ul className="flex flex-col gap-2">
          {items.map((item) => (
            <li
              key={item.id}
              className="noir-tile flex items-center justify-between gap-3 rounded-xl px-3 py-2"
            >
              <span className="text-body-medium text-text-primary">
                {localized(locale, item.name, item.nameEn)}
              </span>
              <span className="text-caption-1-regular text-text-tertiary">
                {installedLabel(item, t)}
              </span>
            </li>
          ))}
          {unsupported.map((id) => (
            <li
              key={id}
              className="noir-tile flex items-center justify-between gap-3 rounded-xl px-3 py-2"
            >
              <span className="text-body-medium text-text-tertiary">{id}</span>
              <span className="text-caption-1-regular text-text-tertiary">{t('本平台没有')}</span>
            </li>
          ))}
        </ul>

        <div className="flex flex-wrap items-center justify-between gap-3">
          <Hint>{t('技术栈只决定装哪些软件；每一步仍然单独确认，随时可以回滚。')}</Hint>
          <Button
            size="small"
            variant={missing.length === 0 ? 'secondary' : 'primary'}
            leadingIcon={RiDownload2Line}
            disabled={busy || missing.length === 0}
            onClick={() =>
              onFill(
                missing.map((item) => ({
                  action: 'install',
                  tool: item.id,
                  version: item.versions[0],
                })),
              )
            }
          >
            {missing.length === 0
              ? unsupported.length === 0
                ? t('全部就绪')
                : t('没有可装的软件')
              : t('补齐缺失')}
          </Button>
        </div>
      </section>

      <section className="flex flex-col gap-3">
        <div className="flex flex-col gap-1">
          <h4 className="text-title-4-semibold text-text-primary">{t('项目依赖')}</h4>
          <p className="text-body-regular text-text-tertiary">
            {t(
              '这些依赖写在项目里，EnvPilot 不安装。复制声明贴进构建文件，或者去官网看当前版本和配置。',
            )}
          </p>
        </div>

        <ul className="flex flex-col gap-2">
          {linked.map((dependency) => {
            const note = localized(locale, dependency.note ?? '', dependency.noteEn)
            return (
              <li
                key={dependency.id}
                className="noir-tile flex flex-col gap-2 rounded-xl px-3 py-3"
              >
                <div className="flex items-start justify-between gap-3">
                  <div className="flex min-w-0 flex-col gap-0.5">
                    <span className="text-body-medium text-text-primary">
                      {localized(locale, dependency.name, dependency.nameEn)}
                    </span>
                    {note ? (
                      <span className="text-caption-1-regular text-text-tertiary">{note}</span>
                    ) : null}
                  </div>
                  <Chip color="soft" variant="caption">
                    {dependency.ecosystem}
                  </Chip>
                </div>

                <pre className="overflow-x-auto rounded-lg bg-background-secondary-default px-3 py-2 text-caption-1-regular text-text-secondary">
                  <code>{dependency.snippet}</code>
                </pre>

                <div className="flex flex-wrap items-center gap-2">
                  <Button
                    size="xs"
                    variant="secondary"
                    leadingIcon={RiExternalLinkLine}
                    onClick={() => openSite(dependency.url)}
                  >
                    {t('打开官网')}
                  </Button>
                  <Button
                    size="xs"
                    variant="ghost"
                    leadingIcon={copied === dependency.id ? RiCheckLine : RiFileCopyLine}
                    onClick={() => void copy(dependency)}
                  >
                    {copied === dependency.id ? t('已复制') : t('复制依赖')}
                  </Button>
                </div>
              </li>
            )
          })}
        </ul>
      </section>
    </div>
  )
}

function AiToolCard({ tool }: { tool: AiTool }) {
  const { t, locale } = useI18n()
  const vendor = localized(locale, tool.vendor, tool.vendorEn)
  const kind = localized(locale, tool.kind, tool.kindEn)
  const description = localized(locale, tool.description, tool.descriptionEn)
  const note = localized(locale, tool.note ?? '', tool.noteEn)

  return (
    <a
      href={tool.url}
      target="_blank"
      rel="noopener noreferrer"
      onClick={(event) => {
        // 桌面壳的 WebView 不认 target=_blank，交给系统浏览器打开。
        if (!inDesktopShell()) return
        event.preventDefault()
        void openUrl(tool.url)
      }}
      className="noir-card noir-link-card group flex flex-col gap-3 p-5"
    >
      <div className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-0.5">
          <h3 className="text-title-3-semibold text-text-primary">{tool.name}</h3>
          <p className="text-caption-1-regular text-text-tertiary">{vendor}</p>
        </div>
        <Chip color="soft" variant="caption">
          {kind}
        </Chip>
      </div>

      <p className="text-body-regular text-text-secondary">{description}</p>
      {note ? <p className="text-caption-1-regular text-text-tertiary">{note}</p> : null}

      <div className="mt-auto flex items-center justify-between gap-3">
        <span className="truncate text-caption-1-regular text-text-tertiary">
          {new URL(tool.url).hostname}
        </span>
        <span className="inline-flex items-center gap-1 text-body-medium text-text-primary">
          {t('访问官网')}
          <RiExternalLinkLine
            className="size-4 text-foreground-icon-secondary transition-transform group-hover:translate-x-0.5"
            aria-hidden
          />
        </span>
      </div>
    </a>
  )
}

function ItemCard({
  item,
  busy,
  onStart,
}: {
  item: CatalogItem
  busy: boolean
  onStart: (goal: GoalInput) => void
}) {
  const { t, locale } = useI18n()
  const name = localized(locale, item.name, item.nameEn)
  const summary = localized(locale, item.summary, item.summaryEn)
  const [version, setVersion] = useState(item.activeVersion ?? item.versions[0])
  const absent = item.health === 'absent'
  // 只有 Homebrew 保留多版本；apt / dnf / winget 的卡片不提供版本选择。
  const switchable = item.switchable
  const onVersion = switchable && item.activeVersion === version

  return (
    <Card className="flex flex-col gap-3 p-5">
      <div className="flex flex-col gap-1">
        <h3 className="text-title-3-semibold text-text-primary">{name}</h3>
        <p className="text-body-regular text-text-tertiary">
          {absent
            ? t('安装方式：{manager}', { manager: item.manager })
            : t('已装来源：{manager}', { manager: item.installedManager ?? t('未知') })}
        </p>
      </div>

      <StatusLine tone={absent ? 'warning' : 'ok'} label={installedLabel(item, t)} />

      <p className="text-body-regular text-text-secondary">{summary}</p>

      <div className="mt-auto flex flex-col gap-2">
        {switchable ? (
          <div className="flex items-end gap-2">
            <Select
              className="flex-1"
              label={t('版本')}
              isDisabled={item.versions.length === 0}
              selectedKey={version}
              onSelectionChange={(key) => setVersion(String(key))}
            >
              {item.versions.map((value) => (
                <SelectItem key={value} id={value}>
                  {value}
                </SelectItem>
              ))}
            </Select>
            <Button
              leadingIcon={RiDownload2Line}
              disabled={busy || onVersion || item.versions.length === 0}
              onClick={() => onStart({ action: 'install', tool: item.id, version })}
            >
              {absent ? t('安装') : onVersion ? t('已是该版本') : t('切换到此版本')}
            </Button>
          </div>
        ) : (
          <Button
            leadingIcon={RiDownload2Line}
            disabled={busy || !absent || item.versions.length === 0}
            onClick={() =>
              onStart({ action: 'install', tool: item.id, version: item.versions[0] })
            }
          >
            {absent ? t('安装') : t('已安装')}
          </Button>
        )}

        {item.removable && (
          <Button
            className="self-start"
            size="small"
            variant="danger"
            leadingIcon={RiDeleteBinLine}
            disabled={busy}
            onClick={() => onStart({ action: 'uninstall', tool: item.id, version: null })}
          >
            {t('卸载')}
          </Button>
        )}
      </div>
    </Card>
  )
}

export function MarketplacePage() {
  const { t, locale } = useI18n()
  const { state, refresh } = useEngine()
  const [section, setSection] = useState<SectionId>('software')
  const [category, setCategory] = useState<string>('all')
  const [query, setQuery] = useState('')
  const [detail, setDetail] = useState<string | null>(null)

  const [open, setOpen] = useState(false)
  const [queue, setQueue] = useState<GoalInput[]>([])
  const [plan, setPlan] = useState<PlanView | null>(null)
  const [execution, setExecution] = useState<ExecutionView | null>(null)
  const [recordError, setRecordError] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [executing, setExecuting] = useState(false)
  const [cancelling, setCancelling] = useState(false)
  const [rescan, setRescan] = useState(false)
  const progress = useExecutionProgress(executing)

  if (state.status !== 'ready') return <EngineStatus />

  const { software, stacks, dependencies, aiTools } = state.environment.catalog

  const needle = query.trim().toLowerCase()
  const matches = (...values: string[]) =>
    needle === '' || values.some((value) => value.toLowerCase().includes(needle))

  const filteredStacks = byName(
    stacks.filter((stack) => matches(stack.name, stack.description, ...stack.tools)),
  )
  const filteredTools = byName(
    aiTools.filter((tool) => matches(tool.name, tool.vendor, tool.kind, tool.description)),
  )
  const filteredMarket = byName(
    software.filter(
      (item) =>
        (category === 'all' || item.category === category) && matches(item.name, item.summary),
    ),
  )

  const counts: Record<SectionId, number> = {
    stack: filteredStacks.length,
    'ai-tool': filteredTools.length,
    software: filteredMarket.length,
  }

  const current = sections.find((item) => item.id === section) ?? sections[0]
  const elsewhere = sections
    .filter((item) => item.id !== section)
    .reduce((total, item) => total + counts[item.id], 0)

  function close() {
    setOpen(false)
    setQueue([])
    setPlan(null)
    setExecution(null)
    setRecordError(null)
    setError(null)
    if (rescan) {
      setRescan(false)
      refresh()
    }
  }

  async function planGoal(goal: GoalInput) {
    setPlan(null)
    setExecution(null)
    setRecordError(null)
    setError(null)
    if (!inDesktopShell()) {
      setError(t('当前页面不在桌面壳里运行，生成不了计划'))
      return
    }
    setBusy(true)
    try {
      setPlan(
        await invoke<PlanView>('plan_goal', {
          action: goal.action,
          tool: goal.tool,
          version: goal.version,
          playbook: null,
        }),
      )
    } catch (reason) {
      setError(String(reason))
    } finally {
      setBusy(false)
    }
  }

  function start(goals: GoalInput[]) {
    const [first, ...rest] = goals
    if (!first) return
    setOpen(true)
    setQueue(rest)
    void planGoal(first)
  }

  async function stop() {
    if (cancelling) return
    setCancelling(true)
    try {
      if (!(await cancelExecution())) setCancelling(false)
    } catch (reason) {
      setCancelling(false)
      setError(String(reason))
    }
  }

  async function execute(approvals: PlanApproval[]) {
    if (!plan || busy) return
    setBusy(true)
    setExecuting(true)
    setCancelling(false)
    setExecution(null)
    setRecordError(null)
    setError(null)
    try {
      const output = await invoke<ExecuteOutput>('execute_plan', {
        input: {
          action: plan.goal.action,
          tool: plan.goal.tool,
          version: plan.goal.version,
          playbook: plan.goal.playbook,
          approvals,
        },
      })
      const result = output.execution
      if (result.outcome.status !== 'needsConfirmation') setRescan(true)
      const [next, ...rest] = queue
      if (result.outcome.status === 'succeeded' && next) {
        setQueue(rest)
        await planGoal(next)
        return
      }
      setPlan(result.plan)
      setExecution(result)
      setRecordError(output.recordError)
    } catch (reason) {
      setExecution(null)
      setError(String(reason))
    } finally {
      setBusy(false)
      setExecuting(false)
      setCancelling(false)
    }
  }

  const goalItem = plan ? software.find((item) => item.id === plan.goal.tool) : undefined
  const goalName = goalItem
    ? localized(locale, goalItem.name, goalItem.nameEn)
    : (plan?.goal.tool ?? '')
  const title = plan
    ? plan.goal.action === 'uninstall'
      ? t('卸载 {name}', { name: goalName })
      : plan.goal.action === 'repair'
        ? t('修复 {name}', { name: goalName })
        : goalItem?.activeVersion
          ? t('切换 {name}', { name: goalName })
          : t('安装 {name}', { name: goalName })
    : t('生成计划')

  const detailStack = detail ? stacks.find((stack) => stack.id === detail) : undefined

  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <p className="max-w-2xl text-body-regular text-text-secondary">
          {t(
            '按技术栈一次补齐，或者单独装某个软件。AI 编程工具只给官网入口，EnvPilot 不替你下载安装。',
          )}
        </p>
        <SearchField
          className="w-full sm:w-72"
          aria-label={t('搜索软件')}
          placeholder={t('搜索软件、技术栈、AI 工具')}
          value={query}
          onChange={setQuery}
        />
      </div>

      <Tabs
        selectedKey={section}
        onSelectionChange={(key) => setSection(String(key) as SectionId)}
      >
        <TabList>
          {sections.map((item) => (
            <Tab key={item.id} id={item.id}>
              {t(item.label)}
            </Tab>
          ))}
        </TabList>
      </Tabs>

      <section className="flex flex-col gap-4">
        <div className="flex flex-wrap items-end justify-between gap-4">
          <p className="text-body-regular text-text-tertiary">{t(current.description)}</p>
          {section === 'software' ? (
            <Tabs selectedKey={category} onSelectionChange={(key) => setCategory(String(key))}>
              <TabList>
                {categories.map((item) => (
                  <Tab key={item.id} id={item.id}>
                    {t(item.label)}
                  </Tab>
                ))}
              </TabList>
            </Tabs>
          ) : null}
        </div>

        {counts[section] === 0 ? (
          <p className="text-body-regular text-text-tertiary">
            {elsewhere > 0
              ? t('这一页没有匹配的内容，其他标签页还有 {n} 条。', { n: elsewhere })
              : t('没有匹配的内容')}
          </p>
        ) : null}

        {section === 'stack' ? (
          <>
            {/* 小屏单列：按原顺序排。 */}
            <div className="flex flex-col gap-4 md:hidden">
              {filteredStacks.map((stack) => (
                <StackCard
                  key={stack.id}
                  stack={stack}
                  software={software}
                  busy={busy}
                  onOpen={(next) => setDetail(next.id)}
                  onFill={start}
                />
              ))}
            </div>
            {/* 瀑布流：卡片按自身内容高度排，不被拉到同高；两列手动分配，
                不用 CSS 多列——WebKit 会把上一张的外边距挤到下一列顶部，两列就错位了。 */}
            <div className="hidden gap-4 md:grid md:grid-cols-2">
              {[0, 1].map((column) => (
                <div key={column} className="flex flex-col gap-4">
                  {filteredStacks
                    .filter((_, index) => index % 2 === column)
                    .map((stack) => (
                      <StackCard
                        key={stack.id}
                        stack={stack}
                        software={software}
                        busy={busy}
                        onOpen={(next) => setDetail(next.id)}
                        onFill={start}
                      />
                    ))}
                </div>
              ))}
            </div>
          </>
        ) : null}

        {section === 'ai-tool' ? (
          <div className="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-3">
            {filteredTools.map((tool) => (
              <AiToolCard key={tool.id} tool={tool} />
            ))}
          </div>
        ) : null}

        {section === 'software' ? (
          <div className="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-3">
            {filteredMarket.map((item) => (
              <ItemCard key={item.id} item={item} busy={busy} onStart={(goal) => start([goal])} />
            ))}
          </div>
        ) : null}
      </section>

      <p className="text-caption-1-regular text-text-tertiary">
        {t(
          '安装前先出计划，确认影响范围后才执行，失败按 journal 逆序回滚。切版本只摘掉旧版本的链接，不会卸载它，验证通过后仍然可以切回去。只有包管理器装的软件才提供卸载（Homebrew / APT / DNF / winget）；系统自带、官方安装包、nvm 装的不由 EnvPilot 卸。卸载是破坏性步骤，回滚只会重新安装，不恢复数据目录。',
        )}
      </p>

      <Modal
        isOpen={detailStack !== undefined}
        onOpenChange={(next) => {
          if (!next) setDetail(null)
        }}
        size="xl"
      >
        {() => (
          <>
            <ModalHeader
              title={detailStack ? localized(locale, detailStack.name, detailStack.nameEn) : ''}
              description={
                detailStack
                  ? localized(locale, detailStack.description, detailStack.descriptionEn)
                  : ''
              }
            />
            <ModalBody>
              {detailStack ? (
                <StackDetail
                  stack={detailStack}
                  software={software}
                  dependencies={dependencies}
                  busy={busy}
                  onFill={(goals) => {
                    setDetail(null)
                    start(goals)
                  }}
                />
              ) : null}
            </ModalBody>
          </>
        )}
      </Modal>

      <Modal
        isOpen={open}
        onOpenChange={(next) => {
          if (!next && !busy) close()
        }}
        isDismissable={!busy}
        isKeyboardDismissDisabled={busy}
        size="lg"
      >
        {() => (
          <>
            <ModalHeader
              title={title}
              description={t(
                '命令、版本和下载地址都由仓库里的 manifest 展开；执行前会按当前快照重新生成计划。',
              )}
            />
            <ModalBody>
              <div className="flex flex-col gap-4">
                {error ? <p className="text-body-regular text-text-error-primary">{error}</p> : null}
                {busy && !plan ? (
                  <p className="text-body-regular text-text-tertiary">{t('正在出计划…')}</p>
                ) : null}
                {plan ? (
                  <PlanPanel
                    plan={plan}
                    execution={execution}
                    busy={busy}
                    progress={progress}
                    cancelling={cancelling}
                    queued={queue.length}
                    recordError={recordError}
                    onExecute={(approvals) => void execute(approvals)}
                    onUsePlan={(next) => {
                      setPlan(next)
                      setQueue([])
                      setExecution(null)
                      setRecordError(null)
                      setError(null)
                    }}
                    onCancel={close}
                    onStop={() => void stop()}
                  />
                ) : null}
              </div>
            </ModalBody>
          </>
        )}
      </Modal>
    </div>
  )
}
