<#
  Measures the agent's idle memory and CPU on Windows (BLUEPRINT 18.2, M1.12).
  Starts the agent without tray (demo mode unless -Real), optionally keeps one idle WebSocket client subscribed to sys.*,
  and samples working set, private bytes and CPU time once per second.

  Usage: pwsh tools/perf/agent-idle.ps1 -Exe target\release\rustydeck-agent.exe [-Client] [-Seconds 60]
#>
param(
  [Parameter(Mandatory = $true)][string]$Exe,
  [switch]$Client,
  [switch]$Real,
  [int]$Seconds = 60,
  [int]$Port = 47660
)
$ErrorActionPreference = 'Stop'
$cfg = Join-Path $env:TEMP "rd-perf-$Port"
Remove-Item $cfg -Recurse -Force -ErrorAction SilentlyContinue
$args = @('--no-tray', '--port', $Port, '--config', $cfg)
if (-not $Real) { $args = @('--demo') + $args }
$p = Start-Process (Resolve-Path $Exe) -ArgumentList $args -PassThru -WindowStyle Hidden `
  -RedirectStandardOutput "$cfg-out.txt" -RedirectStandardError "$cfg-err.txt"
try {
  Start-Sleep -Seconds 3
  $ws = $null; $bytes = 0L; $recv = $null
  if ($Client) {
    $ws = [System.Net.WebSockets.ClientWebSocket]::new()
    $ws.ConnectAsync([uri]"ws://127.0.0.1:$Port/ws", [Threading.CancellationToken]::None).Wait()
    $send = {
      param($text)
      $b = [Text.Encoding]::UTF8.GetBytes($text)
      $ws.SendAsync([ArraySegment[byte]]::new($b), 'Text', $true, [Threading.CancellationToken]::None).Wait()
    }
    & $send '{"t":"hello","proto":1,"client":{"kind":"browser","app":"perf","webview":"0","device":"d_perf","locale":"en-US","screen":{"w":1280,"h":720,"dpr":1.0,"orientation":"landscape"}},"lastEvt":0}'
    & $send '{"t":"sub","req":1,"topics":[{"topic":"sys.cpu","every":1000},{"topic":"sys.mem","every":1000},{"topic":"sys.net","every":1000},{"topic":"sys.disk","every":1000}]}'
  }
  $buf = [byte[]]::new(65536)
  $p.Refresh()
  $cpu0 = $p.TotalProcessorTime.TotalSeconds
  $t0 = [Diagnostics.Stopwatch]::StartNew()
  $ws_samples = @(); $priv_samples = @()
  $next = 1
  while ($t0.Elapsed.TotalSeconds -lt $Seconds) {
    if ($ws) {
      # Never cancel a pending receive: that aborts the socket. Poll the same task instead.
      if (-not $recv) { $recv = $ws.ReceiveAsync([ArraySegment[byte]]::new($buf), [Threading.CancellationToken]::None) }
      if ($recv.Wait(250)) { $bytes += $recv.Result.Count; $recv = $null }
    } else { Start-Sleep -Milliseconds 250 }
    if ($t0.Elapsed.TotalSeconds -ge $next) {
      $next++
      $p.Refresh()
      $ws_samples += $p.WorkingSet64
      $priv_samples += $p.PrivateMemorySize64
    }
  }
  $p.Refresh()
  $cpuSecs = $p.TotalProcessorTime.TotalSeconds - $cpu0
  $wall = $t0.Elapsed.TotalSeconds
  $mb = { param($v) [math]::Round($v / 1MB, 1) }
  [pscustomobject]@{
    mode              = $(if ($Real) { "real" } else { "demo" })
    client            = [bool]$Client
    seconds           = [math]::Round($wall, 1)
    workingSetAvgMB   = & $mb ($ws_samples | Measure-Object -Average).Average
    workingSetMaxMB   = & $mb ($ws_samples | Measure-Object -Maximum).Maximum
    privateAvgMB      = & $mb ($priv_samples | Measure-Object -Average).Average
    cpuPercentOfCore  = [math]::Round(100 * $cpuSecs / $wall, 3)
    wireBytesPerSec   = [math]::Round($bytes / $wall, 0)
    threads           = $p.Threads.Count
    exeSizeMB         = [math]::Round((Get-Item $p.Path).Length / 1MB, 2)
  } | Format-List
} finally {
  if ($ws) { try { $ws.Dispose() } catch { } }
  Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
}