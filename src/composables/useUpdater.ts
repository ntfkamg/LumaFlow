import { ref } from "vue";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";

const updateAvailable = ref(false);
const latestVersion = ref<string | null>(null);
const releaseNotes = ref("");
const releaseDate = ref<string | null>(null);
const isChecking = ref(false);
const isDownloading = ref(false);
const downloadProgress = ref(0);
const error = ref<string | null>(null);
const updaterModalOpen = ref(false);

let pendingUpdate: Update | null = null;
let startupTimer: number | null = null;

export function useUpdater() {
  async function checkForUpdates(options: { silent?: boolean } = {}) {
    if (isChecking.value || isDownloading.value) return;
    isChecking.value = true;
    if (!options.silent) {
      error.value = null;
    }

    try {
      const update = await check();
      if (update) {
        if (pendingUpdate && pendingUpdate !== update) {
          await pendingUpdate.close().catch(() => {});
        }
        pendingUpdate = update;
        updateAvailable.value = true;
        latestVersion.value = update.version;
        releaseNotes.value = update.body?.trim() || "Automatické sestavení pro Windows.";
        releaseDate.value = update.date ?? null;
        error.value = null;
      } else {
        updateAvailable.value = false;
        latestVersion.value = null;
        releaseNotes.value = "";
        releaseDate.value = null;
      }
    } catch (err) {
      // Never block or spam users when offline or while signing pubkey isn't configured yet
      console.debug("[LumaFlow Updater] Update check skipped/failed:", err);
      if (!options.silent) {
        error.value = `Kontrola aktualizace se nezdařila: ${String(err)}`;
      }
    } finally {
      isChecking.value = false;
    }
  }

  function scheduleStartupCheck(delayMs = 3000) {
    if (startupTimer !== null) {
      window.clearTimeout(startupTimer);
    }
    startupTimer = window.setTimeout(() => {
      startupTimer = null;
      void checkForUpdates({ silent: true });
    }, delayMs);
  }

  async function downloadAndInstall() {
    if (!pendingUpdate || isDownloading.value) return;
    isDownloading.value = true;
    downloadProgress.value = 0;
    error.value = null;

    let totalBytes = 0;
    let downloadedBytes = 0;

    try {
      await pendingUpdate.downloadAndInstall((event) => {
        switch (event.event) {
          case "Started":
            totalBytes = event.data.contentLength ?? 0;
            downloadedBytes = 0;
            downloadProgress.value = 2;
            break;
          case "Progress":
            downloadedBytes += event.data.chunkLength;
            if (totalBytes > 0) {
              downloadProgress.value = Math.min(
                99,
                Math.round((downloadedBytes / totalBytes) * 100)
              );
            } else {
              downloadProgress.value = Math.min(95, downloadProgress.value + 5);
            }
            break;
          case "Finished":
            downloadProgress.value = 100;
            break;
        }
      });

      await relaunch();
    } catch (err) {
      console.error("[LumaFlow Updater] Download/install failed:", err);
      error.value = `Aktualizace selhala (ověřte podpis nebo připojení): ${String(err)}`;
      isDownloading.value = false;
    }
  }

  function openUpdaterModal() {
    updaterModalOpen.value = true;
  }

  function closeUpdaterModal() {
    if (!isDownloading.value) {
      updaterModalOpen.value = false;
    }
  }

  function disposeUpdater() {
    if (startupTimer !== null) {
      window.clearTimeout(startupTimer);
      startupTimer = null;
    }
  }

  return {
    updateAvailable,
    latestVersion,
    releaseNotes,
    releaseDate,
    isChecking,
    isDownloading,
    downloadProgress,
    error,
    updaterModalOpen,
    checkForUpdates,
    scheduleStartupCheck,
    downloadAndInstall,
    openUpdaterModal,
    closeUpdaterModal,
    disposeUpdater,
  };
}
