; SPDX-License-Identifier: GPL-3.0-or-later
; Copyright (c) 2026 JoJiu (Jojiu Viewer). All rights reserved.
; Inno Setup 6 Installer Script for Jojiu Viewer V2.0.0 (Windows x64)

#ifndef ExeSource
  #define ExeSource "..\..\Jojiu-Viewer-V2.0.0.exe"
#endif
#ifndef OutputDir
  #define OutputDir "..\..\dist\installer"
#endif

[Setup]
AppId={{8D6E4A2C-9B1F-4E7A-A3D2-6C5F8E1B2000}
AppName=Jojiu Viewer
AppVerName=Jojiu Viewer V2.0.0
AppVersion=2.0.0
AppPublisher=JoJiu
AppPublisherURL=https://github.com/JoJiu99/Jojiu-Viewer
DefaultDirName={code:GetDefaultInstallDir}
DefaultGroupName=Jojiu Viewer
AllowNoIcons=yes
LicenseFile=..\..\LICENSE
SetupIconFile=..\..\ico\jojiuViewer.ico
UninstallDisplayIcon={app}\Jojiu-Viewer-V2.0.0.exe
OutputDir={#OutputDir}
OutputBaseFilename=Jojiu-Viewer-V2.0.0-Windows-x64-Setup
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
DisableProgramGroupPage=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut / 创建桌面快捷方式"; GroupDescription: "Additional shortcuts / 快捷方式:"

[Files]
Source: "{#ExeSource}"; DestDir: "{app}"; DestName: "Jojiu-Viewer-V2.0.0.exe"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LEGAL.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\CHANGELOG.md"; DestDir: "{app}"; Flags: ignoreversion
; Optional runtime DLLs & external CLI tools (libmpv-2.dll, libraw.dll, dwg2SVG.exe, ffmpeg.exe, ffprobe.exe) when present in libs/
Source: "..\..\libs\*.dll"; DestDir: "{app}\libs"; Flags: ignoreversion skipifsourcedoesntexist
Source: "..\..\libs\*.exe"; DestDir: "{app}\libs"; Flags: ignoreversion skipifsourcedoesntexist

[Icons]
Name: "{group}\Jojiu Viewer"; Filename: "{app}\Jojiu-Viewer-V2.0.0.exe"
Name: "{group}\Uninstall Jojiu Viewer"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Jojiu Viewer"; Filename: "{app}\Jojiu-Viewer-V2.0.0.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Jojiu-Viewer-V2.0.0.exe"; Description: "Launch Jojiu Viewer / 立即启动玖九查看器"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\Jojiu-Viewer-V2.0.0.exe"; Parameters: "--uninstall-cleanup"; Flags: runhidden; RunOnceId: "JojiuCleanup"

[UninstallDelete]
Type: filesandordirs; Name: "{userappdata}\JojiuViewer"
Type: filesandordirs; Name: "{localappdata}\JojiuViewer"
Type: filesandordirs; Name: "{app}\libs"
Type: dirifempty; Name: "{app}"

[Code]
function GetDefaultInstallDir(Param: String): String;
begin
  if DirExists('D:\') then
    Result := 'D:\Jojiu-Viewer'
  else
    Result := ExpandConstant('{autopf}\Jojiu-Viewer');
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Classes\JojiuViewer.Image');
    RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Classes\Applications\Jojiu-Viewer-V2.0.0.exe');
    RegDeleteKeyIncludingSubkeys(HKCU, 'Software\JojiuViewer');
    RegDeleteValue(HKCU, 'Software\RegisteredApplications', 'Jojiu Viewer');
  end;
end;
