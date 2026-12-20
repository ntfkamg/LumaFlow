import { readFileSync, writeFileSync, existsSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const __dirname = dirname(fileURLToPath(import.meta.url));
export const rootDir = resolve(__dirname, "..");

const packageJsonPath = join(rootDir, "package.json");
const tauriConfPath = join(rootDir, "src-tauri", "tauri.conf.json");
const cargoTomlPath = join(rootDir, "src-tauri", "Cargo.toml");

export function readPackageVersion() {
  if (!existsSync(packageJsonPath)) {
    throw new Error(`Soubor ${packageJsonPath} neexistuje.`);
  }
  const pkg = JSON.parse(readFileSync(packageJsonPath, "utf8"));
  const version = typeof pkg.version === "string" ? pkg.version.trim() : "";
  if (!version || !/^\d+\.\d+\.\d+([-.+][0-9A-Za-z.-]+)?$/.test(version)) {
    throw new Error(`Neplatná verze v package.json: "${version}"`);
  }
  return version;
}

export function syncTauriConfVersion(version) {
  if (!existsSync(tauriConfPath)) {
    throw new Error(`Soubor ${tauriConfPath} neexistuje.`);
  }
  const conf = JSON.parse(readFileSync(tauriConfPath, "utf8"));
  if (conf.version !== version) {
    conf.version = version;
    writeFileSync(tauriConfPath, `${JSON.stringify(conf, null, 2)}\n`, "utf8");
    console.log(`[LumaFlow Version] Synchronizována verze ${version} -> src-tauri/tauri.conf.json`);
    return true;
  }
  console.log(`[LumaFlow Version] src-tauri/tauri.conf.json již má verzi ${version}`);
  return false;
}

export function syncCargoTomlVersion(version) {
  if (!existsSync(cargoTomlPath)) {
    throw new Error(`Soubor ${cargoTomlPath} neexistuje.`);
  }
  const original = readFileSync(cargoTomlPath, "utf8");
  const eol = original.includes("\r\n") ? "\r\n" : "\n";
  const lines = original.split(/\r?\n/);

  let inPackageSection = false;
  let found = false;
  let changed = false;

  for (let i = 0; i < lines.length; i++) {
    const trimmed = lines[i].trim();
    if (trimmed.startsWith("[")) {
      inPackageSection = trimmed === "[package]";
      continue;
    }
    if (inPackageSection && /^version\s*=\s*"[^"]*"/.test(trimmed)) {
      const nextLine = lines[i].replace(/^(version\s*=\s*)"[^"]*"/, `$1"${version}"`);
      if (nextLine !== lines[i]) {
        lines[i] = nextLine;
        changed = true;
      }
      found = true;
      break;
    }
  }

  if (!found) {
    throw new Error("Nepodařilo se najít pole `version` v sekci [package] v src-tauri/Cargo.toml.");
  }

  if (changed) {
    writeFileSync(cargoTomlPath, lines.join(eol), "utf8");
    console.log(`[LumaFlow Version] Synchronizována verze ${version} -> src-tauri/Cargo.toml`);
  } else {
    console.log(`[LumaFlow Version] src-tauri/Cargo.toml již má verzi ${version}`);
  }
  return changed;
}

export function syncVersions({ stageInGit = false } = {}) {
  const version = readPackageVersion();
  syncTauriConfVersion(version);
  syncCargoTomlVersion(version);

  if (stageInGit) {
    const gitRes = spawnSync(
      "git",
      ["add", "src-tauri/tauri.conf.json", "src-tauri/Cargo.toml"],
      {
        cwd: rootDir,
        stdio: "inherit",
      }
    );
    if (gitRes.error) {
      throw new Error(`Nepodařilo se spustit git add: ${gitRes.error.message}`);
    }
    if (gitRes.status !== 0) {
      throw new Error(`Příkaz git add selhal s kódem ${gitRes.status}.`);
    }
    console.log("[LumaFlow Version] Přidáno do git stage: src-tauri/tauri.conf.json, src-tauri/Cargo.toml");
  }

  return version;
}

const isMainModule =
  process.argv[1] && pathToFileURL(resolve(process.argv[1])).href === import.meta.url;

if (isMainModule) {
  try {
    syncVersions({ stageInGit: true });
  } catch (err) {
    console.error(`\n[LumaFlow Version] CHYBA: ${err.message}`);
    process.exit(1);
  }
}
