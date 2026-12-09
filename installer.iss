#ifndef MyAppVersion
  #define MyAppVersion "0.5.10"
#endif

[Setup]
AppId={{8E4C7A91-3F2B-4D8E-9A1C-5B6E7D8F9A01}
AppName=FFmpeg Studio
AppVersion={#MyAppVersion}
DefaultDirName={localappdata}\Programs\FFmpeg Studio
DefaultGroupName=FFmpeg Studio
PrivilegesRequired=lowest
CloseApplications=yes
CloseApplicationsFilter=ffmpeg-gui.exe,ffmpeg.exe,ffprobe.exe
SetupIconFile=assets\ffmpeg-studio.ico
UninstallDisplayIcon={app}\ffmpeg-gui.exe
OutputDir=.
OutputBaseFilename=FFmpeg-Studio-Windows-Setup
Compression=lzma2
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

[InstallDelete]
Type: filesandordirs; Name: "{app}"
Type: files; Name: "{localappdata}\ffmpeg-studio-caps-*.cache"
Type: files; Name: "{localappdata}\ffmpeg-gui-caps-*.cache"
Type: files; Name: "{localappdata}\ffmpeg-studio-version.txt"
Type: files; Name: "{tmp}\ffmpeg_studio_*"
Type: files; Name: "{tmp}\ffmpeg_gui_*"
Type: files; Name: "{tmp}\ffstudio_*"

[Files]
Source: "FFmpeg-Studio-Windows\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "assets\ffmpeg-studio.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\FFmpeg Studio"; Filename: "{app}\ffmpeg-gui.exe"; IconFilename: "{app}\ffmpeg-gui.exe"
Name: "{autodesktop}\FFmpeg Studio"; Filename: "{app}\ffmpeg-gui.exe"; IconFilename: "{app}\ffmpeg-gui.exe"

[Run]
Filename: "{app}\ffmpeg-gui.exe"; Description: "Launch FFmpeg Studio"; Flags: nowait postinstall skipifsilent

[Code]
procedure CleanOldUninstallEntries;
var
  Names: TArrayOfString;
  I: Integer;
  SubKey, DispName, DispVer: String;
begin
  if RegGetSubkeyNames(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall', Names) then
  begin
    for I := 0 to GetArrayLength(Names) - 1 do
    begin
      SubKey := 'Software\Microsoft\Windows\CurrentVersion\Uninstall\' + Names[I];
      if RegQueryStringValue(HKCU, SubKey, 'DisplayName', DispName) then
      begin
        if (Pos('FFmpeg Studio', DispName) = 1) then
        begin
          RegQueryStringValue(HKCU, SubKey, 'DisplayVersion', DispVer);
          if DispVer <> '{#MyAppVersion}' then
            RegDeleteKeyIncludingSubkeys(HKCU, SubKey);
        end;
      end;
    end;
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssInstall then
    CleanOldUninstallEntries;
end;
