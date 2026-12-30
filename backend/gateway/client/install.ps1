param([Parameter(Mandatory=$true)][string]$Base)
$ErrorActionPreference = "Stop"
$Base = $Base.TrimEnd('/')
if ($Base -notmatch '^https://|^http://(localhost|127\.0\.0\.1):') { throw 'HTTPS required' }
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'Install Rust and Cargo first' }
$dir = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path "$dir/src" -Force | Out-Null
try {
    foreach ($part in 'Cargo.toml','Cargo.lock','main.rs') {
        Invoke-WebRequest -UseBasicParsing -Uri "$Base/client/$part" -OutFile "$dir/$part"
    }
    Move-Item "$dir/main.rs" "$dir/src/main.rs"
    cargo install --locked --path $dir --force
    if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
    Write-Output "Run: ai login $Base"
} finally {
    Remove-Item -LiteralPath $dir -Recurse -Force
}
