<script setup lang="ts">
import { computed, onMounted, onUnmounted, reactive, ref } from 'vue'
import {
  api,
  clone,
  describe,
  fanSetting,
  type AppliedEvent,
  type FanSetting,
  type PowerMode,
  type Profile,
  type Settings,
  type Status,
  type WattLimits,
} from './api'
import FanPanel from './components/FanPanel.vue'
import LimitBar from './components/LimitBar.vue'
import PowerPanel from './components/PowerPanel.vue'
import ProfilesPanel from './components/ProfilesPanel.vue'
import Tile from './components/Tile.vue'

const HISTORY = 120 // seconds of sparkline

const status = ref<Status | null>(null)
const failure = ref<string | null>(null)
const profiles = ref<Profile[]>([])
const busy = ref(false)
const toast = ref<{ ok: boolean; title: string; text: string } | null>(null)
const history = reactive({ ppt: [] as number[], tctl: [] as number[], board: [] as number[], gpu: [] as number[] })

/** The cards' settings: what "Apply power", "Apply fans" and "Save as profile" use. */
const draft = reactive<{ limits: WattLimits; power_mode: PowerMode | null; cpu_fans: FanSetting; system_fan: FanSetting }>({
  limits: { stapm: 55, slow: 55, fast: 100, apu: 70 },
  power_mode: null,
  cpu_fans: { kind: 'auto' },
  system_fan: { kind: 'auto' },
})
let draftFromBoard = false

function push(list: number[], value: number | null | undefined) {
  if (value == null) return
  list.push(value)
  if (list.length > HISTORY) list.shift()
}

function loadCurrent(s: Status) {
  if (s.limits) {
    const w = (v: number) => Math.round(v)
    draft.limits = { stapm: w(s.limits.stapm_w), slow: w(s.limits.slow_w), fast: w(s.limits.fast_w), apu: w(s.limits.apu_w) }
  }
  draft.power_mode = null
  draft.cpu_fans = fanSetting(s.ec?.fans[0]) ?? draft.cpu_fans
  draft.system_fan = fanSetting(s.ec?.fans[2]) ?? draft.system_fan
}

async function poll() {
  try {
    const s = await api.status()
    status.value = s
    failure.value = null
    push(history.ppt, s.gpu.ppt_w)
    push(history.tctl, s.cpu.tctl_c)
    push(history.board, s.ec?.temp_c)
    push(history.gpu, s.gpu.mhz)
    if (!draftFromBoard) {
      loadCurrent(s)
      draftFromBoard = true
    }
  } catch (e) {
    failure.value = String(e)
  }
}

let hideToast: ReturnType<typeof setTimeout> | undefined
function show(ok: boolean, title: string, text: string) {
  toast.value = { ok, title, text }
  clearTimeout(hideToast)
  hideToast = setTimeout(() => (toast.value = null), ok ? 6000 : 15000)
}

async function apply(name: string, settings: Settings) {
  busy.value = true
  try {
    await api.apply(name, settings)
  } catch {
    // The "applied" event reports it, for the tray's applies as well.
  } finally {
    busy.value = false
    await poll()
  }
}

const applyPower = () => apply('Custom', { limits: draft.limits, power_mode: draft.power_mode, cpu_fans: null, system_fan: null })
const applyFans = () => apply('Custom', { limits: null, power_mode: null, cpu_fans: draft.cpu_fans, system_fan: draft.system_fan })

function loadProfile(profile: Profile) {
  const s = clone(profile.settings)
  if (s.limits) draft.limits = s.limits
  draft.power_mode = s.power_mode
  if (s.cpu_fans) draft.cpu_fans = s.cpu_fans
  if (s.system_fan) draft.system_fan = s.system_fan
  show(true, `“${profile.name}” is in the cards`, 'Change it there, then apply or save it again under the same name.')
}

function reapply() {
  const last = status.value?.last_applied
  if (last) apply(last.name, last.settings)
}

const s = computed(() => status.value)
const fans = computed(() => s.value?.ec?.fans ?? [])
const cpuFansStopped = computed(
  () => (s.value?.ec?.temp_c ?? 0) >= 60 && fans.value.filter((f) => f.id <= 2).every((f) => f.rpm === 0),
)
const tone = (value: number | null | undefined, warn: number, hot: number) =>
  value == null ? null : value >= hot ? 'hot' : value >= warn ? 'warn' : null
const fixed = (value: number | null | undefined, digits = 0) => (value == null ? '–' : value.toFixed(digits))
const time = (seconds: number) => new Date(seconds * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })

let timer: ReturnType<typeof setInterval> | undefined
let unlisten: (() => void) | undefined
let unlistenProfiles: (() => void) | undefined
onMounted(async () => {
  profiles.value = await api.profiles()
  await poll()
  timer = setInterval(poll, 1000)
  unlisten = await api.onApplied((event: AppliedEvent) => {
    show(event.ok, event.ok ? `Applied: ${event.name}` : `Not applied: ${event.name}`, event.message)
    poll()
  })
  unlistenProfiles = await api.onProfilesChanged(async () => {
    profiles.value = await api.profiles()
  })
})
onUnmounted(() => {
  clearInterval(timer)
  unlisten?.()
  unlistenProfiles?.()
})
</script>

<template>
  <div class="app">
    <header class="top">
      <div class="brand">
        <h1>AXB35 Control</h1>
        <span class="muted">Ryzen AI Max · Sixunited AXB35-02</span>
      </div>
      <div class="top-right">
        <span v-if="s?.last_applied" class="pill" :class="{ stale: s.limits_reset }" :title="describe(s.last_applied.settings)">
          {{ s.last_applied.name }} · {{ time(s.last_applied.at) }}
        </span>
        <span v-if="s?.helper.dry_run" class="pill warn">Dry run</span>
        <span v-else-if="s && !s.helper.installed" class="pill warn">Read only</span>
        <span v-else-if="s" class="pill ok">Ready</span>
      </div>
    </header>

    <div class="banners">
      <p v-if="failure" class="msg error">The readings failed: {{ failure }}</p>
      <p v-if="cpuFansStopped" class="msg hot">
        Both CPU fans stand still at {{ s?.ec?.temp_c }} °C board temperature. Set them to a curve or a fixed speed.
      </p>
      <p v-if="s?.limits_reset && s.last_applied?.settings.limits" class="msg warn">
        The limits in effect ({{ fixed(s.limits?.stapm_w) }} W) are not the ones applied last
        ({{ s.last_applied.settings.limits.stapm }} W, “{{ s.last_applied.name }}”): a reboot or sleep resets them.
        <button type="button" class="small" :disabled="busy" @click="reapply">Apply “{{ s.last_applied.name }}” again</button>
      </p>
      <p v-if="s?.helper.dry_run" class="msg info">Dry run (AXB35_DRY_RUN=1): applying lists the steps and changes nothing.</p>
      <p v-else-if="s && !s.helper.installed" class="msg info">
        Read only: the helper is not installed at <span class="mono">{{ s.helper.path }}</span>. Run
        <span class="mono">sudo scripts/install-helper.sh</span> from the project folder to change limits and fans.
      </p>
      <p v-if="s && !s.ec" class="msg warn">
        The board's EC driver (ec_su_axb35) is not loaded: no fans, board temperature or power mode. Load it and this
        page picks it up by itself.
      </p>
      <p v-if="s && !s.limits" class="msg warn">The power limits cannot be read (is ryzen_smu loaded?).</p>
    </div>

    <section class="tiles">
      <Tile
        label="Package power"
        :value="s?.gpu.ppt_w"
        unit="W"
        :digits="1"
        :sub="s?.limits ? `limit ${fixed(s.limits.stapm_w)} W sustained` : ''"
        :spark="history.ppt"
        :spark-min="0"
      />
      <Tile
        label="CPU (Tctl)"
        :value="s?.cpu.tctl_c"
        unit="°C"
        :sub="`${fixed(s?.cpu.mhz_avg)} MHz avg · ${fixed(s?.cpu.mhz_max)} max`"
        :spark="history.tctl"
        :spark-min="30"
        :spark-max="100"
        :tone="tone(s?.cpu.tctl_c, 85, 95)"
      />
      <Tile
        label="Board"
        :value="s?.ec?.temp_c"
        unit="°C"
        :sub="s?.ec ? `highest ${fixed(s.ec.temp_max_c)} °C` : 'EC driver not loaded'"
        :spark="history.board"
        :spark-min="30"
        :spark-max="100"
        :tone="tone(s?.ec?.temp_c, 85, 95)"
      />
      <Tile
        label="GPU"
        :value="s?.gpu.mhz"
        unit="MHz"
        :sub="`${fixed(s?.gpu.busy_pct)} % busy · ${fixed(s?.gpu.edge_c)} °C`"
        :spark="history.gpu"
        :spark-min="0"
      />
      <Tile
        label="CPU fans"
        :value="fans[0]?.rpm"
        unit="rpm"
        :sub="fans.length ? `fan 2 ${fixed(fans[1]?.rpm)} · system ${fixed(fans[2]?.rpm)} rpm` : 'EC driver not loaded'"
        :tone="cpuFansStopped ? 'hot' : null"
      />
    </section>

    <section class="columns">
      <section class="card">
        <header class="card-head">
          <h2>Limits in effect</h2>
          <span class="muted">From the SMU's power table.</span>
        </header>
        <template v-if="s?.limits">
          <LimitBar label="Sustained (STAPM)" :now="s.limits.stapm_now_w" :limit="s.limits.stapm_w" />
          <LimitBar label="Slow" :now="s.limits.slow_now_w" :limit="s.limits.slow_w" />
          <LimitBar label="Fast" :now="s.limits.fast_now_w" :limit="s.limits.fast_w" />
          <p class="muted small">
            APU limit {{ fixed(s.limits.apu_w) }} W · board power mode {{ s.ec?.power_mode ?? '–' }} · CPU governor
            {{ s.cpu.governor ?? '–' }}{{ s.cpu.epp ? `, EPP ${s.cpu.epp}` : '' }}
          </p>
        </template>
        <p v-else class="muted">Not readable.</p>
      </section>

      <ProfilesPanel
        v-model="profiles"
        :status="s"
        :busy="busy"
        :draft="draft"
        @apply="(p) => apply(p.name, p.settings)"
        @load="loadProfile"
      />
    </section>

    <PowerPanel v-model:limits="draft.limits" v-model:mode="draft.power_mode" :status="s" :busy="busy" @apply="applyPower" />
    <FanPanel v-model:cpu="draft.cpu_fans" v-model:system="draft.system_fan" :status="s" :busy="busy" @apply="applyFans" />

    <p class="foot muted small">
      <button type="button" class="ghost small" @click="s && loadCurrent(s)">Fill the cards from the board</button>
      Readings every second; nothing here needs root. Changes go through the helper (pkexec).
    </p>

    <transition name="fade">
      <div v-if="toast" class="toast" :class="toast.ok ? 'ok' : 'bad'" role="status" @click="toast = null">
        <b>{{ toast.title }}</b>
        <pre>{{ toast.text }}</pre>
      </div>
    </transition>
  </div>
</template>
