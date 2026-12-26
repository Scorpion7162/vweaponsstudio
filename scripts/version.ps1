# Show or bump the release version without creating a tag or publishing anything.
[CmdletBinding(SupportsShouldProcess)]
param([ValidateSet('show','patch','minor','major')][string]$Action='show')
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
$manifest=Join-Path $root 'Cargo.toml'
$lock=Join-Path $root 'Cargo.lock'
$text=[IO.File]::ReadAllText($manifest)
$packages=[IO.File]::ReadAllText($lock)
$pattern=[regex]'(?m)(?<=^\[workspace\.package\]\s*\nversion = ")\d+\.\d+\.\d+(?="\r?$)'
if ($pattern.Matches($text).Count -ne 1) { throw 'Expected one stable workspace version' }
$current=[version]$pattern.Match($text).Value
switch ($Action) {
    'show' { Write-Output "v$current"; return }
    'patch' { $next=[version]::new($current.Major,$current.Minor,$current.Build+1) }
    'minor' { $next=[version]::new($current.Major,$current.Minor+1,0) }
    'major' { $next=[version]::new($current.Major+1,0,0) }
}
function Get-StudioPackagesAtVersion([version]$Version) {
    $workspace=cargo metadata --manifest-path $manifest --locked --offline --no-deps --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Cannot read workspace members' }
    foreach ($member in $workspace.packages) {
        if ($member.version -ceq "$Version") { $member.name }
    }
}
$entries=@{}
foreach ($name in Get-StudioPackagesAtVersion $current) {
    $entry=[regex]('(?m)(?<=^\[\[package\]\]\r?\nname = "'+[regex]::Escape($name)+'"\r?\nversion = ")'+[regex]::Escape("$current")+'(?="\r?$)')
    if ($entry.Matches($packages).Count -ne 1) { throw "Expected one $name lockfile entry at $current" }
    $entries[$name]=$entry
}
if ($PSCmdlet.ShouldProcess($root,"Bump v$current to v$next")) {
    $encoding=[Text.UTF8Encoding]::new($false)
    try {
        [IO.File]::WriteAllText($manifest,$pattern.Replace($text,"$next"),$encoding)
        # Only members inheriting the workspace version moved from $current to $next.
        $updated=$packages
        foreach ($name in Get-StudioPackagesAtVersion $next) {
            if ($entries.ContainsKey($name)) { $updated=$entries[$name].Replace($updated,"$next") }
        }
        [IO.File]::WriteAllText($lock,$updated,$encoding)
        # Resolve the workspace with the lock frozen. Metadata --no-deps skips this check.
        cargo tree --manifest-path $manifest --workspace --locked --offline --depth 0 | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'Version validation failed' }
    } catch {
        [IO.File]::WriteAllText($manifest,$text,$encoding)
        [IO.File]::WriteAllText($lock,$packages,$encoding)
        throw
    }
    Write-Output "v$next"
}
