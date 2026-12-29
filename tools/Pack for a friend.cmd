<# : The first lines are for Windows' command prompt, the rest is PowerShell.
@echo off
title Pack VR Overlay for a friend
set "PACK_ME=%~f0"
powershell -NoLogo -NoProfile -Command "& ([scriptblock]::Create((Get-Content -Raw -LiteralPath $env:PACK_ME)))"
set "RESULT=%errorlevel%"
if not "%RESULT%"=="0" pause
exit /b %RESULT%
#>

# Makes "VR Overlay for a friend.zip" beside the app. Only the files named here
# go in, so settings, the log and anything else in this folder stay here.
$ErrorActionPreference = 'Stop'
$files = @(
    'VR Overlay.exe'
    'openvr_api.dll'
    'app.vrmanifest'
    'input/actions.json'
    'input/knuckles.json'
    'input/oculus_touch.json'
    'input/vive_controller.json'
    'licenses/VR Overlay.txt'
    'licenses/OpenVR.txt'
    'licenses/Figtree.txt'
    'licenses/Sora.txt'
)
$readme = @'
VR OVERLAY, TEST VERSION

1. Right-click the zip, choose "Extract All", and open the new folder.
   The app does not work from inside the zip.
2. Start SteamVR.
3. Run "VR Overlay.exe". There is nothing to install.

Windows may say "Windows protected your PC", because the app is new and not
signed. If you trust the person who sent it, press "More info", then "Run anyway".

Point at the screen that appears with a controller. The trigger clicks, and
squeezing the grip hard moves it. Lost it? Open the SteamVR dashboard, choose the
VR Overlay tab and press "Bring all here".

If something goes wrong, close the app and send back "log.txt" from this folder
before you start it again. Each start replaces it.

To remove the app, turn off "Start with SteamVR" in its dashboard tab if you
turned it on, close it, and delete the folder. Pictures you took are in
"VR Overlay" in your Pictures folder.
'@

$part = $null
try {
    $here = Split-Path -Parent $env:PACK_ME
    $zip = Join-Path $here 'VR Overlay for a friend.zip'
    $missing = @($files | Where-Object { -not (Test-Path -LiteralPath (Join-Path $here $_) -PathType Leaf) })
    if ($missing) {
        throw "These files are not in this folder: $($missing -join ', '). Keep this script beside VR Overlay.exe."
    }
    Write-Host 'Packing VR Overlay...'

    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $part = "$zip.part"
    if (Test-Path -LiteralPath $part) { Remove-Item -LiteralPath $part -Force }
    $best = [IO.Compression.CompressionLevel]::Optimal
    $archive = [IO.Compression.ZipFile]::Open($part, 'Create')
    try {
        foreach ($f in $files) {
            $null = [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, (Join-Path $here $f), "VR Overlay/$f", $best)
        }
        $writer = New-Object IO.StreamWriter ($archive.CreateEntry('VR Overlay/Read me first.txt', $best).Open())
        try { $writer.Write(($readme -replace "`r?`n", "`r`n") + "`r`n") } finally { $writer.Dispose() }
    } finally {
        $archive.Dispose()
    }

    # The last zip is replaced only now that the new one is whole.
    Move-Item -LiteralPath $part -Destination $zip -Force
    Write-Host "Done: $zip"
    if (-not $env:CI) { Start-Process explorer.exe "/select,`"$zip`"" }
    exit 0
} catch {
    if ($part -and (Test-Path -LiteralPath $part)) { Remove-Item -LiteralPath $part -Force -ErrorAction SilentlyContinue }
    Write-Host ''
    Write-Host "The zip was not made. $($_.Exception.Message)" -ForegroundColor Red
    exit 1
}
