import { afterEach, expect, test } from "bun:test"
import { spawn, spawnSync } from "node:child_process"
import {
  accessSync,
  chmodSync,
  constants,
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  lstatSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from "node:fs"
import { tmpdir } from "node:os"
import { basename, delimiter, dirname, join, parse, resolve } from "node:path"
import { escapeRegExp, put, THEWAY_BIN } from "./helpers"

const REPO = join(import.meta.dirname, "..")
const WINDOWS = process.platform === "win32"
const BASE_PATH = WINDOWS ? "C:\\Windows\\System32" : ["/usr/bin", "/bin"].join(delimiter)
const MARKER = "theway-cli-binary:pixelfactoryio/theway"

type Env = {
  root: string
  home: string
  claude: string
  theway: string
  /** THEWAY_HOME, unset when undefined. */
  thewayHome?: string
  installDir?: string
  path: string
}
const roots: string[] = []

function setup({ defaultHome = false }: { defaultHome?: boolean } = {}): Env {
  const root = mkdtempSync(join(tmpdir(), "theway-test-"))
  roots.push(root)
  const home = join(root, "home")
  mkdirSync(home, { recursive: true })
  const theway = defaultHome ? join(home, ".theway") : join(root, "theway")
  return {
    root,
    home,
    claude: join(root, "claude"),
    theway,
    thewayHome: defaultHome ? undefined : theway,
    path: BASE_PATH,
  }
}

const bin = (env: Env) => join(env.installDir ?? join(env.home, ".local", "bin"), WINDOWS ? "theway.exe" : "theway")

/**
 * An absolute path as install writes it in a permission rule: `/<abs>` on POSIX; on Windows `//<drive>/<rest>`, the
 * drive letter lowercased, its colon dropped and every `\` turned into `/` (`C:\Users\a\theway` is `//c/Users/a/theway`).
 */
const rulePath = (abs: string): string =>
  WINDOWS ? `//${abs.slice(0, 1).toLowerCase()}${abs.slice(2).replaceAll("\\", "/")}` : `/${abs}`

/** The shim a Node-era install wrote beside its copy on Windows. */
const shim = (env: Env) => join(dirname(bin(env)), "theway.cmd")
const pointer = (env: Env) => join(env.home, ".config", "theway", "home")

function vars(env: Env, home = env.home): Record<string, string> {
  return {
    HOME: home,
    // os.homedir() reads USERPROFILE on Windows.
    USERPROFILE: home,
    CLAUDE_CONFIG_DIR: env.claude,
    PATH: env.path,
    ...(env.thewayHome !== undefined ? { THEWAY_HOME: env.thewayHome } : {}),
    ...(env.installDir !== undefined ? { THEWAY_INSTALL_DIR: env.installDir } : {}),
  }
}

function run(env: Env, ...args: string[]) {
  return spawnSync(THEWAY_BIN, args, { encoding: "utf-8", env: vars(env) })
}

/** Runs the installed binary itself, from `env.root`, without THEWAY_HOME. */
function runInstalled(env: Env, ...args: string[]) {
  const rest = vars(env)
  delete rest.THEWAY_HOME
  return spawnSync(bin(env), args, { encoding: "utf-8", env: rest, cwd: env.root })
}

function allow(env: Env): unknown[] {
  return JSON.parse(readFileSync(join(env.claude, "settings.json"), "utf-8")).permissions.allow
}

const mode = (path: string) => statSync(path).mode & 0o777

afterEach(() => {
  for (const r of roots.splice(0)) rmSync(r, { recursive: true, force: true })
})

test("install copies the plugin into CLAUDE_CONFIG_DIR/skills/theway and creates an empty home", () => {
  const env = setup()
  const res = run(env, "install")
  expect(res.status).toBe(0)
  for (const word of ["Initialized", "config.yaml", "standards"]) expect(res.stdout + res.stderr).not.toContain(word)
  expect(existsSync(join(env.claude, "skills", "theway", ".claude-plugin", "plugin.json"))).toBe(true)
  expect(readdirSync(join(env.claude, "skills", "theway", "commands"))).toEqual(["workflow.md"])
  expect(readFileSync(join(env.claude, "skills", "theway", "workflows", "run-pipeline.js"), "utf-8")).toBe(
    readFileSync(join(REPO, "plugin", "workflows", "run-pipeline.js"), "utf-8"),
  )
  expect(readdirSync(env.theway).sort()).toEqual(["prompts", "workflows"])
  for (const dir of ["prompts", "workflows"]) expect(readdirSync(join(env.theway, dir))).toEqual([])
  const old = join(env.claude, "skills", "theway", "commands", "develop-workflow.md")
  expect(existsSync(old)).toBe(false)
  put(old, "# an earlier version's command\n")
  expect(run(env, "install").status).toBe(0)
  expect(existsSync(old)).toBe(false)
  expect(existsSync(join(env.claude, "skills", "theway", "commands", "workflow.md"))).toBe(true)
  expect(existsSync(join(env.theway, "bin"))).toBe(false)
  const installed = join(env.claude, "skills", "theway")
  const source = join(REPO, "plugin")
  const files = [".claude-plugin", "commands", "workflows"].flatMap((d) => walk(source, d)).sort()
  expect(walk(installed).sort()).toEqual(files)
  for (const rel of files) expect(readFileSync(join(installed, rel)).equals(readFileSync(join(source, rel)))).toBe(true)
})

test("install with the default home writes no pointer, the binary in ~/.local/bin and the two rules", () => {
  const env = setup({ defaultHome: true })
  expect(run(env, "install").status).toBe(0)
  expect(existsSync(pointer(env))).toBe(false)
  accessSync(bin(env), constants.X_OK)
  expect(existsSync(join(env.theway, "workflows"))).toBe(true)
  expect(existsSync(join(env.theway, "bin"))).toBe(false)
  expect(allow(env)).toEqual(["Bash(theway:*)", "Read(~/.theway/**)"])
  const res = runInstalled(env, "path", "--verbose")
  expect(res.status).toBe(0)
  expect(res.stdout).toBe(`${env.theway}\n`)
  expect(res.stderr).toBe(`theway: home ${env.theway} (from default)\n`)
})

test("install with a custom home writes the pointer, leaves no ~/.theway and names the absolute home in the rules", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  expect(readFileSync(pointer(env), "utf-8")).toBe(`${env.theway}\n`)
  expect(existsSync(join(env.home, ".theway"))).toBe(false)
  expect(allow(env)).toEqual(["Bash(theway:*)", `Read(${rulePath(env.theway)}/**)`])

  put(
    join(env.theway, "projects", "proj", "changes", "add-x", "change.yaml"),
    "version: theway.change/v1beta1\ndescription: d\ntasks:\n  - text: a\n    done: true\n  - text: b\n",
  )
  const path = runInstalled(env, "path", "--verbose")
  expect(path.stdout).toBe(`${env.theway}\n`)
  expect(path.stderr).toBe(`theway: home ${env.theway} (from pointer)\n`)
  expect(runInstalled(env, "path", "--project", "proj", "add-x").stdout).toBe(
    `${join(env.theway, "projects", "proj", "changes", "add-x")}\n`,
  )
  expect(runInstalled(env, "list", "--project", "proj").stdout).toContain(
    "add-x                1 files   1/2 tasks done",
  )
  expect(existsSync(join(env.home, ".theway"))).toBe(false)
})

test("install with THEWAY_HOME set to ~/.theway removes a pointer left by a custom home", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  expect(existsSync(pointer(env))).toBe(true)
  env.thewayHome = join(env.home, ".theway")
  expect(run(env, "install").status).toBe(0)
  expect(existsSync(pointer(env))).toBe(false)
})

test("install without THEWAY_HOME keeps the home the pointer names, as a reinstall runs it", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  env.thewayHome = undefined
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stdout).not.toContain(join(env.home, ".theway"))
  expect(readFileSync(pointer(env), "utf-8")).toBe(`${env.theway}\n`)
  expect(existsSync(join(env.home, ".theway"))).toBe(false)
  expect(allow(env)).toEqual(["Bash(theway:*)", `Read(${rulePath(env.theway)}/**)`])
  const path = runInstalled(env, "path", "--verbose")
  expect(path.stdout).toBe(`${env.theway}\n`)
  expect(path.stderr).toBe(`theway: home ${env.theway} (from pointer)\n`)
})

test("install with a new THEWAY_HOME drops the Read rule of the previous home", () => {
  const env = setup()
  put(join(env.claude, "settings.json"), JSON.stringify({ permissions: { allow: ["Bash(ls:*)"] } }))
  const first = env.theway
  expect(run(env, "install").status).toBe(0)
  env.thewayHome = join(env.root, "other")
  expect(run(env, "install").status).toBe(0)
  expect(readFileSync(pointer(env), "utf-8")).toBe(`${env.thewayHome}\n`)
  expect(allow(env)).toEqual(["Bash(ls:*)", "Bash(theway:*)", `Read(${rulePath(env.thewayHome)}/**)`])
  expect(existsSync(join(first, "workflows"))).toBe(true)
})

test("install from the default home to a custom one drops the ~/.theway rules", () => {
  const env = setup({ defaultHome: true })
  expect(run(env, "install").status).toBe(0)
  env.thewayHome = join(env.root, "custom")
  expect(run(env, "install").status).toBe(0)
  expect(allow(env)).toEqual(["Bash(theway:*)", `Read(${rulePath(env.thewayHome)}/**)`])
})

test("install refuses to replace a theway in the install dir that it did not write, and changes nothing", () => {
  const env = setup({ defaultHome: true })
  put(bin(env), "#!/bin/sh\necho another tool\n")
  chmodSync(bin(env), 0o755)
  const res = run(env, "install")
  expect(res.status).toBe(1)
  expect(res.stderr).toBe(
    `theway: ${bin(env)} exists and is not a theway binary; nothing was changed. Remove it, or set THEWAY_INSTALL_DIR to another folder\n`,
  )
  expect(readFileSync(bin(env), "utf-8")).toBe("#!/bin/sh\necho another tool\n")
  expect(existsSync(join(env.claude, "skills", "theway"))).toBe(false)
  expect(existsSync(join(env.claude, "settings.json"))).toBe(false)
  expect(existsSync(env.theway)).toBe(false)
})

test("install replaces the theway binary a previous install wrote", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  writeFileSync(bin(env), Buffer.concat([readFileSync(bin(env)), Buffer.from("older copy")]))
  expect(run(env, "install").status).toBe(0)
  expect(readFileSync(bin(env))).toEqual(readFileSync(THEWAY_BIN))
})

test("install writes the binary to THEWAY_INSTALL_DIR", () => {
  const env = setup()
  env.installDir = join(env.root, "tools")
  expect(run(env, "install").status).toBe(0)
  accessSync(bin(env), constants.X_OK)
  expect(existsSync(join(env.home, ".local", "bin", basename(bin(env))))).toBe(false)
})

test("install prints the export PATH line and exits 0 when the install dir is not on PATH", () => {
  const env = setup()
  const res = run(env, "install")
  expect(res.status).toBe(0)
  const dir = dirname(bin(env))
  expect(res.stdout).toContain(
    process.platform === "win32"
      ? `Add ${dir} to your PATH, e.g.: $env:Path = "${dir};$env:Path"\n`
      : `Add ${dir} to your PATH, e.g.: export PATH="${dir}:$PATH"\n`,
  )
  expect(res.stderr).toBe("")

  env.path = [dir, BASE_PATH].join(delimiter)
  const again = run(env, "install")
  expect(again.status).toBe(0)
  expect(again.stdout).not.toContain("to your PATH")
  expect(again.stderr).toBe("")
})

test("install warns naming another theway that comes first on PATH", () => {
  const env = setup()
  const windows = process.platform === "win32"
  const other = join(env.root, "other", windows ? "theway.cmd" : "theway")
  put(other, windows ? "@echo other\r\n" : "#!/bin/sh\necho other\n")
  chmodSync(other, 0o755)
  env.path = [dirname(other), dirname(bin(env)), BASE_PATH].join(delimiter)
  const res = run(env, "install")
  expect(res.status).toBe(0)
  expect(res.stderr).toContain(`theway: warning: ${other} comes before ${bin(env)} on PATH`)
})

test.skipIf(process.platform === "win32")(
  "install ignores npx's node_modules/.bin shim when it checks the PATH order",
  () => {
    const env = setup()
    env.installDir = join(env.root, "bin")
    const npx = join(env.root, "_npx", "abc", "node_modules", ".bin")
    put(join(npx, "theway"), "#!/bin/sh\necho npx\n")
    chmodSync(join(npx, "theway"), 0o755)
    env.path = [npx, dirname(bin(env)), BASE_PATH].join(delimiter)
    const res = run(env, "install")
    expect(res.status).toBe(0)
    expect(res.stderr).not.toContain("comes before")
  },
)

test("install merges the rules once and keeps existing settings", () => {
  const env = setup({ defaultHome: true })
  put(join(env.claude, "settings.json"), JSON.stringify({ model: "x", permissions: { allow: ["Bash(ls:*)"] } }))
  expect(run(env, "install").status).toBe(0)
  expect(run(env, "install").status).toBe(0)
  const settings = JSON.parse(readFileSync(join(env.claude, "settings.json"), "utf-8"))
  expect(settings.model).toBe("x")
  expect(allow(env)).toEqual(["Bash(ls:*)", "Bash(theway:*)", "Read(~/.theway/**)"])
})

test("install writes ~/.theway rules when HOME has a trailing slash", () => {
  const env = setup({ defaultHome: true })
  const res = spawnSync(THEWAY_BIN, ["install"], { encoding: "utf-8", env: vars(env, `${env.home}/`) })
  expect(res.status).toBe(0)
  expect(allow(env)).toEqual(["Bash(theway:*)", "Read(~/.theway/**)"])
  expect(existsSync(pointer(env))).toBe(false)
})

test("install run from the installed copy succeeds and leaves the binary untouched", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const other = join(env.root, "other", WINDOWS ? "theway.cmd" : "theway")
  put(other, WINDOWS ? "@echo other\r\n" : "#!/bin/sh\necho other\n")
  chmodSync(other, 0o755)
  env.path = [dirname(bin(env)), dirname(other), BASE_PATH].join(delimiter)
  const before = statSync(bin(env))
  const res = runInstalled(env, "install")
  expect(res.status).toBe(0)
  expect(res.stderr).toBe("")
  const after = statSync(bin(env))
  expect(after.mtimeMs).toBe(before.mtimeMs)
  expect(after.ino).toBe(before.ino)
  expect(readFileSync(bin(env))).toEqual(readFileSync(THEWAY_BIN))
})

test("the theway binary carries its marker", () => {
  expect(readFileSync(THEWAY_BIN).includes(MARKER)).toBe(true)
})

test("install replaces a Node-era copy", () => {
  const env = setup()
  const dir = dirname(bin(env))
  const nodeEra = join(dir, "theway")
  put(nodeEra, `#!/usr/bin/env node\n// ${MARKER}\n`)
  chmodSync(nodeEra, 0o755)
  if (WINDOWS) put(shim(env), SHIM_TEXT)
  expect(run(env, "install").status).toBe(0)
  if (WINDOWS) {
    expect(existsSync(nodeEra)).toBe(false)
    expect(existsSync(shim(env))).toBe(false)
    expect(existsSync(bin(env))).toBe(true)
  } else {
    expect(readFileSync(bin(env))).toEqual(readFileSync(THEWAY_BIN))
  }
})

test("uninstall removes the plugin, the binary, the pointer and the rules, and keeps the home", () => {
  const env = setup()
  put(join(env.claude, "settings.json"), JSON.stringify({ permissions: { allow: ["Bash(ls:*)"] } }))
  expect(run(env, "install").status).toBe(0)
  // THEWAY_HOME unset: uninstall finds the custom home through the pointer.
  env.thewayHome = undefined
  const res = run(env, "uninstall")
  expect(res.status).toBe(0)
  expect(existsSync(join(env.claude, "skills", "theway"))).toBe(false)
  expect(existsSync(bin(env))).toBe(false)
  expect(existsSync(pointer(env))).toBe(false)
  expect(allow(env)).toEqual(["Bash(ls:*)"])
  expect(existsSync(join(env.theway, "workflows"))).toBe(true)
})

test("uninstall keeps a theway in the install dir that install did not write", () => {
  const env = setup({ defaultHome: true })
  expect(run(env, "install").status).toBe(0)
  writeFileSync(bin(env), "#!/bin/sh\necho another tool\n")
  expect(run(env, "uninstall").status).toBe(0)
  expect(readFileSync(bin(env), "utf-8")).toBe("#!/bin/sh\necho another tool\n")
  expect(allow(env)).toEqual([])
  expect(existsSync(join(env.theway, "workflows"))).toBe(true)
})

test("uninstall drops the rules of the pointer's home and ~/.theway as well as THEWAY_HOME's", () => {
  const env = setup()
  put(
    join(env.claude, "settings.json"),
    JSON.stringify({ permissions: { allow: ["Bash(ls:*)", "Read(~/.theway/**)"] } }),
  )
  expect(run(env, "install").status).toBe(0)
  env.thewayHome = join(env.root, "elsewhere")
  const res = run(env, "uninstall")
  expect(res.status).toBe(0)
  expect(existsSync(pointer(env))).toBe(false)
  expect(allow(env)).toEqual(["Bash(ls:*)"])
})

// Needs POSIX file modes.
test.skipIf(process.platform === "win32")("install and uninstall keep a 640 settings.json at 640", () => {
  const env = setup()
  const settings = join(env.claude, "settings.json")
  put(settings, JSON.stringify({ env: { TOKEN: "x" } }))
  chmodSync(settings, 0o640)
  expect(run(env, "install").status).toBe(0)
  expect(mode(settings)).toBe(0o640)
  expect(run(env, "uninstall").status).toBe(0)
  expect(mode(settings)).toBe(0o640)
  expect(allow(env)).toEqual([])
})

// Needs POSIX file modes.
test.skipIf(process.platform === "win32")("install writes a new settings.json with mode 600", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  expect(mode(join(env.claude, "settings.json"))).toBe(0o600)
})

test("install and uninstall write through a symlinked settings.json", () => {
  const env = setup()
  const target = join(env.root, "dotfiles", "settings.json")
  put(target, JSON.stringify({ permissions: { allow: ["Bash(ls:*)"] } }))
  const link = join(env.claude, "settings.json")
  mkdirSync(env.claude, { recursive: true })
  symlinkSync(target, link)
  expect(run(env, "install").status).toBe(0)
  expect(lstatSync(link).isSymbolicLink()).toBe(true)
  expect(JSON.parse(readFileSync(target, "utf-8")).permissions.allow).toEqual([
    "Bash(ls:*)",
    "Bash(theway:*)",
    `Read(${rulePath(env.theway)}/**)`,
  ])
  expect(run(env, "uninstall").status).toBe(0)
  expect(lstatSync(link).isSymbolicLink()).toBe(true)
  expect(JSON.parse(readFileSync(target, "utf-8")).permissions.allow).toEqual(["Bash(ls:*)"])
})

// Needs POSIX file modes.
test.skipIf(process.platform === "win32")(
  "install creates the target of a dangling settings.json symlink with mode 600",
  () => {
    const env = setup()
    const target = join(env.root, "dotfiles", "claude", "settings.json")
    const link = join(env.claude, "settings.json")
    mkdirSync(env.claude, { recursive: true })
    symlinkSync(target, link)
    expect(run(env, "install").status).toBe(0)
    expect(lstatSync(link).isSymbolicLink()).toBe(true)
    expect(mode(target)).toBe(0o600)
    expect(JSON.parse(readFileSync(target, "utf-8")).permissions.allow).toEqual([
      "Bash(theway:*)",
      `Read(${rulePath(env.theway)}/**)`,
    ])
  },
)

// Needs a chmod-based permission error.
test.skipIf(process.platform === "win32")(
  "install and uninstall refuse a settings.json symlinked into a read-only folder, and change nothing",
  () => {
    const env = setup()
    const dir = join(env.root, "ro")
    const target = join(dir, "settings.json")
    const link = join(env.claude, "settings.json")
    put(target, JSON.stringify({ permissions: { allow: ["Bash(ls:*)"] } }))
    mkdirSync(env.claude, { recursive: true })
    symlinkSync(target, link)
    const line = `theway: cannot write ${link}: ${dir} is not writable; nothing was changed\n`
    chmodSync(target, 0o444)
    chmodSync(dir, 0o555)
    try {
      const res = run(env, "install")
      expect(res.status).toBe(1)
      expect(res.stderr).toBe(line)
      expect(existsSync(join(env.claude, "skills", "theway"))).toBe(false)
      expect(existsSync(bin(env))).toBe(false)
      expect(existsSync(pointer(env))).toBe(false)
      expect(existsSync(join(env.theway, "workflows"))).toBe(false)
    } finally {
      chmodSync(dir, 0o755)
      chmodSync(target, 0o644)
    }

    expect(run(env, "install").status).toBe(0)
    chmodSync(target, 0o444)
    chmodSync(dir, 0o555)
    try {
      const res = run(env, "uninstall")
      expect(res.status).toBe(1)
      expect(res.stderr).toBe(line)
      expect(existsSync(join(env.claude, "skills", "theway"))).toBe(true)
      expect(existsSync(bin(env))).toBe(true)
      expect(existsSync(pointer(env))).toBe(true)
    } finally {
      chmodSync(dir, 0o755)
      chmodSync(target, 0o644)
    }
  },
)

// Needs POSIX file modes.
test.skipIf(process.platform === "win32")(
  "install follows a multi-hop dangling settings.json symlink chain to its end",
  () => {
    const env = setup()
    const mid = join(env.root, "mid")
    const final = join(env.root, "dot", "final.json")
    mkdirSync(env.claude, { recursive: true })
    symlinkSync(mid, join(env.claude, "settings.json"))
    symlinkSync(final, mid)
    expect(run(env, "install").status).toBe(0)
    expect(lstatSync(mid).isSymbolicLink()).toBe(true)
    expect(mode(final)).toBe(0o600)
    expect(JSON.parse(readFileSync(final, "utf-8")).permissions.allow).toEqual([
      "Bash(theway:*)",
      `Read(${rulePath(env.theway)}/**)`,
    ])
  },
)

test("install refuses a settings.json symlink loop and changes nothing", () => {
  const env = setup()
  const link = join(env.claude, "settings.json")
  const b = join(env.root, "b")
  mkdirSync(env.claude, { recursive: true })
  symlinkSync(b, link)
  symlinkSync(link, b)
  const res = run(env, "install")
  expect(res.status).toBe(1)
  expect(res.stderr).toBe(`theway: cannot write ${link}: it is a symlink loop; nothing was changed\n`)
  expect(lstatSync(b).isSymbolicLink()).toBe(true)
  expect(lstatSync(link).isSymbolicLink()).toBe(true)
  expect(existsSync(join(env.claude, "skills", "theway"))).toBe(false)
  expect(existsSync(bin(env))).toBe(false)
  expect(existsSync(pointer(env))).toBe(false)
  expect(existsSync(join(env.theway, "workflows"))).toBe(false)
})

test("install refuses a data home that is HOME, a parent of HOME, or holds a glob character", () => {
  for (const pick of [
    (e: Env) => e.home,
    (e: Env) => e.root,
    (e: Env) => join(e.root, "a*b"),
    (e: Env) => join(e.root, "a[b"),
  ]) {
    const env = setup()
    const home = pick(env)
    env.thewayHome = home
    const settings = join(env.claude, "settings.json")
    const before = `${JSON.stringify({ permissions: { allow: ["Bash(ls:*)"] } })}\n`
    put(settings, before)
    const res = run(env, "install")
    expect(res.status).toBe(1)
    expect(res.stderr).toBe(
      `theway: refusing data home ${resolve(home)}: ${
        home === env.home || home === env.root
          ? "it is your home folder or one of its parents"
          : "it contains a glob character or a line break"
      }; set THEWAY_HOME or --home to a dedicated folder\n`,
    )
    expect(readFileSync(settings, "utf-8")).toBe(before)
    expect(existsSync(join(env.claude, "skills", "theway"))).toBe(false)
    expect(existsSync(bin(env))).toBe(false)
    expect(existsSync(pointer(env))).toBe(false)
    expect(existsSync(join(home, "workflows"))).toBe(false)
  }
})

test("install accepts a data home inside HOME", () => {
  const env = setup()
  env.theway = join(env.home, "data")
  env.thewayHome = env.theway
  expect(run(env, "install").status).toBe(0)
  expect(existsSync(join(env.theway, "workflows"))).toBe(true)
})

/** Every file under `dir`, relative to it. */
function walk(dir: string, prefix = ""): string[] {
  return readdirSync(join(dir, prefix), { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? walk(dir, join(prefix, e.name)) : [join(prefix, e.name)],
  )
}

/** True when install wrote nothing: no data home, plugin, binary or pointer. */
function nothingWritten(env: Env, home = env.theway): void {
  expect(existsSync(home)).toBe(false)
  expect(existsSync(join(env.claude, "skills", "theway"))).toBe(false)
  expect(existsSync(bin(env))).toBe(false)
  expect(existsSync(pointer(env))).toBe(false)
}

test("install --home writes the data home there and the pointer names it, with nothing in ~/.theway", () => {
  const env = setup({ defaultHome: true })
  const data = join(env.root, "data")
  const res = run(env, "install", "--home", data)
  expect(res.status).toBe(0)
  expect(existsSync(join(data, "workflows"))).toBe(true)
  expect(readFileSync(pointer(env), "utf-8")).toBe(`${data}\n`)
  expect(existsSync(join(env.home, ".theway"))).toBe(false)
  expect(allow(env)).toEqual(["Bash(theway:*)", `Read(${rulePath(data)}/**)`])
})

test("install --home ~/data expands under HOME", () => {
  const env = setup({ defaultHome: true })
  expect(run(env, "install", "--home", "~/data").status).toBe(0)
  const data = join(env.home, "data")
  expect(existsSync(join(data, "workflows"))).toBe(true)
  expect(readFileSync(pointer(env), "utf-8")).toBe(`${data}\n`)
  expect(existsSync(join(env.home, ".theway"))).toBe(false)
})

test("install --home ~/.theway/ is the default home and writes no pointer", () => {
  const env = setup({ defaultHome: true })
  expect(run(env, "install", "--home", "~/.theway/").status).toBe(0)
  expect(existsSync(join(env.home, ".theway", "workflows"))).toBe(true)
  expect(existsSync(pointer(env))).toBe(false)
  expect(allow(env)).toEqual(["Bash(theway:*)", "Read(~/.theway/**)"])
})

test("install --home overrides the home the pointer names", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  env.thewayHome = undefined
  const data = join(env.root, "data")
  expect(run(env, "install", "--home", data).status).toBe(0)
  expect(readFileSync(pointer(env), "utf-8")).toBe(`${data}\n`)
  expect(allow(env)).toEqual(["Bash(theway:*)", `Read(${rulePath(data)}/**)`])
})

test("install --home with a relative path exits 1 and writes nothing", () => {
  const env = setup({ defaultHome: true })
  const res = run(env, "install", "--home", "data")
  expect(res.status).toBe(1)
  expect(res.stderr).toBe(
    "theway: invalid --home 'data': must be an absolute path or start with ~/; nothing was changed\n",
  )
  nothingWritten(env)
})

test("install --home that differs from THEWAY_HOME exits 1 and writes nothing", () => {
  const env = setup()
  const data = join(env.root, "data")
  const res = run(env, "install", "--home", data)
  expect(res.status).toBe(1)
  expect(res.stderr).toBe(
    `theway: --home ${data} and THEWAY_HOME ${env.theway} differ; unset THEWAY_HOME or drop --home; nothing was changed\n`,
  )
  nothingWritten(env)
  expect(existsSync(data)).toBe(false)
})

test("install --home equal to THEWAY_HOME installs there", () => {
  const env = setup()
  expect(run(env, "install", "--home", env.theway).status).toBe(0)
  expect(existsSync(join(env.theway, "workflows"))).toBe(true)
  expect(readFileSync(pointer(env), "utf-8")).toBe(`${env.theway}\n`)
})

test("install --home set to HOME is refused with the --home message and writes nothing", () => {
  const env = setup({ defaultHome: true })
  const res = run(env, "install", "--home", env.home)
  expect(res.status).toBe(1)
  expect(res.stderr).toBe(
    `theway: refusing data home ${env.home}: it is your home folder or one of its parents; set THEWAY_HOME or --home to a dedicated folder\n`,
  )
  nothingWritten(env)
  expect(existsSync(join(env.home, "workflows"))).toBe(false)
})

const SHIM_TEXT = '@rem theway-cli-binary:pixelfactoryio/theway\r\n@node "%~dp0theway" %*\r\n'

test.skipIf(process.platform !== "win32")(
  "install writes theway.exe and no theway.cmd, and the installed copy runs",
  () => {
    const env = setup()
    const res = run(env, "install")
    expect(res.status).toBe(0)
    expect(existsSync(shim(env))).toBe(false)
    expect(res.stdout).toContain(`, ${bin(env)} and ${env.theway}. `)
    const path = runInstalled(env, "path", "--verbose")
    expect([path.status, path.stdout, path.stderr]).toEqual([
      0,
      `${env.theway}\n`,
      `theway: home ${env.theway} (from pointer)\n`,
    ])
  },
)

test.skipIf(process.platform !== "win32")(
  "install leaves a theway.cmd it did not write and installs theway.exe",
  () => {
    const env = setup({ defaultHome: true })
    put(shim(env), "@echo another tool\r\n")
    const res = run(env, "install")
    expect(res.status).toBe(0)
    expect(readFileSync(shim(env), "utf-8")).toBe("@echo another tool\r\n")
    expect(existsSync(bin(env))).toBe(true)
  },
)

test.skipIf(process.platform !== "win32")(
  "install refuses a theway.exe in the install dir that it did not write, and changes nothing",
  () => {
    const env = setup({ defaultHome: true })
    put(bin(env), "@echo another tool\r\n")
    const res = run(env, "install")
    expect(res.status).toBe(1)
    expect(res.stderr).toBe(
      `theway: ${bin(env)} exists and is not a theway binary; nothing was changed. Remove it, or set THEWAY_INSTALL_DIR to another folder\n`,
    )
    expect(readFileSync(bin(env), "utf-8")).toBe("@echo another tool\r\n")
    expect(existsSync(shim(env))).toBe(false)
    expect(existsSync(join(env.claude, "skills", "theway"))).toBe(false)
    expect(existsSync(join(env.claude, "settings.json"))).toBe(false)
    expect(existsSync(env.theway)).toBe(false)
  },
)

test.skipIf(process.platform !== "win32")(
  "uninstall removes theway.exe and keeps a theway.cmd it did not write",
  () => {
    const env = setup({ defaultHome: true })
    expect(run(env, "install").status).toBe(0)
    const res = run(env, "uninstall")
    expect(res.status).toBe(0)
    expect(res.stdout).toBe(`Removed theway from ${env.claude} and ${bin(env)}. ${env.theway} was kept.\n`)
    expect(existsSync(bin(env))).toBe(false)

    expect(run(env, "install").status).toBe(0)
    writeFileSync(shim(env), "@echo another tool\r\n")
    const again = run(env, "uninstall")
    expect(again.status).toBe(0)
    expect(again.stdout).toBe(`Removed theway from ${env.claude} and ${bin(env)}. ${env.theway} was kept.\n`)
    expect(existsSync(bin(env))).toBe(false)
    expect(readFileSync(shim(env), "utf-8")).toBe("@echo another tool\r\n")
  },
)

test.skipIf(process.platform !== "win32")(
  "install does not warn about a theway.cmd in node_modules\\.bin, and warns about one elsewhere on PATH",
  () => {
    const env = setup()
    const npm = join(env.root, "proj", "node_modules", ".bin")
    put(join(npm, "theway.cmd"), "@echo npx\r\n")
    env.path = [npm, dirname(bin(env)), BASE_PATH].join(delimiter)
    const quiet = run(env, "install")
    expect([quiet.status, quiet.stderr]).toEqual([0, ""])
    const other = join(env.root, "other", "theway.cmd")
    put(other, "@echo other\r\n")
    env.path = [npm, dirname(other), dirname(bin(env)), BASE_PATH].join(delimiter)
    const warned = run(env, "install")
    expect(warned.status).toBe(0)
    expect(warned.stderr).toContain(`theway: warning: ${other} comes before ${bin(env)} on PATH`)
  },
)

test.skipIf(process.platform !== "win32")("uninstall removes a Node-era theway and theway.cmd", () => {
  const env = setup({ defaultHome: true })
  expect(run(env, "install").status).toBe(0)
  const nodeEra = join(dirname(bin(env)), "theway")
  put(nodeEra, `#!/usr/bin/env node\n// ${MARKER}\n`)
  put(shim(env), SHIM_TEXT)
  const res = run(env, "uninstall")
  expect(res.status).toBe(0)
  expect(res.stdout).toBe(
    `Removed theway from ${env.claude} and ${bin(env)} and ${nodeEra} and ${shim(env)}. ${env.theway} was kept.\n`,
  )
})

test.skipIf(process.platform !== "win32")(
  "uninstall run from the installed theway.exe moves it aside and says so",
  () => {
    const env = setup({ defaultHome: true })
    expect(run(env, "install").status).toBe(0)
    const res = runInstalled(env, "uninstall")
    expect(res.status).toBe(0)
    expect(res.stdout).toBe(`Removed theway from ${env.claude} and ${bin(env)}. ${env.theway} was kept.\n`)
    expect(res.stderr).toMatch(
      new RegExp(
        `^theway: ${escapeRegExp(bin(env))} is still running; it was moved to ${escapeRegExp(bin(env))}\\.old-\\d+ and is deleted by the next install, or by hand once it exits\n$`,
      ),
    )
    expect(existsSync(bin(env))).toBe(false)
  },
)

/** The `theway.exe.old-<pid>` copies install or uninstall moved aside in the install dir. */
const movedAside = (env: Env) => readdirSync(dirname(bin(env))).filter((n) => /^theway\.exe\.old-\d+$/.test(n))

test.skipIf(process.platform !== "win32")(
  "install over a running theway.exe moves it aside, and the next install deletes it once it exited",
  async () => {
    const env = setup({ defaultHome: true })
    expect(run(env, "install").status).toBe(0)
    const dashboard = spawn(bin(env), ["dashboard", "--port", "0"], {
      cwd: env.root,
      env: vars(env),
      stdio: ["ignore", "pipe", "pipe"],
    })
    const exited = new Promise<void>((done) => dashboard.on("exit", () => done()))
    try {
      let stdout = ""
      await new Promise<void>((done, fail) => {
        dashboard.stdout.setEncoding("utf-8")
        dashboard.stdout.on("data", (d: string) => {
          stdout += d
          if (stdout.includes("\n")) done()
        })
        dashboard.on("exit", (code) => fail(new Error(`theway dashboard exited (${code})`)))
      })
      expect(stdout).toMatch(/^theway dashboard: http:\/\/127\.0\.0\.1:\d+\/\n$/)
      const res = run(env, "install")
      expect(res.status).toBe(0)
      expect(readFileSync(bin(env))).toEqual(readFileSync(THEWAY_BIN))
      expect(movedAside(env).length).toBe(1)
    } finally {
      dashboard.kill("SIGTERM")
      await exited
    }
    expect(run(env, "install").status).toBe(0)
    expect(movedAside(env)).toEqual([])
  },
)

test.skipIf(process.platform !== "win32")(
  "install after an uninstall run from the installed theway.exe deletes the copy it moved aside",
  () => {
    const env = setup({ defaultHome: true })
    expect(run(env, "install").status).toBe(0)
    expect(runInstalled(env, "uninstall").status).toBe(0)
    expect(movedAside(env).length).toBe(1)
    expect(run(env, "install").status).toBe(0)
    expect(movedAside(env)).toEqual([])
    expect(readFileSync(bin(env))).toEqual(readFileSync(THEWAY_BIN))
  },
)

const refusedHome = (home: string, reason: string) =>
  `theway: refusing data home ${home}: ${reason}; set THEWAY_HOME or --home to a dedicated folder\n`

test.skipIf(process.platform !== "win32")("install refuses a --home that is not on a drive letter", () => {
  const env = setup({ defaultHome: true })
  const home = "\\\\localhost\\c$\\theway-test"
  const res = run(env, "install", "--home", home)
  expect([res.status, res.stderr]).toEqual([1, refusedHome(home, "it is not on a drive letter")])
  nothingWritten(env)
})

test.skipIf(process.platform !== "win32")("install refuses a drive root as --home", () => {
  const env = setup({ defaultHome: true })
  const root = parse(tmpdir()).root
  const res = run(env, "install", "--home", root)
  expect([res.status, res.stderr]).toEqual([1, refusedHome(root, "it is your home folder or one of its parents")])
  nothingWritten(env)
})

test.skipIf(process.platform !== "win32")(
  "install refuses another case or the long-name form of the home or a parent as --home",
  () => {
    const env = setup({ defaultHome: true })
    for (const home of [env.home.toUpperCase(), realpathSync.native(env.root)]) {
      const res = run(env, "install", "--home", home)
      expect([res.status, res.stderr]).toEqual([1, refusedHome(home, "it is your home folder or one of its parents")])
      nothingWritten(env)
    }
  },
)

test("install over a home an earlier version wrote leaves every file as it is and adds only the missing folder", () => {
  const env = setup()
  const files: Record<string, string> = {
    "config.yaml": "standards:\n  sre:\n    enabled: true\n",
    ".shipped.json": `${JSON.stringify({ "standards/authority.md": "x" })}\n`,
    "standards/authority.md": "# Authority\n\n- my own text\n",
    "workflows/agents.yaml": "version: theway.workflow/v1beta1\ndescription: mine\nsteps: []\n",
    "workflows/agents.default.yaml": "version: theway.workflow/v1beta1\ndescription: shipped\nsteps: []\n",
  }
  for (const [rel, text] of Object.entries(files)) put(join(env.theway, rel), text)
  const before = walk(env.theway).sort()
  const res = run(env, "install")
  expect(res.status).toBe(0)
  for (const word of ["Initialized", "config.yaml", "standards"]) expect(res.stdout + res.stderr).not.toContain(word)
  for (const [rel, text] of Object.entries(files)) expect(readFileSync(join(env.theway, rel), "utf-8")).toBe(text)
  expect(walk(env.theway).sort()).toEqual(before)
  expect(readdirSync(env.theway).sort()).toEqual([".shipped.json", "config.yaml", "prompts", "standards", "workflows"])
  expect(readdirSync(join(env.theway, "prompts"))).toEqual([])
})

test("install --standards is an unknown option: exits 1 and writes nothing", () => {
  const env = setup()
  const res = run(env, "install", "--standards", "none")
  expect(res.status).toBe(1)
  expect(res.stdout).toBe("")
  expect(res.stderr).toContain("--standards")
  nothingWritten(env)
})

test("package.json has no dependencies", () => {
  const pkg = JSON.parse(readFileSync(join(REPO, "package.json"), "utf-8"))
  expect(pkg.dependencies).toBeUndefined()
})

// Needs a chmod-based permission error.
test.skipIf(process.platform === "win32" || process.getuid?.() === 0)(
  "install refuses a plugin folder it cannot move and changes nothing",
  () => {
    const env = setup()
    expect(run(env, "install").status).toBe(0)
    const plugin = join(env.claude, "skills", "theway")
    const workflows = join(env.theway, "workflows")
    const binTime = statSync(bin(env)).mtimeMs
    const workflowsTime = statSync(workflows).mtimeMs
    chmodSync(plugin, 0o555)
    try {
      const res = run(env, "install")
      expect(res.status).toBe(1)
      expect(res.stderr).toStartWith(`theway: cannot write ${plugin}: Permission denied`)
      expect(res.stderr).toEndWith("; nothing was changed\n")
      expect(res.stderr.split("\n").length).toBe(2)
      expect(statSync(bin(env)).mtimeMs).toBe(binTime)
      expect(statSync(workflows).mtimeMs).toBe(workflowsTime)
      expect(existsSync(plugin)).toBe(true)
      expect(
        readdirSync(env.claude).filter((n) => n.startsWith(".theway-old-") || n.startsWith(".theway-install-")),
      ).toEqual([])
    } finally {
      chmodSync(plugin, 0o755)
    }
  },
)

test("install reports what it wrote when the data home cannot be written", () => {
  const env = setup()
  // A file where a home folder goes: not a directory, so the checks before the writes do not look at it.
  const prompts = join(env.theway, "prompts")
  put(prompts, "not a folder\n")
  const res = run(env, "install")
  expect(res.status).toBe(1)
  const plugin = join(env.claude, "skills", "theway")
  const lines = res.stderr.trimEnd().split("\n")
  expect(lines.length).toBe(1)
  expect(lines[0]).toStartWith(`theway: install stopped: ${prompts}: `)
  expect(lines[0]).toContain("; already written: ")
  expect(lines[0]).toContain(`the plugin in ${plugin}`)
  expect(lines[0]).toContain(`the theway binary at ${bin(env)}`)
  expect(readFileSync(prompts, "utf-8")).toBe("not a folder\n")
  expect(existsSync(join(plugin, ".claude-plugin", "plugin.json"))).toBe(true)
  expect(existsSync(bin(env))).toBe(true)
})

test("uninstall refuses invalid settings and removes nothing", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const settings = join(env.claude, "settings.json")
  writeFileSync(settings, "{")
  const res = run(env, "uninstall")
  expect(res.status).toBe(1)
  expect(res.stderr).toBe(`theway: ${settings} is not valid settings JSON; nothing was changed\n`)
  expect(existsSync(join(env.claude, "skills", "theway"))).toBe(true)
  expect(existsSync(bin(env))).toBe(true)
  expect(existsSync(pointer(env))).toBe(true)
})

// Needs a chmod-based permission error.
test.skipIf(process.platform === "win32" || process.getuid?.() === 0)(
  "install refuses an unreadable settings file",
  () => {
    const env = setup()
    const settings = join(env.claude, "settings.json")
    put(settings, "{}\n")
    chmodSync(settings, 0o000)
    try {
      const res = run(env, "install")
      expect(res.status).toBe(1)
      expect(res.stderr).toStartWith(`theway: cannot read ${settings}: Permission denied`)
      expect(res.stderr).toEndWith("; nothing was changed\n")
      expect(res.stderr.split("\n").length).toBe(2)
      nothingWritten(env)
    } finally {
      chmodSync(settings, 0o644)
    }
  },
)

test("uninstall reports what it removed when a later step fails", () => {
  const env = setup({ defaultHome: true })
  const data = join(env.root, "data")
  expect(run(env, "install", "--home", data).status).toBe(0)
  // A folder where the pointer file is: the checks pass (its folder is writable), the delete fails.
  rmSync(pointer(env))
  mkdirSync(pointer(env))
  const plugin = join(env.claude, "skills", "theway")
  const res = run(env, "uninstall")
  expect(res.status).toBe(1)
  expect(res.stderr).toStartWith("theway: uninstall stopped: ")
  expect(res.stderr).toEndWith(`; already removed: the plugin in ${plugin}, the theway binary at ${bin(env)}\n`)
  expect(existsSync(plugin)).toBe(false)
  expect(existsSync(bin(env))).toBe(false)
})

test("install writes a custom home's pointer through a dangling link", () => {
  const env = setup({ defaultHome: true })
  const data = join(env.root, "data")
  expect(run(env, "install", "--home", data).status).toBe(0)
  const target = join(env.root, "pointer-target")
  rmSync(pointer(env))
  symlinkSync(target, pointer(env))
  const res = run(env, "install", "--home", data)
  expect(res.stderr).toBe("")
  expect(res.status).toBe(0)
  expect(readFileSync(target, "utf-8")).toBe(`${data}\n`)
})

/** The version the binary is built with: package.json's. */
const pluginVersion = (): string => JSON.parse(readFileSync(join(REPO, "package.json"), "utf-8")).version

/** Runs `binary` (THEWAY_BIN by default) with `THEWAY_CHANNEL` set to `channel` when given. */
function runAs(env: Env, channel: string | undefined, args: string[], binary = THEWAY_BIN) {
  return spawnSync(binary, args, {
    encoding: "utf-8",
    env: { ...vars(env), ...(channel !== undefined ? { THEWAY_CHANNEL: channel } : {}) },
  })
}

/** The path the package manager's sentence of the uninstall line names, physical, and the line without it. */
function managerSentence(stdout: string, manager: string): { exe: string; line: string } {
  const match = stdout.match(new RegExp(` ${manager} manages (.+?): run `))
  expect(match).not.toBeNull()
  const named = (match as RegExpMatchArray)[1]
  return { exe: realpathSync(named), line: stdout.replace(named, "<exe>") }
}

const NPM_UNINSTALL =
  "run npm uninstall -g @pixelfactoryio/theway, or npm uninstall @pixelfactoryio/theway in the project that installed it."

test("install with THEWAY_CHANNEL=npm writes no binary and leaves it out of the line; uninstall names npm", () => {
  const env = setup()
  env.installDir = join(env.root, "tools")
  const res = runAs(env, "npm", ["install"])
  expect(res.status).toBe(0)
  expect(res.stderr).toBe("")
  expect(existsSync(bin(env))).toBe(false)
  expect(existsSync(env.installDir)).toBe(false)
  expect(res.stdout).not.toContain("to your PATH")
  const plugin = join(env.claude, "skills", "theway")
  expect(res.stdout).toEndWith(
    `Installed theway ${pluginVersion()} to ${plugin} (theway@skills-dir) and ${env.theway}. Start a new Claude Code session or run /reload-plugins.\n`,
  )
  expect(existsSync(join(plugin, ".claude-plugin", "plugin.json"))).toBe(true)

  const removed = runAs(env, "npm", ["uninstall"])
  expect(removed.status).toBe(0)
  const { exe, line } = managerSentence(removed.stdout, "npm")
  expect(exe).toBe(realpathSync(THEWAY_BIN))
  expect(line).toBe(`Removed theway from ${env.claude}. ${env.theway} was kept. npm manages <exe>: ${NPM_UNINSTALL}\n`)
  expect(existsSync(plugin)).toBe(false)
  expect(existsSync(THEWAY_BIN)).toBe(true)
})

test("install with THEWAY_CHANNEL=npx copies the binary as before", () => {
  const env = setup()
  const res = runAs(env, "npx", ["install"])
  expect(res.status).toBe(0)
  expect(readFileSync(bin(env))).toEqual(readFileSync(THEWAY_BIN))
  expect(res.stdout).toContain(`(theway@skills-dir), ${bin(env)} and ${env.theway}.`)
  const removed = runAs(env, "npx", ["uninstall"])
  expect(removed.stdout).toBe(`Removed theway from ${env.claude} and ${bin(env)}. ${env.theway} was kept.\n`)
})

test("install under npm warns of a theway copy in the install dir and leaves it in place", () => {
  const env = setup()
  expect(run(env, "install").status).toBe(0)
  const before = readFileSync(bin(env))
  const res = runAs(env, "npm", ["install"])
  expect(res.status).toBe(0)
  expect(res.stderr).toBe(`theway: warning: ${bin(env)} is another copy of theway, not updated by npm; delete it\n`)
  expect(readFileSync(bin(env))).toEqual(before)
})

test("install under npm leaves a theway in the install dir that it did not write, without a message", () => {
  const env = setup()
  put(bin(env), "#!/bin/sh\necho another tool\n")
  const res = runAs(env, "npm", ["install"])
  expect(res.status).toBe(0)
  expect(res.stderr).toBe("")
  expect(readFileSync(bin(env), "utf-8")).toBe("#!/bin/sh\necho another tool\n")
})

test.skipIf(process.platform === "win32")(
  "install from a Homebrew keg writes no binary; uninstall keeps it and names brew uninstall",
  () => {
    const env = setup()
    const keg = join(env.root, "Cellar", "theway", "9.9.9")
    const brewed = join(keg, "bin", "theway")
    mkdirSync(dirname(brewed), { recursive: true })
    copyFileSync(THEWAY_BIN, brewed)
    chmodSync(brewed, 0o755)
    put(join(keg, "INSTALL_RECEIPT.json"), "{}\n")
    const res = runAs(env, undefined, ["install"], brewed)
    expect(res.status).toBe(0)
    expect(res.stderr).toBe("")
    expect(existsSync(bin(env))).toBe(false)
    expect(res.stdout).not.toContain("to your PATH")
    const plugin = join(env.claude, "skills", "theway")
    expect(res.stdout).toEndWith(
      `Installed theway ${pluginVersion()} to ${plugin} (theway@skills-dir) and ${env.theway}. Start a new Claude Code session or run /reload-plugins.\n`,
    )

    const removed = runAs(env, undefined, ["uninstall"], brewed)
    expect(removed.status).toBe(0)
    const { exe, line } = managerSentence(removed.stdout, "Homebrew")
    expect(exe).toBe(realpathSync(brewed))
    expect(line).toBe(
      `Removed theway from ${env.claude}. ${env.theway} was kept. Homebrew manages <exe>: run brew uninstall theway.\n`,
    )
    expect(existsSync(brewed)).toBe(true)

    // Without its receipt, the keg is not Homebrew's: install copies the binary.
    rmSync(join(keg, "INSTALL_RECEIPT.json"))
    expect(runAs(env, undefined, ["install"], brewed).status).toBe(0)
    expect(readFileSync(bin(env))).toEqual(readFileSync(brewed))
  },
)

test.skipIf(process.platform === "win32")(
  "uninstall from a Homebrew keg keeps brew's link to it in the install dir",
  () => {
    const env = setup()
    const keg = join(env.root, "Cellar", "theway", "9.9.9")
    const brewed = join(keg, "bin", "theway")
    mkdirSync(dirname(brewed), { recursive: true })
    copyFileSync(THEWAY_BIN, brewed)
    chmodSync(brewed, 0o755)
    put(join(keg, "INSTALL_RECEIPT.json"), "{}\n")
    // THEWAY_INSTALL_DIR is brew's bin folder, where <dir>/theway is brew's link into the keg.
    env.installDir = join(env.root, "brew-bin")
    mkdirSync(env.installDir, { recursive: true })
    symlinkSync(brewed, bin(env))
    const res = runAs(env, undefined, ["install"], bin(env))
    expect(res.status).toBe(0)
    expect(res.stderr).toBe("")
    const removed = runAs(env, undefined, ["uninstall"], bin(env))
    expect(removed.status).toBe(0)
    expect(removed.stdout).toStartWith(`Removed theway from ${env.claude}. `)
    expect(lstatSync(bin(env)).isSymbolicLink()).toBe(true)
    expect(existsSync(brewed)).toBe(true)
  },
)
