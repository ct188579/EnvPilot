import { Card } from '@/components/app/card'
import { HeroArt } from '@/components/app/decor'
import { useModels } from '@/components/app/models'
import type { PageProps } from '@/components/app/nav'
import { PlanPanel } from '@/components/app/plan-panel'
import {
  Composer,
  type ComposerExample,
  type ComposerImage,
} from '@/components/application/composer/composer'
import { Chip } from '@/components/base/badges/chip'
import { Button } from '@/components/base/buttons/button'
import { inDesktopShell } from '@/lib/desktop'
import { useEngine } from '@/lib/engine'
import { cancelExecution, useExecutionProgress } from '@/lib/execution'
import { localized, useI18n } from '@/lib/i18n'
import type {
  DiagnosisIssue,
  ExecuteOutput,
  ExecutionView,
  InterpretOutcome,
  PlanApproval,
  PlanView,
} from '@/types/env'
import { RiRefreshLine, RiSparklingLine } from '@remixicon/react'
import { invoke } from '@tauri-apps/api/core'
import { useState } from 'react'

/** 示例问题只写目标，命令仍由 manifest 展开。 */
const EXAMPLES: ComposerExample[] = [
  { label: '装个 MySQL', prompt: '帮我装一个 MySQL' },
  { label: '装 Python 3.14', prompt: '安装 Python 3.14' },
  { label: '检查环境', prompt: '帮我检查一下开发环境有没有问题' },
  { label: '修一下 MySQL 的 PATH', prompt: 'MySQL 装了但命令找不到，帮我修一下' },
  { label: '卸载 Redis', prompt: '把 Redis 卸载掉' },
]

/** 症状标签与诊断页保持一致。 */
function symptomLabel(symptom: DiagnosisIssue['symptom'], t: (text: string) => string) {
  switch (symptom) {
    case 'off-path':
      return t('不在 PATH')
    case 'shadowed':
      return t('被同名二进制遮住')
    case 'probe-failed':
      return t('探测失败')
  }
}

const STEPS = [
  {
    title: '说一句话',
    description: '模型只认 manifest 里的软件与版本，不自己编命令。',
  },
  {
    title: '先看计划',
    description: '每一步的命令、风险与影响范围都摊开给你看。',
  },
  {
    title: '确认再执行',
    description: '需要确认的步骤逐条放行，失败按 journal 逆序回滚。',
  },
]

export function RescuePage({ onNavigate }: PageProps) {
  const { t, locale } = useI18n()
  const { refresh } = useEngine()
  const { models, error: modelsError } = useModels()
  const [request, setRequest] = useState('')
  const [modelId, setModelId] = useState('')
  const [plan, setPlan] = useState<PlanView | null>(null)
  const [diagnosis, setDiagnosis] = useState<{
    summary: string | null
    issues: DiagnosisIssue[]
  } | null>(null)
  const [execution, setExecution] = useState<ExecutionView | null>(null)
  const [recordError, setRecordError] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [executing, setExecuting] = useState(false)
  const [cancelling, setCancelling] = useState(false)
  const progress = useExecutionProgress(executing)

  // 用户在设置里删掉当前模型时，自动退回第一个有 Key 的、再退回第一个。
  const activeModel =
    models.find((model) => model.id === modelId) ??
    models.find((model) => model.hasKey) ??
    models[0]
  const activeModelId = activeModel?.id ?? ''

  function reset() {
    setPlan(null)
    setDiagnosis(null)
    setExecution(null)
    setRecordError(null)
    setError(null)
  }

  async function generate(images: ComposerImage[]) {
    const text = request.trim()
    if (!text || busy) return
    if (!inDesktopShell()) {
      reset()
      setError(t('当前页面不在桌面壳里运行，生成不了计划'))
      return
    }
    if (!activeModelId) {
      reset()
      setError(t('先在设置里添加并选一个模型'))
      return
    }
    setBusy(true)
    // 发送后立刻清空输入框，避免上一条问题继续留在输入框里。
    setRequest('')
    reset()
    try {
      const result = await invoke<InterpretOutcome>('interpret_request', {
        request: text,
        model_id: activeModelId,
        images: images.map(({ mime, data }) => ({ mime, data })),
      })
      if (result.kind === 'plan') {
        setPlan(result.plan)
      } else {
        setDiagnosis({ summary: result.summary, issues: result.issues })
      }
    } catch (reason) {
      setError(String(reason))
    } finally {
      setBusy(false)
    }
  }

  /** 诊断出来的问题：只出修复计划，执行仍然要用户在计划里逐条确认。 */
  async function planRepair(issue: DiagnosisIssue) {
    if (busy) return
    setBusy(true)
    setError(null)
    try {
      setPlan(
        await invoke<PlanView>('plan_goal', {
          action: 'repair',
          tool: issue.toolId,
          version: null,
          playbook: issue.playbook,
        }),
      )
    } catch (reason) {
      setError(String(reason))
    } finally {
      setBusy(false)
    }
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
      setPlan(result.plan)
      setExecution(result)
      setRecordError(output.recordError)
      if (result.outcome.status === 'succeeded') refresh()
    } catch (reason) {
      setExecution(null)
      setError(String(reason))
    } finally {
      setBusy(false)
      setExecuting(false)
      setCancelling(false)
    }
  }

  return (
    <div className="mx-auto flex min-h-full w-full max-w-4xl flex-col gap-6">
      {plan ? (
        <Card className="flex flex-col gap-4 p-5">
          <div className="flex items-start justify-between gap-3">
            <div className="flex flex-col gap-1">
              <span className="text-caption-2-semibold tracking-wider text-text-tertiary uppercase">
                {t('执行计划')}
              </span>
              <h2 className="text-title-2-semibold text-text-primary">{t('先确认，再执行')}</h2>
            </div>
            <Button
              variant="ghost"
              size="small"
              leadingIcon={RiRefreshLine}
              onClick={reset}
            >
              {t('换个问题')}
            </Button>
          </div>

          <PlanPanel
            plan={plan}
            execution={execution}
            busy={busy}
            progress={progress}
            cancelling={cancelling}
            recordError={recordError}
            onExecute={(approvals) => void execute(approvals)}
            onUsePlan={(next) => {
              reset()
              setPlan(next)
            }}
            onCancel={reset}
            onStop={() => void stop()}
          />
        </Card>
      ) : diagnosis ? (
        <Card className="flex flex-col gap-4 p-5">
          <div className="flex items-start justify-between gap-3">
            <div className="flex flex-col gap-1">
              <span className="text-caption-2-semibold tracking-wider text-text-tertiary uppercase">
                {t('环境检测结果')}
              </span>
              <h2 className="text-title-2-semibold text-text-primary">
                {diagnosis.issues.length === 0
                  ? t('这次扫描没有发现问题')
                  : t('发现 {n} 个待处理问题', { n: diagnosis.issues.length })}
              </h2>
              {diagnosis.summary ? (
                <p className="text-body-regular text-text-tertiary">{diagnosis.summary}</p>
              ) : null}
            </div>
            <Button variant="ghost" size="small" onClick={reset}>
              {t('换个问题')}
            </Button>
          </div>

          {diagnosis.issues.length === 0 ? (
            <p className="text-body-regular text-text-secondary">
              {t('阴影、PATH 缺失和探测失败都没有出现；没装的东西不参与诊断。')}
            </p>
          ) : (
            <ul className="flex flex-col gap-3">
              {diagnosis.issues.map((issue) => (
                <li key={issue.id} className="noir-tile flex flex-col gap-2 rounded-2xl p-3.5">
                  <div className="flex items-start justify-between gap-3">
                    <div className="flex min-w-0 flex-col gap-0.5">
                      <span className="text-body-medium text-text-primary">
                        {localized(locale, issue.title, issue.titleEn)}
                      </span>
                      <span className="text-caption-1-regular text-text-tertiary">
                        {issue.tool}
                      </span>
                    </div>
                    <Chip
                      color={issue.severity === 'error' ? 'rose' : 'yellow'}
                      variant="caption"
                    >
                      {symptomLabel(issue.symptom, t)}
                    </Chip>
                  </div>
                  <p className="text-body-regular text-text-secondary">
                    {t('原因：{value}', { value: localized(locale, issue.cause, issue.causeEn) })}
                  </p>
                  <p className="text-body-regular text-text-secondary">
                    {t('修法：{value}', { value: localized(locale, issue.fix, issue.fixEn) })}
                  </p>
                  <p className="font-mono text-caption-1-regular break-words whitespace-pre-wrap text-text-tertiary">
                    {t('证据：{value}', { value: issue.evidence.join('\n') })}
                  </p>
                  {issue.repair ? (
                    <Button
                      className="mt-1 self-start"
                      size="xs"
                      variant="secondary"
                      disabled={busy}
                      onClick={() => void planRepair(issue)}
                    >
                      {t('生成修复计划')}
                    </Button>
                  ) : (
                    <p className="text-caption-1-regular text-text-tertiary">
                      {t('这条没有声明自动修复，按上面的修法手动处理。')}
                    </p>
                  )}
                </li>
              ))}
            </ul>
          )}

          <p className="text-caption-1-regular text-text-tertiary">
            {t(
              '原因、修法和证据都来自人工审核的 playbook；修复计划由 planner 从 manifest 展开，执行前要你逐条确认。',
            )}
          </p>
        </Card>
      ) : (
        <div className="relative flex flex-1 flex-col items-center justify-center gap-6 overflow-hidden py-12 text-center">
          <HeroArt className="noir-hero-art pointer-events-none absolute -top-24 left-1/2 h-[420px] w-[420px] -translate-x-1/2 opacity-20" />

          <span className="noir-tile relative inline-flex items-center gap-1.5 rounded-full px-3 py-1 text-caption-1-medium text-text-secondary">
            <RiSparklingLine className="size-3.5 text-accent-400" aria-hidden />
            {t('有证据 · 有计划 · 可回滚')}
          </span>

          <div className="relative flex flex-col gap-2">
            <h2 className="text-display-3-semibold text-text-primary">{t('哪里不对劲？')}</h2>
            <p className="mx-auto max-w-xl text-body-regular text-text-tertiary">
              {t(
                '用一句话说说你想装什么，或者哪儿用不了。模型只负责听懂目标，命令、版本和下载地址都来自仓库；执行前先给你看计划。',
              )}
            </p>
          </div>

          <div className="relative flex flex-wrap justify-center gap-2">
            {EXAMPLES.map((example) => (
              <button
                key={example.label}
                type="button"
                onClick={() => setRequest(t(example.prompt))}
                className="noir-tile rounded-full px-3.5 py-1.5 text-caption-1-medium text-text-secondary outline-none transition-colors hover:bg-background-secondary-hover hover:text-text-primary focus-visible:ring-2 focus-visible:ring-border-focus-ring"
              >
                {t(example.label)}
              </button>
            ))}
          </div>

          <div className="relative grid w-full max-w-2xl grid-cols-1 gap-2 text-start sm:grid-cols-3">
            {STEPS.map((step, index) => (
              <div key={step.title} className="noir-tile rounded-2xl p-3.5">
                <span className="text-caption-2-semibold tracking-wider text-text-tertiary">
                  0{index + 1}
                </span>
                <p className="mt-1 text-body-medium text-text-primary">{t(step.title)}</p>
                <p className="mt-0.5 text-caption-1-regular text-text-tertiary">
                  {t(step.description)}
                </p>
              </div>
            ))}
          </div>
        </div>
      )}

      <div className="sticky bottom-0 z-10 mt-auto flex flex-col gap-2 bg-linear-to-t from-background-full via-background-full/95 to-transparent pt-6 pb-2">
        {!inDesktopShell() && (
          <p className="noir-tile rounded-2xl px-4 py-2.5 text-caption-1-regular text-text-tertiary">
            {t('浏览器预览：界面可以看，生成计划需要在 EnvPilot 桌面应用里操作。')}
          </p>
        )}

        {modelsError && inDesktopShell() && (
          <p className="text-body-regular text-text-error-primary">{modelsError}</p>
        )}

        {error && (
          <p className="noir-tile rounded-2xl px-4 py-2.5 text-body-regular text-text-error-primary">
            {error}
          </p>
        )}

        <Composer
          value={request}
          onChange={setRequest}
          onSend={(images) => void generate(images)}
          busy={busy}
          models={models.map((model) => ({ id: model.id, label: model.label }))}
          modelId={activeModelId}
          onModelChange={setModelId}
          onManageModels={() => onNavigate('settings')}
          examples={EXAMPLES}
          hint={t('截图会和问题一起发给模型；命令、版本与下载地址仍来自仓库 manifest。')}
        />
      </div>
    </div>
  )
}
