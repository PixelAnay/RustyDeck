<#
.SYNOPSIS
  Writes dist/latest.json, the release manifest that rd-update reads. Publishes nothing.
.DESCRIPTION
  Lists the bare agent exe (the self-update asset) with its SHA-256 and size. The file is signed afterwards by
  sign.ps1 (latest.json.minisig); the agent refuses an unsigned or wrongly signed manifest.
.PARAMETER Tag
  Release tag, for example v0.2.0. The version is the tag without the leading v.
.PARAMETER Repo
  GitHub owner/name that hosts the release.
.PARAMETER Notes
  Short plain-text release notes shown by `rustydeck-agent --update`.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^v\d+\.\d+\.\d+([-+][0-9A-Za-z.-]+)?$')][string]$Tag,
    [string]$Repo = 'PixelAnay/RustyDeck',
    [string]$Notes = '',
    [string]$Dist = (Join-Path (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path 'dist')
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$exeName = 'rustydeck-agent-windows-x64.exe'
$exe = Join-Path $Dist $exeName
if (-not (Test-Path $exe)) { throw "Missing $exe. Run package.ps1 first." }
$item = Get-Item $exe
$manifest = [ordered]@{
    version = $Tag.TrimStart('v')
    notes   = $Notes
    assets  = @([ordered]@{
        name   = $exeName
        url    = "https://github.com/$Repo/releases/download/$Tag/$exeName"
        sha256 = (Get-FileHash -Algorithm SHA256 $exe).Hash.ToLowerInvariant()
        size   = $item.Length
    })
}
$out = Join-Path $Dist 'latest.json'
# UTF-8 without BOM, so the signed bytes are exactly what is downloaded.
[IO.File]::WriteAllText($out, ($manifest | ConvertTo-Json -Depth 5), (New-Object Text.UTF8Encoding($false)))
Write-Host "Wrote $out"
