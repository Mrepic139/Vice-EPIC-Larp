@echo off
rem Puts back a copy of your saves that Mission Skipper made before a skip. Close the game first, then double-click this.
rem Nothing is deleted: the saves you have now are moved to mission-skip-backups\<time>-before-restore.
setlocal
set "SKIPPER_SELF=%~f0"
set "SKIPPER_ROOT=%~dp0."
powershell -NoProfile -ExecutionPolicy Bypass -Command "& ([scriptblock]::Create(([IO.File]::ReadAllText($env:SKIPPER_SELF) -split '(?m)^#POWERSHELL\r?$', 2)[1])); exit $LASTEXITCODE"
set "CODE=%ERRORLEVEL%"
if not defined SKIPPER_NO_PAUSE pause
exit /b %CODE%
#POWERSHELL
$ErrorActionPreference = 'Stop'
function Stop-Here($text, $code = 1) { Write-Host $text; $global:LASTEXITCODE = $code }
function Get-Sums($dir) {
    $full = (Get-Item -LiteralPath $dir).FullName
    @(Get-ChildItem -LiteralPath $full -Recurse -File -Force | Sort-Object FullName | ForEach-Object {
        $_.FullName.Substring($full.Length) + '|' + (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash })
}
function Test-GameRunning($root) {
    foreach ($p in @(Get-Process -Name larp -ErrorAction SilentlyContinue)) {
        # A game whose folder can't be read counts as this one.
        if (-not $p.Path -or $p.Path.StartsWith($root + '\', [StringComparison]::OrdinalIgnoreCase)) { return $true }
    }
    return $false
}
$root = (Get-Item -LiteralPath $env:SKIPPER_ROOT).FullName.TrimEnd('\')
if (Test-GameRunning $root) { return Stop-Here 'The game is running. Close it first, then run this again. Nothing was changed.' }
$list = @()
foreach ($title in @(Get-ChildItem -LiteralPath (Join-Path $root 'data') -Directory -ErrorAction SilentlyContinue)) {
    $home1 = Join-Path $title.FullName 'mission-skip-backups'
    if (-not (Test-Path -LiteralPath $home1)) { continue }
    foreach ($b in Get-ChildItem -LiteralPath $home1 -Directory) {
        if ($b.Name -like '*.partial' -or -not (Test-Path -LiteralPath (Join-Path $b.FullName 'saves'))) { continue }
        $why = Join-Path $b.FullName 'why.txt'
        $list += [pscustomobject]@{ Title = $title.FullName; Dir = $b.FullName; Name = $b.Name
            Why = $(if (Test-Path -LiteralPath $why) { (Get-Content -LiteralPath $why -TotalCount 1) } else { '' }) }
    }
}
$list = @($list | Sort-Object Name -Descending)
if (-not $list.Count) { return Stop-Here "No Mission Skipper backups were found under $root\data. Keep this file in the Larp folder, beside ViceLarp.exe." }
Write-Host 'Backups, newest first:'
for ($i = 0; $i -lt $list.Count; $i++) { Write-Host ('  {0}. {1}  {2}' -f ($i + 1), $list[$i].Name, $list[$i].Why) }
$n = 0
$typed = Read-Host 'Number to put back (Enter alone stops)'
if (-not [int]::TryParse("$typed", [ref]$n) -or $n -lt 1 -or $n -gt $list.Count) { return Stop-Here 'Stopped. Nothing was changed.' }
$pick = $list[$n - 1]
$saves = Join-Path $pick.Title 'saves'
$new = Join-Path $pick.Title 'saves.restoring'
$old = Join-Path $pick.Title ('mission-skip-backups\{0}-before-restore' -f (Get-Date -Format 'yyyyMMdd-HHmmss-fff'))
$moved = $false
try {
    # The chosen copy is made and checked beside the saves first; only then do two renames swap them.
    if (Test-Path -LiteralPath $new) { Remove-Item -LiteralPath $new -Recurse -Force }
    Copy-Item -LiteralPath (Join-Path $pick.Dir 'saves') -Destination $new -Recurse -Force
    $want = Get-Sums (Join-Path $pick.Dir 'saves')
    if (-not $want.Count -or (Compare-Object $want (Get-Sums $new))) { throw 'the copy differs from the backup' }
    if (Test-GameRunning $root) { throw 'the game was started' }
    [void](New-Item -ItemType Directory -Path $old)
    Set-Content -LiteralPath (Join-Path $old 'why.txt') -Value "the saves as they were before $($pick.Name) was put back" -Encoding ASCII
    if (Test-Path -LiteralPath $saves) { [IO.Directory]::Move($saves, (Join-Path $old 'saves')); $moved = $true }
    [IO.Directory]::Move($new, $saves)
} catch {
    if ($moved -and -not (Test-Path -LiteralPath $saves)) { [IO.Directory]::Move((Join-Path $old 'saves'), $saves) }
    return Stop-Here "Not restored: $($_.Exception.Message). Your saves are as they were."
}
Stop-Here "Done: $($pick.Name) is back. The saves from before are in $old." 0
