# Installs or updates clipsync on Windows, then opens it. Safe to run again.
#   irm https://raw.githubusercontent.com/AskAlice/clipsync/main/setup.ps1 | iex
if (-not $PSScriptRoot) {
    # Piped to iex: get the source, then run the copy in it. A child scope keeps these settings out of the caller's shell.
    & {
        $ErrorActionPreference = 'Stop'
        $ProgressPreference = 'SilentlyContinue'
        $dir = Join-Path $env:TEMP "clipsync-$([guid]::NewGuid())"
        New-Item -ItemType Directory $dir | Out-Null
        try {
            Write-Host '==> Downloading clipsync'
            Invoke-WebRequest -UseBasicParsing https://github.com/AskAlice/clipsync/archive/refs/heads/main.zip -OutFile "$dir\src.zip"
            Expand-Archive "$dir\src.zip" $dir
            powershell -NoProfile -ExecutionPolicy Bypass -File "$dir\clipsync-main\setup.ps1"
        } finally {
            Remove-Item $dir -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
    return
}

$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
function Check($what) { if ($LASTEXITCODE) { throw "$what failed ($LASTEXITCODE)" } }

$env:Path += ";$HOME\.cargo\bin"
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
if (-not ((Test-Path $vswhere) -and (& $vswhere -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath))) {
    Write-Host '==> Installing the Visual Studio C++ build tools (several GB)'
    winget install --exact --id Microsoft.VisualStudio.2022.BuildTools --accept-package-agreements --accept-source-agreements --override '--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended'
    Check 'Installing the build tools'
}
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Host '==> Installing Rust'
    winget install --exact --id Rustlang.Rustup --accept-package-agreements --accept-source-agreements
    Check 'Installing Rust'
}

Write-Host '==> Building and installing clipsync'
# Windows can't replace a program while it runs.
Get-Process clipsync -ErrorAction SilentlyContinue | Stop-Process -Force -PassThru | Wait-Process
# --root: the login entry below needs to know where it is.
cargo install --locked --path desktop --root "$HOME\.cargo"
Check 'Building clipsync'
$exe = "$HOME\.cargo\bin\clipsync.exe"

# Start it again if it was set to run at login. This has to match set_syncing in desktop/src/setup.rs.
if ((Get-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Run).clipsync) {
    Start-Process conhost.exe "--headless `"$exe`" run"
}
if (-not [Console]::IsInputRedirected -and -not [Console]::IsOutputRedirected) { & $exe }
Write-Host '==> Installed. Open it any time in a new terminal with: clipsync'
