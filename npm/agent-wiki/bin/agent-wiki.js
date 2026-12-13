#!/usr/bin/env node
"use strict";

const { spawnSync } = require("node:child_process");

const PLATFORMS = {
  "darwin-arm64": "@chenqinggang/agent-wiki-darwin-arm64",
  "darwin-x64": "@chenqinggang/agent-wiki-darwin-x64",
  "linux-x64": "@chenqinggang/agent-wiki-linux-x64",
  "linux-arm64": "@chenqinggang/agent-wiki-linux-arm64",
  "win32-x64": "@chenqinggang/agent-wiki-win32-x64",
};

const key = `${process.platform}-${process.arch}`;
const pkg = PLATFORMS[key];

if (!pkg) {
  console.error(`Unsupported platform: ${key}`);
  process.exit(1);
}

const binName = process.platform === "win32" ? "agent-wiki.exe" : "agent-wiki";
let binPath;
try {
  binPath = require.resolve(`${pkg}/bin/${binName}`);
} catch {
  console.error(
    `Missing platform binary package ${pkg}. Try reinstalling without --omit=optional.`
  );
  process.exit(1);
}

const result = spawnSync(binPath, process.argv.slice(2), {
  stdio: "inherit",
});

if (result.error) {
  console.error(result.error.message);
  process.exit(1);
}
if (result.signal) {
  process.kill(process.pid, result.signal);
}
process.exit(result.status ?? 0);
