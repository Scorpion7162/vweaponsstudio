param([switch]$WithBaseline,[string]$Compiler = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe")
$ErrorActionPreference = "Stop"
$tempDir = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { $env:TEMP }
$root = Join-Path $tempDir ("vws-smoke-"+[guid]::NewGuid())
$id = Split-Path -Leaf $root
$classes = "HKCU:\Software\$id"
$install = Join-Path $root "Studio test"
New-Item -ItemType Directory $root | Out-Null
function Invoke-StudioTest([string]$Path,[string]$Arguments) {
    $process = Start-Process -FilePath $Path -ArgumentList $Arguments -WindowStyle Hidden -PassThru
    if (!$process.WaitForExit(90000)) { throw "Timeout running $Path" }
    if ($process.ExitCode) { throw "$Path failed with code $($process.ExitCode)" }
}
$binary = Join-Path $install 'vweapons-studio.exe'
$uninstaller = Join-Path $install 'unins000.exe'
$sentinel = Join-Path $install 'user-data.txt'
function Assert-StudioUserData {
    if (![IO.File]::ReadAllText($sentinel).Equals('keep')) { throw "User data changed" }
}
try {
    if ($WithBaseline) {
        $old = Join-Path $root "baseline.exe"
        Invoke-WebRequest 'https://github.com/Scorpion7162/vweaponsstudio/releases/download/v0.2.2/vweapons-studio-v0.2.2-windows-x64.exe' -OutFile $old
        if ((Get-FileHash $old).Hash -ne 'DE6B697B4A9316290BAEF4C2EC7EFB9BA88890D9C45E75E6AD8F86FB830AF63F') { throw "Unexpected release digest" }
    }
    foreach ($version in '0.2.2','0.3.0') {
        $payload = if ($WithBaseline -and $version -eq '0.2.2') { $old } else { (Resolve-Path target/release/vweapons-studio.exe).Path }
        & $Compiler /Q "/DSmoke=$id" "/DPayload=$payload" "/DVersion=$version" "/O$root" installer/Studio.iss
        if ($LASTEXITCODE) { throw "Compilation failed" }
        Invoke-StudioTest "$root\vweapons-studio-v$version-windows-x64-setup.exe" "/DIR=`"$install`" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /TASKS=associate,desktop"
        if ((Get-FileHash $binary).Hash -ne (Get-FileHash $payload).Hash) { throw "Unexpected payload" }
        Invoke-StudioTest $binary '--check-windows'
        foreach ($key in 'VWeaponsStudio.Project\shell\open\command','SystemFileAssociations\.vws\shell\VWeaponsStudio\command') {
            $value = (Get-Item -LiteralPath "$classes\$key").GetValue('')
            if ($value -ne ('"{0}" "%1"' -f $binary)) { throw "Invalid project command $value" }
        }
        if ((Get-Item "$classes\.vws\OpenWithProgids").GetValueNames() -notcontains 'VWeaponsStudio.Project') { throw "Missing project association" }
        # Windows can expand an 8.3 TEMP path when resolving a shortcut.
        $shell = New-Object -ComObject WScript.Shell
        $files = New-Object -ComObject Scripting.FileSystemObject
        foreach ($dir in 'test-menu','test-desktop') {
            $shortcut = Join-Path $install "$dir\vWeapons Studio.lnk"
            if (!(Test-Path -LiteralPath $shortcut -PathType Leaf)) { throw "Missing shortcut $shortcut" }
            $target = $shell.CreateShortcut($shortcut).TargetPath
            if (!$target -or !(Test-Path -LiteralPath $target -PathType Leaf) -or
                $files.GetFile($target).ShortPath -ne $files.GetFile($binary).ShortPath) {
                throw "Invalid shortcut $shortcut. Expected '$binary', found '$target'"
            }
        }
        if ($version -eq '0.2.2') {
            [IO.File]::WriteAllText($sentinel, 'keep')
            if (!$WithBaseline) { Set-Content -LiteralPath $binary 'stale payload' }
        }
        Assert-StudioUserData
    }
} finally {
    if (Test-Path $uninstaller) { Invoke-StudioTest $uninstaller '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' }
}
if ((Test-Path $classes) -or (Test-Path $binary)) { throw "Uninstall failed" }
Assert-StudioUserData
$resolvedRoot = (Resolve-Path -LiteralPath $root).Path
if ([IO.Path]::GetDirectoryName($resolvedRoot) -eq (Resolve-Path $tempDir).Path -and [IO.Path]::GetFileName($resolvedRoot) -match '^vws-smoke-[0-9a-f-]{36}$') {
    Remove-Item -LiteralPath $resolvedRoot -Recurse -Force
}
Write-Output "Install, shortcuts, associations, startup, upgrade, uninstall and data retention passed"
