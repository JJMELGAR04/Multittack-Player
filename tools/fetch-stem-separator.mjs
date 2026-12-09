#!/usr/bin/env node
// Prepares the stem separator's resources in
// apps/desktop/src-tauri/resources/stems/ (big binaries, never committed):
//
//   onnxruntime.dll / libonnxruntime.dylib   ONNX Runtime 1.31.1 (Microsoft, MIT), official release
//   msvcp140*.dll, vcruntime140*.dll        Microsoft C++ runtime (Windows; free redistributable,
//                                            copied from the Visual Studio Build Tools already
//                                            needed to compile the app)
//   htdemucs_ft_drums.onnx, htdemucs_6s.onnx Demucs v4 models (Meta, MIT)
//
// The models come from the project's GitHub release `stem-models-v1` when it
// exists (checked by SHA-256); otherwise they are exported from Meta's
// weights with Python: tools/stems/export_models.py.
//
// Usage: node tools/fetch-stem-separator.mjs
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const dest = join(root, "apps", "desktop", "src-tauri", "resources", "stems");
const isWin = process.platform === "win32";
const isMac = process.platform === "darwin";
const ORT_VERSION = "1.31.1";
const MODELS_RELEASE = "https://github.com/JJMELGAR04/Multittack-Player/releases/download/stem-models-v1";
const MODELS = {
  "htdemucs_ft_drums.onnx": "9e953b683e8b1e5786c4e02a184051bcb2d6fea1eccd223be0ccd4bd37899078",
  "htdemucs_6s.onnx": "dfd9d9b03eed717f68a436ef42bc9ad2449662d547dd11a922a6f48e40abb514",
};

mkdirSync(dest, { recursive: true });
const sha256 = (file) => createHash("sha256").update(readFileSync(file)).digest("hex");

async function download(url, file) {
  console.log(`Descargando ${url} ...`);
  const res = await fetch(url, { redirect: "follow" });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  writeFileSync(file, Buffer.from(await res.arrayBuffer()));
}

// 1. ONNX Runtime (official Microsoft build).
const ortLib = isWin ? "onnxruntime.dll" : isMac ? "libonnxruntime.dylib" : "libonnxruntime.so";
if (!existsSync(join(dest, ortLib))) {
  const asset = isWin ? `onnxruntime-win-x64-${ORT_VERSION}.zip` : isMac ? `onnxruntime-osx-arm64-${ORT_VERSION}.tgz` : `onnxruntime-linux-x64-${ORT_VERSION}.tgz`;
  const work = join(tmpdir(), `lp-ort-${process.pid}`);
  mkdirSync(work, { recursive: true });
  const archive = join(work, asset);
  await download(`https://github.com/microsoft/onnxruntime/releases/download/v${ORT_VERSION}/${asset}`, archive);
  // bsdtar (Windows 10+, macOS) extracts both zip and tgz.
  const r = spawnSync("tar", ["-xf", archive, "-C", work], { stdio: "inherit" });
  if (r.status !== 0) throw new Error("no se pudo descomprimir ONNX Runtime");
  const lib = join(work, asset.replace(/\.(zip|tgz)$/, ""), "lib");
  const file = isWin ? "onnxruntime.dll" : readdirSync(lib).find((f) => f.startsWith("libonnxruntime") && !statSync(join(lib, f)).isSymbolicLink() && /\.(dylib|so)/.test(f));
  copyFileSync(join(lib, file), join(dest, ortLib));
  copyFileSync(join(lib, "..", "LICENSE"), join(dest, "ONNXRUNTIME_LICENSE.txt"));
  rmSync(work, { recursive: true, force: true });
  console.log(`ONNX Runtime ${ORT_VERSION} listo.`);
}

// 2. Microsoft C++ runtime next to onnxruntime.dll (a fresh Windows may not have it).
if (isWin) {
  const want = ["msvcp140.dll", "msvcp140_1.dll", "vcruntime140.dll", "vcruntime140_1.dll"];
  if (want.some((f) => !existsSync(join(dest, f)))) {
    const roots = ["C:\\Program Files (x86)\\Microsoft Visual Studio", "C:\\Program Files\\Microsoft Visual Studio"];
    let crt = null;
    for (const r of roots) {
      if (!existsSync(r)) continue;
      for (const year of readdirSync(r))
        for (const edition of existsSync(join(r, year)) ? readdirSync(join(r, year)) : []) {
          const redist = join(r, year, edition, "VC", "Redist", "MSVC");
          if (!existsSync(redist)) continue;
          for (const v of readdirSync(redist).sort().reverse()) {
            const dir = join(redist, v, "x64", "Microsoft.VC143.CRT");
            if (existsSync(join(dir, "vcruntime140.dll"))) crt ??= dir;
          }
        }
    }
    if (!crt) throw new Error("No encontré el runtime de C++ de Visual Studio (VC\\Redist). Instala Visual Studio Build Tools (gratis).");
    for (const f of want) copyFileSync(join(crt, f), join(dest, f));
    console.log(`Runtime de C++ copiado desde ${crt}`);
  }
}

// 3. Models.
const missing = Object.keys(MODELS).filter((f) => !existsSync(join(dest, f)));
for (const f of missing) {
  try {
    await download(`${MODELS_RELEASE}/${f}`, join(dest, f));
    if (sha256(join(dest, f)) !== MODELS[f]) {
      rmSync(join(dest, f));
      throw new Error("el archivo descargado no coincide (SHA-256)");
    }
  } catch (e) {
    console.warn(`No se pudo descargar ${f}: ${e.message}`);
  }
}
if (Object.keys(MODELS).some((f) => !existsSync(join(dest, f)))) {
  const py = isWin ? "python" : "python3";
  console.log("\nCreando los modelos con Python (tools/stems/export_models.py)...");
  const r = spawnSync(py, [join(root, "tools", "stems", "export_models.py"), dest], { stdio: "inherit" });
  if (r.status !== 0) {
    console.error(
      "\nFaltan los modelos del separador. Instala Python 3.11 y luego:\n" +
        `  ${py} -m pip install -r tools/stems/requirements.txt\n` +
        `  ${py} tools/stems/export_models.py "${dest}"\n` +
        "La app se puede compilar igual; solo «Separar canción» quedará desactivado.",
    );
    process.exit(1);
  }
}
console.log(`\nSeparador listo en ${dest}`);
