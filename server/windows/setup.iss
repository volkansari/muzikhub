; MüzikHub Sunucu — Windows kurulum programı (Inno Setup 6.3+)
; Derleme: .github/scripts/build-installer.ps1 -Exe <muzikhub-server.exe> -Arch x64|x86|arm64
; Dosya UTF-8 BOM ile kaydedilmelidir; yoksa Türkçe harfler bozulur.

#define AppName "MüzikHub Sunucu"
#define ExeName "muzikhub-server.exe"
#define RuleName "MuzikHub Sunucu"

[Setup]
AppId={{8C1B7E52-3F0A-4D0E-9B57-6E2C4A91D7F3}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=Volkan SARI
AppPublisherURL=https://github.com/volkansari/muzikhub
AppSupportURL=https://github.com/volkansari/muzikhub/issues
VersionInfoVersion={#AppVersion}
DefaultDirName={autopf}\MuzikHub Sunucu
DisableProgramGroupPage=yes
; Program Files ve güvenlik duvarı kuralı için gerekli.
PrivilegesRequired=admin
MinVersion=10.0
#if Arch == "x64"
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#elif Arch == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#endif
; Güncellerken çalışan sunucu kapatılır ("çıkılsın mı" sorusu beklenmez).
CloseApplications=force
RestartApplications=no
SetupIconFile=muzikhub.ico
UninstallDisplayIcon={app}\muzikhub.ico
OutputBaseFilename=muzikhub-server-setup-windows-{#Arch}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "tr"; MessagesFile: "compiler:Languages\Turkish.isl"

[Tasks]
Name: "autostart"; Description: "Bilgisayar açılınca sunucuyu otomatik başlat (simge durumunda)"; GroupDescription: "Başlangıç:"
Name: "firewall"; Description: "Güvenlik duvarında özel ağlardan (ev, iş) bağlantıya izin ver"; GroupDescription: "Ağ:"
Name: "desktopicon"; Description: "Masaüstüne kısayol koy"; GroupDescription: "Kısayollar:"

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "{#ExeName}"; Flags: ignoreversion
Source: "muzikhub.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#ExeName}"; IconFilename: "{app}\muzikhub.ico"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#ExeName}"; IconFilename: "{app}\muzikhub.ico"; Tasks: desktopicon

[Run]
; Otomatik başlatma, yöneticinin değil kurulumu açan kullanıcının ayarıdır.
Filename: "{app}\{#ExeName}"; Parameters: "--set-autostart on"; Flags: runhidden runasoriginaluser; Tasks: autostart; StatusMsg: "Otomatik başlatma ayarlanıyor..."
Filename: "{app}\{#ExeName}"; Parameters: "--set-autostart off"; Flags: runhidden runasoriginaluser; Tasks: not autostart
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""{#RuleName}"""; Flags: runhidden
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall add rule name=""{#RuleName}"" dir=in action=allow protocol=TCP profile=private program=""{app}\{#ExeName}"""; Flags: runhidden; Tasks: firewall; StatusMsg: "Güvenlik duvarı ayarlanıyor..."
Filename: "{app}\{#ExeName}"; Description: "{#AppName} programını şimdi aç"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/f /im {#ExeName}"; Flags: runhidden; RunOnceId: "Kapat"
Filename: "{app}\{#ExeName}"; Parameters: "--set-autostart off"; Flags: runhidden; RunOnceId: "OtomatikBaslatma"
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""{#RuleName}"""; Flags: runhidden; RunOnceId: "GuvenlikDuvari"
