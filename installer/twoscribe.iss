#define AppVer GetEnv("APP_VERSION")
#ifdef GPU
#define Suffix " GPU"
#define FileSuffix "-GPU"
#define DirSuffix "-GPU"
#define Guid "{{6F1C2B7A-5B1E-4C0F-9B58-7A1E2D3C4F11}"
#else
#define Suffix ""
#define FileSuffix ""
#define DirSuffix ""
#define Guid "{{6F1C2B7A-5B1E-4C0F-9B58-7A1E2D3C4F10}"
#endif

[Setup]
AppId={#Guid}
AppName=TwoScribe{#Suffix}
AppVersion={#AppVer}
AppPublisher=Aryan Shah
DefaultDirName={localappdata}\Programs\TwoScribe{#DirSuffix}
DefaultGroupName=TwoScribe{#Suffix}
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
OutputDir=..\dist
OutputBaseFilename=TwoScribe{#FileSuffix}-{#AppVer}-setup
Compression=lzma2
SolidCompression=yes
UninstallDisplayName=TwoScribe{#Suffix}
UninstallDisplayIcon={app}\twoscribe.exe
ArchitecturesInstallIn64BitMode=x64compatible
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "..\stage\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\TwoScribe{#Suffix}"; Filename: "{app}\twoscribe.exe"
Name: "{autodesktop}\TwoScribe{#Suffix}"; Filename: "{app}\twoscribe.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\twoscribe.exe"; Description: "Start TwoScribe (it downloads its speech models on first start)"; Flags: nowait postinstall skipifsilent

; Everything TwoScribe ever puts in its folder, including the downloaded models, is removed on uninstall.
[UninstallDelete]
Type: filesandordirs; Name: "{app}"
