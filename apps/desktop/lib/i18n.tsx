import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from 'react'

import { en as environmentEn } from './i18n/environment'
import { en as marketplaceEn } from './i18n/marketplace'
import { en as overviewEn } from './i18n/overview'
import { en as repairEn } from './i18n/repair'
import { en as rescueEn } from './i18n/rescue'
import { en as settingsEn } from './i18n/settings'
import { en as sharedEn } from './i18n/shared'
import { en as shellEn } from './i18n/shell'
import { en as tasksEn } from './i18n/tasks'

export type Locale = 'zh' | 'en'

const STORAGE_KEY = 'envpilot.locale'

/**
 * 英文字典以中文原文为 key：代码里保留可读的中文，`t()` 只在 en 下查表。
 * 带参数的句子用 `{name}` 占位，例如 `t('共 {n} 个目标', { n })`。
 */
const ENGLISH: Record<string, string> = {
  ...shellEn,
  ...sharedEn,
  ...settingsEn,
  ...rescueEn,
  ...overviewEn,
  ...marketplaceEn,
  ...repairEn,
  ...environmentEn,
  ...tasksEn,
}

type Vars = Record<string, string | number>

function interpolate(template: string, vars?: Vars) {
  if (!vars) return template
  return template.replace(/\{(\w+)\}/g, (match, name) =>
    name in vars ? String(vars[name]) : match,
  )
}

interface I18nContextValue {
  locale: Locale
  setLocale: (locale: Locale) => void
  t: (text: string, vars?: Vars) => string
}

const I18nContext = createContext<I18nContextValue | null>(null)

export function I18nProvider({ children }: { children: ReactNode }) {
  const [locale, setLocaleState] = useState<Locale>(() => {
    if (typeof window === 'undefined') return 'zh'
    return window.localStorage.getItem(STORAGE_KEY) === 'en' ? 'en' : 'zh'
  })

  useEffect(() => {
    document.documentElement.lang = locale === 'zh' ? 'zh-CN' : 'en'
  }, [locale])

  const setLocale = useCallback((next: Locale) => {
    setLocaleState(next)
    try {
      window.localStorage.setItem(STORAGE_KEY, next)
    } catch {
      // 存不进去只影响下次启动的默认语言，不影响当前切换。
    }
  }, [])

  const t = useCallback(
    (text: string, vars?: Vars) => {
      const template = locale === 'en' ? (ENGLISH[text] ?? text) : text
      return interpolate(template, vars)
    },
    [locale],
  )

  const value = useMemo(() => ({ locale, setLocale, t }), [locale, setLocale, t])
  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>
}

export function useI18n() {
  const context = useContext(I18nContext)
  if (!context) throw new Error('useI18n 必须在 I18nProvider 内使用')
  return context
}

/** 知识层同时带中英文文案时，按当前语言取。 */
export function localized(locale: Locale, zh: string, en?: string | null) {
  return locale === 'en' && en ? en : zh
}
