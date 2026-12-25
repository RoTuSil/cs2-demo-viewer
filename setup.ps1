# Called by build.cmd: looks for the tools, offers to install missing ones with winget, builds, and starts the viewer.
#   -Check     only say what is there and what is missing
#   -NoStart   build, but do not start the viewer
param([switch]$Check, [switch]$NoStart)
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot

function Update-Path {
  # What was installed a moment ago is not known to this window yet.
  $all = @($env:Path, [Environment]::GetEnvironmentVariable('Path', 'Machine'), [Environment]::GetEnvironmentVariable('Path', 'User'), "$env:USERPROFILE\.cargo\bin", "$env:ProgramFiles\Go\bin") -join ';'
  $env:Path = (($all -split ';' | Where-Object { $_ } | Select-Object -Unique) -join ';')
}
function Find-Bash {
  # The one of Git for Windows; the bash in System32 belongs to WSL and cannot be used here.
  $places = @("$env:ProgramFiles\Git", "${env:ProgramFiles(x86)}\Git", "$env:LOCALAPPDATA\Programs\Git")
  $git = Get-Command git.exe -ErrorAction SilentlyContinue | Select-Object -First 1
  if ($git) { $d = Split-Path (Split-Path $git.Source); $places += $d, (Split-Path $d) }
  foreach ($p in $places) { if ($p -and (Test-Path -LiteralPath "$p\bin\bash.exe") -and (Test-Path -LiteralPath "$p\usr\bin\patch.exe")) { return "$p\bin\bash.exe" } }
}
function Find-Version([string]$exe, [string[]]$ask) {
  if (-not (Get-Command $exe -ErrorAction SilentlyContinue)) { return $null }
  try { if ((& $exe @ask | Out-String) -match '(\d+)\.(\d+)(\.\d+)?') { return [version]("$($Matches[1]).$($Matches[2])") } } catch { }
  return $null
}
function Find-Cpp {
  $where = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
  if (Test-Path -LiteralPath $where) { return (& $where -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath | Select-Object -First 1) }
}
function Find-Game {
  $app = 'steamapps\common\Counter-Strike Global Offensive\game'; $places = @()
  if ($env:CS2_PATH) { $places += $env:CS2_PATH }
  $steam = (Get-ItemProperty 'HKCU:\Software\Valve\Steam' -ErrorAction SilentlyContinue).SteamPath
  foreach ($s in @($steam, "${env:ProgramFiles(x86)}\Steam") | Where-Object { $_ }) {
    $list = Join-Path $s 'steamapps\libraryfolders.vdf'
    if (Test-Path -LiteralPath $list) { foreach ($m in [regex]::Matches((Get-Content -LiteralPath $list -Raw), '"path"\s+"([^"]+)"')) { $places += Join-Path ($m.Groups[1].Value -replace '\\\\', '\') $app } }
  }
  foreach ($p in $places) { if (Test-Path -LiteralPath "$p\csgo\pak01_dir.vpk") { return $p } }
}
function Get-Missing {
  Update-Path; $l = @()
  $script:bash = Find-Bash
  if (-not $script:bash) { $l += @{ name = 'Git for Windows'; id = 'Git.Git'; size = '0.4 GB' } }
  # Go fetches the exact version it needs by itself from 1.21 on.
  $go = Find-Version 'go' @('version'); if (-not $go -or $go -lt [version]'1.21') { $l += @{ name = 'Go'; id = 'GoLang.Go'; size = '0.3 GB' } }
  $rust = Find-Version 'cargo' @('--version')
  if (-not $rust) { $l += @{ name = 'Rust'; id = 'Rustlang.Rustup'; size = '1.5 GB' } } elseif ($rust -lt [version]'1.95') { $l += @{ name = "Rust 1.95 or later (this is $rust)"; id = 'update'; size = '1.5 GB' } }
  if (-not (Find-Cpp)) { $l += @{ name = 'Visual Studio Build Tools with C++'; id = 'Microsoft.VisualStudio.2022.BuildTools'; size = '7 GB'; more = @('--override', '--quiet --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended') } }
  return , $l
}

Write-Host ''; Write-Host 'CS2 Demo Viewer' -ForegroundColor White
$game = Find-Game
if ($game) { Write-Host "  CS2 found: $game" } else { Write-Host '  CS2 was not found. The viewer can be built, but it needs an installed CS2 to start. If it is in an unusual place, set CS2_PATH to its "game" folder.' -ForegroundColor Yellow }

$missing = Get-Missing
if ($missing.Count -eq 0) { Write-Host '  All tools are there.' }
else {
  Write-Host ''; Write-Host '  These tools are needed for building and are missing:' -ForegroundColor Yellow
  foreach ($m in $missing) { Write-Host ("    {0,-40} about {1}" -f $m.name, $m.size) }
}
if ($Check) { exit ([int]($missing.Count -gt 0)) }

if ($missing.Count -gt 0) {
  if (-not (Get-Command winget -ErrorAction SilentlyContinue)) { Write-Host '  Please install them yourself (see README.md); winget, which could do it, is not on this computer.' -ForegroundColor Red; exit 1 }
  Write-Host ''; $yes = Read-Host '  Install them now with winget, from their makers? By that you accept their licence terms. Windows will ask for permission. [y/N]'
  if ($yes -notmatch '^\s*y') { Write-Host '  Nothing was installed.'; exit 1 }
  foreach ($m in $missing) {
    Write-Host ''; Write-Host "  Installing $($m.name) ..." -ForegroundColor White
    if ($m.id -eq 'update') { & rustup update stable } else { $more = @(); if ($m.more) { $more = $m.more }; & winget install --id $m.id -e --source winget --accept-package-agreements --accept-source-agreements @more }
  }
  $missing = Get-Missing
  if ($missing.Count -gt 0) { Write-Host ''; Write-Host "  Still missing: $(($missing | ForEach-Object { $_.name }) -join ', '). Sign out of Windows and in again, or install by hand, then start this once more." -ForegroundColor Red; exit 1 }
}

Write-Host ''; Write-Host '  Building. The first time takes several minutes.' -ForegroundColor White
& $bash './build.sh'
if ($LASTEXITCODE -ne 0) { Write-Host ''; Write-Host '  The build failed; the reason is above.' -ForegroundColor Red; exit 1 }
if ($NoStart) { exit 0 }
Write-Host ''; Write-Host '  Starting the viewer. From now on open bin\demoview.exe.' -ForegroundColor Green
Start-Process -FilePath (Join-Path $PSScriptRoot 'bin\demoview.exe') -WorkingDirectory $PSScriptRoot
