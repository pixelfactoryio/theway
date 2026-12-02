# Installs theway: downloads the release binary for this machine, checks it against the release's SHA256SUMS, then
# runs `theway install` with this script's arguments.
#
#   irm https://github.com/pixelfactoryio/theway/releases/latest/download/install.ps1 | iex
#   & ([scriptblock]::Create((irm https://github.com/pixelfactoryio/theway/releases/latest/download/install.ps1))) --home <path>
#
# $env:THEWAY_VERSION = 'X.Y.Z' installs that release instead of the latest one.
#
# The script never calls `exit`: run through `iex` or as a scriptblock, `exit` would end the user's PowerShell session.
# A failure writes its line to stderr, sets $LASTEXITCODE to 1 and returns; install leaves its own exit code there.

$installArgs = $args

$arch = $env:PROCESSOR_ARCHITECTURE
$target = switch ($arch) {
  'AMD64' { 'x86_64-pc-windows-msvc' }
  'ARM64' { 'aarch64-pc-windows-msvc' }
}
if (-not $target) {
  [Console]::Error.WriteLine("theway: no binary for Windows $arch")
  $global:LASTEXITCODE = 1
  return
}

if ($env:THEWAY_VERSION) {
  $base = "https://github.com/pixelfactoryio/theway/releases/download/v$($env:THEWAY_VERSION)"
} else {
  $base = 'https://github.com/pixelfactoryio/theway/releases/latest/download'
}
$archive = "theway-$target.zip"

# Windows PowerShell 5.1 may not offer TLS 1.2, which GitHub requires.
if ($PSVersionTable.PSVersion.Major -lt 6) {
  [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
}

$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ('theway-' + [System.Guid]::NewGuid().ToString('N'))
$savedProgress = $ProgressPreference
try {
  try {
    New-Item -ItemType Directory -Path $tmp -ErrorAction Stop | Out-Null
  } catch {
    [Console]::Error.WriteLine("theway: could not create $tmp")
    $global:LASTEXITCODE = 1
    return
  }

  # The progress bar slows Invoke-WebRequest down on Windows PowerShell 5.1.
  $ProgressPreference = 'SilentlyContinue'

  foreach ($name in @($archive, 'SHA256SUMS')) {
    $url = "$base/$name"
    try {
      Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile (Join-Path $tmp $name) -ErrorAction Stop
    } catch {
      [Console]::Error.WriteLine("theway: $url was not found; a release may be publishing, try again in a few minutes")
      $global:LASTEXITCODE = 1
      return
    }
  }

  $expected = $null
  foreach ($line in Get-Content -LiteralPath (Join-Path $tmp 'SHA256SUMS')) {
    $fields = $line -split '\s+', 2
    if ($fields.Count -eq 2 -and ($fields[1] -eq $archive -or $fields[1] -eq "*$archive")) {
      $expected = $fields[0]
      break
    }
  }
  $actual = (Get-FileHash -LiteralPath (Join-Path $tmp $archive) -Algorithm SHA256).Hash
  # -ne compares case-insensitively: SHA256SUMS is lowercase, Get-FileHash uppercase.
  if (-not $expected -or $expected -ne $actual) {
    [Console]::Error.WriteLine("theway: checksum mismatch for $archive")
    $global:LASTEXITCODE = 1
    return
  }

  try {
    Expand-Archive -LiteralPath (Join-Path $tmp $archive) -DestinationPath $tmp -ErrorAction Stop
  } catch {
    [Console]::Error.WriteLine("theway: could not extract $archive")
    $global:LASTEXITCODE = 1
    return
  }

  # Only a binary that fails to start is caught, so the install's own exit code stays in $LASTEXITCODE.
  try {
    & (Join-Path $tmp 'theway.exe') install @installArgs
  } catch [System.Management.Automation.ApplicationFailedException] {
    [Console]::Error.WriteLine("theway: theway.exe failed to start")
    $global:LASTEXITCODE = 1
    return
  }
} finally {
  $ProgressPreference = $savedProgress
  Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
}
return
