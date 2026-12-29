<# : The first lines are for Windows' command prompt, the rest is PowerShell.
@echo off
title Release Luma OVR
set "PACK_ME=%~f0"
powershell -NoLogo -NoProfile -Command "& ([scriptblock]::Create((Get-Content -Raw -LiteralPath $env:PACK_ME)))"
set "RESULT=%errorlevel%"
if not "%RESULT%"=="0" pause
exit /b %RESULT%
#>

# Packs the app and publishes it as a release on GitHub, with Git's own sign-in.
# Only the files named here go in, so settings, the log and anything else in this
# folder stay here. The build tests set PACK_TO to get only the zip, and PACK_TAG
# to publish under another name.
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

# The number stays the same when the repository gets another name.
$owner = 'AIexadia'
$api = 'https://api.github.com/repositories/1512488807'
$notes = @'
**To use it:** download the Luma-OVR zip below, unzip all of it, start SteamVR and run `Luma OVR.exe`. There is nothing to install.

Windows may say "Windows protected your PC", because the app is new and not signed. If you trust it, press **More info**, then **Run anyway**.
'@

function Git-Credential($action, $text) {
    # PowerShell's own pipe ends lines in a way Git does not understand, and
    # some consoles would put a mark in front that it does not understand either.
    try { [Console]::InputEncoding = New-Object Text.UTF8Encoding $false } catch { }
    $info = New-Object Diagnostics.ProcessStartInfo $git, "credential $action"
    $info.UseShellExecute = $false
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.EnvironmentVariables['GIT_TERMINAL_PROMPT'] = '0'
    $p = [Diagnostics.Process]::Start($info)
    $bytes = [Text.Encoding]::UTF8.GetBytes("$text`n`n")
    $p.StandardInput.BaseStream.Write($bytes, 0, $bytes.Length)
    $p.StandardInput.Close()
    $answer = $p.StandardOutput.ReadToEnd()
    $p.WaitForExit()
    if ($p.ExitCode -eq 0) { $answer.Trim() -replace "`r", '' }
}

function Ask-GitHub($method, $url, $body) {
    $more = @{}
    if ($body) { $more = @{ Body = [Text.Encoding]::UTF8.GetBytes((ConvertTo-Json $body)); ContentType = 'application/json' } }
    Invoke-RestMethod -Method $method -Uri $url -Headers $headers @more
}

function Status($problem) {
    if ($problem.Exception.Response) { [int]$problem.Exception.Response.StatusCode }
}

$zip = $null
$draft = $null
try {
    $here = Split-Path -Parent $env:PACK_ME
    $missing = @($files | Where-Object { -not (Test-Path -LiteralPath (Join-Path $here $_) -PathType Leaf) })
    if ($missing) {
        throw "These files are not in this folder: $($missing -join ', '). Keep this script beside Luma OVR.exe."
    }
    $version = [Diagnostics.FileVersionInfo]::GetVersionInfo((Join-Path $here 'Luma OVR.exe')).ProductVersion
    if ($version -notmatch '^\d+(\.\d+)+$') { throw "Luma OVR.exe does not say which version it is." }
    Write-Host "Packing Luma OVR $version..."
    $name = "Luma-OVR-$version.zip"
    $zip = Join-Path ([IO.Path]::GetTempPath()) "$([Guid]::NewGuid()).zip"

    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $best = [IO.Compression.CompressionLevel]::Optimal
    $archive = [IO.Compression.ZipFile]::Open($zip, 'Create')
    try {
        foreach ($f in $files) {
            $null = [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, (Join-Path $here $f), "Luma OVR/$f", $best)
        }
        $writer = New-Object IO.StreamWriter ($archive.CreateEntry('Luma OVR/Read me first.txt', $best).Open())
        try { $writer.Write(($readme -replace "`r?`n", "`r`n") + "`r`n") } finally { $writer.Dispose() }
    } finally {
        $archive.Dispose()
    }

    if ($env:PACK_TO) {
        Move-Item -LiteralPath $zip -Destination (Join-Path $env:PACK_TO $name) -Force
        exit 0
    }

    $commit = [Diagnostics.FileVersionInfo]::GetVersionInfo((Join-Path $here 'Luma OVR.exe')).Comments
    if ($commit -notmatch '^[0-9a-f]{40}$') { throw 'Luma OVR.exe does not say which code it was made from.' }
    $git = (Get-Command git.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1).Source
    if (-not $git) { $git = Join-Path $env:ProgramFiles 'Git\cmd\git.exe' }
    if (-not (Test-Path -LiteralPath $git)) { throw 'Git for Windows is needed to sign in to GitHub: https://git-scm.com' }

    Write-Host 'Signing in to GitHub. The first time, a window asks you to...'
    $login = [string](Git-Credential 'fill' "protocol=https`nhost=github.com`nusername=$owner")
    if ($login -notmatch '(?m)^password=(.+)$') { throw 'The sign-in to GitHub did not finish.' }
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $ProgressPreference = 'SilentlyContinue'
    $headers = @{ Authorization = "Bearer $($Matches[1])"; Accept = 'application/vnd.github+json'; 'User-Agent' = 'luma-ovr-release' }
    try {
        $repo = Ask-GitHub 'Get' $api
    } catch {
        # A sign-in that GitHub no longer accepts is asked for anew next time.
        if ((Status $_) -eq 401) {
            $null = Git-Credential 'reject' $login
            throw 'GitHub no longer accepts the saved sign-in. Run this again to sign in anew.'
        }
        if ((Status $_) -eq 404) { throw "The GitHub account that is signed in cannot see the repository. Sign in as $owner." }
        throw
    }
    $null = Git-Credential 'approve' $login

    $tag = if ($env:PACK_TAG) { $env:PACK_TAG } else { "v$version" }
    $release = $null
    try { $release = Ask-GitHub 'Get' "$api/releases/tags/$tag" } catch { if ((Status $_) -ne 404) { throw } }
    if (-not $release) {
        # Nobody sees it until the zip is in.
        $draft = Ask-GitHub 'Post' "$api/releases" @{ tag_name = $tag; target_commitish = $commit; name = "Luma OVR $version"; body = $notes; draft = $true }
        $release = $draft
    }
    Write-Host 'Uploading...'
    $to = ($release.upload_url -replace '\{.*$', '') + "?name=new-$([Guid]::NewGuid()).zip"
    $new = Invoke-RestMethod -Method Post -Uri $to -Headers $headers -ContentType 'application/zip' -InFile $zip
    # The zip that is already there goes only now that the new one is in.
    foreach ($a in $release.assets) { if ($a.id) { $null = Ask-GitHub 'Delete' "$api/releases/assets/$($a.id)" } }
    $null = Ask-GitHub 'Patch' "$api/releases/assets/$($new.id)" @{ name = $name }
    if ($draft) {
        $release = Ask-GitHub 'Patch' "$api/releases/$($draft.id)" @{ draft = $false; prerelease = [bool]$env:PACK_TAG }
        $draft = $null
    }
    Write-Host "Done: $($release.html_url)"
    if ($repo.private) { Write-Host 'The repository is private, so only people you invited there can open this.' -ForegroundColor Yellow }
    if (-not $env:CI) {
        Start-Process $release.html_url
        if ($repo.private) { Start-Sleep -Seconds 6 }
    }
    exit 0
} catch {
    Write-Host ''
    Write-Host "The release was not made. $($_.Exception.Message)" -ForegroundColor Red
    if ($draft) { try { $null = Ask-GitHub 'Delete' "$api/releases/$($draft.id)" } catch { Write-Host 'An unfinished draft is left on the releases page.' } }
    exit 1
} finally {
    if ($zip -and (Test-Path -LiteralPath $zip)) { Remove-Item -LiteralPath $zip -Force -ErrorAction SilentlyContinue }
}
