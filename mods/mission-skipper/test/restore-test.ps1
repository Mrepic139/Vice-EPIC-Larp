# Runs Restore-Mission-Skip-Backup.cmd on made-up saves: the right copy comes back, the old saves are kept, and a
# refusal changes nothing.
param([Parameter(Mandatory)][string]$Work)
$ErrorActionPreference = 'Stop'
$script:fails = 0
function Check($ok, $what) { if ($ok) { "ok    $what" } else { "FAIL  $what"; $script:fails++ } }
function Text($p) { if (Test-Path -LiteralPath $p) { [IO.File]::ReadAllText($p) } else { '<missing>' } }
if (Test-Path -LiteralPath $Work) { Remove-Item -LiteralPath $Work -Recurse -Force }
$larp = Join-Path $Work "Player's Larp (1)"
$title = Join-Path $larp 'data\7952987A'
$bk = Join-Path $title 'mission-skip-backups'
function Put($dir, $text) { [void](New-Item -ItemType Directory -Force "$dir\a b\v1"); [IO.File]::WriteAllText("$dir\a b\v1\0", $text) }
Put "$title\saves" 'now'
[IO.File]::WriteAllText("$title\saves\only-now", 'x')
Put "$bk\20260101-000000-000\saves" 'old'
Put "$bk\20260102-000000-000\saves" 'new'
Put "$bk\20260103-000000-000.partial\saves" 'half'
Copy-Item (Join-Path $PSScriptRoot '..\Restore-Mission-Skip-Backup.cmd') $larp
$env:SKIPPER_NO_PAUSE = '1'
function Run($typed) { $o = $typed | & cmd /c "`"$larp\Restore-Mission-Skip-Backup.cmd`""; $script:code = $LASTEXITCODE; ($o -join "`n") }
$live = "$title\saves\a b\v1\0"

$o = Run ''
Check ($code -ne 0 -and (Text $live) -eq 'now' -and @(Get-ChildItem $bk).Count -eq 3) 'Enter alone changes nothing'
Check ($o -match '1\. 20260102' -and $o -match '2\. 20260101' -and $o -notmatch 'partial') 'lists the whole copies, newest first'
$o = Run '9'
Check ($code -ne 0 -and (Text $live) -eq 'now') 'a number off the list changes nothing'

$held = [IO.File]::Open($live, 'Open', 'Read', 'None')
$o = Run '2'
$held.Close()
Check ($code -ne 0 -and (Text $live) -eq 'now' -and (Test-Path "$title\saves\only-now") -and $o -match 'as they were') 'a save in use: refused, the saves stay'

Copy-Item "$env:SystemRoot\System32\PING.EXE" "$larp\larp.exe"
$game = Start-Process "$larp\larp.exe" '-n 60 127.0.0.1' -PassThru -WindowStyle Hidden
$o = Run '2'
Stop-Process -Id $game.Id -Force; $game.WaitForExit()
Check ($code -ne 0 -and (Text $live) -eq 'now' -and $o -match 'Close it first') 'the game is running: refused'

$o = Run '2'
Check ($code -eq 0 -and (Text $live) -eq 'old' -and -not (Test-Path "$title\saves\only-now")) 'puts the chosen copy back'
$kept = @(Get-ChildItem $bk -Directory -Filter '*-before-restore' | Where-Object { Test-Path "$($_.FullName)\saves" })
Check ($kept.Count -eq 1 -and (Text "$($kept[0].FullName)\saves\a b\v1\0") -eq 'now' -and (Test-Path "$($kept[0].FullName)\saves\only-now")) 'the saves from before are kept whole'
Check ((Text "$bk\20260101-000000-000\saves\a b\v1\0") -eq 'old' -and -not (Test-Path "$title\saves.restoring")) 'the backup itself stays, nothing half done is left'
$o = Run '1'
Check ($code -eq 0 -and (Text $live) -eq 'now') 'and going back again works'
"$fails failed"
exit [int]($fails -ne 0)
