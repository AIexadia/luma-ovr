# Updates the finished app in a folder of its own, on real Windows: a plain
# update, one with a file in use, one that was interrupted, and one while closing.
# Run it as: tests/update.ps1 "dist/Luma OVR". SteamVR and the app must be closed.
param([Parameter(Mandatory)] [string] $Built)
$ErrorActionPreference = 'Stop'
$top = Join-Path ([IO.Path]::GetTempPath()) "luma-ovr-swap-$PID"
$app = Join-Path $top 'app'
$exe = Join-Path $app 'Luma OVR.exe'
$new = Join-Path $app 'update/new'

function Running { @(Get-Process 'Luma OVR' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe -or $_.Path -like "$app*" }) }
function Stop-App { Running | Stop-Process -Force; Until 'the app is gone' { -not (Running) } }
function Check($what, $ok) { if (-not $ok) { Get-Content "$app/log.txt" -ErrorAction SilentlyContinue; throw "Not so: $what" }; Write-Host "ok: $what" }
function Until($what, $test) {
    $end = (Get-Date).AddSeconds(30)
    # Files may be on the move while they are looked at.
    while (-not $(try { & $test } catch { $false })) { if ((Get-Date) -gt $end) { Check $what $false }; Start-Sleep -Milliseconds 200 }
    Write-Host "ok: $what"
}
# Every file of the app, without what is the person's or temporary.
function State($folder) {
    $start = (Get-Item $folder).FullName.Length + 1
    (Get-ChildItem $folder -Recurse -File | ForEach-Object { @{ Name = $_.FullName.Substring($start); Path = $_.FullName } } |
        Where-Object { $_.Name -notmatch '^(update[\\/]|voice[\\/]|log\.txt|settings\.json)' } | Sort-Object { $_.Name } |
        ForEach-Object { "$($_.Name) $((Get-FileHash -LiteralPath $_.Path).Hash)" }) -join "`n"
}
function Fresh {
    if (Test-Path $top) { Remove-Item $top -Recurse -Force }
    $null = New-Item $top -ItemType Directory
    Copy-Item $Built $app -Recurse
    Set-Content "$app/settings.json" '{"grip_force": 0.6}' -NoNewline
    $null = New-Item "$app/voice" -ItemType Directory
    Set-Content "$app/voice/model" 'mine'
}
function Stage {
    $null = New-Item "$app/update" -ItemType Directory
    Copy-Item $Built $new -Recurse
    # The same app, but every file can be told apart.
    Get-ChildItem $new -Recurse -File | Where-Object Extension -in '.exe', '.dll', '.txt', '.json', '.vrmanifest' | ForEach-Object { Add-Content $_.FullName ' ' -NoNewline }
    Set-Content "$new/licenses/New.txt" 'new'
    Set-Content "$app/update/version" '99.0.0' -NoNewline
    $script:after = State $new
    if (-not $after) { throw 'Nothing to compare with' }
}
function Check-Mine { Check 'settings and the speech model are untouched' ((Get-Content "$app/settings.json") -match '0\.6' -and (Get-Content "$app/voice/model") -eq 'mine') }

try {
    Write-Host '--- A plain update'
    Fresh; Stage
    $first = Start-Process $exe -PassThru
    Until 'the old version closed' { $first.HasExited }
    Until 'the new version runs' { (Running).Count -eq 1 }
    Check 'every file is new' ((State $app) -eq $after)
    Until 'nothing is left behind' { -not (Test-Path "$app/update") }
    Check 'it still runs' ((Running).Count -eq 1)
    Check-Mine
    Stop-App

    Write-Host '--- A file in use'
    Fresh; Stage
    $before = State $app
    $lock = [IO.File]::Open("$app/licenses/OpenVR.txt", 'Open', 'Read', 'Read')
    $first = Start-Process $exe -PassThru
    Until 'it says so' { (Get-Content "$app/log.txt" -ErrorAction SilentlyContinue) -match 'could not be put in place' }
    Check 'the old version runs on' (-not $first.HasExited)
    $lock.Dispose()
    Check 'every file is the old one' ((State $app) -eq $before)
    Stop-App
    $null = Start-Process $exe -PassThru
    Until 'the next start does it' { (State $app) -eq $after }
    Stop-App
    Check-Mine

    Write-Host '--- Interrupted halfway'
    Fresh; Stage
    $null = New-Item "$app/update/old" -ItemType Directory
    Move-Item "$app/app.vrmanifest" "$app/update/old/"
    Move-Item "$new/app.vrmanifest" "$app/"
    Move-Item "$app/openvr_api.dll" "$app/update/old/"
    $null = Start-Process $exe -PassThru
    Until 'the next start finishes it' { (State $app) -eq $after }
    Until 'the new version runs' { (Running).Count -eq 1 }
    Stop-App

    Write-Host '--- While closing'
    Fresh
    $first = Start-Process $exe -PassThru
    Until 'it waits for SteamVR' { $first.Refresh(); $first.MainWindowHandle -ne 0 }
    Stage
    $null = $first.CloseMainWindow()
    Until 'it closed' { $first.HasExited }
    Check 'every file is new' ((State $app) -eq $after)
    Start-Sleep 1
    Check 'it did not start again by itself' (-not (Running))
    Check-Mine
} finally {
    Running | Stop-Process -Force
    Start-Sleep -Milliseconds 500
    Remove-Item $top -Recurse -Force -ErrorAction SilentlyContinue
}
