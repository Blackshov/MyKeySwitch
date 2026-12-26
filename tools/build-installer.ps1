param(
    [string]$Version
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) {
        throw 'cargo build --release failed'
    }

    if (-not $Version) {
        $manifest = Get-Content 'Cargo.toml' -Raw
        $match = [regex]::Match($manifest, '(?m)^version\s*=\s*"([^"]+)"')
        if (-not $match.Success) {
            throw 'Cannot read version from Cargo.toml'
        }
        $Version = $match.Groups[1].Value
    }

    $candidates = @(
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
        "${env:ProgramFiles(x86)}\Inno Setup 5\ISCC.exe"
    )
    $iscc = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $iscc) {
        $command = Get-Command iscc.exe -ErrorAction SilentlyContinue
        if ($command) {
            $iscc = $command.Source
        }
    }
    if (-not $iscc) {
        throw 'Inno Setup 6 not found. Install it from https://jrsoftware.org/isdl.php or run: winget install JRSoftware.InnoSetup'
    }

    New-Item -ItemType Directory -Force 'dist' | Out-Null
    & $iscc "/DMyAppVersion=$Version" 'installer\MyKeySwitch.iss'
    if ($LASTEXITCODE -ne 0) {
        throw 'ISCC failed'
    }

    $setup = Join-Path $root 'dist\MyKeySwitch-Setup.exe'
    if (-not (Test-Path $setup)) {
        throw "Installer was not created: $setup"
    }
    $hash = (Get-FileHash -Algorithm SHA256 $setup).Hash.ToLowerInvariant()
    $name = Split-Path $setup -Leaf
    Set-Content -Path "$setup.sha256" -Value "$hash *$name" -Encoding ascii
    $portable = Join-Path $root 'dist\MyKeySwitch.exe'
    $stale = "$portable.old"
    if (Test-Path $stale) {
        try {
            Remove-Item $stale -Force -ErrorAction Stop
        }
        catch {
            # The previous portable copy is still running.
        }
    }
    try {
        Copy-Item 'target\release\mykeyswitch.exe' $portable -Force -ErrorAction Stop
    }
    catch {
        if (-not (Test-Path $portable)) {
            throw
        }
        # Windows lets a running executable be renamed but not overwritten.
        Move-Item $portable $stale -Force
        Copy-Item 'target\release\mykeyswitch.exe' $portable -Force
        try {
            Remove-Item $stale -Force -ErrorAction Stop
        }
        catch {
            Write-Host "Portable copy is running; previous build kept at $stale"
        }
    }
    Copy-Item 'README.md' 'dist\README.md' -Force
    Copy-Item 'LICENSE' 'dist\LICENSE' -Force
    Copy-Item 'NOTICE.md' 'dist\NOTICE.md' -Force
    Copy-Item 'USER_GUIDE.pdf' 'dist\USER_GUIDE.pdf' -Force
    Write-Host "Built $setup (version $Version, SHA-256 $hash)"
}
finally {
    Pop-Location
}
