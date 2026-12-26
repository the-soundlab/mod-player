# Holt die drei DLLs der Visual-C++-Runtime nach vendor\vcruntime, die neben dem Programm
# ausgeliefert werden (msvcp140.dll, vcruntime140.dll, vcruntime140_1.dll).
#
#   .\tools\get_vcruntime.ps1           -> nur, wenn sie fehlen
#   .\tools\get_vcruntime.ps1 -Force    -> neu holen (etwa nach einem Update von Visual Studio)
#
# Sie liegen mit Absicht nicht im Repository: Microsoft erlaubt die Weitergabe zusammen mit
# einem Programm, sie stehen aber nicht unter der Lizenz dieses Projekts. Quelle ist die
# Visual-Studio-Installation, die zum Bauen ohnehin nötig ist (Ordner VC\Redist\MSVC).
# make_dist.ps1 ruft dieses Skript selbst auf. Heruntergeladen wird nichts.
param([switch]$Force)

$ErrorActionPreference = 'Stop'
$names = 'msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll'
$target = Join-Path (Split-Path $PSScriptRoot -Parent) 'vendor\vcruntime'
$missing = @($names | Where-Object { -not (Test-Path (Join-Path $target $_)) })
if (-not $Force -and $missing.Count -eq 0) { return }

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$vs = $null
if (Test-Path $vswhere) {
    $vs = & $vswhere -latest -prerelease -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
}
if (-not $vs) { throw 'Visual Studio mit C++-Workload wurde nicht gefunden.' }

# neueste Runtime: VC\Redist\MSVC\<Version>\x64\Microsoft.VC<nnn>.CRT
$source = Get-ChildItem (Join-Path $vs 'VC\Redist\MSVC') -Directory |
    Where-Object { $_.Name -match '^\d+(\.\d+)+$' } |
    Sort-Object { [version]$_.Name } -Descending |
    ForEach-Object { Get-ChildItem (Join-Path $_.FullName 'x64') -Directory -Filter 'Microsoft.VC*.CRT' -ErrorAction SilentlyContinue } |
    Select-Object -First 1
if (-not $source) { throw "Keine Runtime unter $vs\VC\Redist\MSVC gefunden (im Visual Studio Installer den Workload Desktopentwicklung mit C++ installieren)." }

New-Item -ItemType Directory -Force $target | Out-Null
foreach ($n in $names) { Copy-Item (Join-Path $source.FullName $n) $target -Force }
Write-Host "Visual-C++-Runtime $((Get-Item (Join-Path $target $names[0])).VersionInfo.FileVersion) nach vendor\vcruntime kopiert"