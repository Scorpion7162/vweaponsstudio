$ErrorActionPreference='Stop'
[void][Reflection.Assembly]::LoadFrom($env:VWS_CODEWALKER)
$bytes=[IO.File]::ReadAllBytes($env:VWS_CLIP)
$file=[CodeWalker.GameFiles.RpfFile].GetMethod('GetResourceFile').MakeGenericMethod([CodeWalker.GameFiles.YcdFile]).Invoke($null,@(,$bytes))
$tags=@{}
foreach($id in $env:VWS_TAGS.Split(',')) { $tags[[int]$id]=$true }
$writer=[IO.BinaryWriter]::new([IO.BufferedStream]::new([Console]::OpenStandardOutput()))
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
    $writer.Write([int]$count)
    $writer.Write([int]$selected.Length)
    for ($f=0;$f -lt $count;$f++) {
        $at=$anim.GetFramePosition($f/30.0)
        foreach ($i in $selected) {
            $bone=$bones[$i]
            if ($bone.Track -eq 1) { $v=$anim.EvaluateQuaternion($at,$i,$true) }
            else { $v=$anim.EvaluateVector4($at,$i,$true) }
            $writer.Write([uint16]$bone.BoneId)
            $writer.Write([byte]$bone.Track)
            $writer.Write([single]$v.X)
            $writer.Write([single]$v.Y)
            $writer.Write([single]$v.Z)
            $writer.Write([single]$v.W)
        }
    }
}

$writer.Flush()
