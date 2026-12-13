import { Card } from '@/components/app/card'
import { Button } from '@/components/base/buttons/button'
import { useEngine } from '@/lib/engine'
import { useI18n } from '@/lib/i18n'

/** 引擎还没连上或正在扫描时，页面只说明真实状态，不显示任何假数据。 */
export function EngineStatus() {
  const { state, refresh } = useEngine()
  const { t } = useI18n()

  if (state.status === 'ready') return null

  if (state.status === 'loading') {
    return (
      <Card className="flex flex-col gap-2 p-6">
        <h2 className="text-title-3-semibold text-text-primary">{t('正在扫描环境…')}</h2>
        <p className="text-body-regular text-text-tertiary">
          {t('逐个探测 manifest 里的工具，只读，不改任何配置。')}
        </p>
      </Card>
    )
  }

  if (state.status === 'unavailable') {
    return (
      <Card className="flex flex-col gap-3 p-6">
        <h2 className="text-title-3-semibold text-text-primary">{t('没有连上引擎')}</h2>
        <p className="text-body-regular text-text-secondary">{t(state.reason)}</p>
        <p className="text-body-regular text-text-tertiary">
          {t('用')} <span className="font-mono">pnpm tauri dev</span>{' '}
          {t('启动桌面壳后再看，这里只显示真实扫描结果。')}
        </p>
      </Card>
    )
  }

  return (
    <Card className="flex flex-col gap-3 p-6">
      <h2 className="text-title-3-semibold text-text-primary">{t('扫描失败')}</h2>
      <p className="font-mono text-caption-1-regular break-words text-text-secondary">
        {state.message}
      </p>
      <Button className="self-start" size="small" variant="secondary" onClick={refresh}>
        {t('重试')}
      </Button>
    </Card>
  )
}
