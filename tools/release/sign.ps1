<#
.SYNOPSIS
  Signs the release files with minisign-compatible signatures (rsign2). Publishes nothing.
.DESCRIPTION
  Signs the files in dist/ that users or the agent verify: the zip, the APK, the bare agent exe, SHA256SUMS.txt and
  latest.json. Each gets a `<file>.minisig` next to it.
  The secret key comes from the environment, never from the repository:
    MINISIGN_SECRET_KEY       full text of the secret key file (minisign.key)
    MINISIGN_PASSWORD         its password, if it has one (optional)
  Without MINISIGN_SECRET_KEY the script warns and signs nothing, and exits 0 so an unsigned DRAFT can still be
  produced. Pass -Require to make that an error (use it before publishing).
  The `rsign` program (cargo install rsign2 --version =0.6.7 --locked) must be on PATH.
#>
[CmdletBinding()]
param(
    [string]$Dist = (Join-Path (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path 'dist'),
    [switch]$Require
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if (-not $env:MINISIGN_SECRET_KEY) {
    if ($Require) { throw 'MINISIGN_SECRET_KEY is not set.' }
    Write-Warning 'MINISIGN_SECRET_KEY is not set: nothing was signed. The draft will have no .minisig files.'
    exit 0
}
if (-not (Get-Command rsign -ErrorAction SilentlyContinue)) { throw 'rsign is not on PATH (cargo install rsign2 --version =0.6.7 --locked).' }

$patterns = 'rustydeck-*-windows-x64.zip', 'rustydeck.apk', 'rustydeck-agent-windows-x64.exe', 'SHA256SUMS.txt', 'latest.json'
$files = foreach ($pat in $patterns) { Get-ChildItem -Path $Dist -Recurse -File -Filter $pat }
if (-not $files) { throw "No release files found in $Dist" }

$keyFile = Join-Path ([IO.Path]::GetTempPath()) ("rd-minisign-" + [Guid]::NewGuid().ToString('N') + '.key')
try {
    [IO.File]::WriteAllText($keyFile, $env:MINISIGN_SECRET_KEY)
    foreach ($f in $files) {
        $sig = "$($f.FullName).minisig"
        $comment = "RustyDeck $($f.Name)"
        # The password goes in on stdin (an empty line when the key has none). It never appears on a command line.
        $env:MINISIGN_PASSWORD | & rsign sign -s $keyFile -x $sig -t $comment $f.FullName | Out-Null
        if ($LASTEXITCODE -ne 0 -or -not (Test-Path $sig)) { throw "Signing failed for $($f.Name)" }
        Write-Host "signed $($f.Name)"
    }
} finally {
    if (Test-Path $keyFile) { Remove-Item -Force $keyFile }
}
