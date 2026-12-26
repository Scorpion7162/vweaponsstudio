$ErrorActionPreference = 'Stop'

function Wait-EditorExit($process) {
    if ($process -and !$process.WaitForExit(60000)) { throw 'The editor is still running.' }
    return $true
}

function Replace-Executable($from, $to, $previous) {
    for ($attempt = 1; ; $attempt++) {
        try {
            [IO.File]::Replace($from, $to, $previous)
            return
        } catch [IO.IOException] {
            if ($attempt -ge 30) { throw }
            Start-Sleep -Milliseconds $retryDelayMs
        }
    }
}

function Get-UpdateRecovery($reason, $installed, $relaunch) {
    $message = "Update failed. $reason"
    if ($installed) {
        try {
            # Replace consumes its input. Keep the original backup intact even if it fails.
            $restore = "$backup.restore"
            [IO.File]::Copy($backup, $restore)
            Replace-Executable $restore $target $source
        } catch {
            $relaunch = $false
            $message += "`n`nAutomatic rollback failed. $($_.Exception.Message)"
            $message += "`n`nClose Studio and replace '$target' with a copy of the backup at '$backup'."
        }
    }
    if ($relaunch) { $message += "`n`nThe previous version will reopen." }
    return @{ Message = $message; Relaunch = $relaunch }
}

$target = $env:VWS_TARGET
$source = $env:VWS_SOURCE
$backup = $env:VWS_BACKUP
$retryDelayMs = 200
$installed = $false
$parentExited = $false
try {
    if ($env:VWS_PARENT) {
        try { $parent = [Diagnostics.Process]::GetProcessById([int]$env:VWS_PARENT) }
        catch [ArgumentException] { $parent = $null } # Already exited.
        $parentExited = Wait-EditorExit $parent
    }
    $stream = [IO.File]::OpenRead($source)
    $sha = [Security.Cryptography.SHA256]::Create()
    try { $digest = [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-','') }
    finally { $stream.Dispose(); $sha.Dispose() }
    if ($digest -ne $env:VWS_DIGEST) { throw 'The download changed.' }
    Replace-Executable $source $target $backup
    $installed = $true
    $check = Start-Process -FilePath $target -ArgumentList '--check-windows' -WindowStyle Hidden -PassThru
    if (!$check.WaitForExit(20000)) { $check.Kill(); $check.WaitForExit(); throw 'Startup timed out.' }
    if ($check.ExitCode -ne 0) { throw 'Startup check failed.' }
    if ($parentExited) { Start-Process -FilePath $target }
    exit 0
} catch {
    $recovery = Get-UpdateRecovery $_.Exception.Message $installed $parentExited
    [Console]::Error.WriteLine($recovery.Message)
    if ($env:VWS_PARENT) {
        Add-Type -AssemblyName System.Windows.Forms
        [void][Windows.Forms.MessageBox]::Show($recovery.Message, 'vWeapons Studio')
    }
    if ($recovery.Relaunch) { Start-Process -FilePath $target }
    exit 1
}
