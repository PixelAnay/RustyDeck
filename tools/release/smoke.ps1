<#
.SYNOPSIS
  Starts the packaged agent from dist/ in demo mode and checks the served files. Needs no phone.
#>
[CmdletBinding()]
param([string]$PackageDir, [int]$Port = 47690)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
if (-not $PackageDir) {
    $PackageDir = (Get-ChildItem (Join-Path $root 'dist') -Directory -Filter 'rustydeck-*-windows-x64' | Select-Object -First 1).FullName
}
$exe = Join-Path $PackageDir 'rustydeck-agent.exe'
if (-not (Test-Path $exe)) { throw "No agent at $exe" }

$cfg = Join-Path ([IO.Path]::GetTempPath()) ("rd-smoke-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $cfg | Out-Null
$proc = Start-Process -FilePath $exe -WorkingDirectory $PackageDir -PassThru -WindowStyle Hidden `
    -ArgumentList @('--demo', '--no-tray', '--config', $cfg, '--port', "$Port")
$failed = $false
function Get-Code([string]$Path) {
    try { return [int](Invoke-WebRequest -UseBasicParsing -Uri "http://127.0.0.1:$Port$Path" -TimeoutSec 5).StatusCode }
    catch [System.Net.WebException] { if ($_.Exception.Response) { return [int]$_.Exception.Response.StatusCode } else { return -1 } }
}
try {
    $up = $false
    for ($i = 0; $i -lt 50 -and -not $up; $i++) {
        if ($proc.HasExited) { throw "Agent exited early with code $($proc.ExitCode)" }
        if ((Get-Code '/healthz') -eq 200) { $up = $true } else { Start-Sleep -Milliseconds 200 }
    }
    if (-not $up) { throw 'Agent did not answer /healthz in 10 s' }
    foreach ($c in @(@('/healthz', 200), @('/panel/index.html', 200), @('/editor/index.html', 200), @('/api/diagnostics', 401))) {
        $got = Get-Code $c[0]
        $ok = $got -eq $c[1]
        if (-not $ok) { $failed = $true }
        '{0,-22} expected {1} got {2} {3}' -f $c[0], $c[1], $got, $(if ($ok) { 'OK' } else { 'FAIL' })
    }
} finally {
    if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
    Start-Sleep -Milliseconds 300
    Remove-Item -Recurse -Force $cfg -ErrorAction SilentlyContinue
}
if ($failed) { throw 'Smoke test failed' }
Write-Host 'Smoke test passed' -ForegroundColor Green

