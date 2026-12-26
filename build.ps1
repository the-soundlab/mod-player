# Baut den MOD Player in der Visual-Studio-Entwicklerumgebung.
# wxDragon kompiliert wxWidgets aus dem Quellcode und braucht dafür cl, CMake und Ninja im PATH.
#
#   .\build.ps1                      -> cargo build --release
#   .\build.ps1 build -p wxdragon    -> beliebige cargo-Argumente
param([Parameter(ValueFromRemainingArguments = $true)] [string[]]$CargoArgs)

$ErrorActionPreference = 'Stop'

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$vs = $null
if (Test-Path $vswhere) {
    $vs = & $vswhere -latest -prerelease -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
}
if (-not $vs) { throw 'Visual Studio mit C++-Workload wurde nicht gefunden.' }

& (Join-Path $vs 'Common7\Tools\Launch-VsDevShell.ps1') -Arch amd64 -HostArch amd64 -SkipAutomaticLocation | Out-Null

# Rust/Cargo aus der Benutzerumgebung sicherstellen
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if (($env:Path -split ';') -notcontains $cargoBin) { $env:Path = "$cargoBin;$env:Path" }

Set-Location $PSScriptRoot
if (-not $CargoArgs -or $CargoArgs.Count -eq 0) { $CargoArgs = @('build', '--release') }
# cargo schreibt Fortschritt nach stderr; das darf in PowerShell 5.1 kein Abbruch sein.
$ErrorActionPreference = 'Continue'
& cargo @CargoArgs
exit $LASTEXITCODE
