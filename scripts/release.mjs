import { existsSync, readdirSync, statSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { join } from "node:path";
import { rootDir, syncVersions } from "./sync-version.mjs";

const bundleDir = join(rootDir, "src-tauri", "target", "release", "bundle");

function fail(message, code = 1) {
  console.error(`\n[LumaFlow Release] CHYBA: ${message}`);
  process.exit(code);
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
  let version;
  try {
    version = syncVersions({ stageInGit: false });
  } catch (err) {
    fail(err.message);
  }

  console.log(`\n=== LumaFlow Release Builder v${version} ===\n`);
  console.log("[LumaFlow Release] Spouštím produkční build (s --features onnx)...\n");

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
