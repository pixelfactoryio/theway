import { afterAll, expect, test } from "bun:test"
import { spawnSync } from "node:child_process"
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { join } from "node:path"

const SCRIPT = join(import.meta.dirname, "..", "scripts", "homebrew-formula.ts")
const SUMS = join(import.meta.dirname, "fixtures", "homebrew", "SHA256SUMS")
const TMP = mkdtempSync(join(tmpdir(), "theway-formula-"))
afterAll(() => rmSync(TMP, { recursive: true, force: true }))

/** Runs the script with bun, the runtime the release's homebrew job uses. */
const formula = (...args: string[]) => spawnSync(process.execPath, [SCRIPT, ...args], { encoding: "utf-8" })

const EXPECTED = `class Theway < Formula
  desc "Claude Code plugin for workflows of prompts"
  homepage "https://github.com/pixelfactoryio/theway"
  version "1.2.3"
  license "MIT"

  if OS.mac? && Hardware::CPU.arm?
    url "https://github.com/pixelfactoryio/theway/releases/download/v1.2.3/theway-aarch64-apple-darwin.tar.gz"
    sha256 "602526fe5d0720f8fb8f60272c924a754eb90c461381908e5d8a5f04f6e504c0"
  end

  if OS.mac? && Hardware::CPU.intel?
    url "https://github.com/pixelfactoryio/theway/releases/download/v1.2.3/theway-x86_64-apple-darwin.tar.gz"
    sha256 "838636fb51c7c295f53ac0becfa66f4e7726c388af3fc9397e57c97f5f97c840"
  end

  if OS.linux? && Hardware::CPU.arm?
    url "https://github.com/pixelfactoryio/theway/releases/download/v1.2.3/theway-aarch64-unknown-linux-musl.tar.gz"
    sha256 "38990144ad7c86a796fa7844440da54dbc1ca481e48f87796209d8a9f5d26611"
  end

  if OS.linux? && Hardware::CPU.intel?
    url "https://github.com/pixelfactoryio/theway/releases/download/v1.2.3/theway-x86_64-unknown-linux-musl.tar.gz"
    sha256 "11a7f97d7c53e609ba9fb10d25657f4474d2bfc81353533ddaec0ab2ca688e9c"
  end

  def install
    bin.install "theway"
  end

  def caveats
    <<~EOS
      Run \`theway install\` to install the Claude Code plugin, and again after each upgrade.
    EOS
  end

  test do
    assert_equal version.to_s, shell_output("#{bin}/theway --version").strip
  end
end
`

test("the formula installs the release's Unix archive of the machine", () => {
  const r = formula("1.2.3", SUMS)
  expect([r.status, r.stderr]).toEqual([0, ""])
  expect(r.stdout).toBe(EXPECTED)
})

test("a missing version or archive line fails with the reason", () => {
  const noVersion = formula()
  expect(noVersion.status).toBe(1)
  expect(noVersion.stderr).toStartWith("homebrew-formula: ")

  const badVersion = formula("v1.2.3", SUMS)
  expect([badVersion.status, badVersion.stderr]).toEqual([1, 'homebrew-formula: invalid version "v1.2.3"\n'])

  const partial = join(TMP, "SHA256SUMS")
  writeFileSync(
    partial,
    readFileSync(SUMS, "utf-8")
      .split("\n")
      .filter((l) => !l.includes("x86_64-apple-darwin"))
      .join("\n"),
  )
  const missing = formula("1.2.3", partial)
  expect([missing.status, missing.stdout, missing.stderr]).toEqual([
    1,
    "",
    "homebrew-formula: SHA256SUMS has no line for theway-x86_64-apple-darwin.tar.gz\n",
  ])
})
