import { invoke } from '@tauri-apps/api/core'
import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from 'react'
import { inDesktopShell } from '@/lib/desktop'
import { useI18n } from '@/lib/i18n'

/** 用户在设置页添加的一个模型。API Key 不进这份状态，只记是否已写入钥匙串。 */
export interface ModelConfig {
  id: string
  /** 列表里显示的名字。 */
  label: string
  provider: string
  baseUrl: string
  /** 端点里的模型 ID，例如 deepseek-chat。 */
  name: string
  hasKey: boolean
}

export interface NewModel {
  label: string
  provider: string
  baseUrl: string
  name: string
  /** 不填表示不动钥匙串；空字符串表示删掉已存的 key。 */
  apiKey?: string
}

interface ModelsContextValue {
  models: ModelConfig[]
  error: string | null
  addModel: (model: NewModel) => Promise<ModelConfig>
  removeModel: (id: string) => Promise<void>
}

const ModelsContext = createContext<ModelsContextValue | null>(null)

export function ModelsProvider({ children }: { children: ReactNode }) {
  const { t } = useI18n()
  const [models, setModels] = useState<ModelConfig[]>([])
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    if (!inDesktopShell()) {
      setError(t('当前页面不在桌面壳里运行，读不到已保存的模型'))
      return
    }
    let cancelled = false
    invoke<ModelConfig[]>('read_models')
      .then((list) => {
        if (!cancelled) setModels(list)
      })
      .catch((reason: unknown) => {
        if (!cancelled) setError(String(reason))
      })
    return () => {
      cancelled = true
    }
    // 语言变化不重新读模型；这里只需要在挂载时提示一次。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  const value = useMemo<ModelsContextValue>(
    () => ({
      models,
      error,
      addModel: async (model) => {
        if (!inDesktopShell()) {
          throw new Error(t('当前页面不在桌面壳里运行，模型配置不会保存'))
        }
        const saved = await invoke<ModelConfig>('save_model', { input: model })
        setModels((prev) => [...prev, saved])
        setError(null)
        return saved
      },
      removeModel: async (id) => {
        if (!inDesktopShell()) {
          throw new Error(t('当前页面不在桌面壳里运行，删不掉已保存的模型'))
        }
        await invoke('delete_model', { id })
        setModels((prev) => prev.filter((model) => model.id !== id))
        setError(null)
      },
    }),
    [models, error, t],
  )

  return <ModelsContext.Provider value={value}>{children}</ModelsContext.Provider>
}

export function useModels() {
  const context = useContext(ModelsContext)
  if (!context) throw new Error('useModels must be used inside ModelsProvider')
  return context
}
