# Read only base-game Legacy texture resources. Never write into the game or project.
$ErrorActionPreference = 'Stop'
$game = $env:VWS_GAME
$destination = $env:VWS_TEXTURE_CACHE
[void][Reflection.Assembly]::LoadFrom($env:VWS_CODEWALKER)
[CodeWalker.GameFiles.GTA5Keys]::LoadFromPath($game, $false, $null)
$manager = New-Object CodeWalker.GameFiles.RpfManager
$manager.Init($game, $false, {}, {}, $false, $true)
$best = @{}
foreach ($path in $manager.EntryDict.Keys) {
    if ($path -notmatch '\\weapons\.rpf\\(w_[a-z0-9_-]+\.ytd)$') { continue }
    $name = $Matches[1]
    $rank = 0
    if ($path -match '\\patchday(\d+)ng\\') { $rank = 100 + [int]$Matches[1] }
    elseif ($path.StartsWith('update\')) { $rank = 1 }
    if (!$best.ContainsKey($name) -or $rank -gt $best[$name].Rank) {
        $best[$name] = @{ Rank = $rank; Entry = $manager.EntryDict[$path] }
    }
}
$total = 0
$count = 0
foreach ($name in ($best.Keys | Sort-Object)) {
    $entry = $best[$name].Entry
    if ($entry.FileSize -gt 33554432) { continue }
    $data = $entry.File.ExtractFile($entry)
    if (!$data -or $data.Length -gt 134217728) { continue }
    $packed = [CodeWalker.GameFiles.ResourceBuilder]::Compress($data)
    $resource = [CodeWalker.GameFiles.ResourceBuilder]::AddResourceHeader($entry, $packed)
    $total += $resource.Length
    if ($total -gt 1073741824) { throw 'Texture cache exceeds 1 GiB' }
    [IO.File]::WriteAllBytes([IO.Path]::Combine($destination,$name),$resource)
    $count++
}
if (!$count) { throw 'No Legacy dictionaries found' }
Write-Output $count
