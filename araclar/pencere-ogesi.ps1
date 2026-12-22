# Echora'yı Windows 11 "Pencere öğeleri" panosuna ekler ya da kaldırır.
#   .\araclar\pencere-ogesi.ps1            derler, kurar, kaydeder
#   .\araclar\pencere-ogesi.ps1 -Kaldir    kaydı ve dosyaları siler
# Paket imzasızdır: Windows'ta Geliştirici Modu açık olmalıdır (betik bu ayara DOKUNMAZ).
param([switch]$Kaldir)
$ErrorActionPreference = 'Stop'

$kok = Split-Path $PSScriptRoot -Parent
$paketAdi = 'Echora.PencereOgesi'
$echora = Join-Path $env:LOCALAPPDATA 'Programs\Echora'
$hedef = Join-Path $echora 'pencere-ogesi'

function Stop-Oge {
    # Yalnız bizim klasördeki öğe süreci; pano gerekince yeniden başlatır.
    Get-Process 'echora-oge' -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -ieq (Join-Path $hedef 'echora-oge.exe') } | Stop-Process -Force
    Start-Sleep -Milliseconds 300
}

if ($Kaldir) {
    Get-AppxPackage -Name $paketAdi | ForEach-Object { Remove-AppxPackage -Package $_.PackageFullName }
    Stop-Oge
    if (Test-Path -LiteralPath $hedef) { Remove-Item -LiteralPath $hedef -Recurse -Force }
    Write-Host 'Echora pencere öğesi kaldırıldı.'
    return
}

$mod = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock' -ErrorAction SilentlyContinue
if (-not $mod -or $mod.AllowDevelopmentWithoutDevLicense -ne 1) {
    throw 'Geliştirici Modu kapalı. Ayarlar > Sistem > Geliştiriciler için bölümünden açıp yeniden deneyin.'
}
if (-not (Test-Path -LiteralPath (Join-Path $echora 'echora.exe'))) { throw "Echora kurulu değil: $echora" }

Push-Location $kok
try {
    & cargo build --release --locked -p pencere-ogesi
    if ($LASTEXITCODE -ne 0) { throw "Derleme başarısız (çıkış kodu $LASTEXITCODE)" }
} finally { Pop-Location }

$surum = [regex]::Match([IO.File]::ReadAllText("$kok\Cargo.toml"), '(?m)^version = "(\d+\.\d+\.\d+)"').Groups[1].Value
if (-not $surum) { throw 'Sürüm kök Cargo.toml içinde bulunamadı' }

# Yükseltmede kayıt kaldırılmaz: kaldırılsa panoya eklenmiş öğe de silinirdi.
Stop-Oge
New-Item -ItemType Directory -Force -Path $hedef | Out-Null
Copy-Item -Path "$kok\uygulama\pencere-ogesi\paket\*" -Destination $hedef -Recurse -Force
Copy-Item -LiteralPath "$kok\target\release\echora-oge.exe" -Destination $hedef
$bildirim = Join-Path $hedef 'AppxManifest.xml'
$metin = [IO.File]::ReadAllText($bildirim).Replace('Version="0.0.0.0"', "Version=`"$surum.0`"")
[IO.File]::WriteAllText($bildirim, $metin, (New-Object Text.UTF8Encoding $false))
Add-AppxPackage -Register $bildirim -ForceApplicationShutdown
$p = Get-AppxPackage -Name $paketAdi
if (-not $p) { throw 'Paket kaydedilemedi' }
Write-Host "Kaydedildi: $($p.PackageFullName)"
Write-Host 'Panoyu Win+W ile açın, + düğmesinden "Echora" öğesini ekleyin.'
# Pano hizmeti Geliştirici Modu'nu yalnız başlarken okuyor: mod sonradan açıldıysa öğeyi listelemez.
Write-Host 'Listede yoksa oturumu kapatıp açın ya da Görev Yöneticisi''nden WidgetService ile WidgetBoard''u sonlandırın.'
