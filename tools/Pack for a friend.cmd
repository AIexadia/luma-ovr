<# : The first lines are for Windows' command prompt, the rest is PowerShell.
@echo off
title Pack Luma OVR
set "PACK_ME=%~f0"
powershell -NoLogo -NoProfile -Command "& ([scriptblock]::Create((Get-Content -Raw -LiteralPath $env:PACK_ME)))"
set "RESULT=%errorlevel%"
if not "%RESULT%"=="0" pause
exit /b %RESULT%
#>

# Makes "Builds\Luma OVR <version>.zip" beside the app. Only the files named
# here go in, so settings, the log and anything else in this folder stay here.
$ErrorActionPreference = 'Stop'
$files = @(
    'Luma OVR.exe'
    'openvr_api.dll'
    'app.vrmanifest'
    'input/actions.json'
    'input/knuckles.json'
    'input/oculus_touch.json'
    'input/vive_controller.json'
    'licenses/Luma OVR.txt'
    'licenses/OpenVR.txt'
    'licenses/Figtree.txt'
    'licenses/Sora.txt'
)
$readme = @'
LUMA OVR, TEST VERSION

1. Right-click the zip, choose "Extract All", and open the new folder.
   The app does not work from inside the zip.
2. Start SteamVR.
3. Run "Luma OVR.exe". There is nothing to install.

Windows may say "Windows protected your PC", because the app is new and not
signed. If you trust the person who sent it, press "More info", then "Run anyway".

Point at the screen that appears with a controller. The trigger clicks, and
squeezing the grip hard moves it. Lost it? Open the SteamVR dashboard, choose the
Luma OVR tab and press "Bring all here".

If something goes wrong, close the app and send back "log.txt" from this folder
before you start it again. Each start replaces it.

To remove the app, turn off "Start with SteamVR" in its dashboard tab if you
turned it on, close it, and delete the folder. Pictures you took are in
"Luma OVR" in your Pictures folder.
'@

$part = $null
try {
    $here = Split-Path -Parent $env:PACK_ME
    $missing = @($files | Where-Object { -not (Test-Path -LiteralPath (Join-Path $here $_) -PathType Leaf) })
    if ($missing) {
        throw "These files are not in this folder: $($missing -join ', '). Keep this script beside Luma OVR.exe."
    }
    $version = [Diagnostics.FileVersionInfo]::GetVersionInfo((Join-Path $here 'Luma OVR.exe')).ProductVersion
    if ($version -notmatch '^\d+(\.\d+)+$') { throw "Luma OVR.exe does not say which version it is." }
    Write-Host "Packing Luma OVR $version..."
    $builds = Join-Path $here 'Builds'
    $null = [IO.Directory]::CreateDirectory($builds)
    $zip = Join-Path $builds "Luma OVR $version.zip"

    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $part = "$zip.part"
    if (Test-Path -LiteralPath $part) { Remove-Item -LiteralPath $part -Force }
    $best = [IO.Compression.CompressionLevel]::Optimal
    $archive = [IO.Compression.ZipFile]::Open($part, 'Create')
    try {
        foreach ($f in $files) {
            $null = [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, (Join-Path $here $f), "Luma OVR/$f", $best)
        }
        $writer = New-Object IO.StreamWriter ($archive.CreateEntry('Luma OVR/Read me first.txt', $best).Open())
        try { $writer.Write(($readme -replace "`r?`n", "`r`n") + "`r`n") } finally { $writer.Dispose() }
    } finally {
        $archive.Dispose()
    }

    # An earlier zip of this version is replaced only now that the new one is whole.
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
