import { readFileSync, writeFileSync, existsSync, readdirSync, statSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = dirname(fileURLToPath(import.meta.url));
const rootDir = resolve(__dirname, "..");

const packageJsonPath = join(rootDir, "package.json");
const tauriConfPath = join(rootDir, "src-tauri", "tauri.conf.json");
const cargoTomlPath = join(rootDir, "src-tauri", "Cargo.toml");
const bundleDir = join(rootDir, "src-tauri", "target", "release", "bundle");

function fail(message, code = 1) {
  console.error(`\n[LumaFlow Release] CHYBA: ${message}`);
  process.exit(code);
}

function readVersion() {
  if (!existsSync(packageJsonPath)) {
    fail(`Soubor ${packageJsonPath} neexistuje.`);
  }
  let pkg;
  try {
    pkg = JSON.parse(readFileSync(packageJsonPath, "utf8"));
  } catch (err) {
    fail(`Nepodařilo se načíst package.json: ${err.message}`);
  }
  const version = typeof pkg.version === "string" ? pkg.version.trim() : "";
  if (!version || !/^\d+\.\d+\.\d+([-.+][0-9A-Za-z.-]+)?$/.test(version)) {
    fail(`Neplatná verze v package.json: "${version}"`);
  }
  return version;
}

function syncTauriConf(version) {
  if (!existsSync(tauriConfPath)) {
    fail(`Soubor ${tauriConfPath} neexistuje.`);
  }
  const raw = readFileSync(tauriConfPath, "utf8");
  const conf = JSON.parse(raw);
  if (conf.version !== version) {
    conf.version = version;
    writeFileSync(tauriConfPath, `${JSON.stringify(conf, null, 2)}\n`, "utf8");
    console.log(`[LumaFlow Release] Synchronizována verze ${version} -> src-tauri/tauri.conf.json`);
  } else {
    console.log(`[LumaFlow Release] src-tauri/tauri.conf.json již má verzi ${version}`);
  }
}

function syncCargoToml(version) {
  if (!existsSync(cargoTomlPath)) {
    fail(`Soubor ${cargoTomlPath} neexistuje.`);
  }
  const original = readFileSync(cargoTomlPath, "utf8");
  const eol = original.includes("\r\n") ? "\r\n" : "\n";
  const lines = original.split(/\r?\n/);

  let inPackageSection = false;
  let replaced = false;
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
      replaced = true;
      break;
    }
  }

  if (!replaced) {
    fail("Nepodařilo se najít pole `version` v sekci [package] v src-tauri/Cargo.toml.");
  }

  if (changed) {
    writeFileSync(cargoTomlPath, lines.join(eol), "utf8");
    console.log(`[LumaFlow Release] Synchronizována verze ${version} -> src-tauri/Cargo.toml`);
  } else {
    console.log(`[LumaFlow Release] src-tauri/Cargo.toml již má verzi ${version}`);
  }
}

function collectInstallers(dir, results = []) {
  if (!existsSync(dir)) return results;
  for (const entry of readdirSync(dir)) {
    const fullPath = join(dir, entry);
    const st = statSync(fullPath);
    if (st.isDirectory()) {
      collectInstallers(fullPath, results);
    } else if (/\.(exe|msi)$/i.test(entry)) {
      results.push({ path: fullPath, sizeBytes: st.size });
    }
  }
  return results;
}

function main() {
  const version = readVersion();
  console.log(`\n=== LumaFlow Release Builder v${version} ===\n`);

  syncTauriConf(version);
  syncCargoToml(version);

  console.log("\n[LumaFlow Release] Spouštím produkční build (s --features onnx)...\n");

  const npmCmd = process.platform === "win32" ? "npm.cmd" : "npm";
  const result = spawnSync(npmCmd, ["run", "tauri", "build", "--", "--features", "onnx"], {
    cwd: rootDir,
    stdio: "inherit",
    shell: process.platform === "win32",
  });

  if (result.error) {
    fail(`Nepodařilo se spustit Tauri build: ${result.error.message}`);
  }
  if (result.status !== 0) {
    fail(`Produkční build selhal s návratovým kódem ${result.status}.`, result.status ?? 1);
  }

  const artifacts = collectInstallers(bundleDir);
  console.log(`\n=== Release v${version} úspěšně dokončen ===`);
  if (artifacts.length === 0) {
    console.warn(`[LumaFlow Release] Upozornění: V ${bundleDir} nebyly nalezeny žádné .exe/.msi soubory.`);
  } else {
    console.log("Vygenerované instalační balíčky:");
    for (const item of artifacts) {
      const sizeMb = (item.sizeBytes / (1024 * 1024)).toFixed(2);
      console.log(`  - v${version} | ${sizeMb} MB | ${item.path}`);
    }
  }
  console.log("");
}

main();
