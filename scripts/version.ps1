# Show or bump the release version without creating a tag or publishing anything.
[CmdletBinding(SupportsShouldProcess)]
param([ValidateSet('show','patch','minor','major')][string]$Action='show')
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
$manifest=Join-Path $root 'Cargo.toml'
$lock=Join-Path $root 'Cargo.lock'
$text=[IO.File]::ReadAllText($manifest)
$packages=[IO.File]::ReadAllText($lock)
$pattern=[regex]'(?m)^version = "(\d+\.\d+\.\d+)"(?=\r?$)'
if ($pattern.Matches($text).Count -ne 1) { throw 'Expected one stable workspace version' }
$current=[version]$pattern.Match($text).Groups[1].Value
switch ($Action) {
    'show' { Write-Output "v$current"; return }
    'patch' { $next=[version]::new($current.Major,$current.Minor,$current.Build+1) }
    'minor' { $next=[version]::new($current.Major,$current.Minor+1,0) }
    'major' { $next=[version]::new($current.Major+1,0,0) }
}
$entries=[regex]('(?m)(^name = "vweapons-(?:app|core|renderer)"\r?\nversion = ")'+[regex]::Escape("$current")+'"')
if ($entries.Matches($packages).Count -ne 3) { throw 'Workspace and lockfile versions disagree' }
if ($PSCmdlet.ShouldProcess($root,"Bump v$current to v$next")) {
    $encoding=[Text.UTF8Encoding]::new($false)
    try {
        [IO.File]::WriteAllText($manifest,$pattern.Replace($text,('version = "'+$next+'"')),$encoding)
        [IO.File]::WriteAllText($lock,$entries.Replace($packages,('$'+'{1}'+$next+'"')),$encoding)
        cargo metadata --manifest-path $manifest --locked --offline --no-deps --format-version 1 | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'Version validation failed' }
    } catch {
        [IO.File]::WriteAllText($manifest,$text,$encoding)
        [IO.File]::WriteAllText($lock,$packages,$encoding)
        throw
    }
    Write-Output "v$next"
}
