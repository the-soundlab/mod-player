# Baut die Dateien für eine Veröffentlichung in einem neutralen Ordner (Vorgabe C:\Build) und legt
# sie mit Prüfsummen nach release\<Version>\.
#
# Warum nicht einfach make_dist.ps1: Rust, LAME und wxWidgets schreiben die Pfade ihrer Quelldateien
# in das fertige Programm. Liegt das Projekt unter C:\Users\<Name>, steht dieser Name darin. Hier
# liegen Projekt, Rust-Bibliotheken und wxWidgets alle im neutralen Ordner. Am Ende sucht das Skript
# den Windows-Benutzernamen in allen Dateien und bricht ab, wenn es ihn findet.
#
#   .\tools\make_release.ps1                 -> Stand des Zweigs main bauen, prüfen, ablegen
#   .\tools\make_release.ps1 -BuildRoot D:\B -> anderer Ordner
#
# Heruntergeladen wird nichts: Voraussetzung ist, dass das Projekt hier schon einmal gebaut wurde
# (make_dist.ps1). Beim ersten Mal wird wxWidgets zweimal vollständig gebaut, das dauert.
# -Jobs begrenzt die gleichzeitigen Übersetzer (jeder braucht einige hundert MB Arbeitsspeicher).
param([string]$BuildRoot = 'C:\Build', [string]$Branch = 'main', [int]$Jobs = 4)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$name = Split-Path $root -Leaf
$git = (Get-Command git -ErrorAction SilentlyContinue).Source
if (-not $git) {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    $vs = & $vswhere -latest -prerelease -products * -property installationPath
    $git = Join-Path $vs 'Common7\IDE\CommonExtensions\Microsoft\TeamFoundation\Team Explorer\Git\cmd\git.exe'
}
if (& $git -C $root status --porcelain) { throw 'Es gibt nicht gespeicherte Änderungen. Erst committen.' }

function Copy-Tree([string]$from, [string]$to) {
    if (-not (Test-Path $from)) { throw "$from fehlt: das Projekt erst einmal mit make_dist.ps1 bauen" }
    robocopy $from $to /E /MT:8 /R:1 /W:1 /NFL /NDL /NJH /NJS /NP | Out-Null
    if ($LASTEXITCODE -ge 8) { throw "Kopieren fehlgeschlagen: $from" }
}

# --- Quelltext, Rust-Bibliotheken und wxWidgets in den neutralen Ordner ---
$src = Join-Path $BuildRoot "src\$name"
if (Test-Path $src) {
    & $git -C $src fetch -q origin $Branch
    if ($LASTEXITCODE -ne 0) { throw 'git fetch fehlgeschlagen' }
    & $git -C $src reset -q --hard FETCH_HEAD
} else {
    & $git clone -q --single-branch --branch $Branch $root $src
}
if ($LASTEXITCODE -ne 0) { throw 'Quelltext nicht übernommen' }
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
foreach ($d in 'index', 'cache') { Copy-Tree (Join-Path $cargoHome "registry\$d") (Join-Path $BuildRoot "cargo\registry\$d") }
$wx = Join-Path $BuildRoot 'src\shared-target\release\wxWidgets'
Copy-Tree (Join-Path (Split-Path $root -Parent) 'shared-target\release\wxWidgets') $wx
# Quellpakete, die wegen ihrer Größe nicht im Repository liegen
Get-ChildItem (Join-Path $root 'vendor\lgpl-source') -Filter *.zip | Copy-Item -Destination (Join-Path $src 'vendor\lgpl-source') -Force

# --- Bauen ---
$saved = @{}
foreach ($v in 'CARGO_HOME', 'CARGO_NET_OFFLINE', 'CARGO_BUILD_JOBS', 'WXWIDGETS_DIR') { $saved[$v] = [Environment]::GetEnvironmentVariable($v) }
try {
    $env:CARGO_HOME = Join-Path $BuildRoot 'cargo'
    $env:CARGO_NET_OFFLINE = 'true'
    $env:CARGO_BUILD_JOBS = $Jobs
    $env:WXWIDGETS_DIR = $wx
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $src 'tools\make_dist.ps1')
    if ($LASTEXITCODE -ne 0) { throw "make_dist fehlgeschlagen ($LASTEXITCODE)" }
} finally {
    foreach ($v in $saved.Keys) { [Environment]::SetEnvironmentVariable($v, $saved[$v]) }
}

# --- Benutzername in den fertigen Dateien? (ASCII und UTF-16; in ZIP-Dateien jede Datei einzeln) ---
Add-Type -AssemblyName System.IO.Compression.FileSystem
$words = @($env:USERNAME) + @($env:USERNAME -split '\W+' | Where-Object { $_.Length -ge 4 }) | Select-Object -Unique
$pattern = '(?<![A-Za-z])(' + (($words | ForEach-Object { [regex]::Escape($_) }) -join '|') + ')(?![A-Za-z])'
$latin = [Text.Encoding]::GetEncoding(28591)
function Find-Name([byte[]]$b, [string]$what) {
    $texts = $latin.GetString($b), [Text.Encoding]::Unicode.GetString($b), $(if ($b.Length -gt 1) { [Text.Encoding]::Unicode.GetString($b, 1, $b.Length - 1) } else { '' })
    foreach ($t in $texts) {
        $m = [regex]::Match($t, $pattern)
        if ($m.Success) { "$what`: " + ($t.Substring([math]::Max(0, $m.Index - 30), [math]::Min(90, $t.Length - [math]::Max(0, $m.Index - 30))) -replace '[^\x20-\x7e]', '.') }
    }
}
$version = (Select-String -Path (Join-Path $src 'Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$dist = Join-Path $src 'dist'
$files = @(Get-ChildItem $dist -File | Where-Object { $_.Name -match [regex]::Escape($version) -or $_.Name -match '^libopenmpt.*\.zip$' })
$hits = @()
$checked = 0
foreach ($f in $files | Where-Object { $_.Name -notmatch '^libopenmpt' }) {
    $hits += Find-Name ([IO.File]::ReadAllBytes($f.FullName)) $f.Name
    $checked++
    if ($f.Extension -eq '.zip') {
        $z = [IO.Compression.ZipFile]::OpenRead($f.FullName)
        foreach ($e in $z.Entries) {
            $ms = New-Object IO.MemoryStream
            $st = $e.Open(); $st.CopyTo($ms); $st.Dispose()
            $hits += Find-Name $ms.ToArray() "$($f.Name)\$($e.FullName)"
            $checked++
        }
        $z.Dispose()
    }
}
if ($hits) { $hits | ForEach-Object { Write-Host $_ }; throw 'Der Benutzername steht noch in den Dateien, nichts abgelegt.' }
Write-Host "Benutzername gesucht in $checked Dateien: kein Treffer"

# --- Ablegen, mit Prüfsummen ---
$out = Join-Path $root "release\$version"
New-Item -ItemType Directory -Force $out | Out-Null
$sums = foreach ($f in $files | Sort-Object Name -Descending) {
    # GitHub ersetzt Sonderzeichen wie „+“ in Dateinamen
    $n = if ($f.Name -match '^libopenmpt') { "$name-$version-LGPL-Quelltext.zip" } else { $f.Name }
    Copy-Item $f.FullName (Join-Path $out $n) -Force
    "$((Get-FileHash (Join-Path $out $n)).Hash.ToLower())  $n"
}
[IO.File]::WriteAllText((Join-Path $out 'SHA256SUMS.txt'), ($sums -join "`n") + "`n", (New-Object Text.UTF8Encoding $false))
Write-Host "Fertig: $out"
$sums | ForEach-Object { Write-Host "  $_" }
exit 0
