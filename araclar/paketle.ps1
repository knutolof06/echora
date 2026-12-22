<#
.SYNOPSIS
    Echora sürüm paketini üretir: dist\Echora-<sürüm>-win64\ klasörü, zip'i ve SHA256SUMS.txt.

.DESCRIPTION
    Yerelde ve GitHub Actions'ta aynı betik çalışır (PowerShell 5.1 uyumlu).
    1. `cargo build --release --locked -p echora` (-DerlemeYok ile atlanır).
    2. dist\Echora-<sürüm>-win64\ altına: echora.exe, README.md, UCUNCU-TARAF.txt ve 0.3
       güncelleyicisi için küçük metin köprü dosyaları (4 DLL adı ve modelin final.mdl'i; 0.4
       kurulumu bunları kopyalamaz).
    3. dist\Echora-<sürüm>-win64.zip (girdiler "Echora-<sürüm>-win64/" altında, "/" ayırıcılı,
       sıralı).
    4. dist\Echora-Kurulum-<sürüm>.exe: zip, ECHORA_PAKET_ZIP ile `cargo build --release --locked
       -p kurulum` sırasında exe'ye gömülür; `--dogrula` ile (pencere açmadan) denetlenir.
    5. dist\SHA256SUMS.txt (sha256sum biçimi): zip ve kurulum exe'si.

    Sürüm `cargo metadata`'dan (workspace sürümü) okunur.

.PARAMETER DerlemeYok
    echora.exe derlemesini atlar; mevcut target\release\echora.exe kullanılır (kurulum exe'si yine derlenir).

.PARAMETER Cikti
    Çıktı klasörü (varsayılan: depo kökünde dist).

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File .\araclar\paketle.ps1
#>
[CmdletBinding()]
param(
    [switch]$DerlemeYok,
    [string]$Cikti
)

$ErrorActionPreference = 'Stop'
$kok = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (-not $Cikti) { $Cikti = Join-Path $kok 'dist' }

$meta = & cargo metadata --no-deps --format-version 1 --manifest-path (Join-Path $kok 'Cargo.toml') | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw "cargo metadata başarısız (çıkış kodu $LASTEXITCODE)" }
$surum = ($meta.packages | Where-Object { $_.name -eq 'echora' }).version
if (-not $surum -or $surum -notmatch '^\d+\.\d+\.\d+$') { throw "Sürüm okunamadı ya da X.Y.Z değil: '$surum'" }
Write-Host "Echora $surum paketleniyor"

# 0.3.0'ın güncelleyicisi zip'te bu dosyaları arar, biri eksikse güncellemeyi reddeder.
$kopruler = @(
    'libvosk.dll'
    'libstdc++-6.dll'
    'libgcc_s_seh-1.dll'
    'libwinpthread-1.dll'
    'modeller/vosk-model-small-tr-0.3/final.mdl'
)

if (-not $DerlemeYok) {
    Write-Host 'Derleniyor (cargo build --release --locked -p echora)...'
    Push-Location $kok
    try {
        & cargo build --release --locked -p echora
        if ($LASTEXITCODE -ne 0) { throw "Derleme başarısız (çıkış kodu $LASTEXITCODE)" }
    } finally { Pop-Location }
}
$exe = Join-Path $kok 'target\release\echora.exe'
if (-not (Test-Path $exe)) { throw "Derlenmiş echora.exe yok: $exe" }

# Zip'te exe'nin yanında aynı adlı metin dosyaları durur: exe bu DLL'lerden birini içe aktarsaydı açılamazdı.
if (Get-Command objdump -ErrorAction SilentlyContinue) {
    # Ad bilerek $Cikti değil: PowerShell büyük/küçük harf ayırmaz.
    $aktarimlar = & objdump -p $exe
    if ($LASTEXITCODE -ne 0) { throw "objdump başarısız (çıkış kodu $LASTEXITCODE)" }
    $alinan = @($aktarimlar | Select-String -Pattern 'DLL Name:\s*(\S+)' | ForEach-Object { $_.Matches[0].Groups[1].Value })
    $cakisan = @($alinan | Where-Object { $kopruler -contains $_ })
    if ($cakisan.Count -gt 0) { throw "echora.exe köprü dosyasıyla aynı adlı DLL içe aktarıyor: $($cakisan -join ', ')" }
} else {
    Write-Warning 'objdump yok: echora.exe içe aktarma listesi denetlenmedi.'
}

$ad = "Echora-$surum-win64"
$klasor = Join-Path $Cikti $ad
$zip = Join-Path $Cikti "$ad.zip"
$ozetler = Join-Path $Cikti 'SHA256SUMS.txt'
New-Item -ItemType Directory -Force -Path $Cikti | Out-Null
# Önceki koşulardan kalanlar (eski sürümler dahil) temizlenir; yalnız $Cikti altında ve yalnız bilinen adlar.
Get-ChildItem -LiteralPath $Cikti -Directory -Filter 'Echora-*-win64' -ErrorAction SilentlyContinue | Remove-Item -Recurse -Force
Get-ChildItem -LiteralPath $Cikti -File -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -like 'Echora-*.zip' -or $_.Name -like 'Echora-Kurulum-*.exe' -or $_.Name -eq 'SHA256SUMS.txt' -or $_.Name -eq 'dogrula.tmp' } |
    Remove-Item -Force

New-Item -ItemType Directory -Force -Path $klasor | Out-Null
Copy-Item $exe -Destination $klasor
foreach ($k in $kopruler) {
    $yol = Join-Path $klasor $k.Replace('/', '\')
    New-Item -ItemType Directory -Force -Path (Split-Path $yol) | Out-Null
    [System.IO.File]::WriteAllText($yol, "Echora 0.3 guncelleyicisi icin yer tutucu; kullanilmaz.`r`n")
}
Copy-Item (Join-Path $kok 'README.md') -Destination $klasor
Copy-Item (Join-Path $kok 'araclar\UCUNCU-TARAF.txt') -Destination $klasor

# Zip elle yazılır: PowerShell 5.1'in Compress-Archive'ı girdi adlarında "\" kullanabiliyor.
# Girdiler sıralı, "/" ayırıcılı ve "<ad>/" önekli; yalnız deflate.
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$dosyalar = Get-ChildItem $klasor -Recurse -File | Sort-Object { $_.FullName.Substring($klasor.Length + 1).Replace('\', '/') } -CaseSensitive
$akis = [System.IO.File]::Open($zip, [System.IO.FileMode]::CreateNew)
try {
    $arsiv = New-Object System.IO.Compression.ZipArchive($akis, [System.IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($f in $dosyalar) {
            $goreli = $f.FullName.Substring($klasor.Length + 1).Replace('\', '/')
            $girdi = $arsiv.CreateEntry("$ad/$goreli", [System.IO.Compression.CompressionLevel]::Optimal)
            $girdi.LastWriteTime = $f.LastWriteTime
            $hedef = $girdi.Open()
            try {
                $kaynak = [System.IO.File]::OpenRead($f.FullName)
                try { $kaynak.CopyTo($hedef) } finally { $kaynak.Dispose() }
            } finally { $hedef.Dispose() }
        }
    } finally { $arsiv.Dispose() }
} finally { $akis.Dispose() }

# Tek dosyalık kurulum exe'si: zip derleme anında ECHORA_PAKET_ZIP ile gömülür (-DerlemeYok yalnız
# echora.exe derlemesini atlar; kurulum exe'si her zaman bu zip'ten yeniden derlenir).
$kurulumAdi = "Echora-Kurulum-$surum.exe"
$kurulumExe = Join-Path $Cikti $kurulumAdi
if (Test-Path $kurulumExe) { Remove-Item $kurulumExe -Force }
Write-Host 'Kurulum exe''si derleniyor (cargo build --release --locked -p kurulum)...'
$env:ECHORA_PAKET_ZIP = $zip
Push-Location $kok
try {
    & cargo build --release --locked -p kurulum
    if ($LASTEXITCODE -ne 0) { throw "Kurulum exe'si derlenemedi (çıkış kodu $LASTEXITCODE)" }
} finally {
    Pop-Location
    Remove-Item Env:\ECHORA_PAKET_ZIP -ErrorAction SilentlyContinue
}
$kurulumKaynak = Join-Path $kok 'target\release\echora-kurulum.exe'
if (-not (Test-Path $kurulumKaynak)) { throw "Derlenmiş kurulum exe'si yok: $kurulumKaynak" }
Copy-Item $kurulumKaynak -Destination $kurulumExe

# Pencere açmadan gömülü paketi doğrula (özet + zip içeriği); GUI exe'nin çıktısı yönlendirilip okunur.
# Start-Process yerine .NET Process: ortamda büyük/küçük harfi farklı aynı adlı değişkenler varsa
# (Git Bash'ten çağrıda HOME/Home) Start-Process 5.1'de "anahtar zaten eklenmiş" diye düşer.
$bilgi = New-Object System.Diagnostics.ProcessStartInfo
$bilgi.FileName = $kurulumExe
$bilgi.Arguments = '--dogrula'
$bilgi.UseShellExecute = $false
$bilgi.RedirectStandardOutput = $true
$bilgi.CreateNoWindow = $true
$bilgi.StandardOutputEncoding = [Text.Encoding]::UTF8
$p = [System.Diagnostics.Process]::Start($bilgi)
$dogrulaMetni = $p.StandardOutput.ReadToEnd()
$p.WaitForExit()
if ($p.ExitCode -ne 0) { throw "Kurulum exe'si gömülü paketi doğrulayamadı (çıkış kodu $($p.ExitCode)): $dogrulaMetni" }
Write-Host "Kurulum doğrulaması: $($dogrulaMetni.Trim())"

# sha256sum biçimi: "<küçük harf onaltılık>  <ad>", LF satır sonu, BOM'suz UTF-8. İki dosya: zip ve kurulum.
$h = (Get-FileHash -Algorithm SHA256 -Path $zip).Hash.ToLowerInvariant()
$hk = (Get-FileHash -Algorithm SHA256 -Path $kurulumExe).Hash.ToLowerInvariant()
[System.IO.File]::WriteAllText($ozetler, "$h  $ad.zip`n$hk  $kurulumAdi`n", (New-Object System.Text.UTF8Encoding($false)))

# Özet: zip içeriği ve boyutlar.
$okuma = [System.IO.Compression.ZipFile]::OpenRead($zip)
try {
    Write-Host ''
    Write-Host "Zip içeriği ($($okuma.Entries.Count) girdi):"
    foreach ($g in $okuma.Entries) {
        '{0,12:N0}  {1}' -f $g.Length, $g.FullName | Write-Host
    }
    $acik = ($okuma.Entries | Measure-Object -Property Length -Sum).Sum
} finally { $okuma.Dispose() }
$boyut = (Get-Item $zip).Length
Write-Host ''
Write-Host ('{0}: {1:N0} bayt (açılmış {2:N0} bayt)' -f $zip, $boyut, $acik)
Write-Host "SHA-256: $h"
Write-Host ('{0}: {1:N0} bayt' -f $kurulumExe, (Get-Item $kurulumExe).Length)
Write-Host "SHA-256: $hk"
Write-Host "Özet dosyası: $ozetler"
