import { Card } from '@/components/app/card'
import type { PageProps } from '@/components/app/nav'
import { Button } from '@/components/base/buttons/button'
import { inDesktopShell } from '@/lib/desktop'
import { useI18n } from '@/lib/i18n'
import type { ExecutionOutcome, RunRecord } from '@/types/env'
import { RiArrowRightSLine } from '@remixicon/react'
import { invoke } from '@tauri-apps/api/core'
import { useEffect, useState } from 'react'

function outcomeLabel(outcome: ExecutionOutcome): string {
  switch (outcome.status) {
    case 'succeeded':
      return '全部成功'
    case 'needsConfirmation':
      return '未执行：待确认'
    case 'failed':
      return '失败并已回滚'
    case 'cancelled':
      return '已取消并回滚'
  }
}

export function TasksPage({ onNavigate }: PageProps) {
  const { t, locale } = useI18n()
  const [runs, setRuns] = useState<RunRecord[] | null>(null)
  const [error, setError] = useState<string | null>(() =>
    inDesktopShell() ? null : '当前页面不在桌面壳里运行，读不到执行记录',
  )

  useEffect(() => {
    if (!inDesktopShell()) return
    let cancelled = false
    invoke<RunRecord[]>('read_runs')
      .then((records) => {
        if (!cancelled) setRuns(records)
      })
      .catch((reason: unknown) => {
        if (!cancelled) setError(String(reason))
      })
    return () => {
      cancelled = true
    }
  }, [])

  if (error) {
    return (
      <Card className="flex max-w-2xl flex-col gap-4 p-6">
        <h2 className="text-title-3-semibold text-text-primary">{t('读不到执行记录')}</h2>
        <p className="text-body-regular text-text-error-primary">{t(error)}</p>
      </Card>
    )
  }

  if (!runs) {
    return (
      <Card className="flex max-w-2xl flex-col gap-4 p-6">
        <h2 className="text-title-3-semibold text-text-primary">{t('正在读取执行记录…')}</h2>
      </Card>
    )
  }

  if (runs.length === 0) {
    return (
      <Card className="flex max-w-2xl flex-col gap-4 p-6">
        <h2 className="text-title-3-semibold text-text-primary">{t('还没有执行记录')}</h2>
        <p className="text-body-regular text-text-secondary">
          {t(
            '在 AI 救援里生成计划并执行后，每一步的命令、结果和回滚都会出现在这里。记录写在应用配置目录里，重启后还在，最多保留最近 50 条。',
          )}
        </p>
        <Button
          className="self-start"
          variant="secondary"
          trailingIcon={RiArrowRightSLine}
          onClick={() => onNavigate('rescue')}
        >
          {t('打开 AI 救援')}
        </Button>
      </Card>
    )
  }

  return (
    <div className="flex flex-col gap-4">
      <p className="text-caption-1-regular text-text-tertiary">
        {t(
          '共 {n} 条执行记录，最新的在最前面。记录写在应用配置目录里，重启后还在，最多保留最近 50 条。',
          { n: runs.length },
        )}
      </p>

      <ul className="flex flex-col gap-3">
        {[...runs].reverse().map((run) => {
          const { plan, outcome } = run.execution
          return (
            <li key={run.id}>
              <Card className="flex flex-col gap-3 p-5">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-body-medium text-text-primary">
                    {plan.goal.action === 'uninstall'
                      ? t('卸载')
                      : plan.goal.action === 'repair'
                        ? t('修复')
                        : t('安装')}{' '}
                    {plan.goal.tool}
                    {plan.goal.version ? ` ${plan.goal.version}` : ''}
                  </span>
                  <span className="rounded-full bg-background-tertiary-default px-2 py-0.5 text-caption-2-semibold text-text-secondary">
                    {t(outcomeLabel(outcome))}
                  </span>
                  <span className="text-caption-1-regular text-text-tertiary">
                    {new Date(run.startedAt).toLocaleString(locale === 'zh' ? 'zh-CN' : 'en-US')}
                  </span>
                </div>

                <ol className="grid grid-cols-1 gap-3 md:grid-cols-2">
                  {plan.steps.map((step) => (
                    <li key={step.id} className="flex flex-col gap-1">
                      <span className="text-body-regular text-text-secondary">{step.summary}</span>
                      <span className="font-mono text-caption-1-regular break-words text-text-tertiary">
                        {step.program} {step.args.join(' ')}
                      </span>
                      {step.files.map((file) => (
                        <span
                          key={file}
                          className="font-mono text-caption-1-regular break-words text-text-tertiary"
                        >
                          {t('写入 {file}', { file })}
                        </span>
                      ))}
                    </li>
                  ))}
                </ol>

                {outcome.status === 'needsConfirmation' && (
                  <p className="text-caption-1-regular text-text-tertiary">
                    {t('{step} 是{risk}步骤，没拿到确认，这次没有执行任何命令。', {
                      step: outcome.step,
                      risk: t(outcome.risk),
                    })}
                  </p>
                )}

                {outcome.status === 'failed' && (
                  <div className="flex flex-col gap-1">
                    <p className="text-body-regular text-text-error-primary">
                      {t('{step} 失败：{reason}', {
                        step: outcome.step,
                        reason: outcome.reason,
                      })}
                    </p>
                    <ul className="flex flex-col gap-1">
                      {outcome.rollback.map((item) => (
                        <li key={item.step} className="text-caption-1-regular text-text-tertiary">
                          {item.ok
                            ? t('{step}：已撤销', { step: item.step })
                            : t('{step}：撤销失败：{reason}', {
                                step: item.step,
                                reason: String(item.error),
                              })}
                        </li>
                      ))}
                    </ul>
                  </div>
                )}

                {outcome.status === 'cancelled' && (
                  <div className="flex flex-col gap-1">
                    <p className="text-body-regular text-text-secondary">
                      {outcome.step
                        ? t('{step} 执行时收到取消', { step: outcome.step })
                        : t('在步骤之间收到取消')}
                    </p>
                    {outcome.rollback.length > 0 && (
                      <ul className="flex flex-col gap-1">
                        {outcome.rollback.map((item) => (
                          <li
                            key={item.step}
                            className="text-caption-1-regular text-text-tertiary"
                          >
                            {item.ok
                              ? t('{step}：已撤销', { step: item.step })
                              : t('{step}：撤销失败：{reason}', {
                                  step: item.step,
                                  reason: String(item.error),
                                })}
                          </li>
                        ))}
                      </ul>
                    )}
                  </div>
                )}
              </Card>
            </li>
          )
        })}
      </ul>
    </div>
  )
}
