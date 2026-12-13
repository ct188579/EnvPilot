import { AppShell } from '@/components/app/app-shell'
import { ModelsProvider } from '@/components/app/models'
import { navItems, type PageId, type PageProps } from '@/components/app/nav'
import {
  CommandPalette,
  CommandPaletteItem,
  CommandPaletteSection,
} from '@/components/base/command-palette/command-palette'
import { Toaster } from '@/components/base/toast/toast'
import { DirectionProvider } from '@/components/foundations/direction/direction'
import { EngineProvider } from '@/lib/engine'
import { I18nProvider, useI18n } from '@/lib/i18n'
import { EnvironmentPage } from '@/pages/environment'
import { MarketplacePage } from '@/pages/marketplace'
import { OverviewPage } from '@/pages/overview'
import { RepairPage } from '@/pages/repair'
import { RescuePage } from '@/pages/rescue'
import { SettingsPage } from '@/pages/settings'
import { TasksPage } from '@/pages/tasks'
import { useState } from 'react'
import type { ReactElement } from 'react'

const pages: Record<PageId, (props: PageProps) => ReactElement> = {
  overview: OverviewPage,
  rescue: RescuePage,
  environment: EnvironmentPage,
  marketplace: MarketplacePage,
  tasks: TasksPage,
  repair: RepairPage,
  settings: SettingsPage,
}

export default function App() {
  return (
    <I18nProvider>
      <AppRoot />
    </I18nProvider>
  )
}

function AppRoot() {
  const { locale, t } = useI18n()
  const [page, setPage] = useState<PageId>('overview')
  const [paletteOpen, setPaletteOpen] = useState(false)
  const Page = pages[page]

  return (
    <DirectionProvider locale={locale === 'zh' ? 'zh-CN' : 'en-US'}>
      <EngineProvider>
        <ModelsProvider>
          <AppShell page={page} onNavigate={setPage} onOpenPalette={() => setPaletteOpen(true)}>
            <Page onNavigate={setPage} />
          </AppShell>
        </ModelsProvider>
      </EngineProvider>

      <CommandPalette
        isOpen={paletteOpen}
        onOpenChange={setPaletteOpen}
        onAction={(key) => setPage(key as PageId)}
      >
        <CommandPaletteSection title={t('页面')}>
          {navItems.map((item) => (
            <CommandPaletteItem
              key={item.id}
              id={item.id}
              icon={item.icon}
              description={t(item.description)}
            >
              {t(item.label)}
            </CommandPaletteItem>
          ))}
        </CommandPaletteSection>
      </CommandPalette>

      <Toaster />
    </DirectionProvider>
  )
}
