# Windows kurulum programını Inno Setup ile derler; hatayı "annotation" olarak yazar.
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Arch, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'

$server = (Resolve-Path "$PSScriptRoot/../../server").Path
$version = [regex]::Match((Get-Content "$server/Cargo.toml" -Raw), '(?m)^version = "([\d.]+)"').Groups[1].Value
$iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
if (-not (Test-Path $iscc)) { choco install innosetup -y --no-progress | Out-Host }

$log = & $iscc /Qp "/DAppVersion=$version" "/DArch=$Arch" "/DExe=$((Resolve-Path $Exe).Path)" `
    "/O$([IO.Path]::GetFullPath($Out, $PWD.Path))" "$server\windows\setup.iss" 2>&1 | Out-String
$code = $LASTEXITCODE
Write-Host $log
$msg = $log.Replace('%', '%25').Replace("`r", '').Replace("`n", '%0A')
if ($code -ne 0) { Write-Host "::error title=Kurulum programı derlenemedi::$msg"; exit $code }
if ($log -match 'Warning') { Write-Host "::warning title=Kurulum programı uyarıları::$msg" }
