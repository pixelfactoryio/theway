import { afterAll, expect, test } from "bun:test"
import { spawnSync } from "node:child_process"
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"

const LAUNCHER = join(import.meta.dirname, "..", "bin", "theway.js")
const TMP = mkdtempSync(join(tmpdir(), "theway-launcher-"))
afterAll(() => rmSync(TMP, { recursive: true, force: true }))

/** The release target of the test machine, as the launcher maps it. */
const TARGET = (
  {
    "darwin-arm64": "aarch64-apple-darwin",
    "darwin-x64": "x86_64-apple-darwin",
    "linux-x64": "x86_64-unknown-linux-musl",
    "linux-arm64": "aarch64-unknown-linux-musl",
  } as Record<string, string>
)[`${process.platform}-${process.arch}`]

/**
 * A copy of the npm package under `root`: the launcher, and a stub binary that prints its arguments and
 * `THEWAY_CHANNEL`, then exits with the code of its first argument, or is killed by SIGTERM when it is `term`.
 */
function pkg(root: string): string {
  mkdirSync(join(root, "bin", TARGET), { recursive: true })
  writeFileSync(join(root, "package.json"), '{ "type": "module" }\n')
  copyFileSync(LAUNCHER, join(root, "bin", "theway.js"))
  writeFileSync(
    join(root, "bin", TARGET, "theway"),
    '#!/bin/sh\necho "args: $*"\necho "channel: $THEWAY_CHANNEL"\n[ "$1" = term ] && kill -TERM $$\nexit "$1"\n',
    { mode: 0o755 },
  )
  return join(root, "bin", "theway.js")
}

/** Runs a launcher with `node`, the runtime npm users have. */
const launch = (launcher: string, args: string[], env: Record<string, string> = {}) =>
  spawnSync("node", [launcher, ...args], { encoding: "utf-8", env: { ...process.env, ...env } })

// spawnSync with `shell: false` cannot run the stub script on Windows.
const unix = test.skipIf(process.platform === "win32")

const installed = process.platform === "win32" ? "" : pkg(join(TMP, "lib", "node_modules", "@pixelfactoryio", "theway"))

unix("arguments pass through and the binary's exit code is kept", () => {
  const ok = launch(installed, ["0", "install", "--home", "/x"])
  expect([ok.status, ok.stdout, ok.stderr]).toEqual([0, "args: 0 install --home /x\nchannel: npm\n", ""])
  const failed = launch(installed, ["3"])
  expect([failed.status, failed.stdout]).toEqual([3, "args: 3\nchannel: npm\n"])
})

unix("a binary killed by a signal exits with 128 plus the signal number", () => {
  expect(launch(installed, ["term"]).status).toBe(128 + 15)
})

unix("THEWAY_CHANNEL is npx under npx's cache folder", () => {
  const npx = pkg(join(TMP, "_npx", "0123abcd", "node_modules", "@pixelfactoryio", "theway"))
  const r = launch(npx, ["0"])
  expect([r.status, r.stdout]).toEqual([0, "args: 0\nchannel: npx\n"])
})

unix("a platform without a binary is named", () => {
  const r = launch(installed, ["0"], { THEWAY_LAUNCHER_PLATFORM: "aix-ppc64" })
  expect([r.status, r.stdout, r.stderr]).toEqual([1, "", "theway: no binary for aix-ppc64\n"])
})

unix("a binary that cannot start fails with its error", () => {
  const broken = pkg(join(TMP, "broken"))
  rmSync(join(TMP, "broken", "bin", TARGET, "theway"))
  const r = launch(broken, ["0"])
  expect(r.status).toBe(1)
  expect(r.stderr).toMatch(/^theway: .*ENOENT/)
})
