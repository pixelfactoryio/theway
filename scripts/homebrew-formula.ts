/**
 * Prints the Homebrew formula `theway.rb` of a release: `bun scripts/homebrew-formula.ts <version> <SHA256SUMS path>`.
 * The formula installs the prebuilt binary of the machine's platform, picked from the release's four Unix archives.
 */
import { existsSync, readFileSync } from "node:fs"

const RELEASES = "https://github.com/pixelfactoryio/theway/releases/download"

/** The Unix targets of a release, each with the Ruby condition that picks it. */
const TARGETS: [condition: string, target: string][] = [
  ["OS.mac? && Hardware::CPU.arm?", "aarch64-apple-darwin"],
  ["OS.mac? && Hardware::CPU.intel?", "x86_64-apple-darwin"],
  ["OS.linux? && Hardware::CPU.arm?", "aarch64-unknown-linux-musl"],
  ["OS.linux? && Hardware::CPU.intel?", "x86_64-unknown-linux-musl"],
]

/** A failure the script reports as `homebrew-formula: <reason>`. */
class FormulaError extends Error {
  constructor(reason: string) {
    super(`homebrew-formula: ${reason}`)
  }
}

/** The checksums of a `SHA256SUMS` text, by file name. */
function checksums(text: string): Map<string, string> {
  const sums = new Map<string, string>()
  for (const line of text.split("\n")) {
    const m = /^([0-9a-fA-F]{64}) [ *](.+)$/.exec(line.trimEnd())
    if (m) sums.set(m[2], m[1].toLowerCase())
  }
  return sums
}

/** The formula of `version`, with the archives' checksums read from a `SHA256SUMS` text. */
export function formula(version: string, sumsText: string): string {
  if (!/^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(version)) throw new FormulaError(`invalid version "${version}"`)
  const sums = checksums(sumsText)
  const archives = TARGETS.map(([condition, target]) => {
    const archive = `theway-${target}.tar.gz`
    const sha = sums.get(archive)
    if (!sha) throw new FormulaError(`SHA256SUMS has no line for ${archive}`)
    return `  if ${condition}\n    url "${RELEASES}/v${version}/${archive}"\n    sha256 "${sha}"\n  end`
  })
  return [
    "class Theway < Formula",
    '  desc "Claude Code plugin for workflows of prompts"',
    '  homepage "https://github.com/pixelfactoryio/theway"',
    `  version "${version}"`,
    '  license "MIT"',
    "",
    archives.join("\n\n"),
    "",
    "  def install",
    '    bin.install "theway"',
    "  end",
    "",
    "  def caveats",
    "    <<~EOS",
    "      Run `theway install` to install the Claude Code plugin, and again after each upgrade.",
    "    EOS",
    "  end",
    "",
    "  test do",
    '    assert_equal version.to_s, shell_output("#{bin}/theway --version").strip',
    "  end",
    "end",
    "",
  ].join("\n")
}

if (import.meta.main) {
  try {
    const [version, sumsPath] = process.argv.slice(2)
    if (!version || !sumsPath) throw new FormulaError("usage: homebrew-formula.ts <version> <SHA256SUMS path>")
    if (!existsSync(sumsPath)) throw new FormulaError(`${sumsPath} not found`)
    process.stdout.write(formula(version, readFileSync(sumsPath, "utf-8")))
  } catch (err) {
    if (!(err instanceof FormulaError)) throw err
    console.error(err.message)
    process.exit(1)
  }
}
