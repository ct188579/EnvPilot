import { Card } from '@/components/app/card'
import { HeroArt } from '@/components/app/decor'
import { EngineStatus } from '@/components/app/engine-status'
import {
  MetricCard,
  RingGauge,
  Sparkline,
  StatusLine,
  TONE_DOT,
  type MetricTone,
} from '@/components/app/metrics'
import type { PageProps } from '@/components/app/nav'
import { RepairModal } from '@/components/app/repair-modal'
import { Hint } from '@/components/app/tips'
import { Button } from '@/components/base/buttons/button'
import { useEngine } from '@/lib/engine'
import { archLabel, formatSize, formatTime, systemLabel } from '@/lib/format'
import { localized, useI18n } from '@/lib/i18n'
import { issuesFromDiagnoses } from '@/lib/issues'
import type {
  HealthScore,
  Issue,
  ScanRecord,
  SystemInfo,
} from '@/types/env'
import { cx } from '@/utils/cx'
import { RiArrowRightSLine } from '@remixicon/react'
import { useState } from 'react'

function HeroCard({
  rows,
  onRescan,
  className,
}: {
  rows: { tone: MetricTone; label: string; value: string }[]
  onRescan: () => void
  className?: string
}) {
  const { t } = useI18n()

  return (
    <Card className={cx('flex flex-col gap-6 p-6', className)}>
      <HeroArt className="noir-hero-art absolute -end-24 -top-16 h-[380px] w-[380px] opacity-45" />

      <div className="relative flex flex-col gap-1">
        <p className="text-body-regular text-text-tertiary">{t('欢迎回来')}</p>
        <h2 className="text-display-3-semibold text-text-primary">{t('你的环境')}</h2>
      </div>

      <ul className="relative flex flex-col gap-4">
        {rows.map((row) => (
          <li key={row.label} className="flex items-start gap-3">
            <span aria-hidden className={cx('mt-1.5 size-2 shrink-0 rounded-full', TONE_DOT[row.tone])} />
            <div className="flex min-w-0 flex-col">
              <span className="text-body-semibold text-text-primary">{row.label}</span>
              <span className="text-body-regular text-text-tertiary">{row.value}</span>
            </div>
          </li>
        ))}
      </ul>

      <div className="relative mt-auto flex justify-end">
        <Button variant="secondary" trailingIcon={RiArrowRightSLine} onClick={onRescan}>
          {t('重新扫描')}
        </Button>
      </div>
    </Card>
  )
}

function HealthCard({ health, className }: { health: HealthScore; className?: string }) {
  const { t } = useI18n()
  const { score } = health
  const tone: MetricTone =
    score === null ? 'warning' : score >= 90 ? 'ok' : score >= 60 ? 'warning' : 'error'

  return (
    <MetricCard
      className={className}
      title={t('环境健康度')}
      subtitle={t('正常 {ok} · 有隐患 {warning} · 故障 {error}', {
        ok: health.ok,
        warning: health.warning,
        error: health.error,
      })}
      status={{
        tone,
        label:
          score === null
            ? t('给不出分')
            : score >= 90
              ? t('状态良好')
              : score >= 60
                ? t('有隐患')
                : t('需要修复'),
      }}
      gauge={score === null ? undefined : <RingGauge value={score} max={100} unit={t('分')} />}
      hint={t(
        '只看已安装的工具能不能用：正常记满分，有隐患记一半，故障记零分；未安装不参与评分。',
      )}
    />
  )
}

function TrendCard({
  history,
  error,
  className,
}: {
  history: ScanRecord[]
  error: string | null
  className?: string
}) {
  const { t, locale } = useI18n()
  const scored = history.filter((record) => record.score !== null)
  const values = scored.map((record) => record.score as number)

  return (
    <Card className={cx('flex flex-col gap-4 p-5', className)}>
      <div className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-1">
          <h2 className="text-title-3-semibold text-text-primary">{t('健康度趋势')}</h2>
          <p className="text-body-regular text-text-tertiary">{t('每次扫描记一条，只存在本机')}</p>
        </div>
        {values.length >= 2 ? (
          <StatusLine tone="ok" label={t('最近 {n} 次', { n: values.length })} />
        ) : null}
      </div>

      {error ? (
        <p className="text-body-regular text-text-error-primary">
          {t('历史读写失败：{reason}', { reason: error })}
        </p>
      ) : null}

      {values.length >= 2 ? (
        <>
          <Sparkline values={values} />
          <div className="flex items-center justify-between gap-3 text-caption-1-regular text-text-tertiary">
            <span>{formatTime(scored[0].at, locale === 'zh' ? 'zh-CN' : 'en-US')}</span>
            <span>
              {formatTime(scored[scored.length - 1].at, locale === 'zh' ? 'zh-CN' : 'en-US')}
            </span>
          </div>
        </>
      ) : (
        <p className="text-body-regular text-text-secondary">
          {error
            ? t('读不出历史，所以画不出趋势。')
            : t('至少扫描两次、而且两次都有分，才画得出趋势。')}
        </p>
      )}
    </Card>
  )
}

function IssuesCard({
  issues,
  onRepair,
  className,
}: {
  issues: Issue[]
  onRepair: (issue: Issue) => void
  className?: string
}) {
  const { t } = useI18n()

  return (
    <Card className={cx('flex flex-col gap-4 p-5', className)} pattern="dots-blue">
      <div className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-1">
          <h2 className="text-title-3-semibold text-text-primary">{t('待处理问题')}</h2>
          <p className="text-body-regular text-text-tertiary">{t('每条结论都引用了证据')}</p>
        </div>
        <StatusLine
          tone={issues.length === 0 ? 'ok' : 'warning'}
          label={
            issues.length === 0 ? t('没有发现问题') : t('{n} 个待处理', { n: issues.length })
          }
        />
      </div>

      {issues.length === 0 ? (
        <p className="text-body-regular text-text-secondary">
          {t('这次扫描没有发现阴影、PATH 缺失或探测失败。')}
        </p>
      ) : (
        <ul className="flex flex-col gap-2">
          {issues.map((issue) => (
            <li key={issue.id} className="noir-tile flex flex-col gap-1 rounded-2xl p-3">
              <div className="flex items-center gap-2">
                <span
                  aria-hidden
                  className={cx(
                    'size-2 shrink-0 rounded-full',
                    TONE_DOT[issue.severity === 'error' ? 'error' : 'warning'],
                  )}
                />
                <span className="text-body-medium text-text-primary">{issue.title}</span>
              </div>
              <p className="font-mono text-caption-1-regular break-words text-text-tertiary">
                {t('证据：{value}', { value: issue.evidence })}
              </p>
              {issue.repair && (
                <Button
                  className="mt-1 self-start"
                  size="xs"
                  variant="secondary"
                  onClick={() => onRepair(issue)}
                >
                  {t('生成修复计划')}
                </Button>
              )}
            </li>
          ))}
        </ul>
      )}

      <Hint>
        {t('修复计划由 planner 从 manifest 生成；执行前会展示每一步的命令和影响范围。')}
      </Hint>
    </Card>
  )
}

function ActionsCard({
  onNavigate,
  onRescan,
  className,
}: { onRescan: () => void; className?: string } & PageProps) {
  const { t } = useI18n()
  const actions = [
    { label: t('重新扫描环境'), onClick: onRescan },
    { label: t('查看环境明细'), onClick: () => onNavigate('environment') },
    { label: t('安装新软件'), onClick: () => onNavigate('marketplace') },
    { label: t('打开 AI 救援'), onClick: () => onNavigate('rescue') },
  ]

  return (
    <Card className={cx('flex flex-col gap-4 p-5', className)} pattern="dots">
      <div className="flex flex-col gap-1">
        <h2 className="text-title-3-semibold text-text-primary">{t('快速操作')}</h2>
        <p className="text-body-regular text-text-tertiary">{t('执行前都会先生成计划')}</p>
      </div>
      <div className="mt-auto flex flex-col gap-2">
        {actions.map((action) => (
          <button
            key={action.label}
            type="button"
            onClick={action.onClick}
            className="noir-tile flex items-center justify-between gap-2 rounded-xl px-3 py-2.5 text-body-medium text-text-primary outline-none transition-colors hover:bg-background-tertiary-hover focus-visible:ring-2 focus-visible:ring-border-focus-ring"
          >
            {action.label}
            <RiArrowRightSLine className="size-4 text-foreground-icon-secondary" aria-hidden />
          </button>
        ))}
      </div>
    </Card>
  )
}

function SystemCard({
  system,
  onNavigate,
  className,
}: { system: SystemInfo; className?: string } & PageProps) {
  const { t } = useI18n()
  const rows: [string, string][] = [
    [t('系统'), systemLabel(system)],
    [t('架构'), archLabel(system.arch)],
    ['CPU', system.cpu ?? t('探测不到')],
    ['GPU', system.gpu ?? t('探测不到')],
    [t('内存'), formatSize(system.memoryBytes, t('探测不到'))],
    [t('Homebrew 前缀'), system.homebrewPrefix ?? t('未安装 Homebrew')],
  ]

  return (
    <Card className={cx('flex flex-col gap-4 p-5', className)}>
      <h2 className="text-title-3-semibold text-text-primary">{t('系统')}</h2>

      <div className="flex flex-col gap-2">
        <p className="text-caption-2-semibold tracking-wider text-text-tertiary uppercase">
          {t('硬件')}
        </p>
        {rows.map(([label, value]) => (
          <div key={label} className="flex items-baseline justify-between gap-3">
            <span className="shrink-0 text-body-2-medium text-text-tertiary">{label}</span>
            <span className="min-w-0 text-end text-body-2-medium break-words text-text-primary">
              {value}
            </span>
          </div>
        ))}
      </div>

      <Button
        variant="secondary"
        className="mt-auto w-full"
        trailingIcon={RiArrowRightSLine}
        onClick={() => onNavigate('settings')}
      >
        {t('全部设置')}
      </Button>
    </Card>
  )
}

function TaskCard({ onNavigate, className }: { className?: string } & PageProps) {
  const { t } = useI18n()

  return (
    <Card className={cx('flex flex-col gap-4 p-5', className)} pattern="lines">
      <div className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-1">
          <h2 className="text-title-3-semibold text-text-primary">{t('任务')}</h2>
          <p className="text-body-regular text-text-tertiary">
            {t(
              '还没有执行记录。在 AI 救援里执行计划后，每一步的命令、结果和回滚会出现在任务中心。',
            )}
          </p>
        </div>
        <StatusLine tone="ok" label={t('空闲')} />
      </div>

      <Button
        variant="secondary"
        className="mt-auto self-start"
        trailingIcon={RiArrowRightSLine}
        onClick={() => onNavigate('tasks')}
      >
        {t('查看任务中心')}
      </Button>
    </Card>
  )
}

export function OverviewPage({ onNavigate }: PageProps) {
  const { t, locale } = useI18n()
  const { state, refresh } = useEngine()
  const [repairing, setRepairing] = useState<Issue | null>(null)
  if (state.status !== 'ready') return <EngineStatus />

  const { system, tools } = state.environment.snapshot
  const installed = tools.filter((tool) => tool.health !== 'absent').length
  const broken = tools.filter((tool) => tool.health === 'error').length
  const diagnoses = state.environment.diagnoses
  const issues = issuesFromDiagnoses(diagnoses).map((issue, index) => ({
    ...issue,
    title: localized(locale, diagnoses[index].title, diagnoses[index].titleEn),
  }))

  const diskUsed =
    system.diskTotalBytes !== null && system.diskFreeBytes !== null
      ? system.diskTotalBytes - system.diskFreeBytes
      : null
  const diskPercent =
    diskUsed !== null && system.diskTotalBytes
      ? Math.round((diskUsed / system.diskTotalBytes) * 100)
      : null

  const heroRows: { tone: MetricTone; label: string; value: string }[] = [
    {
      tone: 'ok',
      label: t('系统'),
      value: `${systemLabel(system)} · ${archLabel(system.arch)}`,
    },
    {
      tone: installed === tools.length ? 'ok' : 'warning',
      label: t('已装工具'),
      value: t('{installed} / {total} 个目标工具', { installed, total: tools.length }),
    },
    {
      tone: issues.length === 0 ? 'ok' : 'warning',
      label: t('待处理问题'),
      value:
        issues.length === 0
          ? t('没有发现问题')
          : t('{n} 个 · {broken} 个工具故障', { n: issues.length, broken }),
    },
    {
      tone: 'ok',
      label: t('上次扫描'),
      value: state.scannedAt.toLocaleTimeString(locale === 'zh' ? 'zh-CN' : 'en-US', {
        hour: '2-digit',
        minute: '2-digit',
      }),
    },
  ]

  return (
    <div className="flex flex-col gap-4">
      <div className="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-12">
        <HeroCard
          className="md:col-span-2 xl:col-span-4 xl:row-span-2"
          rows={heroRows}
          onRescan={refresh}
        />

        <MetricCard
          className="xl:col-span-4"
          title={t('已装工具')}
          subtitle={t('共 {n} 个目标工具', { n: tools.length })}
          status={{
            tone: installed === tools.length ? 'ok' : 'warning',
            label:
              installed === tools.length
                ? t('全部就绪')
                : t('{n} 个未安装', { n: tools.length - installed }),
          }}
          gauge={
            <RingGauge
              value={installed}
              max={tools.length}
              unit={t('/ {n} 个', { n: tools.length })}
            />
          }
          hint={t(
            '是否安装不等于能不能用：被 PATH 里更靠前的同名二进制遮住时，版本号会骗人。',
          )}
          onAction={() => onNavigate('environment')}
        />

        <MetricCard
          className="xl:col-span-4"
          title={t('待处理问题')}
          subtitle={t('阴影、PATH 缺失、探测失败')}
          status={{
            tone: issues.length === 0 ? 'ok' : 'warning',
            label:
              issues.length === 0
                ? t('没有发现问题')
                : t('{n} 个待处理', { n: issues.length }),
          }}
          gauge={
            <RingGauge
              value={issues.length}
              max={Math.max(issues.length, 1)}
              unit={t('个问题')}
            />
          }
          hint={t('每条结论都引用快照里的证据：解析路径、探测输出、PATH 顺序。')}
          onAction={() => onNavigate('repair')}
        />

        <MetricCard
          className="xl:col-span-4"
          title={t('磁盘')}
          subtitle={
            system.diskFreeBytes === null
              ? t('探测不到')
              : t('剩余 {free} / 共 {total}', {
                  free: formatSize(system.diskFreeBytes, t('探测不到')),
                  total: formatSize(system.diskTotalBytes, t('探测不到')),
                })
          }
          status={{
            tone: diskPercent !== null && diskPercent > 90 ? 'warning' : 'ok',
            label:
              diskPercent === null ? t('未知') : t('已用 {percent}%', { percent: diskPercent }),
          }}
          utilization={
            diskPercent === null
              ? undefined
              : { label: t('已用'), value: diskPercent, valueLabel: `${diskPercent}%` }
          }
        />

        <MetricCard
          className="xl:col-span-4"
          title={t('内存')}
          subtitle={formatSize(system.memoryBytes, t('探测不到'))}
          status={{ tone: 'ok', label: t('总容量') }}
          hint={t('macOS 会尽量把内存拿去做缓存，这里只报总容量，不报占用。')}
        />
      </div>

      <div className="grid grid-cols-1 gap-4 xl:grid-cols-12">
        <HealthCard className="xl:col-span-4" health={state.environment.health} />
        <TrendCard
          className="xl:col-span-8"
          history={state.environment.history}
          error={state.environment.historyError}
        />
      </div>

      <div className="grid grid-cols-1 gap-4 xl:grid-cols-12">
        <IssuesCard
          className="xl:col-span-5"
          issues={issues}
          onRepair={(issue) => setRepairing(issue)}
        />
        <ActionsCard className="xl:col-span-3" onNavigate={onNavigate} onRescan={refresh} />
        <SystemCard className="xl:col-span-4" system={system} onNavigate={onNavigate} />
      </div>

      <div className="grid grid-cols-1 gap-4 xl:grid-cols-12">
        <TaskCard className="xl:col-span-12" onNavigate={onNavigate} />
      </div>

      {repairing ? (
        <RepairModal issue={repairing} onClose={() => setRepairing(null)} />
      ) : null}
    </div>
  )
}
