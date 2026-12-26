#ifndef MyAppVersion
  #define MyAppVersion "0.9.20"
#endif
#ifndef StageDir
  #define StageDir "out\stage"
#endif
#ifndef OutDir
  #define OutDir "out"
#endif

[Setup]
AppId={{8F4C3D2A-7B1E-4A9D-9E6F-2B8D4C1A5F20}
AppName=LinuxLive
AppVersion={#MyAppVersion}
AppPublisher=LinuxLive (MIT fork of mustafabushra/WINDOLIVE)
AppPublisherURL=https://github.com/iijawadm/linuxlive
AppSupportURL=https://github.com/iijawadm/linuxlive/issues
DefaultDirName={autopf}\LinuxLive
DefaultGroupName=LinuxLive
DisableProgramGroupPage=yes
LicenseFile={#StageDir}\LICENSE.txt
OutputDir={#OutDir}
OutputBaseFilename=LinuxLive-windows-x64-Setup
SetupIconFile=windolive.ico
UninstallDisplayIcon={app}\bin\windolive-app.exe
Compression=lzma2/fast
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
WizardStyle=modern
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ChangesEnvironment=yes
CloseApplications=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "addtopath"; Description: "Add LinuxLive CLI tools to PATH"; GroupDescription: "System Integration"

[Files]
Source: "{#StageDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\LinuxLive"; Filename: "{app}\bin\windolive-app.exe"; WorkingDir: "{app}"; Comment: "Talk to Windows. It sees your screen and acts safely."
Name: "{group}\Uninstall LinuxLive"; Filename: "{uninstallexe}"
Name: "{autodesktop}\LinuxLive"; Filename: "{app}\bin\windolive-app.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{olddata};{app}\bin"; Tasks: addtopath; Check: NeedsAddPath(ExpandConstant('{app}\bin'))
Root: HKCU; Subkey: "Software\Google\Chrome\NativeMessagingHosts\com.windolive.page"; ValueType: string; ValueData: "{app}\browser\com.windolive.page.json"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Microsoft\Edge\NativeMessagingHosts\com.windolive.page"; ValueType: string; ValueData: "{app}\browser\com.windolive.page.json"; Flags: uninsdeletekey

[Run]
Filename: "{app}\bin\windolive-app.exe"; Description: "Launch LinuxLive"; Flags: nowait postinstall skipifsilent

[Code]
function NeedsAddPath(Param: string): boolean;
var
  OrigPath: string;
begin
  if not RegQueryStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', OrigPath) then
  begin
    Result := True;
    exit;
  end;
  Result := Pos(';' + Uppercase(Param) + ';', ';' + Uppercase(OrigPath) + ';') = 0;
end;
