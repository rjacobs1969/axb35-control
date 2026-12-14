// The app's commands and the shapes they exchange (mirrors src-tauri/src/{sensors,profiles,privileged}.rs).

import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

export type PowerMode = 'quiet' | 'balanced' | 'performance'
export const POWER_MODES: PowerMode[] = ['quiet', 'balanced', 'performance']

export interface WattLimits {
  stapm: number
  slow: number
  fast: number
  apu: number
}

export type FanSetting =
  | { kind: 'auto' }
  | { kind: 'fixed'; level: number }
  | { kind: 'curve'; up: number[]; down: number[] }

export interface Settings {
  limits: WattLimits | null
  power_mode: PowerMode | null
  cpu_fans: FanSetting | null
  system_fan: FanSetting | null
}

export interface Profile {
  name: string
  settings: Settings
}

export interface Fan {
  id: number
  label: string
  rpm: number | null
  mode: string | null
  level: number | null
  up: number[] | null
  down: number[] | null
}

export interface Limits {
  stapm_w: number
  stapm_now_w: number
  fast_w: number
  fast_now_w: number
  slow_w: number
  slow_now_w: number
  apu_w: number
  apu_now_w: number
}

export interface Status {
  ec: {
    temp_c: number | null
    temp_min_c: number | null
    temp_max_c: number | null
    power_mode: string | null
    fans: Fan[]
  } | null
  limits: Limits | null
  cpu: { tctl_c: number | null; mhz_avg: number | null; mhz_max: number | null; governor: string | null; epp: string | null }
  gpu: { ppt_w: number | null; mhz: number | null; edge_c: number | null; busy_pct: number | null }
  helper: { installed: boolean; path: string; dry_run: boolean }
  last_applied: { name: string; settings: Settings; at: number } | null
  limits_reset: boolean
}

export interface AppliedEvent {
  name: string
  ok: boolean
  message: string
}

export const api = {
  status: () => invoke<Status>('status'),
  profiles: () => invoke<Profile[]>('profiles'),
  saveProfiles: (profiles: Profile[]) => invoke<void>('save_profiles', { profiles }),
  plan: (settings: Settings) => invoke<string[]>('plan', { settings }),
  apply: (name: string, settings: Settings) => invoke<string>('apply', { name, settings }),
  onApplied: (handler: (event: AppliedEvent) => void): Promise<UnlistenFn> =>
    listen<AppliedEvent>('applied', (e) => handler(e.payload)),
  /** The config file was changed by something else (the MCP server) and its profiles differ. */
  onProfilesChanged: (handler: () => void): Promise<UnlistenFn> => listen('profiles-changed', () => handler()),
}

/** The power steps: sustained (STAPM and slow), fast, APU. */
export const POWER_STEPS: { label: string; limits: WattLimits }[] = [
  { label: '55 W', limits: { stapm: 55, slow: 55, fast: 100, apu: 70 } },
  { label: '70 W', limits: { stapm: 70, slow: 70, fast: 100, apu: 70 } },
  { label: '85 W', limits: { stapm: 85, slow: 85, fast: 100, apu: 85 } },
  { label: '100 W', limits: { stapm: 100, slow: 100, fast: 120, apu: 100 } },
  { label: '120 W', limits: { stapm: 120, slow: 120, fast: 140, apu: 120 } },
]

export const CURVES: { label: string; up: number[]; down: number[]; note: string }[] = [
  { label: 'Gaming', up: [0, 45, 55, 68, 80], down: [0, 40, 50, 63, 75], note: 'never below 20 %, full speed from 80 °C' },
  { label: 'Cool', up: [0, 40, 50, 60, 70], down: [0, 35, 45, 55, 65], note: 'louder, full speed from 70 °C' },
  { label: 'Driver default', up: [60, 70, 83, 95, 97], down: [40, 50, 80, 94, 96], note: 'stops below 60 °C' },
]

export const LEVEL_PERCENT = [0, 20, 40, 60, 80, 100]

export const SUSTAINED_RANGE = [25, 120] as const
export const FAST_RANGE = [25, 140] as const

/** The fan setting a fan's current state amounts to. */
export function fanSetting(fan: Fan | undefined): FanSetting | null {
  if (!fan?.mode) return null
  if (fan.mode === 'auto') return { kind: 'auto' }
  if (fan.mode === 'fixed') return { kind: 'fixed', level: fan.level ?? 3 }
  if (fan.mode === 'curve' && fan.up?.length === 5 && fan.down?.length === 5) {
    return { kind: 'curve', up: [...fan.up], down: [...fan.down] }
  }
  return null
}

export function describeFan(fan: FanSetting | null): string {
  if (!fan) return 'unchanged'
  if (fan.kind === 'auto') return 'board'
  if (fan.kind === 'fixed') return `fixed ${LEVEL_PERCENT[fan.level] ?? '?'} %`
  const preset = CURVES.find((c) => same(c.up, fan.up) && same(c.down, fan.down))
  return preset ? `${preset.label.toLowerCase()} curve` : 'own curve'
}

export function describe(settings: Settings): string {
  const parts: string[] = []
  if (settings.limits) parts.push(`${settings.limits.stapm} W`)
  if (settings.power_mode) parts.push(`board ${settings.power_mode}`)
  if (settings.cpu_fans) parts.push(`CPU fans ${describeFan(settings.cpu_fans)}`)
  if (settings.system_fan) parts.push(`system fan ${describeFan(settings.system_fan)}`)
  return parts.join(' · ') || 'nothing'
}

export function same(a: number[], b: number[]): boolean {
  return a.length === b.length && a.every((v, i) => v === b[i])
}

export function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T
}
