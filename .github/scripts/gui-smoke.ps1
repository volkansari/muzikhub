# Sunucu arayüzünü açar; pencere geliyor ve program ayakta kalıyor mu bakar.
# Sonucu "annotation" olarak yazar (loglar indirilemediğinde de görülebilsin diye).
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Shot)
$ErrorActionPreference = 'Stop'

$log = Join-Path $env:RUNNER_TEMP 'gui-smoke.log'
$p = Start-Process -FilePath (Resolve-Path $Exe) -ArgumentList '--gui' -PassThru -RedirectStandardError $log
$null = $p.Handle   # ExitCode okunabilsin
Start-Sleep -Seconds 20
$p.Refresh()

$alive = -not $p.HasExited
$title = if ($alive) { $p.MainWindowTitle } else { '' }
if ($alive) {
    try {
        Add-Type -AssemblyName System.Windows.Forms, System.Drawing
        $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
        $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
        [System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
        $bmp.Save([IO.Path]::GetFullPath($Shot, $PWD.Path))
    } catch { Write-Host "Ekran görüntüsü alınamadı: $_" }
    Stop-Process -Id $p.Id -Force
}

$text = (Get-Content $log -Raw -Encoding utf8) ?? ''
Write-Host $text
$msg = "pencere='$title' çıkış='$(if (-not $alive) { $p.ExitCode })'`n$text"
$msg = $msg.Replace('%', '%25').Replace("`r", '').Replace("`n", '%0A')
# Hata penceresi de aynı başlığı taşır; bu yüzden günlüğe de bakılır.
if ($alive -and $title -like '*Hub Sunucu*' -and $text -notmatch 'Arayüz açılamadı') {
    Write-Host "::notice title=Arayüz açıldı::$msg"
} else {
    Write-Host "::error title=Arayüz açılmadı::$msg"
    exit 1
}
