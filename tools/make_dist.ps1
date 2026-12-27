# Baut den MOD Player und erzeugt in .\dist das portable ZIP und den Installer.
#
#   .\tools\make_dist.ps1              -> Release-Build von Programm und Setup, ZIP, Installer
#   .\tools\make_dist.ps1 -NoBuild     -> vorhandene EXE-Dateien verpacken
#
# Der Installer ist ein eigenes Setup-Programm (Crate setup\, aufgebaut wie das Setup von
# MIDI Studio): modplayer-pack hängt die Programmdateien an ModPlayer-Setup.exe an.
# Nach Änderungen an den Abhängigkeiten vorher die Lizenzliste erneuern:
#   python -E -P tools\third_party_licenses.py
param([switch]$NoBuild)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
Write-Host "MOD Player $version"

# Build-Ordner von Cargo erfragen (gemeinsamer Ordner laut .cargo\config.toml)
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path $cargo)) { $cargo = 'cargo' }
$meta = & $cargo metadata --format-version 1 --no-deps --offline | ConvertFrom-Json
$bin = Join-Path $meta.target_directory 'release'
# Das Setup wird mit statischer Visual-C++-Runtime gebaut: Es startet auch auf Rechnern ohne
# installierte Runtime, und die Deinstallation sperrt keine DLL im Programmordner. Dafür hat es
# einen eigenen Build-Ordner (wxWidgets dort ein zweites Mal, mit /MT; derselbe wie für das
# Setup von MIDI Studio); die wxWidgets-Quellen kommen aus dem gemeinsamen Build-Ordner.
$staticDir = Join-Path (Split-Path $root -Parent) 'shared-target-static'

# Visual-C++-Runtime zum Beilegen (nicht im Repository, kommt aus der VS-Installation)
& (Join-Path $PSScriptRoot 'get_vcruntime.ps1')

$build = Join-Path $root 'build.ps1'
if (-not $NoBuild) {
    & powershell -NoProfile -ExecutionPolicy Bypass -File $build build --release --package modplayer
    if ($LASTEXITCODE -ne 0) { throw "Build fehlgeschlagen ($LASTEXITCODE)" }
    $env:RUSTFLAGS = '-C target-feature=+crt-static'
    $env:WXWIDGETS_DIR = Join-Path $bin 'wxWidgets'
    try {
        & powershell -NoProfile -ExecutionPolicy Bypass -File $build build --release --package modplayer-setup --target-dir $staticDir --jobs 4
        if ($LASTEXITCODE -ne 0) { throw "Build des Setups fehlgeschlagen ($LASTEXITCODE)" }
    } finally {
        Remove-Item Env:\RUSTFLAGS, Env:\WXWIDGETS_DIR -ErrorAction SilentlyContinue
    }
}
$exe = Join-Path $bin 'ModPlayer.exe'
$stub = Join-Path $staticDir 'release\ModPlayer-Setup.exe'
$pack = Join-Path $staticDir 'release\modplayer-pack.exe'
foreach ($f in $exe, $stub, $pack) { if (-not (Test-Path $f)) { throw "$f fehlt" } }
$stubText = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($stub))
if ($stubText -match '(?i)vcruntime140|msvcp140') { throw "$stub braucht die Visual-C++-Runtime (nicht statisch gebaut)" }

$licenses = Join-Path $root 'installer\THIRD-PARTY-LICENSES.txt'
if (-not (Test-Path $licenses)) { throw "$licenses fehlt (python -E -P tools\third_party_licenses.py)" }

$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force $dist | Out-Null

# --- Quelltext von mpg123 (LGPL), im Quellpaket von libopenmpt ---
$lgplName = 'libopenmpt-0.8.10+release.msvc.zip'
$lgpl = Join-Path $root "vendor\lgpl-source\$lgplName"
if (Test-Path $lgpl) {
    if ((Get-FileHash $lgpl).Hash -ne 'ffa62a4ac10e59d6abb59470306f54d6576ea10ac480c5b9d0e793b4d4616eb7') { throw "$lgplName hat eine falsche Prüfsumme" }
    Copy-Item $lgpl $dist -Force
    Write-Host "mpg123-Quelltext (bei jeder Veröffentlichung mit anbieten): $(Join-Path $dist $lgplName)"
} else {
    Write-Warning "$lgplName fehlt in vendor\lgpl-source. Vor einer Veröffentlichung herunterladen und mit anbieten (LGPL, siehe README.txt dort)."
}

# --- Quelltext von LAME (LGPL, statisch eingebunden) ---
$lame = Join-Path $root 'vendor\lgpl-source\mp3lame-sys-0.2.1.crate'
if ((Get-FileHash $lame).Hash -ne '136782b3290b236e347af0397ae6a90459b53bf648cd25cc982bf4a027621101') { throw "$lame fehlt oder hat eine falsche Prüfsumme" }
$lameZip = Join-Path $dist "ModPlayer-$version-LAME-Quelltext.zip"
Compress-Archive -Path $lame, (Join-Path $root 'vendor\lgpl-source\README.txt') -DestinationPath $lameZip -Force
Write-Host "LAME-Quelltext (bei jeder Veröffentlichung mit anbieten): $lameZip"

# --- Portables Paket ---
$name = "ModPlayer-$version-portabel"
$stage = Join-Path $dist $name
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item $exe $stage
Copy-Item (Join-Path $root 'vendor\libopenmpt\bin\*.dll') $stage
Copy-Item (Join-Path $root 'vendor\vcruntime\*.dll') $stage
Copy-Item (Join-Path $root 'LICENSE'), (Join-Path $root 'NOTICE'), (Join-Path $root 'README.md'), $licenses $stage
$portable = "Diese Datei sorgt dafür, dass der MOD Player Einstellungen, Titelliste und Lautheitswerte in diesem Ordner speichert (settings.json, lautheit.json).`r`nZum Installieren lieber den Installer verwenden; dann liegen sie unter %APPDATA%\ModPlayer.`r`n"
[IO.File]::WriteAllText((Join-Path $stage 'portable.txt'), $portable, (New-Object Text.UTF8Encoding $true))
$zip = Join-Path $dist "$name.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip
Remove-Item -Recurse -Force $stage
Write-Host "Portabel: $zip"

# --- Installer ---
$setup = Join-Path $dist "ModPlayer-Setup-$version.exe"
& $pack --stub $stub --root $root --exe $exe --version $version --out $setup | Select-Object -Last 2
if ($LASTEXITCODE -ne 0) { throw "modplayer-pack fehlgeschlagen ($LASTEXITCODE)" }
Write-Host "Installer: $setup"
