# Builds the gadgets (wasm), bundles them into the app and writes dist/ + registry/index.json.
# Usage: ./build.ps1 [-Owner tu-usuario-github] [-Tag v0.1.0]
param([string]$Owner = "deimisq", [string]$Tag = "v0.4.0")
$ErrorActionPreference = "Continue"  # cargo writes progress to stderr; failures are checked via $LASTEXITCODE
Set-Location $PSScriptRoot

$gadgets = Get-ChildItem gadgets -Directory | ForEach-Object Name
cargo build --release --target wasm32-unknown-unknown @($gadgets | ForEach-Object { "-p", "gadget-$_" })
if ($LASTEXITCODE) { exit 1 }

$target = (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory
New-Item -ItemType Directory -Force host/bundled, dist | Out-Null
foreach ($g in $gadgets) {
    Copy-Item "$target/wasm32-unknown-unknown/release/gadget_$g.wasm" "host/bundled/$g.wasm"
    Copy-Item "$target/wasm32-unknown-unknown/release/gadget_$g.wasm" "dist/$g.wasm"
}

cargo build --release -p deskgadgets
if ($LASTEXITCODE) { exit 1 }
Copy-Item "$target/release/deskgadgets.exe" dist/DeskGadgets.exe

# gallery index: each entry points at the .wasm attached to the GitHub release
$index = foreach ($g in $gadgets) {
    $src = Get-Content "gadgets/$g/src/lib.rs" -Raw
    $m = [regex]::Match($src, 'gadget!\(r#"(.*?)"#', 'Singleline').Groups[1].Value | ConvertFrom-Json
    [ordered]@{
        id = $m.id; name = $m.name; version = $m.version; author = $m.author; description = $m.description; icon = $m.icon
        url = "https://github.com/$Owner/deskgadgets/releases/download/$Tag/$g.wasm"
        sha256 = (Get-FileHash "dist/$g.wasm" -Algorithm SHA256).Hash.ToLower()
    }
}
# without BOM: JSON parsers reject it
[IO.File]::WriteAllText("$PSScriptRoot/registry/index.json", (ConvertTo-Json @($index) -Depth 3), [Text.UTF8Encoding]::new($false))
# installer (Inno Setup 6), if installed
$uninst = "Software\Microsoft\Windows\CurrentVersion\Uninstall\Inno Setup 6_is1"
$iscc = @("HKCU:\$uninst", "HKLM:\$uninst", "HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Inno Setup 6_is1") |
    ForEach-Object { (Get-ItemProperty $_ -ErrorAction SilentlyContinue).InstallLocation } |
    Where-Object { $_ } | ForEach-Object { Join-Path $_ "ISCC.exe" } | Where-Object { Test-Path $_ } | Select-Object -First 1
if ($iscc) {
    $version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "(.+?)"').Groups[1].Value
    & $iscc /Q "/DAppVersion=$version" installer/DeskGadgets.iss
    if ($LASTEXITCODE) { exit 1 }
} else {
    Write-Warning "Inno Setup 6 no encontrado: no se genera el instalador (winget install JRSoftware.InnoSetup)"
}
Get-ChildItem dist | Select-Object Name, @{n = "KB"; e = { [math]::Round($_.Length / 1KB) } }
