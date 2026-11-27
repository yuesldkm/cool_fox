[CmdletBinding()]
param(
    [string]$PackageDir = (Split-Path -Parent $PSScriptRoot),
    [string]$GameDir,
    [ValidatePattern('^[a-zA-Z0-9][a-zA-Z0-9_-]{0,59}$')][string]$RunId,
    [string]$SeedFrom,
    [switch]$LauncherDefaults,
    [switch]$DrawTrace,
    [switch]$Inspect
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$package = (Resolve-Path -LiteralPath $PackageDir).Path
$launcher = Join-Path $package 'Play-VIctory.cmd'
if (!(Test-Path -LiteralPath $launcher -PathType Leaf)) { throw "Missing $launcher" }
$runner = Join-Path $package 'victory-3d-rtx-pareto-residency.exe'
if (!(Test-Path -LiteralPath $runner -PathType Leaf)) { $runner = Join-Path $package 'target\release\victory.exe' }
$diagnosticsSwitch = Select-String -LiteralPath $launcher -Pattern 'VICTORY_DIAGNOSTICS_EXE' -SimpleMatch -Quiet
if ($DrawTrace -and !$diagnosticsSwitch) { throw 'This package predates the F8 draw trace.' }
if ($DrawTrace -or ($diagnosticsSwitch -and !$LauncherDefaults -and $env:VICTORY_DIAGNOSTICS_EXE -eq '1')) {
    $runner = Join-Path $package 'target\diag\victory.exe'
}
if (!(Test-Path -LiteralPath $runner -PathType Leaf)) { throw "Missing $runner" }

$tag = (Get-Date -Format 'yyyyMMdd-HHmmss') + '-' + [guid]::NewGuid().ToString('N').Substring(0, 8)
if (!$RunId) { $RunId = $tag }
$checks = Join-Path $env:LOCALAPPDATA 'VIctory\cache-checks'
$cache = Join-Path $checks "run-$RunId"
$reused = Test-Path -LiteralPath $cache -PathType Container
if ($SeedFrom -and $reused) { throw 'Choose a new RunId when seeding from an existing cache.' }

if ($SeedFrom) {
    $source = (Resolve-Path -LiteralPath $SeedFrom).Path
    # Copy only derived shader data and pipeline files. All writes are to the test directory.
    $sourceShaders = Join-Path $source 'shaders'
    if (Test-Path -LiteralPath $sourceShaders -PathType Container) {
        $targetShaders = Join-Path $cache 'shaders'
        & robocopy.exe $sourceShaders $targetShaders /E /XJ /R:0 /W:0 /NFL /NDL /NJH /NJS | Out-Null
        if ($LASTEXITCODE -ge 8) { throw "Copying the shader cache failed with code $LASTEXITCODE" }
    }
    $targetPipelines = Join-Path $cache 'pipelines'
    New-Item -ItemType Directory -Path $targetPipelines -Force | Out-Null
    foreach ($name in 'host-pipelines.bin', 'host-pipelines.next', 'early-pipelines.txt', 'slow-pipelines.txt') {
        $file = Join-Path $source "pipelines\$name"
        if (Test-Path -LiteralPath $file -PathType Leaf) { Copy-Item -LiteralPath $file -Destination $targetPipelines }
    }
}

$logDir = Join-Path $checks 'reports'
New-Item -ItemType Directory -Path $logDir -Force | Out-Null
$log = Join-Path $logDir "$RunId-$tag.log"
$changed = @{}
function Set-SessionVariable([string]$Name, $Value) {
    if (!$changed.ContainsKey($Name)) { $changed[$Name] = [Environment]::GetEnvironmentVariable($Name, 'Process') }
    if ($null -eq $Value) { $Value = [NullString]::Value }
    [Environment]::SetEnvironmentVariable($Name, $Value, 'Process')
}

Push-Location -LiteralPath $package
try {
    $pathVariables = 'VICTORY_GAME_DIR', 'VICTORY_DATA_DIR', 'VICTORY_CONFIG', 'VICTORY_CACHE_DIR', 'VICTORY_TEST_TITLES'
    if ($LauncherDefaults) {
        Get-ChildItem Env:VICTORY_* | Where-Object { $_.Name -notin $pathVariables } | ForEach-Object {
            Set-SessionVariable $_.Name $null
        }
    }
    if ($GameDir) { Set-SessionVariable 'VICTORY_GAME_DIR' $GameDir }
    if (!$env:VICTORY_GAME_DIR) { Set-SessionVariable 'VICTORY_GAME_DIR' (Join-Path $package '..\GTA6.Xbox.v1.0.2.1') }
    Set-SessionVariable 'VICTORY_CACHE_DIR' $cache
    Set-SessionVariable 'VICTORY_FRAME_PROFILE' '1'
    Set-SessionVariable 'VICTORY_LOG' 'warn,victory_gpu::cache_audit=info,victory_gpu::pipeline=info,victory_gpu::frame_profile=info,victory_gpu::bake_sources=info,victory_gpu::tile_dispatch=info,victory_gpu::ambient=info'
    if ($DrawTrace) {
        Set-SessionVariable 'VICTORY_DIAGNOSTICS_EXE' '1'
        Set-SessionVariable 'VICTORY_DRAW_TRACE_DIR' (Join-Path $logDir "$RunId-$tag-draws")
        Set-SessionVariable 'VICTORY_LOG' "$env:VICTORY_LOG,victory_gpu::draw_audit=info"
    }

    $header = @(
        "Run ID $RunId"
        "Executable $runner"
        "Executable SHA256 $((Get-FileHash -LiteralPath $runner -Algorithm SHA256).Hash)"
        "Test cache $cache"
        "Existing test cache $reused"
        "Seed cache $SeedFrom"
        "Launcher defaults $LauncherDefaults"
    )
    if (Test-Path -LiteralPath .\BUILD-COMMIT.txt -PathType Leaf) { $header += "Packaged commit $(Get-Content -LiteralPath .\BUILD-COMMIT.txt)" }
    $header | Tee-Object -FilePath $log
    $settings = 'VICTORY_THIN', 'VICTORY_JOIN_PARTS', 'VICTORY_AMBIENT', 'VICTORY_AMBIENT_AIR', 'VICTORY_TEXTURE_GUARD',
        'VICTORY_TEXTURE_NO_WAIT', 'VICTORY_OUTPUT', 'VICTORY_RENDER_SCALE', 'VICTORY_TARGET_VARIANTS', 'VICTORY_BAKE_SOURCES',
        'VICTORY_DISPATCH_SPLIT', 'VICTORY_SCENE_INPUT_WAIT', 'VICTORY_PIPELINE_WAIT_MS', 'VICTORY_SCREEN_WAIT_MS', 'VICTORY_WAVE_WIDE'
    foreach ($name in $settings) {
        $value = [Environment]::GetEnvironmentVariable($name, 'Process')
        if ($null -ne $value) { "Override $name=$value" | Tee-Object -FilePath $log -Append }
    }
    & $runner config | Tee-Object -FilePath $log -Append
    if ($LASTEXITCODE -ne 0) { throw 'The selected executable could not resolve its configuration.' }
    Write-Host "Report $log"
    if ($DrawTrace) { Write-Host "Hold F8 in the focused game window until a draw trace is armed. Trace folder $env:VICTORY_DRAW_TRACE_DIR" }
    if (!$Inspect) {
        & cmd.exe /d /c '.\Play-VIctory.cmd 2>&1' | Tee-Object -FilePath $log -Append
        if ($LASTEXITCODE -ne 0) { throw "VIctory exited with code $LASTEXITCODE" }
    }
} finally {
    Pop-Location
    foreach ($name in $changed.Keys) {
        $value = $changed[$name]
        if ($null -eq $value) { $value = [NullString]::Value }
        [Environment]::SetEnvironmentVariable($name, $value, 'Process')
    }
}
