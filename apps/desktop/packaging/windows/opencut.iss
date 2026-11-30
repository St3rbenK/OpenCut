; Windows installer for OpenCut, built by .github/workflows/desktop-release.yml:
;   iscc /DAppVersion=0.8.0 /DSourceDir=dist\OpenCut /DOutputDir=dist opencut.iss
; Installs for the current user by default (no administrator rights needed),
; or for everyone if the user picks that in the first dialog.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\\..\\..\\..\\dist\\OpenCut"
#endif
#ifndef OutputDir
  #define OutputDir "."
#endif

[Setup]
AppId={{283CEED4-60AE-4C38-BFBB-5BA84A2DC946}
AppName=OpenCut
AppVersion={#AppVersion}
AppVerName=OpenCut {#AppVersion}
AppPublisher=OpenCut
AppPublisherURL=https://github.com/St3rbenK/OpenCut
DefaultDirName={autopf}\OpenCut
DefaultGroupName=OpenCut
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir={#OutputDir}
OutputBaseFilename=OpenCut-{#AppVersion}-windows-x86_64-setup
SetupIconFile=icon.ico
UninstallDisplayIcon={app}\OpenCut.exe
UninstallDisplayName=OpenCut
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
ChangesAssociations=yes
CloseApplications=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\OpenCut"; Filename: "{app}\OpenCut.exe"
Name: "{autodesktop}\OpenCut"; Filename: "{app}\OpenCut.exe"; Tasks: desktopicon

[Registry]
; Double-clicking a .opencut project opens it in OpenCut.
Root: HKA; Subkey: "Software\Classes\.opencut"; ValueType: string; ValueName: ""; ValueData: "OpenCut.Project"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\OpenCut.Project"; ValueType: string; ValueName: ""; ValueData: "OpenCut project"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\OpenCut.Project\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\OpenCut.exe,0"
Root: HKA; Subkey: "Software\Classes\OpenCut.Project\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\OpenCut.exe"" ""%1"""

[Run]
Filename: "{app}\OpenCut.exe"; Description: "{cm:LaunchProgram,OpenCut}"; Flags: nowait postinstall skipifsilent
