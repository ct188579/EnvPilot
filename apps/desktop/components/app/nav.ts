import {
  RiChatAiLine,
  RiDashboardLine,
  RiFirstAidKitLine,
  RiRocket2Line,
  RiSettings3Line,
  RiSettings4Line,
  RiStethoscopeLine,
  RiStore2Line,
  RiTaskLine,
  RiTerminalBoxLine,
} from '@remixicon/react'
import type { ComponentType } from 'react'

export type PageId =
  | 'overview'
  | 'rescue'
  | 'environment'
  | 'marketplace'
  | 'tasks'
  | 'repair'
  | 'settings'

export interface NavItem {
  id: PageId
  label: string
  description: string
  icon: ComponentType<{ className?: string }>
}

export interface NavGroup {
  id: string
  label: string
  icon: ComponentType<{ className?: string }>
  items: NavItem[]
}

/** Every page receives the shell's navigation, so a card can jump to another page. */
export interface PageProps {
  onNavigate: (page: PageId) => void
}

const overview: NavItem = {
  id: 'overview',
  label: '总览',
  description: '系统状态、环境健康度和待修复问题',
  icon: RiDashboardLine,
}

const rescue: NavItem = {
  id: 'rescue',
  label: 'AI 救援',
  description: '描述问题，Agent 给证据、给计划，等你确认再执行',
  icon: RiChatAiLine,
}

const environment: NavItem = {
  id: 'environment',
  label: '环境',
  description: '已安装的软件、真实解析路径和 PATH 生效状态',
  icon: RiTerminalBoxLine,
}

const marketplace: NavItem = {
  id: 'marketplace',
  label: '软件市场',
  description: '从人工审核的 manifest 安装开发环境',
  icon: RiStore2Line,
}

const tasks: NavItem = {
  id: 'tasks',
  label: '任务中心',
  description: '安装队列、执行日志、任务历史和失败重试',
  icon: RiTaskLine,
}

const repair: NavItem = {
  id: 'repair',
  label: '环境修复',
  description: '按 playbook 修 PATH、阴影和探测失败，每条结论都带证据',
  icon: RiFirstAidKitLine,
}

const settings: NavItem = {
  id: 'settings',
  label: '设置',
  description: '模型供应商、API Key、权限和隐私',
  icon: RiSettings3Line,
}

/** Flat list, in sidebar order — the command palette walks this. */
export const navItems: NavItem[] = [
  overview,
  rescue,
  environment,
  marketplace,
  tasks,
  repair,
  settings,
]

/** The sidebar's top-level entry, above the grouped sections. */
export const navTopItem = overview

export const navGroups: NavGroup[] = [
  { id: 'diagnose', label: '诊断', icon: RiStethoscopeLine, items: [rescue, environment] },
  { id: 'deliver', label: '交付', icon: RiRocket2Line, items: [marketplace, tasks, repair] },
  { id: 'system', label: '系统', icon: RiSettings4Line, items: [settings] },
]
