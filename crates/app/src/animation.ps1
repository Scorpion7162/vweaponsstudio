$ErrorActionPreference='Stop'
[void][Reflection.Assembly]::LoadFrom($env:VWS_CODEWALKER)
$bytes=[IO.File]::ReadAllBytes($env:VWS_CLIP)
$file=[CodeWalker.GameFiles.RpfFile].GetMethod('GetResourceFile').MakeGenericMethod([CodeWalker.GameFiles.YcdFile]).Invoke($null,@(,$bytes))
$tags=@{}
foreach($id in $env:VWS_TAGS.Split(',')) { $tags[[int]$id]=$true }
$limit=120000
foreach ($entry in $file.AnimMapEntries) {
    $anim=$entry.Animation
    if (!$anim -or $anim.Duration -le 0 -or $anim.Duration -gt 120) { continue }
    $bones=$anim.BoneIds.data_items
    $selected=@(for ($i=0;$i -lt $bones.Length;$i++) {
        if ($tags.ContainsKey([int]$bones[$i].BoneId) -and $bones[$i].Track -le 2) { $i }
    })
    if (!$selected.Length) { continue }
    $count=[int][Math]::Ceiling(30.0*$anim.Duration)
    $limit-=$count*$selected.Length
    if ($limit -lt 0) { break }
    $frames=New-Object Collections.ArrayList
    for ($f=0;$f -lt $count;$f++) {
        $at=$anim.GetFramePosition($f/30.0)
        $frame=New-Object Collections.ArrayList
        foreach ($i in $selected) {
            $bone=$bones[$i]
            if ($bone.Track -eq 1) { $v=$anim.EvaluateQuaternion($at,$i,$true) }
            else { $v=$anim.EvaluateVector4($at,$i,$true) }
            [void]$frame.Add(@($bone.BoneId,$bone.Track,@($v.X,$v.Y,$v.Z,$v.W)))
        }
        [void]$frames.Add($frame)
    }
    ConvertTo-Json -InputObject $frames -Compress -Depth 6
}
