import { afterAll, expect, test } from "bun:test"
import { spawnSync } from "node:child_process"
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"

const LAUNCHER = join(import.meta.dirname, "..", "bin", "theway.js")
const TMP = mkdtempSync(join(tmpdir(), "theway-launcher-"))
afterAll(() => rmSync(TMP, { recursive: true, force: true }))

/** The libc of a Linux test machine, as the launcher reads it from `ldd --version`. */
const LIBC = (() => {
  const r = spawnSync("ldd", ["--version"], { encoding: "utf-8" })
  return `${r.stdout ?? ""}${r.stderr ?? ""}`.includes("musl") ? "musl" : "gnu"
})()

/** The release target of the test machine, as the launcher maps it. */
const TARGET = (
  {
    "darwin-arm64": "aarch64-apple-darwin",
    "darwin-x64": "x86_64-apple-darwin",
    "linux-x64": `x86_64-unknown-linux-${LIBC}`,
    "linux-arm64": `aarch64-unknown-linux-${LIBC}`,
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

/** The absolute path of `node`, so that a launcher runs with a `PATH` that has no `ldd`. */
const NODE = (spawnSync("/bin/sh", ["-c", "command -v node"], { encoding: "utf-8" }).stdout ?? "").trim()

/** Stub `ldd`s as musl and glibc ship them; musl's `ldd --version` writes to stderr and exits 1. */
const LDD = {
  musl: 'echo "musl libc (x86_64)" >&2\nexit 1',
  glibc: 'echo "ldd (GNU libc) 2.17"',
}

/** A copy of the npm package under `root` whose glibc and musl binaries of `arch` each print their own target. */
function linuxPkg(root: string, arch: string): string {
  for (const target of [`${arch}-unknown-linux-gnu`, `${arch}-unknown-linux-musl`]) {
    mkdirSync(join(root, "bin", target), { recursive: true })
    writeFileSync(join(root, "bin", target, "theway"), `#!/bin/sh\necho ${target}\n`, { mode: 0o755 })
  }
  writeFileSync(join(root, "package.json"), '{ "type": "module" }\n')
  copyFileSync(LAUNCHER, join(root, "bin", "theway.js"))
  return join(root, "bin", "theway.js")
}

/** Runs a launcher as `platform`, with `PATH` holding only a stub `ldd` of `body`, or nothing when undefined. */
function launchWithLdd(launcher: string, platform: string, body: string | undefined) {
  const path = mkdtempSync(join(TMP, "path-"))
  if (body !== undefined) writeFileSync(join(path, "ldd"), `#!/bin/sh\n${body}\n`, { mode: 0o755 })
  return spawnSync(NODE, [launcher], {
    encoding: "utf-8",
    env: { PATH: path, THEWAY_LAUNCHER_PLATFORM: platform },
  })
}

for (const [platform, arch] of [
  ["linux-x64", "x86_64"],
  ["linux-arm64", "aarch64"],
]) {
  unix(`${platform} runs the musl binary when ldd says musl, the glibc one otherwise and with no ldd`, () => {
    const launcher = linuxPkg(join(TMP, platform), arch)
    const runs = Object.fromEntries(
      (["musl", "glibc", "none"] as const).map((ldd) => {
        const r = launchWithLdd(launcher, platform, ldd === "none" ? undefined : LDD[ldd])
        return [ldd, [r.status, r.stdout, r.stderr]]
      }),
    )
    expect(runs).toEqual({
      musl: [0, `${arch}-unknown-linux-musl\n`, ""],
      glibc: [0, `${arch}-unknown-linux-gnu\n`, ""],
      none: [0, `${arch}-unknown-linux-gnu\n`, ""],
    })
  })
}
