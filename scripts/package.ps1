param([Parameter(Mandatory)][string]$Version,
    [string]$Compiler = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe")
$ErrorActionPreference = "Stop"
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Invalid version" }
$exe = "target/release/vweapons-studio.exe"
$base = "vweapons-studio-v$Version-windows-x64"
New-Item dist -ItemType Directory -Force | Out-Null
function Sign-StudioFile([string]$File) {
    if (!$env:VWS_PFX) {
        if ($env:VWS_REQUIRE_SIGNING -eq "true" -or $env:VWS_PASSWORD) { throw "Missing Windows signing certificate" }
        Write-Warning "$File will be unsigned"
        return
    }
    $cert = [Security.Cryptography.X509Certificates.X509Certificate2]::new(
        [Convert]::FromBase64String($env:VWS_PFX), $env:VWS_PASSWORD,
        [Security.Cryptography.X509Certificates.X509KeyStorageFlags]::UserKeySet)
    try {
        if (!$cert.HasPrivateKey -or $cert.NotAfter -lt (Get-Date)) { throw "Missing private key or expired certificate" }
        $result = Set-AuthenticodeSignature -FilePath $File -Certificate $cert -HashAlgorithm SHA256 -TimestampServer http://timestamp.digicert.com
        if ($result.Status -ne 'Valid' -or !$result.TimeStamperCertificate -or $result.SignerCertificate.Thumbprint -ne $cert.Thumbprint) { throw "Signing failed for $File" }
    } finally { $cert.Dispose() }
}
Sign-StudioFile $exe
Copy-Item $exe "dist/$base.exe"
& $Compiler /Q "/DVersion=$Version" installer/Studio.iss
if ($LASTEXITCODE) { throw "Installer build failed" }
Sign-StudioFile "dist/$base-setup.exe"
@("$base.exe","$base-setup.exe") | ForEach-Object {
    "$((Get-FileHash -LiteralPath "dist/$_").Hash.ToLowerInvariant())  $_"
} | Set-Content dist/SHA256SUMS.txt -Encoding ascii
