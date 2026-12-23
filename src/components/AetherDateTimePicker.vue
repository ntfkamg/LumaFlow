<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { Calendar, ChevronLeft, ChevronRight, Clock, Minus, Plus } from "lucide-vue-next";
import { useI18n } from "../i18n/useI18n";

const { t } = useI18n();

const props = defineProps<{
  modelValue: number;
}>();

const emit = defineEmits<{
  (e: "update:modelValue", value: number): void;
}>();

const open = ref(false);
const rootRef = ref<HTMLElement | null>(null);

const selectedDate = computed(() => {
  const ts = props.modelValue > 0 ? props.modelValue : Date.now() + 60_000;
  return new Date(ts);
});

const viewYear = ref(selectedDate.value.getFullYear());
const viewMonth = ref(selectedDate.value.getMonth());

const hoursDraft = ref("00");
const minutesDraft = ref("00");
const secondsDraft = ref("00");

function pad2(n: number): string {
  return String(Math.max(0, Math.floor(n))).padStart(2, "0");
}

function syncDrafts(d: Date) {
  viewYear.value = d.getFullYear();
  viewMonth.value = d.getMonth();
  hoursDraft.value = pad2(d.getHours());
  minutesDraft.value = pad2(d.getMinutes());
  secondsDraft.value = pad2(d.getSeconds());
}

watch(
  () => props.modelValue,
  () => {
    syncDrafts(selectedDate.value);
  },
  { immediate: true }
);

const weekdayLabels = computed(() => t("zeroHour.pickerWeekdays").split(","));
const monthLabels = computed(() => t("zeroHour.pickerMonths").split(","));

const formattedSummary = computed(() => {
  const d = selectedDate.value;
  return `${pad2(d.getDate())}. ${pad2(d.getMonth() + 1)}. ${d.getFullYear()}  ·  ${pad2(
    d.getHours()
  )}:${pad2(d.getMinutes())}:${pad2(d.getSeconds())}`;
});

interface CalendarCell {
  key: string;
  day: number;
  inMonth: boolean;
  year: number;
  month: number;
}

const calendarCells = computed<CalendarCell[]>(() => {
  const y = viewYear.value;
  const m = viewMonth.value;
  const firstDay = new Date(y, m, 1);
  // Monday-first offset (0 = Mon .. 6 = Sun)
  const startOffset = (firstDay.getDay() + 6) % 7;
  const daysInMonth = new Date(y, m + 1, 0).getDate();
  const prevMonthDays = new Date(y, m, 0).getDate();

  const cells: CalendarCell[] = [];

  for (let i = startOffset - 1; i >= 0; i--) {
    const pm = m === 0 ? 11 : m - 1;
    const py = m === 0 ? y - 1 : y;
    const day = prevMonthDays - i;
    cells.push({ key: `p-${py}-${pm}-${day}`, day, inMonth: false, year: py, month: pm });
  }

  for (let day = 1; day <= daysInMonth; day++) {
    cells.push({ key: `c-${y}-${m}-${day}`, day, inMonth: true, year: y, month: m });
  }

  const remaining = 42 - cells.length;
  for (let day = 1; day <= remaining; day++) {
    const nm = m === 11 ? 0 : m + 1;
    const ny = m === 11 ? y + 1 : y;
    cells.push({ key: `n-${ny}-${nm}-${day}`, day, inMonth: false, year: ny, month: nm });
  }

  return cells;
});

function isSelected(cell: CalendarCell): boolean {
  const d = selectedDate.value;
  return (
    d.getFullYear() === cell.year &&
    d.getMonth() === cell.month &&
    d.getDate() === cell.day
  );
}

function isToday(cell: CalendarCell): boolean {
  const now = new Date();
  return (
    now.getFullYear() === cell.year &&
    now.getMonth() === cell.month &&
    now.getDate() === cell.day
  );
}

function updateTimestamp(y: number, m: number, day: number, h: number, min: number, s: number) {
  const next = new Date(y, m, day, h, min, s, 0);
  emit("update:modelValue", next.getTime());
}

function selectDay(cell: CalendarCell) {
  const d = selectedDate.value;
  updateTimestamp(cell.year, cell.month, cell.day, d.getHours(), d.getMinutes(), d.getSeconds());
}

function prevMonth() {
  if (viewMonth.value === 0) {
    viewMonth.value = 11;
    viewYear.value -= 1;
  } else {
    viewMonth.value -= 1;
  }
}

function nextMonth() {
  if (viewMonth.value === 11) {
    viewMonth.value = 0;
    viewYear.value += 1;
  } else {
    viewMonth.value += 1;
  }
}

function jumpToday() {
  const now = new Date();
  const d = selectedDate.value;
  viewYear.value = now.getFullYear();
  viewMonth.value = now.getMonth();
  updateTimestamp(
    now.getFullYear(),
    now.getMonth(),
    now.getDate(),
    d.getHours(),
    d.getMinutes(),
    d.getSeconds()
  );
}

function stepField(field: "h" | "m" | "s", delta: number) {
  const d = selectedDate.value;
  let h = d.getHours();
  let m = d.getMinutes();
  let s = d.getSeconds();
  if (field === "h") h = (h + delta + 24) % 24;
  if (field === "m") m = (m + delta + 60) % 60;
  if (field === "s") s = (s + delta + 60) % 60;
  updateTimestamp(d.getFullYear(), d.getMonth(), d.getDate(), h, m, s);
}

function commitTimeInput(field: "h" | "m" | "s", raw: string, clampNow: boolean) {
  const cleaned = raw.replace(/[^0-9]/g, "").slice(0, 2);
  if (field === "h") hoursDraft.value = cleaned;
  if (field === "m") minutesDraft.value = cleaned;
  if (field === "s") secondsDraft.value = cleaned;

  if (cleaned === "" && !clampNow) return;

  const max = field === "h" ? 23 : 59;
  const parsed = Math.max(0, Math.min(max, parseInt(cleaned || "0", 10) || 0));
  const d = selectedDate.value;
  const h = field === "h" ? parsed : d.getHours();
  const m = field === "m" ? parsed : d.getMinutes();
  const s = field === "s" ? parsed : d.getSeconds();

  if (clampNow) {
    hoursDraft.value = pad2(h);
    minutesDraft.value = pad2(m);
    secondsDraft.value = pad2(s);
  }
  updateTimestamp(d.getFullYear(), d.getMonth(), d.getDate(), h, m, s);
}

function handleClickOutside(event: MouseEvent) {
  if (!open.value) return;
  if (rootRef.value && !rootRef.value.contains(event.target as Node)) {
    open.value = false;
  }
}

onMounted(() => window.addEventListener("mousedown", handleClickOutside));
onBeforeUnmount(() => window.removeEventListener("mousedown", handleClickOutside));
</script>

<template>
  <div ref="rootRef" class="relative w-full">
    <!-- Trigger Row -->
    <button
      type="button"
      @click="open = !open"
      class="aether-input w-full px-4 py-2.5 flex items-center justify-between gap-3 text-left cursor-pointer hover:border-[var(--aether-rule-strong)] transition-colors"
    >
      <div class="flex items-center gap-3 min-w-0">
        <Calendar class="w-4 h-4 text-[var(--aether-text-secondary)] shrink-0" :stroke-width="1.5" />
        <span class="font-mono-tech text-sm text-[var(--aether-text-primary)] tracking-wide truncate">
          {{ formattedSummary }}
        </span>
      </div>
      <Clock class="w-4 h-4 text-[var(--aether-text-muted)] shrink-0" :stroke-width="1.5" />
    </button>

    <!-- Matte Aether Editorial Calendar & 24h Time Popover -->
    <Transition name="popover-fade">
      <div
        v-if="open"
        class="aether-popover mt-2 p-4 grid grid-cols-1 sm:grid-cols-[1fr_220px] gap-5 z-40"
      >
        <!-- Left: Month Calendar Grid -->
        <div class="flex flex-col gap-3">
          <div class="flex items-center justify-between gap-2">
            <button
              type="button"
              @click="prevMonth"
              class="w-7 h-7 rounded-[4px] aether-control flex items-center justify-center cursor-pointer"
            >
              <ChevronLeft class="w-4 h-4" :stroke-width="1.5" />
            </button>

            <div class="flex items-center gap-2">
              <span class="text-sm font-semibold text-[var(--aether-text-primary)]">
                {{ monthLabels[viewMonth] }} {{ viewYear }}
              </span>
              <button
                type="button"
                @click="jumpToday"
                class="text-[11px] font-mono-tech text-[var(--aether-text-muted)] hover:text-[var(--aether-text-primary)] px-1.5 py-0.5 rounded-[2px] border border-[var(--aether-rule)] cursor-pointer"
              >
                {{ t("zeroHour.pickerToday") }}
              </button>
            </div>

            <button
              type="button"
              @click="nextMonth"
              class="w-7 h-7 rounded-[4px] aether-control flex items-center justify-center cursor-pointer"
            >
              <ChevronRight class="w-4 h-4" :stroke-width="1.5" />
            </button>
          </div>

          <div class="grid grid-cols-7 gap-1 text-center">
            <span
              v-for="wd in weekdayLabels"
              :key="wd"
              class="font-mono-tech text-[10.5px] uppercase text-[var(--aether-text-muted)] py-1"
            >
              {{ wd }}
            </span>

            <button
              v-for="cell in calendarCells"
              :key="cell.key"
              type="button"
              @click="selectDay(cell)"
              class="h-8 rounded-[3px] font-mono-tech text-xs transition-colors cursor-pointer border"
              :class="
                isSelected(cell)
                  ? 'bg-[var(--aether-text-primary)] text-[var(--aether-bg)] border-transparent font-bold'
                  : isToday(cell)
                    ? 'bg-[var(--aether-surface-2)] text-[var(--aether-text-primary)] border-[var(--aether-rule-strong)]'
                    : cell.inMonth
                      ? 'bg-transparent text-[var(--aether-text-primary)] border-transparent hover:bg-[var(--aether-surface-2)]'
                      : 'bg-transparent text-[var(--aether-text-muted)]/55 border-transparent hover:bg-[var(--aether-surface-2)]'
              "
            >
              {{ cell.day }}
            </button>
          </div>
        </div>

        <!-- Right: 24h Precision Time Controls (HH:MM:SS) -->
        <div class="sm:border-l sm:border-[var(--aether-rule)] sm:pl-5 flex flex-col justify-between gap-4">
          <div class="flex flex-col gap-3">
            <span class="aether-kicker">{{ t("zeroHour.pickerTime") }}</span>

            <div class="grid grid-cols-3 gap-2">
              <!-- Hours -->
              <div class="flex flex-col items-center gap-1.5">
                <span class="font-mono-tech text-[10.5px] text-[var(--aether-text-muted)]">
                  {{ t("zeroHour.pickerHours") }}
                </span>
                <button
                  type="button"
                  @click="stepField('h', 1)"
                  class="w-full h-7 rounded-[3px] aether-control flex items-center justify-center cursor-pointer"
                >
                  <Plus class="w-3.5 h-3.5" :stroke-width="1.5" />
                </button>
                <input
                  :value="hoursDraft"
                  type="text"
                  inputmode="numeric"
                  maxlength="2"
                  @input="(e) => commitTimeInput('h', (e.target as HTMLInputElement).value, false)"
                  @blur="(e) => commitTimeInput('h', (e.target as HTMLInputElement).value, true)"
                  class="aether-input w-full py-2 text-center font-mono-tech text-base font-semibold"
                />
                <button
                  type="button"
                  @click="stepField('h', -1)"
                  class="w-full h-7 rounded-[3px] aether-control flex items-center justify-center cursor-pointer"
                >
                  <Minus class="w-3.5 h-3.5" :stroke-width="1.5" />
                </button>
              </div>

              <!-- Minutes -->
              <div class="flex flex-col items-center gap-1.5">
                <span class="font-mono-tech text-[10.5px] text-[var(--aether-text-muted)]">
                  {{ t("zeroHour.pickerMinutes") }}
                </span>
                <button
                  type="button"
                  @click="stepField('m', 1)"
                  class="w-full h-7 rounded-[3px] aether-control flex items-center justify-center cursor-pointer"
                >
                  <Plus class="w-3.5 h-3.5" :stroke-width="1.5" />
                </button>
                <input
                  :value="minutesDraft"
                  type="text"
                  inputmode="numeric"
                  maxlength="2"
                  @input="(e) => commitTimeInput('m', (e.target as HTMLInputElement).value, false)"
                  @blur="(e) => commitTimeInput('m', (e.target as HTMLInputElement).value, true)"
                  class="aether-input w-full py-2 text-center font-mono-tech text-base font-semibold"
                />
                <button
                  type="button"
                  @click="stepField('m', -1)"
                  class="w-full h-7 rounded-[3px] aether-control flex items-center justify-center cursor-pointer"
                >
                  <Minus class="w-3.5 h-3.5" :stroke-width="1.5" />
                </button>
              </div>

              <!-- Seconds -->
              <div class="flex flex-col items-center gap-1.5">
                <span class="font-mono-tech text-[10.5px] text-[var(--aether-text-muted)]">
                  {{ t("zeroHour.pickerSeconds") }}
                </span>
                <button
                  type="button"
                  @click="stepField('s', 1)"
                  class="w-full h-7 rounded-[3px] aether-control flex items-center justify-center cursor-pointer"
                >
                  <Plus class="w-3.5 h-3.5" :stroke-width="1.5" />
                </button>
                <input
                  :value="secondsDraft"
                  type="text"
                  inputmode="numeric"
                  maxlength="2"
                  @input="(e) => commitTimeInput('s', (e.target as HTMLInputElement).value, false)"
                  @blur="(e) => commitTimeInput('s', (e.target as HTMLInputElement).value, true)"
                  class="aether-input w-full py-2 text-center font-mono-tech text-base font-semibold"
                />
                <button
                  type="button"
                  @click="stepField('s', -1)"
                  class="w-full h-7 rounded-[3px] aether-control flex items-center justify-center cursor-pointer"
                >
                  <Minus class="w-3.5 h-3.5" :stroke-width="1.5" />
                </button>
              </div>
            </div>
          </div>

          <button
            type="button"
            @click="open = false"
            class="w-full py-2 rounded-[4px] bg-[var(--aether-text-primary)] text-[var(--aether-bg)] text-xs font-semibold cursor-pointer hover:opacity-90 transition"
          >
            OK
          </button>
        </div>
      </div>
    </Transition>
  </div>
</template>
