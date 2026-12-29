# A pretend Discord: its pipe, and its sign-in on the web.
$web = [Net.HttpListener]::new(); $web.Prefixes.Add('http://localhost:8099/'); $web.Start()
$pipe = [IO.Pipes.NamedPipeServerStream]::new('discord-ipc-0', 'InOut', 1, 'Byte', 'Asynchronous')
$pipe.WaitForConnection()
function Read-Exactly($n) { $b = [byte[]]::new($n); $at = 0; while ($at -lt $n) { $k = $pipe.Read($b, $at, $n - $at); if ($k -eq 0) { return $null }; $at += $k }; , $b }
function Send($op, $o) { $b = [Text.Encoding]::UTF8.GetBytes((ConvertTo-Json $o -Compress -Depth 9)); $h = [BitConverter]::GetBytes([int]$op) + [BitConverter]::GetBytes([int]$b.Length); $pipe.Write($h, 0, 8); $pipe.Flush(); Start-Sleep -Milliseconds 30; $pipe.Write($b, 0, $b.Length); $pipe.Flush() }
function Event($evt, $author) { Send 1 @{ cmd = 'DISPATCH'; evt = $evt; data = @{ channel_id = '123456789012345678'; title = 'x'; body = 'sécret'; message = @{ id = '1'; content = 'sécret'; author = @{ id = $author } } } } }
function Web { $c = $web.GetContext(); $body = [IO.StreamReader]::new($c.Request.InputStream).ReadToEnd(); Write-Host "WEB $($c.Request.Url.AbsolutePath) $body"; $b = [Text.Encoding]::UTF8.GetBytes('{"access_token":"tok"}'); $c.Response.ContentType = 'application/json'; $c.Response.OutputStream.Write($b, 0, $b.Length); $c.Response.Close() }
while ($h = Read-Exactly 8) {
    $m = [Text.Encoding]::UTF8.GetString((Read-Exactly ([BitConverter]::ToInt32($h, 4)))); Write-Host "GOT $m"; $m = ConvertFrom-Json $m
    if ($m.v) { Send 1 @{ cmd = 'DISPATCH'; evt = 'READY'; data = @{} }; continue }
    $a = @{ cmd = $m.cmd; nonce = $m.nonce; evt = $null; data = @{} }
    switch ($m.cmd) {
        'AUTHORIZE' { $a.data = @{ code = 'c0de' }; Send 1 $a; Web; Web }
        'AUTHENTICATE' { $a.data = @{ user = @{ id = '42' } }; Send 1 $a }
        'GET_CHANNEL' { $a.data = @{ type = 1; messages = @() }; Send 1 $a }
        'SUBSCRIBE' {
            if ($m.evt -eq 'MESSAGE_CREATE') { $a.evt = 'ERROR'; $a.data = @{ code = 4005; message = 'Invalid channel id' }; Send 1 $a; Send 3 @{ x = 1 }; $h = Read-Exactly 8; Write-Host "PONG $([BitConverter]::ToInt32($h, 0))"; $null = Read-Exactly ([BitConverter]::ToInt32($h, 4)); Start-Sleep 3; Event 'NOTIFICATION_CREATE' '42'; Web }
            else { Send 1 $a; Start-Sleep 2; Event 'NOTIFICATION_CREATE' '7' }
        }
    }
}
