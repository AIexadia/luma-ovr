<# : The first lines start the rest in PowerShell.
@echo off
title Discord test for Luma OVR
set "LUMA_ME=%~f0"
powershell -NoProfile -ExecutionPolicy Bypass -Command "& ([ScriptBlock]::Create([IO.File]::ReadAllText($env:LUMA_ME)))"
echo.
pause
exit /b
#>
# Finds out what Discord's own local connection tells an app about messages.
# It saves nothing, never shows or keeps what a message says, and gives back
# its permission at the end.
$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = 'Tls12'
$api = if ($env:LUMA_TEST_API) { $env:LUMA_TEST_API } else { 'https://discord.com/api' }
$patience = if ($env:LUMA_TEST_WAIT) { [int]$env:LUMA_TEST_WAIT } else { 90 }
$redirect = 'http://localhost'
$id = '1587396592820813836'
$scopes = 'rpc', 'rpc.notifications.read', 'messages.read'
$found = New-Object Collections.ArrayList
$script:pipe = $null; $script:reading = $null; $script:got = New-Object IO.MemoryStream
$script:events = New-Object Collections.Queue
$script:token = $null; $script:me = $null

function Say($text) { Write-Host ''; Write-Host $text -ForegroundColor Cyan }
function Note($text) { $null = $found.Add($text); Write-Host "  $text" -ForegroundColor Gray }

function Send([int]$op, $body) {
    $bytes = [Text.Encoding]::UTF8.GetBytes((ConvertTo-Json $body -Compress -Depth 6))
    $all = [BitConverter]::GetBytes($op) + [BitConverter]::GetBytes([int]$bytes.Length) + $bytes
    $script:pipe.Write($all, 0, $all.Length)
    $script:pipe.Flush()
}

# The next message from Discord, or nothing if none comes in time.
function Receive([int]$ms) {
    $end = [DateTime]::UtcNow.AddMilliseconds($ms)
    while ($true) {
        $have = $script:got.ToArray()
        if ($have.Length -ge 8) {
            $op = [BitConverter]::ToInt32($have, 0); $size = [BitConverter]::ToInt32($have, 4)
            if ($have.Length -ge 8 + $size) {
                $text = [Text.Encoding]::UTF8.GetString($have, 8, $size)
                $script:got = New-Object IO.MemoryStream
                $script:got.Write($have, 8 + $size, $have.Length - 8 - $size)
                if ($op -eq 3) { Send 4 (ConvertFrom-Json $text); continue }
                if ($op -eq 2) { throw "Discord closed the connection: $text" }
                return ConvertFrom-Json $text
            }
        }
        if (-not $script:reading) {
            $script:buffer = New-Object byte[] 65536
            $script:reading = $script:pipe.ReadAsync($script:buffer, 0, $script:buffer.Length)
        }
        $left = [int]($end - [DateTime]::UtcNow).TotalMilliseconds
        if ($left -le 0 -or -not $script:reading.Wait($left)) { return $null }
        $n = $script:reading.Result; $script:reading = $null
        if ($n -eq 0) { throw 'Discord closed the connection.' }
        $script:got.Write($script:buffer, 0, $n)
    }
}

# Asks for something and waits for the answer. Events that come first are kept.
function Ask($cmd, $arguments, $evt, [int]$ms = 15000) {
    $nonce = [Guid]::NewGuid().ToString()
    $body = @{ cmd = $cmd; args = $arguments; nonce = $nonce }
    if ($evt) { $body.evt = $evt }
    Send 1 $body
    $end = [DateTime]::UtcNow.AddMilliseconds($ms)
    while ([DateTime]::UtcNow -lt $end) {
        $m = Receive ([int]($end - [DateTime]::UtcNow).TotalMilliseconds)
        if (-not $m) { break }
        if ($m.nonce -eq $nonce) {
            if ($m.evt -eq 'ERROR') { throw "$cmd $evt was refused: $($m.data.code) $($m.data.message)" }
            return $m.data
        }
        $script:events.Enqueue($m)
    }
    throw "$cmd $evt got no answer"
}

function Connect($id) {
    foreach ($i in 0..9) {
        $p = New-Object IO.Pipes.NamedPipeClientStream('.', "discord-ipc-$i", 'InOut', 'Asynchronous')
        try { $p.Connect(300) } catch { $p.Dispose(); continue }
        $script:pipe = $p
        Send 0 @{ v = 1; client_id = $id }
        $hello = Receive 10000
        if ($hello.evt -ne 'READY') { throw "Discord did not accept the Client ID: $($hello.data.message)" }
        return
    }
    throw 'The Discord app was not found. Start it, sign in, and run this again. The website is not enough.'
}

function Web64($bytes) { [Convert]::ToBase64String($bytes).TrimEnd('=').Replace('+', '-').Replace('/', '_') }

function Sign-In($id) {
    $random = New-Object byte[] 48
    [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($random)
    $secret = Web64 $random
    $hash = Web64 ([Security.Cryptography.SHA256]::Create().ComputeHash([Text.Encoding]::ASCII.GetBytes($secret)))
    try {
        $code = (Ask 'AUTHORIZE' @{ client_id = $id; scopes = $scopes; redirect_uri = $redirect; code_challenge = $hash; code_challenge_method = 'S256' } $null 180000).code
    }
    catch {
        if ("$_" -match 'redirect') { throw "$_ In the Discord Developer Portal, on the OAuth2 page, add the redirect http://localhost and save. Then run this again." }
        throw
    }
    $form = @{ grant_type = 'authorization_code'; client_id = $id; code = $code; code_verifier = $secret; redirect_uri = $redirect }
    try { $answer = Invoke-RestMethod "$api/oauth2/token" -Method Post -Body $form -UseBasicParsing }
    catch { throw "Signing in failed: $($_.Exception.Message) $($_.ErrorDetails.Message)" }
    $script:token = $answer.access_token
    # Without this setting, everybody would have to sign in again every week.
    try {
        $script:token = (Invoke-RestMethod "$api/oauth2/token" -Method Post -Body @{ grant_type = 'refresh_token'; client_id = $id; refresh_token = $answer.refresh_token } -UseBasicParsing).access_token
        Note 'Public Client: on'
    } catch { Note "Public Client: seems off. Turn it on in the Discord Developer Portal, on the OAuth2 page. $($_.ErrorDetails.Message)" }
    $script:me = (Ask 'AUTHENTICATE' @{ access_token = $script:token }).user.id
}

# Waits for a message by somebody else, and says how it came.
function Listen($name) {
    # What came before the question is not the answer.
    while (Receive 50) { }
    $script:events.Clear()
    $came = @{}; $channel = $null
    $end = [DateTime]::UtcNow.AddSeconds($patience)
    while ([DateTime]::UtcNow -lt $end) {
        $m = if ($script:events.Count) { $script:events.Dequeue() } else { Receive ([int][Math]::Min(1000, ($end - [DateTime]::UtcNow).TotalMilliseconds)) }
        if (-not $m) { Write-Host '.' -NoNewline; continue }
        if ($m.evt -notin 'NOTIFICATION_CREATE', 'MESSAGE_CREATE' -or $m.data.message.author.id -eq $script:me) { continue }
        $words = if ($m.data.message.content -or $m.data.body) { 'with its text' } else { 'without its text' }
        if (-not $came.ContainsKey($m.evt)) { $came[$m.evt] = $words }
        $channel = $m.data.channel_id
        # The other kind may follow right away.
        $soon = [DateTime]::UtcNow.AddSeconds(4)
        if ($soon -lt $end) { $end = $soon }
    }
    Write-Host ''
    foreach ($evt in 'NOTIFICATION_CREATE', 'MESSAGE_CREATE') {
        Note "$name, ${evt}: $(if ($came[$evt]) { "came $($came[$evt])" } else { 'nothing' })"
    }
    return $channel
}

function Pop-Up($name) { Note "$name, desktop pop-up: $(Read-Host '  Did Discord show a pop-up on your desktop for it? (y/n)')" }

function Watch-Chat($channel) {
    try {
        $c = Ask 'GET_CHANNEL' @{ channel_id = $channel }
        Note "GET_CHANNEL: type $($c.type), $(@($c.messages | Where-Object { $_ }).Count) messages"
    } catch { Note "$_" }
    try { $null = Ask 'SUBSCRIBE' @{ channel_id = $channel } 'MESSAGE_CREATE'; Note 'SUBSCRIBE MESSAGE_CREATE: accepted' } catch { Note "$_" }
}

try {
    Say 'This tests what Discord tells an app about new messages. You need a friend who can send you three direct messages.'
    Connect $id
    Say 'Discord now asks for your permission. Go to Discord and press Authorize.'
    Sign-In $id
    Note 'Signed in'
    try { $null = Ask 'SUBSCRIBE' @{} 'NOTIFICATION_CREATE'; Note 'SUBSCRIBE NOTIFICATION_CREATE: accepted' } catch { Note "$_" }

    Say "1 of 3. In Discord, open any chat except your friend's. Then ask your friend for a message. Waiting up to $patience seconds..."
    $channel = Listen '1 other chat open'
    Pop-Up '1 other chat open'
    if (-not $channel) {
        Say "The next steps need the number of your friend's chat. In Discord, turn on Developer Mode under User Settings > Advanced, right-click your friend's chat in the list and press Copy Channel ID."
        $channel = (Read-Host 'Paste it here, or press Enter to go on without it').Trim()
    }
    if ($channel -match '^\d{17,20}$') { Watch-Chat $channel }

    Say "2 of 3. Open your friend's chat, click in it so that Discord is the active window, and leave it like that. Then ask for another message. Waiting up to $patience seconds..."
    $null = Listen '2 chat open and active'
    Pop-Up '2 chat open and active'

    Say "3 of 3. Leave your friend's chat open, but click on this window, so that Discord is visible and not active. Then ask for the last message. Waiting up to $patience seconds..."
    $null = Listen '3 chat open, not active'
    Pop-Up '3 chat open, not active'
} catch {
    Note "Stopped: $($_.Exception.Message)"
} finally {
    if ($script:token) {
        try { $null = Invoke-RestMethod "$api/oauth2/token/revoke" -Method Post -Body @{ token = $script:token; client_id = $id } -UseBasicParsing; Note 'Permission given back' }
        catch { Note 'Permission could not be given back. You can remove it in Discord under User Settings > Authorized Apps.' }
    }
    if ($script:pipe) { $script:pipe.Dispose() }
}

Say 'Done. This is the result. It has no names and no message text:'
$text = $found -join "`r`n"
Write-Host $text
try { Set-Clipboard $text; Say 'It is copied already. Paste it into the chat with Claude. You can delete this file afterwards.' }
catch { Say 'Select the result and copy it into the chat with Claude. You can delete this file afterwards.' }
