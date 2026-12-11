$ErrorActionPreference = "Stop"

$RootDir = Resolve-Path (Join-Path $PSScriptRoot "..")
Set-Location $RootDir

if (-not (Get-Command npm.cmd -ErrorAction SilentlyContinue)) {
    $progDir = "$env:LOCALAPPDATA\Programs"
    $env:Path = "$progDir\nodejs;$env:Path"
}

$ApiPort = if ($env:WAYFORGE_PORT) { $env:WAYFORGE_PORT } else { "3000" }
Write-Host "[wayforge] Building release API binary..."
cargo build --release -p wayforge-api
if ($LASTEXITCODE -ne 0) { throw "Failed to build wayforge-api" }

$ApiExe = Join-Path $RootDir "target\release\wayforge-api.exe"
Write-Host "[wayforge] Starting API server on http://127.0.0.1:$ApiPort..."
$ApiProc = Start-Process -FilePath $ApiExe -ArgumentList "--port", $ApiPort -PassThru -NoNewWindow

try {
    for ($i = 0; $i -lt 40; $i++) {
        try {
            $resp = Invoke-RestMethod -Uri "http://127.0.0.1:$ApiPort/health" -Method Get -ErrorAction Stop
            if ($resp.status -eq "ok") { break }
        } catch {
            Start-Sleep -Milliseconds 250
        }
    }

    Write-Host "[wayforge] Starting Web UI on http://localhost:5173..."
    npm.cmd --prefix web run dev
} finally {
    if ($ApiProc -and -not $ApiProc.HasExited) {
        Write-Host "[wayforge] Stopping API server (PID $($ApiProc.Id))..."
        Stop-Process -Id $ApiProc.Id -Force -ErrorAction SilentlyContinue
    }
}
