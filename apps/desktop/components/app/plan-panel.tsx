import { FailureExplain } from '@/components/app/failure-explain'
import { Button } from '@/components/base/buttons/button'
import { ProgressBar } from '@/components/base/progress/progress'
import { useI18n } from '@/lib/i18n'
import type { ExecutionProgress, ExecutionView, PlanApproval, PlanView } from '@/types/env'
import { cx } from '@/utils/cx'
import { useEffect, useState } from 'react'

type Translate = (text: string, vars?: Record<string, string | number>) => string

function stepSummary(plan: PlanView, id: string): string {
  return plan.steps.find((step) => step.id === id)?.summary ?? id
}

function goalLabel(goal: PlanView['goal'], t: Translate): string {
  if (goal.action === 'uninstall') return t('卸载 {tool}', { tool: goal.tool })
  if (goal.action === 'repair') {
    return t('按 playbook {playbook} 修复 {tool}', {
      playbook: goal.playbook ?? '',
      tool: goal.tool,
    })
  }
  return goal.version
    ? t('安装 {tool} {version}', { tool: goal.tool, version: goal.version })
    : t('安装 {tool}', { tool: goal.tool })
}

/** 执行期间的秒表；只在 busy 时挂载，卸载即归零。 */
function Elapsed() {
  const { t } = useI18n()
  const [seconds, setSeconds] = useState(0)

  useEffect(() => {
    const timer = window.setInterval(() => setSeconds((value) => value + 1), 1000)
    return () => window.clearInterval(timer)
  }, [])

  return (
    <span className="shrink-0 text-caption-1-regular text-text-tertiary">
      {t('已用时 {seconds} 秒', { seconds })}
    </span>
  )
}

/**
 * 计划展示 + 逐条确认 + 执行结果。确认状态留在这里：提交后清空，
 * 所以重新生成的计划（快照变了）不会带着旧确认直接执行。
 */
export function PlanPanel({
  plan,
  execution,
  busy,
  progress = null,
  cancelling = false,
  queued = 0,
  recordError = null,
  onExecute,
  onUsePlan,
  onCancel,
  onStop,
}: {
  plan: PlanView
  execution: ExecutionView | null
  busy: boolean
  /** 执行期间的进度事件；还没收到事件时为 null。 */
  progress?: ExecutionProgress | null
  /** 已经请求取消，正在等当前命令停下。 */
  cancelling?: boolean
  /** 队列里还没出计划的软件个数；技术栈补齐时用。 */
  queued?: number
  /** 这次执行没写进任务记录的原因；写失败不影响已经执行的结果。 */
  recordError?: string | null
  onExecute: (approvals: PlanApproval[]) => void
  /** 失败归因给出的修复计划：替换当前计划，执行仍然要重新确认。 */
  onUsePlan: (plan: PlanView) => void
  /** 没在执行时关闭这个计划面板。 */
  onCancel: () => void
  /** 执行期间请求取消。 */
  onStop: () => void
}) {
  const { t } = useI18n()
  const [confirmed, setConfirmed] = useState<string[]>([])

  const pending = plan.steps.filter(
    (step) => step.needsConfirmation && !confirmed.includes(step.id),
  )
  const outcome = execution?.outcome ?? null

  function toggle(id: string) {
    setConfirmed((current) =>
      current.includes(id) ? current.filter((item) => item !== id) : [...current, id],
    )
  }

  function submit() {
    const approvals = plan.steps
      .filter((step) => confirmed.includes(step.id))
      .map((step) => ({ id: step.id, scope: step.scope }))
    setConfirmed([])
    onExecute(approvals)
  }

  return (
    <div className="flex flex-col gap-4">
      <p className="text-body-regular text-text-secondary">
        {t('目标：{goal}。每条命令都由仓库里的 manifest 展开。', {
          goal: goalLabel(plan.goal, t),
        })}
        {queued > 0 ? t('补齐队列里还剩 {count} 个软件。', { count: queued }) : ''}
      </p>

      {busy && (
        <div className="flex flex-col gap-1.5">
          <ProgressBar
            label={progress?.phase === 'rollingBack' ? t('正在回滚') : t('正在执行')}
            value={progress?.completed ?? 0}
            maxValue={progress?.total || 1}
            isIndeterminate={progress === null || progress.total === 0}
            showValueLabel={
              progress !== null && progress.total > 0 && progress.phase === 'running'
            }
            description={
              progress === null
                ? t('正在按当前快照生成计划…')
                : progress.phase === 'rollingBack'
                  ? (progress.current ?? t('正在按 journal 逆序回滚'))
                  : progress.current
                    ? t('第 {current} / {total} 步：{summary}', {
                        current: progress.completed + 1,
                        total: progress.total,
                        summary: progress.current,
                      })
                    : t('已完成 {done} / {total} 步', {
                        done: progress.completed,
                        total: progress.total,
                      })
            }
            size="sm"
          />
          <div className="flex min-w-0 items-start gap-3">
            <Elapsed />
            {progress && progress.output.length > 0 && (
              <ul
                className="flex min-w-0 flex-1 flex-col gap-0.5"
                aria-label={t('当前命令的输出')}
              >
                {progress.output.map((line, index) => (
                  <li
                    key={`${index}-${line}`}
                    className={cx(
                      'truncate font-mono text-caption-1-regular',
                      index === progress.output.length - 1
                        ? 'text-text-secondary'
                        : 'text-text-tertiary',
                    )}
                    title={line}
                  >
                    {line}
                  </li>
                ))}
              </ul>
            )}
          </div>
        </div>
      )}

      <ol className="flex flex-col gap-3">
        {plan.steps.map((step) => (
          <li key={step.id} className="noir-tile flex flex-col gap-2 rounded-2xl p-3">
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-body-medium text-text-primary">{step.summary}</span>
              <span className="rounded-full bg-background-tertiary-default px-2 py-0.5 text-caption-2-semibold text-text-secondary">
                {t(step.risk)}
              </span>
              {step.needsConfirmation && (
                <span className="rounded-full bg-background-tertiary-default px-2 py-0.5 text-caption-2-semibold text-text-error-primary">
                  {t('执行前需单独确认')}
                </span>
              )}
            </div>
            <p className="font-mono text-caption-1-regular break-words text-text-secondary">
              {step.program} {step.args.join(' ')}
            </p>
            {step.files.map((file) => (
              <p
                key={file}
                className="font-mono text-caption-1-regular break-words text-text-secondary"
              >
                {t('写入 {file}', { file })}
              </p>
            ))}
            <p className="text-caption-1-regular text-text-tertiary">
              {t('影响范围：{scope}', { scope: step.scope })}
            </p>
            {step.needsConfirmation && (
              <Button
                className="self-start"
                size="xs"
                variant={confirmed.includes(step.id) ? 'secondary' : 'primary'}
                aria-pressed={confirmed.includes(step.id)}
                onClick={() => toggle(step.id)}
              >
                {confirmed.includes(step.id) ? t('已确认，点此取消') : t('确认这一步')}
              </Button>
            )}
          </li>
        ))}
      </ol>

      <div className="flex flex-wrap items-center gap-3">
        <Button size="small" disabled={busy || pending.length > 0} onClick={submit}>
          {t('执行')}
        </Button>
        {busy ? (
          <Button size="small" variant="secondary" disabled={cancelling} onClick={onStop}>
            {cancelling ? t('正在取消…') : t('取消执行')}
          </Button>
        ) : (
          <Button size="small" variant="secondary" onClick={onCancel}>
            {t('取消')}
          </Button>
        )}
        <span className="text-caption-1-regular text-text-tertiary">
          {busy
            ? cancelling
              ? t('已请求取消，正在等当前命令停下，再按 journal 逆序回滚。')
              : t('取消会先停掉正在跑的命令，再按 journal 逆序回滚已经做过的改动。')
            : pending.length > 0
              ? t('还有 {count} 步需要单独确认，没确认完不会执行任何命令。', {
                  count: pending.length,
                })
              : t('执行前会按当前快照重新生成计划，对不上就停下来。')}
        </span>
      </div>

      {execution && outcome && (
        <div className="flex flex-col gap-2 border-t border-separator-border pt-4">
          <h3 className="text-title-3-semibold text-text-primary">{t('执行结果')}</h3>

          {recordError && (
            <p className="text-body-regular text-text-error-primary">
              {t('这次执行没有写进任务记录：{error}', { error: recordError })}
            </p>
          )}

          {outcome.status === 'succeeded' && (
            <p className="text-body-regular text-text-secondary">
              {t('计划里的 {count} 步全部成功。', { count: execution.plan.steps.length })}
            </p>
          )}

          {outcome.status === 'needsConfirmation' && (
            <p className="text-body-regular text-text-secondary">
              {t(
                '「{step}」是{risk}步骤，需要你单独确认影响范围（{scope}）。这次没有执行任何命令。',
                {
                  step: stepSummary(execution.plan, outcome.step),
                  risk: t(outcome.risk),
                  scope: outcome.scope,
                },
              )}
            </p>
          )}

          {outcome.status === 'failed' && (
            <>
              <p className="text-body-regular text-text-error-primary">
                {t('「{step}」失败：{reason}。已按 journal 逆序回滚。', {
                  step: stepSummary(execution.plan, outcome.step),
                  reason: outcome.reason,
                })}
              </p>
              <ul className="flex flex-col gap-1">
                {outcome.rollback.map((item) => (
                  <li key={item.step} className="text-caption-1-regular text-text-tertiary">
                    {item.step}：
                    {item.ok ? t('已撤销') : t('撤销失败：{error}', { error: item.error ?? '' })}
                  </li>
                ))}
              </ul>
              <FailureExplain
                tool={execution.plan.goal.tool}
                step={stepSummary(execution.plan, outcome.step)}
                reason={outcome.reason}
                onUsePlan={onUsePlan}
              />
            </>
          )}

          {outcome.status === 'cancelled' && (
            <>
              <p className="text-body-regular text-text-secondary">
                {outcome.step
                  ? t('「{step}」执行时收到取消，已按 journal 逆序回滚。', {
                      step: stepSummary(execution.plan, outcome.step),
                    })
                  : t('执行在步骤之间收到取消，已按 journal 逆序回滚。')}
              </p>
              {outcome.rollback.length > 0 && (
                <ul className="flex flex-col gap-1">
                  {outcome.rollback.map((item) => (
                    <li key={item.step} className="text-caption-1-regular text-text-tertiary">
                      {item.step}：
                      {item.ok ? t('已撤销') : t('撤销失败：{error}', { error: item.error ?? '' })}
                    </li>
                  ))}
                </ul>
              )}
            </>
          )}
        </div>
      )}
    </div>
  )
}
