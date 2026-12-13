import { Avatar } from '@/components/base/avatar/avatar'
import { Button } from '@/components/base/buttons/button'
import { Logo } from '@/components/foundations/brand/logo'
import { ScrollFade, useScrollFade } from '@/components/foundations/scroll-fade/scroll-fade'
import { useEngine } from '@/lib/engine'
import { archLabel, systemLabel } from '@/lib/format'
import { useI18n } from '@/lib/i18n'
import { cx } from '@/utils/cx'
import {
  RiArrowDownSLine,
  RiMenuFoldLine,
  RiMenuUnfoldLine,
  RiQuestionLine,
  RiSearchLine,
} from '@remixicon/react'
import { useState, type ReactNode } from 'react'
import { navGroups, navItems, navTopItem, type NavGroup, type NavItem, type PageId } from './nav'
import { TipsProvider } from './tips'

interface AppShellProps {
  page: PageId
  onNavigate: (page: PageId) => void
  onOpenPalette: () => void
  children: ReactNode
}

const selectedClasses = 'relative z-10 bg-background-primary-default text-text-primary shadow-nav-selected'
const idleClasses = 'text-text-secondary hover:bg-background-secondary-hover hover:text-text-primary'

function NavRow({
  item,
  selected,
  onNavigate,
}: {
  item: NavItem
  selected: boolean
  onNavigate: (page: PageId) => void
}) {
  const { t } = useI18n()
  const Icon = item.icon

  return (
    <button
      type="button"
      onClick={() => onNavigate(item.id)}
      aria-current={selected ? 'page' : undefined}
      className={cx(
        'flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-start text-body-medium outline-none transition-colors',
        'focus-visible:ring-2 focus-visible:ring-border-focus-ring',
        selected ? selectedClasses : idleClasses,
      )}
    >
      <Icon
        className={cx(
          'size-4 shrink-0',
          selected ? 'text-foreground-icon-primary' : 'text-foreground-icon-secondary',
        )}
      />
      {t(item.label)}
    </button>
  )
}

/** The collapsed rail's entry: icon only, name in the tooltip. */
function RailRow({
  item,
  selected,
  onNavigate,
}: {
  item: NavItem
  selected: boolean
  onNavigate: (page: PageId) => void
}) {
  const { t } = useI18n()
  const Icon = item.icon
  const label = t(item.label)

  return (
    <button
      type="button"
      onClick={() => onNavigate(item.id)}
      aria-label={label}
      aria-current={selected ? 'page' : undefined}
      title={label}
      className={cx(
        'flex h-10 w-full items-center justify-center rounded-xl outline-none transition-colors',
        'focus-visible:ring-2 focus-visible:ring-border-focus-ring',
        selected ? selectedClasses : idleClasses,
      )}
    >
      <Icon
        className={cx(
          'size-4 shrink-0',
          selected ? 'text-foreground-icon-primary' : 'text-foreground-icon-secondary',
        )}
      />
    </button>
  )
}

function NavGroupRow({
  group,
  page,
  onNavigate,
}: {
  group: NavGroup
  page: PageId
  onNavigate: (page: PageId) => void
}) {
  const { t } = useI18n()
  const [expanded, setExpanded] = useState(true)
  const Icon = group.icon

  return (
    <div className="flex flex-col">
      <button
        type="button"
        onClick={() => setExpanded((value) => !value)}
        aria-expanded={expanded}
        className="flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-start text-body-medium text-text-secondary outline-none transition-colors hover:bg-background-secondary-hover hover:text-text-primary focus-visible:ring-2 focus-visible:ring-border-focus-ring"
      >
        <Icon className="size-4 shrink-0 text-foreground-icon-secondary" />
        {t(group.label)}
        <RiArrowDownSLine
          className={cx(
            'ms-auto size-4 text-foreground-icon-tertiary transition-transform',
            !expanded && '-rotate-90',
          )}
        />
      </button>

      {expanded ? (
        <ul className="ms-4 flex flex-col border-s border-border-button-default ps-3">
          {group.items.map((item) => (
            <li
              key={item.id}
              className="relative before:absolute before:top-1/2 before:-start-3 before:h-px before:w-3 before:bg-border-button-default"
            >
              <NavRow item={item} selected={item.id === page} onNavigate={onNavigate} />
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  )
}

export function AppShell({ page, onNavigate, onOpenPalette, children }: AppShellProps) {
  const { t } = useI18n()
  const fade = useScrollFade()
  const [collapsed, setCollapsed] = useState(false)
  const { state } = useEngine()
  const current = navItems.find((item) => item.id === page) ?? navItems[0]
  const FoldIcon = collapsed ? RiMenuUnfoldLine : RiMenuFoldLine
  const machine =
    state.status === 'ready'
      ? `${systemLabel(state.environment.snapshot.system)} · ${archLabel(state.environment.snapshot.system.arch)}`
      : t('未连接引擎')

  return (
    <div className="noir-canvas flex h-screen gap-3 p-3">
      <aside
        className={cx(
          'noir-panel flex shrink-0 flex-col overflow-hidden rounded-3xl transition-[width] duration-300 ease-in-out',
          collapsed ? 'w-[76px]' : 'w-64',
        )}
      >
        <div
          className={cx(
            'flex items-center gap-2 pb-4 pt-5 transition-[padding] duration-300',
            collapsed ? 'flex-col items-center px-0' : 'px-5',
          )}
        >
          <Logo size={28} />
          <div
            className={cx(
              'flex min-w-0 items-center gap-2 overflow-hidden transition-[max-width,opacity] duration-300',
              collapsed ? 'max-w-0 opacity-0' : 'max-w-[160px] opacity-100',
            )}
          >
            <span className="whitespace-nowrap text-title-2-semibold text-text-primary">
              EnvPilot
            </span>
            <span className="rounded-full bg-background-tertiary-default px-2 py-0.5 text-caption-2-semibold text-text-secondary">
              beta
            </span>
          </div>
          <button
            type="button"
            onClick={() => setCollapsed((value) => !value)}
            aria-label={collapsed ? t('展开侧边栏') : t('收起侧边栏')}
            aria-expanded={!collapsed}
            className={cx(
              'noir-tile flex size-8 shrink-0 items-center justify-center rounded-xl text-foreground-icon-secondary outline-none transition-colors hover:bg-background-secondary-hover hover:text-text-primary focus-visible:ring-2 focus-visible:ring-border-focus-ring',
              collapsed ? 'mt-1' : 'ms-auto',
            )}
          >
            <FoldIcon className="size-4" />
          </button>
        </div>

        <nav className="relative flex min-h-0 flex-1 flex-col overflow-x-hidden overflow-y-auto px-3 py-1">
          <div
            inert={collapsed || undefined}
            className={cx(
              'flex flex-col gap-1 transition-opacity duration-150',
              collapsed ? 'pointer-events-none opacity-0' : 'opacity-100 delay-100',
            )}
          >
            <NavRow item={navTopItem} selected={navTopItem.id === page} onNavigate={onNavigate} />

            <p className="px-3 pt-4 pb-1 text-caption-2-semibold tracking-wider text-text-tertiary uppercase">
              Main
            </p>

            {navGroups.map((group) => (
              <NavGroupRow key={group.id} group={group} page={page} onNavigate={onNavigate} />
            ))}
          </div>

          <div
            inert={!collapsed || undefined}
            className={cx(
              'absolute inset-x-0 top-0 flex flex-col gap-1 px-2 py-1 transition-opacity duration-150',
              collapsed ? 'opacity-100 delay-100' : 'pointer-events-none opacity-0',
            )}
          >
            {navItems.map((item) => (
              <RailRow
                key={item.id}
                item={item}
                selected={item.id === page}
                onNavigate={onNavigate}
              />
            ))}
          </div>
        </nav>

        <div className={cx('flex flex-col gap-3 transition-[padding] duration-300', collapsed ? 'p-2' : 'p-3')}>
          {collapsed ? (
            <button
              type="button"
              onClick={() => onNavigate('rescue')}
              aria-label={t('需要帮助？打开 AI 救援')}
              title={t('需要帮助？')}
              className="noir-tile flex h-10 w-full items-center justify-center rounded-xl text-foreground-icon-secondary outline-none transition-colors hover:bg-background-secondary-hover hover:text-text-primary focus-visible:ring-2 focus-visible:ring-border-focus-ring"
            >
              <RiQuestionLine className="size-4" />
            </button>
          ) : (
            <div className="noir-tile flex flex-col gap-3 rounded-2xl p-4">
              <div className="flex flex-col gap-1">
                <span className="text-body-semibold text-text-primary">{t('需要帮助？')}</span>
                <span className="text-caption-1-regular text-text-tertiary">
                  {t('说一句话，先看计划再决定')}
                </span>
              </div>
              <Button size="small" className="w-full" onClick={() => onNavigate('rescue')}>
                {t('打开 AI 救援')}
              </Button>
            </div>
          )}
        </div>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        <header className="flex items-center justify-between gap-6 px-4 pt-3 pb-4">
          <div className="min-w-0 flex-1">
            <p className="truncate text-body-regular text-text-tertiary">
              {t(current.description)}
            </p>
            <h1 className="truncate text-display-4-semibold text-text-primary">
              {t(current.label)}
            </h1>
          </div>

          <div className="flex shrink-0 items-center gap-3">
            <Button
              variant="ghost"
              iconOnly
              leadingIcon={RiSearchLine}
              aria-label={t('搜索（⌘K）')}
              onClick={onOpenPalette}
              className="noir-tile rounded-2xl"
            />

            <div className="flex items-center gap-3">
              <Avatar size="lg" initials={t('本')} />
              <div className="hidden min-w-0 flex-col xl:flex">
                <span className="truncate text-caption-1-regular text-text-tertiary">
                  {machine}
                </span>
                <span className="truncate text-body-medium text-text-primary">{t('本机用户')}</span>
              </div>
            </div>
          </div>
        </header>

        <div className="relative min-h-0 flex-1">
          <div onScroll={fade.onScroll} className="h-full overflow-y-auto px-4 pb-6">
            <TipsProvider>{children}</TipsProvider>
          </div>
          <ScrollFade progress={fade.progress} surfaceClassName="from-background-full" />
        </div>
      </div>
    </div>
  )
}
