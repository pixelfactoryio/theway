#!/usr/bin/env node
/**
 * The npm entry point of theway: runs the release binary of this machine, shipped beside this file in
 * `bin/<target>/`, and tells it through `THEWAY_CHANNEL` whether it runs under npx or from an npm install.
 */
import { spawnSync } from "node:child_process"
import { realpathSync } from "node:fs"
import { constants } from "node:os"
import { dirname, join } from "node:path"
import process from "node:process"
import { fileURLToPath } from "node:url"

/** The release target of each `<platform>-<arch>` of Node. */
const TARGETS = {
  "darwin-arm64": "aarch64-apple-darwin",
  "darwin-x64": "x86_64-apple-darwin",
  "linux-x64": "x86_64-unknown-linux-musl",
  "linux-arm64": "aarch64-unknown-linux-musl",
  "win32-x64": "x86_64-pc-windows-msvc",
  "win32-arm64": "aarch64-pc-windows-msvc",
}

/** Writes `theway: <message>` to stderr and sets the exit code to 1. */
function fail(message) {
  process.stderr.write(`theway: ${message}\n`)
  process.exitCode = 1
}

function main() {
  const platform = process.env.THEWAY_LAUNCHER_PLATFORM ?? `${process.platform}-${process.arch}`
  const target = Object.hasOwn(TARGETS, platform) ? TARGETS[platform] : undefined
  if (!target) return fail(`no binary for ${platform}`)

  const self = realpathSync(fileURLToPath(import.meta.url))
  // npx runs a package from `<npm cache>/_npx/<hash>/node_modules/<package>`.
  const channel = self.split(/[\\/]/).includes("_npx") ? "npx" : "npm"
  const binary = join(dirname(self), target, target.includes("windows") ? "theway.exe" : "theway")

  const env = { ...process.env, THEWAY_CHANNEL: channel }
  const result = spawnSync(binary, process.argv.slice(2), { stdio: "inherit", shell: false, env })
  if (result.error) return fail(result.error.message)
  process.exitCode = result.signal ? 128 + (constants.signals[result.signal] ?? 0) : (result.status ?? 1)
}

main()
