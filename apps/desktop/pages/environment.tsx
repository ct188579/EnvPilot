import { AiEnvironmentPanel } from '@/components/app/ai-environment'
import { Card } from '@/components/app/card'
import { EngineStatus } from '@/components/app/engine-status'
import { StatTile } from '@/components/app/metrics'
import { HealthChip, HealthDot } from '@/components/app/status'
import { Chip } from '@/components/base/badges/chip'
import { SearchField } from '@/components/base/search-field/search-field'
import { Tab, TabList, Tabs } from '@/components/base/tabs/tabs'
import {
  Table,
  TableBody,
  TableCell,
  TableColumn,
  TableHeader,
  TableRow,
} from '@/components/base/table/table'
import { useEngine } from '@/lib/engine'
import { localized, useI18n } from '@/lib/i18n'
import type { ToolSnapshot } from '@/types/env'
import { useState } from 'react'

const categories = [
  { id: 'all', label: '全部' },
  { id: 'language', label: '语言' },
  { id: 'database', label: '数据库' },
  { id: 'tool', label: '工具' },
  { id: 'ai-env', label: 'AI 开发环境' },
] as const

const count = (tools: ToolSnapshot[], health: string) =>
  tools.filter((tool) => tool.health === health).length

export function EnvironmentPage() {
  const { state } = useEngine()
  const { t, locale } = useI18n()
  const [category, setCategory] = useState<string>('all')
  const [query, setQuery] = useState('')

  if (state.status !== 'ready') return <EngineStatus />

  const tools = state.environment.snapshot.tools
  const aiView = category === 'ai-env'
  const needle = query.trim().toLowerCase()
  const filtered = tools.filter((tool) => {
    const matchesCategory = category === 'all' || tool.category === category
    const matchesQuery =
      needle === '' ||
      tool.name.toLowerCase().includes(needle) ||
      (tool.resolvedPath ?? '').toLowerCase().includes(needle)
    return matchesCategory && matchesQuery
  })

  return (
    <div className="flex flex-col gap-4">
      <div className="grid grid-cols-2 gap-4 xl:grid-cols-4">
        <StatTile
          label={t('已装工具')}
          value={String(tools.length - count(tools, 'absent'))}
          status={{ tone: 'ok', label: t('共 {n} 个目标', { n: tools.length }) }}
        />
        <StatTile
          label={t('有隐患')}
          value={String(count(tools, 'warning'))}
          status={{ tone: 'warning', label: t('能用但不干净') }}
        />
        <StatTile
          label={t('故障')}
          value={String(count(tools, 'error'))}
          status={{ tone: 'error', label: t('需要修复') }}
        />
        <StatTile
          label={t('未安装')}
          value={String(count(tools, 'absent'))}
          status={{ tone: 'ok', label: t('可从软件市场安装') }}
        />
      </div>

      <div className="flex flex-wrap items-center justify-between gap-4">
        <Tabs selectedKey={category} onSelectionChange={(key) => setCategory(String(key))}>
          <TabList>
            {categories.map((item) => (
              <Tab key={item.id} id={item.id}>
                {t(item.label)}
              </Tab>
            ))}
          </TabList>
        </Tabs>

        {aiView ? null : (
          <SearchField
            aria-label={t('搜索已安装软件')}
            placeholder={t('搜索名称或路径')}
            value={query}
            onChange={setQuery}
          />
        )}
      </div>

      {aiView ? (
        <AiEnvironmentPanel ai={state.environment.ai} />
      ) : (
        <>
          <Card className="overflow-hidden">
            <Table aria-label={t('已安装软件')} size="sm">
              <TableHeader>
                <TableColumn isRowHeader>{t('软件')}</TableColumn>
                <TableColumn>{t('版本')}</TableColumn>
                <TableColumn>{t('解析路径')}</TableColumn>
                <TableColumn>{t('包管理器')}</TableColumn>
                <TableColumn>{t('状态')}</TableColumn>
              </TableHeader>
              <TableBody
                renderEmptyState={() => (
                  <div className="p-6 text-center text-body-regular text-text-tertiary">
                    {t('没有匹配的工具')}
                  </div>
                )}
              >
                {filtered.map((tool) => (
                  <TableRow key={tool.id} id={tool.id}>
                    <TableCell>
                      <div className="flex items-center gap-2">
                        <HealthDot health={tool.health} />
                        <span className="text-body-medium text-text-primary">
                          {localized(locale, tool.name, tool.nameEn)}
                        </span>
                      </div>
                    </TableCell>
                    <TableCell>
                      <span className="text-body-2-medium text-text-secondary">
                        {tool.health === 'absent'
                          ? t('未安装')
                          : (tool.version ?? t('解析不出版本'))}
                      </span>
                    </TableCell>
                    <TableCell>
                      <span
                        title={tool.resolvedPath ?? undefined}
                        className="block max-w-[28ch] truncate font-mono text-caption-1-regular text-text-secondary"
                      >
                        {tool.resolvedPath ?? '—'}
                      </span>
                    </TableCell>
                    <TableCell>
                      <span className="text-body-2-medium text-text-secondary">
                        {tool.manager ? t(tool.manager) : '—'}
                      </span>
                    </TableCell>
                    <TableCell>
                      <div className="flex flex-col items-start gap-1">
                        <div className="flex items-center gap-1.5 whitespace-nowrap">
                          <HealthChip health={tool.health} />
                          {tool.shadowedBy && (
                            <Chip color="orange" variant="subtle">
                              {t('被遮住')}
                            </Chip>
                          )}
                        </div>
                        {tool.note && (
                          <span className="text-caption-1-regular text-text-tertiary">
                            {tool.note}
                          </span>
                        )}
                      </div>
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </Card>

          <p className="text-caption-1-regular text-text-tertiary">
            {t(
              '判断能不能用看解析路径，不看是否安装：被 PATH 里更靠前的同名二进制遮住时，版本号会骗人。',
            )}
          </p>
        </>
      )}
    </div>
  )
}
