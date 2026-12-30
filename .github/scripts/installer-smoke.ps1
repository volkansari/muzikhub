# Kurulum programını gerçekten kurar, otomatik başlatmayı ve kaldırmayı sınar.
# Sonucu "annotation" olarak yazar (loglar indirilemediğinde de görülebilsin diye).
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Shot)
$ErrorActionPreference = 'Stop'

$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$name = 'MuzikHub Sunucu'
$setupLog = Join-Path $env:RUNNER_TEMP 'setup.log'
$notes = [Collections.Generic.List[string]]::new()

Add-Type -Namespace Win -Name Api -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string title);
[DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
'@

function Check([bool]$ok, [string]$what) {
    if (-not $ok) { throw "BAŞARISIZ: $what" }
    $notes.Add("tamam: $what"); Write-Host "tamam: $what"
}
function Wait-Until([scriptblock]$test, [int]$seconds) {
    for ($i = 0; $i -lt $seconds * 2; $i++) { if (& $test) { return $true }; Start-Sleep -Milliseconds 500 }
    return $false
}
function Install([string[]]$extra) {
    $p = Start-Process (Resolve-Path $Setup) -ArgumentList (@('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/LOG=`"$setupLog`"") + $extra) -PassThru
    $null = $p.Handle
    if (-not $p.WaitForExit(180000)) { $p.Kill(); throw 'kurulum 3 dakikada bitmedi' }
    Check ($p.ExitCode -eq 0) "kurulum bitti (çıkış $($p.ExitCode)) $extra"
}
function Get-Autostart { (Get-ItemProperty $runKey -Name $name -ErrorAction Ignore).$name }
function Get-Rule { Get-NetFirewallRule -DisplayName $name -ErrorAction Ignore }
function Get-Server { @(Get-Process muzikhub-server -ErrorAction Ignore) }
function Get-Window { [Win.Api]::FindWindowW('Window Class', 'MüzikHub Sunucu') }
function Get-Greeting {
    try {
        $c = [Net.Sockets.TcpClient]::new('127.0.0.1', 6600); $c.ReceiveTimeout = 2000
        try { [IO.StreamReader]::new($c.GetStream()).ReadLine() } finally { $c.Dispose() }
    } catch { '' }
}
# Oturum açılışında Windows'un yaptığı gibi: kayıttaki komut satırı aynen çalıştırılır.
function Start-AsLogin { $null = (New-Object -ComObject WScript.Shell).Run((Get-Autostart), 1, $false) }

try {
    Install @()
    $cmd = Get-Autostart
    Check ($cmd -match '^"(.+\\muzikhub-server\.exe)" "?--minimized"?$') "otomatik başlatma kaydı: $cmd"
    $exe = $Matches[1]; $dir = Split-Path $exe
    Check ((Test-Path $exe) -and $dir -like '*\Program Files*') 'program Program Files altında'
    $r = Get-Rule
    Check ("$($r.Profile) $($r.Direction) $($r.Action) $($r.Enabled)" -eq 'Private Inbound Allow True') 'güvenlik duvarı kuralı yalnızca özel ağ'
    Check (Test-Path "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\MüzikHub Sunucu.lnk") 'Başlat menüsü kısayolu'

    Start-AsLogin
    Check (Wait-Until { (Get-Greeting) -like 'OK MPD*' } 60) 'otomatik açılışta sunucu bağlantı kabul ediyor'
    Check (Wait-Until { $w = Get-Window; $w -ne [IntPtr]::Zero -and [Win.Api]::IsIconic($w) } 20) 'pencere simge durumunda'

    $second = Start-Process $exe -PassThru; $null = $second.Handle
    Check ($second.WaitForExit(20000)) 'ikinci kopya kendini kapatıyor'
    Check ((Get-Server).Count -eq 1) 'tek kopya çalışıyor'
    Check (Wait-Until { -not [Win.Api]::IsIconic((Get-Window)) } 10) 'kısayol çalışan pencereyi öne getiriyor'
    Start-Sleep 3
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $b = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bmp = [Drawing.Bitmap]::new($b.Width, $b.Height)
    [Drawing.Graphics]::FromImage($bmp).CopyFromScreen($b.Location, [Drawing.Point]::Empty, $b.Size)
    $bmp.Save([IO.Path]::GetFullPath($Shot, $PWD.Path))

    # Program açıkken güncelleme, otomatik başlatma işaretsiz
    Install @('/TASKS=""')
    Check ((Get-Server).Count -eq 0) 'güncelleme çalışan sunucuyu kapatıyor'
    Check (-not (Get-Autostart)) 'işaret kaldırılınca otomatik başlatma siliniyor'
    Check (-not (Get-Rule)) 'işaret kaldırılınca güvenlik duvarı kuralı siliniyor'

    Install @('/TASKS="autostart,firewall"')
    Check ([bool](Get-Autostart)) 'otomatik başlatma yeniden açıldı'
    Start-AsLogin
    Check (Wait-Until { (Get-Server).Count -eq 1 } 20) 'program yeniden başladı'

    Start-Process "$dir\unins000.exe" -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
    Check (Wait-Until { -not (Test-Path $exe) } 60) 'program dosyası silindi'
    Check (Wait-Until { -not (Get-Autostart) -and -not (Get-Rule) -and (Get-Server).Count -eq 0 } 20) 'kaldırınca kayıt, kural ve süreç kalmıyor'
    $msg = $notes -join "`n"; $kind = 'notice title=Kurulum programı çalışıyor'
} catch {
    $tail = if (Test-Path $setupLog) { (Get-Content $setupLog -Tail 30) -join "`n" }
    $msg = "$_`n$($notes -join "`n")`n--- kurulum günlüğü ---`n$tail"; $kind = 'error title=Kurulum programı sınaması'
}
Get-Server | Stop-Process -Force
Write-Host $msg
Write-Host "::$kind::$($msg.Replace('%', '%25').Replace("`r", '').Replace("`n", '%0A'))"
if ($kind -like 'error*') { exit 1 }
