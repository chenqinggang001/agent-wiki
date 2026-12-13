#!/usr/bin/env node
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

const TARGETS = [
  { key: "darwin-arm64", os: "darwin", cpu: "arm64", bin: "agent-wiki" },
  { key: "darwin-x64", os: "darwin", cpu: "x64", bin: "agent-wiki" },
  { key: "linux-x64", os: "linux", cpu: "x64", bin: "agent-wiki" },
  { key: "linux-arm64", os: "linux", cpu: "arm64", bin: "agent-wiki" },
  { key: "win32-x64", os: "win32", cpu: "x64", bin: "agent-wiki.exe" },
];

function parseArgs(argv) {
  const opts = { version: "", artifacts: "", out: path.join(REPO_ROOT, "dist-npm") };
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--version") opts.version = argv[++i] || "";
    else if (argv[i] === "--artifacts") opts.artifacts = argv[++i] || "";
    else if (argv[i] === "--out") opts.out = path.resolve(argv[++i] || opts.out);
  }
  opts.version = opts.version.replace(/^v/, "").trim();
  if (!opts.version) throw new Error("--version is required");
  if (!opts.artifacts) throw new Error("--artifacts is required");
  return opts;
}

function main() {
  const opts = parseArgs(process.argv.slice(2));
  const artifactsDir = path.resolve(opts.artifacts);
  const outDir = opts.out;

  fs.rmSync(outDir, { recursive: true, force: true });
  fs.mkdirSync(outDir, { recursive: true });

  const mainSrc = path.join(REPO_ROOT, "npm", "agent-wiki");
  const mainPkg = JSON.parse(fs.readFileSync(path.join(mainSrc, "package.json"), "utf8"));
  mainPkg.version = opts.version;
  mainPkg.optionalDependencies = {};

  const builtTargets = [];

  for (const t of TARGETS) {
    const srcBin = path.join(artifactsDir, `agent-wiki-${t.key}`, t.bin);
    if (!fs.existsSync(srcBin)) {
      throw new Error(`Missing built binary: ${srcBin}`);
    }

    const pkgName = `@chenqinggang/agent-wiki-${t.key}`;
    const pkgDir = path.join(outDir, `agent-wiki-${t.key}`);
    const binDir = path.join(pkgDir, "bin");
    fs.mkdirSync(binDir, { recursive: true });

    const destBin = path.join(binDir, t.bin);
    fs.copyFileSync(srcBin, destBin);
    if (t.os !== "win32") {
      fs.chmodSync(destBin, 0o755);
    }

    const subPkg = {
      name: pkgName,
      version: opts.version,
      description: `Prebuilt ${t.key} binary for @chenqinggang/agent-wiki`,
      license: mainPkg.license,
      repository: mainPkg.repository,
      os: [t.os],
      cpu: [t.cpu],
      files: [`bin/${t.bin}`, "LICENSE"],
      publishConfig: { access: "public" },
    };

    fs.writeFileSync(path.join(pkgDir, "package.json"), JSON.stringify(subPkg, null, 2) + "\n");
    fs.copyFileSync(path.join(REPO_ROOT, "LICENSE"), path.join(pkgDir, "LICENSE"));

    mainPkg.optionalDependencies[pkgName] = opts.version;
    builtTargets.push(pkgDir);
  }

  const mainOut = path.join(outDir, "agent-wiki");
  fs.mkdirSync(path.join(mainOut, "bin"), { recursive: true });
  fs.writeFileSync(path.join(mainOut, "package.json"), JSON.stringify(mainPkg, null, 2) + "\n");
  const mainBinDest = path.join(mainOut, "bin", "agent-wiki.js");
  fs.copyFileSync(path.join(mainSrc, "bin", "agent-wiki.js"), mainBinDest);
  fs.chmodSync(mainBinDest, 0o755);
  fs.copyFileSync(path.join(REPO_ROOT, "README.md"), path.join(mainOut, "README.md"));
  fs.copyFileSync(path.join(REPO_ROOT, "LICENSE"), path.join(mainOut, "LICENSE"));

  console.log(`Prepared ${builtTargets.length} platform packages + @chenqinggang/agent-wiki@${opts.version} in ${outDir}`);
}

main();
