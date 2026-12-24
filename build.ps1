# Builds the gadgets (wasm), bundles them into the app and writes dist/ + registry/ (gallery).
# Usage: ./build.ps1 [-Owner tu-usuario-github]
param([string]$Owner = "deimisq")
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

# gallery: each version is kept as registry/gadgets/<id>-<version>.wasm and served from the repo, so a gadget
# is published by pushing, without an app release. Files are never overwritten: a cached (older) index.json
# still finds the file and hash it names.
New-Item -ItemType Directory -Force registry/gadgets | Out-Null
$since = @{ media = "0.8.0"; notify = "0.10.0"; http = "0.12.0"; link = "0.12.0" } # permission -> first app version that has it
$index = foreach ($g in $gadgets) {
    $src = [IO.File]::ReadAllText("$PSScriptRoot/gadgets/$g/src/lib.rs", [Text.Encoding]::UTF8)
    $m = [regex]::Match($src, 'gadget!\(r#"(.*?)"#', 'Singleline').Groups[1].Value | ConvertFrom-Json
    $file = "registry/gadgets/$($m.id)-$($m.version).wasm"
    if (!(Test-Path $file)) {
        Copy-Item "dist/$g.wasm" $file
    } elseif ((Get-FileHash $file).Hash -ne (Get-FileHash "dist/$g.wasm").Hash) {
        Write-Warning "$($m.id) ha cambiado pero sigue en la version $($m.version): sube su version para publicarlo"
    }
    # oldest app that has what the gadget uses, so the gallery can say "update the app first"
    $min = [version]$(if ($m.min_app) { $m.min_app } else { "0.0.0" })
    if ($m.settings -and $min -lt [version]"0.7.0") { $min = [version]"0.7.0" }
    if (@($m.settings | Where-Object { $_.type -in "text", "number", "secret" }).Count -and $min -lt [version]"0.12.0") { $min = [version]"0.12.0" }
    foreach ($p in $m.permissions) {
        $p = $p.Split(":")[0] # http:<host>
        if ($since[$p] -and [version]$since[$p] -gt $min) { $min = [version]$since[$p] }
    }
    [ordered]@{
        id = $m.id; name = $m.name; version = $m.version; author = $m.author; description = $m.description; icon = $m.icon
        min_app = $(if ($min -gt [version]"0.0.0") { "$min" } else { "" })
        url = "https://raw.githubusercontent.com/$Owner/deskgadgets/main/$file"
        sha256 = (Get-FileHash $file -Algorithm SHA256).Hash.ToLower()
    }
}
# Windows PowerShell mangles private-use glyphs (icons) when writing: emit every non-ASCII char as \uXXXX
$json = [regex]::Replace((ConvertTo-Json @($index) -Depth 3), '[^\x00-\x7F]', { '\u{0:x4}' -f [int][char]$args[0].Value })
[IO.File]::WriteAllText("$PSScriptRoot/registry/index.json", $json, [Text.UTF8Encoding]::new($false))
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
