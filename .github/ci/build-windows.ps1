# Made by Nordan
$ErrorActionPreference = 'Stop'
cargo check --target aarch64-pc-windows-msvc --locked -p windowcraft-app -p windowcraft-cli
if ($LASTEXITCODE) { throw 'ARM64 check failed.' }
cargo test --locked -p windowcraft-app --lib render_pages -- --ignored
if ($LASTEXITCODE) { throw 'UI rendering failed.' }
foreach ($theme in 'dark','light') {
    foreach ($page in 'applications','tweaks','system','updates','iso','time-machine','inspector','extensions','settings','drawer') {
        if ((Get-Item "target/pages-preview/$page-$theme.png").Length -lt 1024) { throw "Empty render for $page $theme." }
    }
}
cargo build --release --locked
if ($LASTEXITCODE) { throw 'Release build failed.' }
./packaging/build.ps1 -Architecture x64 -SkipBuild
./packaging/build.ps1 -Architecture arm64
