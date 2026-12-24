[Setup]
AppId={#Identity}
AppName=ReadyDrop
AppVersion={#Version}
AppPublisher=madebydaniz
VersionInfoVersion={#Version}.{#Build}
DefaultDirName={localappdata}\Programs\ReadyDrop
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19041
UninstallDisplayIcon={app}\readydrop.exe
DisableProgramGroupPage=yes
Compression=lzma2
SolidCompression=yes
SetupIconFile={#Icon}
OutputBaseFilename={#Name}
OutputDir={#Dest}
#ifdef Signed
SignTool=rd
SignedUninstaller=yes
#endif

[Files]
Source: "{#Layout}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\ReadyDrop"; Filename: "{app}\readydrop.exe"
