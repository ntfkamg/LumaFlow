import { ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type {
  AppConfig,
  DeviceConfig,
  HueEntertainmentArea,
  HuePairingResult,
  HyperXDetectionInfo,
  LightMode,
  RgbColor,
  TrustGxt160DetectionInfo,
} from "../types/lumaflow";
import { useLumaFlowState } from "./useLumaFlowState";

export function useDevices() {
  const { config } = useLumaFlowState();

  const deviceModalOpen = ref(false);
  const editingDevice = ref<DeviceConfig | null>(null);

  function openAddModal() {
    editingDevice.value = null;
    deviceModalOpen.value = true;
  }

  function openEditModal(device: DeviceConfig) {
    editingDevice.value = device;
    deviceModalOpen.value = true;
  }

  function closeDeviceModal() {
    deviceModalOpen.value = false;
    editingDevice.value = null;
  }

  async function saveDevice(device: DeviceConfig) {
    config.value = await invoke<AppConfig>("upsert_device", { device });
    closeDeviceModal();
  }

  async function deleteDevice(deviceId: string) {
    config.value = await invoke<AppConfig>("delete_device", { deviceId });
  }

  async function toggleDeviceEnabled(deviceId: string, enabled: boolean) {
    config.value = await invoke<AppConfig>("set_device_enabled", { deviceId, enabled });
  }

  async function setDeviceMode(deviceId: string, modeOverride: LightMode | null) {
    config.value = await invoke<AppConfig>("set_device_mode", { deviceId, modeOverride });
  }

  async function setDeviceBrightness(deviceId: string, brightness: number) {
    config.value = await invoke<AppConfig>("set_device_brightness", { deviceId, brightness });
  }

  async function setDeviceStaticColor(
    deviceId: string,
    color: RgbColor,
    useAlbumColor: boolean
  ) {
    config.value = await invoke<AppConfig>("set_device_static_color", {
      deviceId,
      color,
      useAlbumColor,
    });
  }

  async function pairHueBridge(bridgeIp: string): Promise<HuePairingResult> {
    return invoke<HuePairingResult>("pair_hue_bridge", { bridgeIp: bridgeIp.trim() });
  }

  async function listHueEntertainmentAreas(
    bridgeIp: string,
    username: string
  ): Promise<HueEntertainmentArea[]> {
    return invoke<HueEntertainmentArea[]>("list_hue_entertainment_areas", {
      bridgeIp: bridgeIp.trim(),
      username: username.trim(),
    });
  }

  async function testHomeAssistant(
    haUrl: string,
    accessToken: string,
    entityId: string
  ): Promise<string> {
    return invoke<string>("test_ha_connection", {
      haUrl: haUrl.trim(),
      accessToken: accessToken.trim(),
      entityId: entityId.trim(),
    });
  }

  async function detectHyperXKeyboard(): Promise<HyperXDetectionInfo> {
    return invoke<HyperXDetectionInfo>("detect_hyperx_keyboard");
  }

  async function detectTrustGxt160(): Promise<TrustGxt160DetectionInfo> {
    return invoke<TrustGxt160DetectionInfo>("detect_trust_gxt160");
  }

  return {
    deviceModalOpen,
    editingDevice,
    openAddModal,
    openEditModal,
    closeDeviceModal,
    saveDevice,
    deleteDevice,
    toggleDeviceEnabled,
    setDeviceMode,
    setDeviceBrightness,
    setDeviceStaticColor,
    pairHueBridge,
    listHueEntertainmentAreas,
    testHomeAssistant,
    detectHyperXKeyboard,
    detectTrustGxt160,
  };
}
