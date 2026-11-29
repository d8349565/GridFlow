import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  chmodSync, closeSync, copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync,
  openSync, readFileSync, readdirSync, readSync, writeFileSync,
} from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const packageSource = join(root, "fnos/package");
const manifest = readFileSync(join(packageSource, "manifest"), "utf8");
const version = /^version=(\d+\.\d+\.\d+)$/m.exec(manifest)?.[1];
if (!version) throw new Error("飞牛 manifest 缺少有效的版本号");
const platforms = {
  x86: { target: "x86_64-unknown-linux-gnu", filename: "x86_64", duck: "amd64", machine: 62, sha256: "b845005f5132a7d8180057c35e14a7626632258782f871a90861b19c1c03841b" },
  arm: { target: "aarch64-unknown-linux-gnu", filename: "arm64", duck: "arm64", machine: 183, sha256: "b72ed9f05003f5e9d2015f7ceada6416b377d9dd33169cdde3c9e33897856eee" },
};
const [platform = process.arch === "arm64" ? "arm" : "x86", option] = process.argv.slice(2);
const arch = Object.hasOwn(platforms, platform) ? platforms[platform] : null;
if (!arch || (option && !["--stage", "--signed"].includes(option))) {
  throw new Error("用法：npm run package:fnos -- [x86|arm] [--stage|--signed]");
}
if (process.platform !== "linux" && option !== "--stage") {
  throw new Error("请在 Linux 中运行 fnpack 打包。跨平台构建可使用 --stage 准备目录。");
}

function run(executable, args, options = {}) {
  execFileSync(executable, args, { cwd: root, stdio: "inherit", ...options });
}

function checkElf(path) {
  const header = Buffer.alloc(20);
  const fd = openSync(path, "r");
  try { readSync(fd, header); } finally { closeSync(fd); }
  if (header.readUInt32BE(0) !== 0x7f454c46 || header[4] !== 2 || header[5] !== 1 || header.readUInt16LE(18) !== arch.machine) {
    throw new Error(`需要 ${arch.filename} Linux ELF 文件：${path}`);
  }
}

function icon(size) {
  const file = readFileSync(join(root, "src-tauri/icons/icon.ico"));
  for (let index = 0; index < file.readUInt16LE(4); index++) {
    const entry = 6 + index * 16;
    if ((file[entry] || 256) !== size || (file[entry + 1] || 256) !== size) continue;
    const start = file.readUInt32LE(entry + 12);
    const png = file.subarray(start, start + file.readUInt32LE(entry + 8));
    if (png.readUInt32BE(0) === 0x89504e47) return png;
  }
  throw new Error(`应用图标缺少 ${size}×${size} PNG`);
}

const cache = join(root, ".cache");
mkdirSync(cache, { recursive: true });
const stage = mkdtempSync(join(cache, `fnos-${platform}-`));
const pkg = join(stage, "gridflow");
const duckDir = process.env.DUCKDB_LIB_DIR ? resolve(process.env.DUCKDB_LIB_DIR) : join(root, `.tools/fnos/duckdb-${arch.duck}`);
const duckLib = join(duckDir, "libduckdb.so");
if (!existsSync(duckLib) && !process.env.DUCKDB_LIB_DIR && process.platform === "linux") {
  mkdirSync(duckDir, { recursive: true });
  const tar = join(stage, "duckdb.zip");
  run("curl", ["-fSL", "--retry", "2", "-o", tar, `https://github.com/duckdb/duckdb/releases/download/v1.5.6/libduckdb-linux-${arch.duck}.zip`]);
  if (createHash("sha256").update(readFileSync(tar)).digest("hex") !== arch.sha256) throw new Error("DuckDB 安装文件的 SHA-256 不一致");
  run("unzip", ["-o", tar, "libduckdb.so", "-d", duckDir]);
}
checkElf(duckLib);

let server = process.env.GRIDFLOW_FNOS_SERVER;
if (!server) {
  const targetDir = join(cache, "fnos-rust");
  run("cargo", ["build", "--manifest-path", "src-tauri/Cargo.toml", "--locked", "--no-default-features", "--features", "fnos", "--bin", "gridflow-fnos", "--target", arch.target, "--release"], {
    env: { ...process.env, CARGO_TARGET_DIR: targetDir, DUCKDB_LIB_DIR: duckDir, DUCKDB_DOWNLOAD_LIB: "0" },
  });
  server = join(targetDir, arch.target, "release/gridflow-fnos");
}
checkElf(resolve(server));
run(process.execPath, [join(root, "node_modules/typescript/bin/tsc"), "--noEmit"]);
run(process.execPath, [join(root, "node_modules/vite/bin/vite.js"), "build", "--mode", "fnos"]);

cpSync(packageSource, pkg, { recursive: true });
for (const folder of ["wizard", "app/server", "app/lib", "app/ui/images"]) mkdirSync(join(pkg, folder), { recursive: true });
// fnpack requires every lifecycle entry even when the package has no setup work for it.
for (const phase of ["install", "upgrade", "uninstall", "config"]) {
  for (const hook of ["init", "callback"]) {
    writeFileSync(join(pkg, `cmd/${phase}_${hook}`), "#!/bin/sh\nexit 0\n", { mode: 0o755 });
  }
}
writeFileSync(join(pkg, "manifest"), manifest.replace(/^platform=.*$/m, `platform=${platform}`));
copyFileSync(resolve(server), join(pkg, "app/server/gridflow-fnos"));
copyFileSync(duckLib, join(pkg, "app/lib/libduckdb.so"));
cpSync(join(cache, "fnos-web"), join(pkg, "app/web"), { recursive: true });
copyFileSync(join(root, "LICENSE"), join(pkg, "app/LICENSE"));
copyFileSync(join(root, "THIRD_PARTY_NOTICES.md"), join(pkg, "app/THIRD_PARTY_NOTICES.md"));
copyFileSync(join(root, "docs/licenses/DuckDB-LICENSE.txt"), join(pkg, "app/lib/DuckDB-LICENSE.txt"));
for (const [size, top] of [[64, "ICON.PNG"], [256, "ICON_256.PNG"]]) {
  const png = icon(size);
  writeFileSync(join(pkg, top), png);
  writeFileSync(join(pkg, `app/ui/images/icon_${size}.png`), png);
}
const cmdDir = join(pkg, "cmd");
const binary = join(pkg, "app/server/gridflow-fnos");
chmodSync(pkg, 0o755);
for (const entry of readdirSync(pkg, { recursive: true, withFileTypes: true })) {
  const path = join(entry.parentPath, entry.name);
  const executable = entry.isDirectory() || entry.parentPath === cmdDir || path === binary;
  chmodSync(path, executable ? 0o755 : 0o644);
}

if (option === "--stage") {
  console.log(pkg);
} else {
  const fnpack = process.env.FNPACK_BIN ? resolve(process.env.FNPACK_BIN) : "fnpack";
  run(fnpack, ["build", "--directory", pkg, ...(option === "--signed" ? [] : ["--nosign"])], { cwd: stage });
  const destination = join(root, `release/fnos/GridFlow-v${version}-fnos-${arch.filename}.fpk`);
  mkdirSync(dirname(destination), { recursive: true });
  copyFileSync(join(stage, "gridflow.fpk"), destination);
  console.log(destination);
}
