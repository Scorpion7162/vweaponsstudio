$ErrorActionPreference = 'Stop'
$target = $env:VWS_TARGET
$source = $env:VWS_SOURCE
$backup = $env:VWS_BACKUP
$installed = $false
try {
    if ($env:VWS_PARENT) {
        $parent = Get-Process -Id ([int]$env:VWS_PARENT) -ErrorAction SilentlyContinue
        if ($parent -and !$parent.WaitForExit(60000)) { throw 'The editor is still running.' }
    }
    $stream = [IO.File]::OpenRead($source)
    $sha = [Security.Cryptography.SHA256]::Create()
    try { $digest = [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-','') }
    finally { $stream.Dispose(); $sha.Dispose() }
    if ($digest -ne $env:VWS_DIGEST) { throw 'The download changed.' }
    for ($i=0; $i -lt 30; $i++) {
        try {
            [IO.File]::Replace($source,$target,$backup)
            $installed = $true
            break
        } catch [IO.IOException] { Start-Sleep -Milliseconds 200 }
    }
    if (!$installed) { throw 'Unable to replace the executable.' }
    $check = Start-Process -FilePath $target -ArgumentList '--check-windows' -WindowStyle Hidden -PassThru
    if (!$check.WaitForExit(20000)) { $check.Kill(); $check.WaitForExit(); throw 'Startup timed out.' }
    if ($check.ExitCode -ne 0) { throw 'Startup check failed.' }
    if ($env:VWS_PARENT) { Start-Process -FilePath $target }
    exit 0
} catch {
    if ($installed) { [IO.File]::Replace($backup,$target,$source) }
    if ($env:VWS_PARENT) {
        Add-Type -AssemblyName System.Windows.Forms
        [void][Windows.Forms.MessageBox]::Show("Update failed. The previous version will reopen. " + $_.Exception.Message,'vWeapons Studio')
        Start-Process -FilePath $target
    }
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}
