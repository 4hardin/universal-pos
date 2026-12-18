param([switch]$Dev)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
$profileName = if ($Dev) { 'dev' } else { 'wasm' }
$artifact = if ($Dev) { 'debug' } else { 'wasm' }
cargo build --locked -p pos-ui --target wasm32-unknown-unknown --profile $profileName
if ($LASTEXITCODE) { throw "Leptos build failed" }
New-Item -ItemType Directory -Force -Path 'ui/dist' | Out-Null
Copy-Item -Recurse -Force 'ui/public/*' 'ui/dist/'
node scripts/assets.mjs
if ($LASTEXITCODE) { throw "Asset bundling failed" }
$extra = if ($Dev) { @() } else { @('--remove-name-section','--remove-producers-section') }
wasm-bindgen @extra --target web --no-typescript --out-dir ui/dist --out-name pos "target/wasm32-unknown-unknown/$artifact/pos_ui.wasm"
if ($LASTEXITCODE) { throw "Wasm binding generation failed" }
