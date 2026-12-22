; ISCC /DAppVersion=... /DPayloadDir=... installer\setup.iss
#define Product "Castle Telemetry Studio"
#define DefaultStudio "{localappdata}\Programs\Castle-Telemetry-Studio"
#define PreviousDefault "{localappdata}\Programs\Castle Telemetry Studio"
; Keep versioned sources in the published ZIP. After the 0.9.4 migration the
; updater replaces installed files without invalidating shortcuts or Inno's log.
#define Studio "castle-telemetry-studio.exe"
#define Helper "castle-telemetry-art.exe"
#define Plugin "castle-telemetry.dll"
#define InstallKey "Software\CastleTelemetryStudio\Setup"
[Setup]
AppId={{7D904902-E2E8-43F3-A2B9-F7FFEA056B58}
AppName={#Product}
AppVersion={#AppVersion}
VersionInfoVersion={#AppVersion}
VersionInfoTextVersion={#AppVersion}
AppPublisher=Castle Crashers Community
AppPublisherURL=https://github.com/JunkSphere/castle-telemetry
AppSupportURL=https://github.com/JunkSphere/castle-telemetry/issues
DefaultDirName={#DefaultStudio}
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
LicenseFile=..\LICENSE
#ifndef MoveOnly
SetupIconFile={#PayloadDir}\studio.ico
#endif
UninstallDisplayName={#Product}
UninstallDisplayIcon={app}\{#Studio}
DisableProgramGroupPage=yes
DisableDirPage=no
; NextButtonClick keeps the localized warning except for an empty legacy layout.
DirExistsWarning=no
DisableWelcomePage=no
AlwaysShowDirOnReadyPage=yes
ShowLanguageDialog=yes
UsePreviousLanguage=yes
UsePreviousAppDir=yes
ChangesAssociations=yes
UsePreviousTasks=no
WizardStyle=modern
WizardSizePercent=132,130
Compression=lzma2/fast
SolidCompression=no
OutputBaseFilename=castle-telemetry-setup
CloseApplications=no
RestartApplications=no
SetupMutex=CastleTelemetryStudioSetup

[Languages]
Name: "enGB"; MessagesFile: "compiler:Default.isl"
Name: "enUS"; MessagesFile: "compiler:Default.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "pt"; MessagesFile: "compiler:Languages\Portuguese.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "zhCN"; MessagesFile: "{#PayloadDir}\ChineseSimplified.isl"

Name: "it"; MessagesFile: "compiler:Languages\Italian.isl"
Name: "ja"; MessagesFile: "{#PayloadDir}\Japanese.isl"
Name: "ko"; MessagesFile: "{#PayloadDir}\Korean.isl"
Name: "zhTW"; MessagesFile: "{#PayloadDir}\ChineseTraditional.isl"
Name: "ptBR"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "es419"; MessagesFile: "compiler:Languages\Spanish.isl"

[LangOptions]
enGB.LanguageName=English (United Kingdom)
enGB.LanguageID=$0809
enUS.LanguageName=English (United States)
enUS.LanguageID=$0409
es.LanguageName=Español (España)
es419.LanguageName=Español (Latinoamérica)
es419.LanguageID=$580A
pt.LanguageName=Português (Portugal)
ptBR.LanguageName=Português (Brasil)
zhCN.LanguageName=简体中文 (Chinese, Simplified)
zhTW.LanguageName=繁體中文 (Chinese, Traditional)
ja.LanguageName=日本語 (Japanese)
ko.LanguageName=한국어 (Korean)

[CustomMessages]
#include "messages.isi"

[Tasks]
Name: "startmenu"; Description: "{cm:SearchLink}"; GroupDescription: "{cm:Access}"
Name: "desktop"; Description: "{cm:DesktopLink}"; GroupDescription: "{cm:Access}"; Flags: unchecked
Name: "associations"; Description: "{cm:AssociateFiles}"; GroupDescription: "{cm:Opening}"
Name: "checkstudio"; Description: "{cm:CheckStudio}"; GroupDescription: "{cm:Opening}"; Flags: unchecked
Name: "reopen"; Description: "{cm:Reopen}"; GroupDescription: "{cm:Opening}"
Name: "cachedart"; Description: "{cm:CachedArt}"; GroupDescription: "{cm:Opening}"
; Keep /TASKS for unattended installs. Interactive setup shows native controls
; on separate pages instead of a scrolling, tri-state task tree.
Name: "recorder"; Description: "{cm:Record}"; GroupDescription: "{cm:Game}"; Flags: checkablealone
Name: "recorder\loader"; Description: "{cm:Loader}"
Name: "recorder\check"; Description: "{cm:CheckGame}"; Flags: unchecked dontinheritcheck
Name: "recorder\cache"; Description: "{cm:CacheExit}"; Flags: unchecked dontinheritcheck
Name: "recorder\updates"; Description: "{cm:UpdatePlugins}"

[Dirs]
; 001. CanWrite creates folders before Inno starts tracking them. Record
; only the directories we created. Inno removes these only when empty.
Name: "{app}"; Flags: uninsalwaysuninstall; Check: CreatedApp
Name: "{code:Folder|packs}"; Flags: uninsalwaysuninstall; Check: CreatedPacks
Name: "{code:Folder|game}\plugins"; Flags: uninsalwaysuninstall; Check: CreatedPlugins
Name: "{code:Folder|game}\CastleTelemetry"; Flags: uninsalwaysuninstall; Check: CreatedHelper

#ifdef MoveOnly
; The in-app updater already installed these files. Only refresh the
; registered folder, links and uninstall information for the same version.
[UninstallDelete]
Type: files; Name: "{app}\{#Studio}"
Type: files; Name: "{app}\NOTICES.txt"
Type: files; Name: "{app}\cc-plugins\README.txt"
Type: dirifempty; Name: "{app}\cc-plugins"
#include AddBackslash(PayloadDir) + "moved-packs.isi"
Type: dirifempty; Name: "{app}\resource_packs"; Check: MovedDefaultPacks
Type: dirifempty; Name: "{app}"
[Files]
Source: "..\LICENSE"; DestDir: "{tmp}"; DestName: "studio-license.txt"; Flags: deleteafterinstall; AfterInstall: ApplyChoices
#else
[Files]
Source: "{#PayloadDir}\castle-telemetry-studio-v{#AppVersion}.exe"; DestDir: "{app}"; DestName: "{#Studio}"; Flags: ignoreversion
Source: "{#PayloadDir}\resource_packs\*.cctpack"; DestDir: "{code:Folder|packs}"; Flags: ignoreversion
Source: "{#PayloadDir}\plugins\castle-telemetry-v{#AppVersion}.dll"; DestDir: "{code:Folder|game}\plugins"; DestName: "{#Plugin}"; Check: WithRecorder; Flags: ignoreversion
Source: "{#PayloadDir}\plugins\castle-telemetry-art-v{#AppVersion}.exe"; DestDir: "{code:Folder|game}\CastleTelemetry"; DestName: "{#Helper}"; Check: WithRecorder; Flags: ignoreversion
Source: "{#PayloadDir}\castle-telemetry.ini"; DestDir: "{code:Folder|game}\plugins"; Check: CreatedIni; Flags: ignoreversion
Source: "{#PayloadDir}\castle-telemetry.ini"; DestDir: "{code:Folder|game}\plugins"; Check: ResetExistingIni; Flags: ignoreversion uninsneveruninstall
Source: "{#PayloadDir}\cc-plugins\dinput8.dll"; DestDir: "{code:Folder|game}"; Check: WithLoader; Flags: onlyifdoesntexist uninsneveruninstall
Source: "{#PayloadDir}\cc-plugins\README.txt"; DestDir: "{app}\cc-plugins"; Flags: ignoreversion
Source: "{#PayloadDir}\legacy-plugins.txt"; Flags: dontcopy
Source: "{#PayloadDir}\NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion; AfterInstall: ApplyChoices
#endif

[Registry]
; 001. Persist Setup's own choices independently of recent-file browsing
; and player-editable settings. Read these before the uninstall log runs.
Root: HKCU; Subkey: "Software\CastleTelemetryStudio"; Flags: uninsdeletekeyifempty
Root: HKCU; Subkey: "{#InstallKey}"; ValueType: string; ValueName: "Studio"; ValueData: "{app}"; Flags: uninsdeletevalue uninsdeletekeyifempty
Root: HKCU; Subkey: "{#InstallKey}"; ValueType: string; ValueName: "Packs"; ValueData: "{code:Folder|packs}"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "{#InstallKey}"; ValueType: string; ValueName: "Recordings"; ValueData: "{code:Folder|logs}"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "{#InstallKey}"; ValueType: string; ValueName: "OwnedCache"; ValueData: "{code:Folder|cache}"; Check: CreatedCache; Flags: uninsdeletevalue
Root: HKCU; Subkey: "{#InstallKey}"; ValueType: string; ValueName: "Game"; ValueData: "{code:Folder|game}"; Check: HasRecorder; Flags: uninsdeletevalue
; Use stable identifiers so that Windows can keep the user's choice across versions.
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "CastleTelemetryStudio"; ValueData: "Software\CastleTelemetryStudio\Capabilities"; Flags: uninsdeletevalue; Check: WithAssociations
Root: HKCU; Subkey: "Software\CastleTelemetryStudio\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{#Product}"; Flags: uninsdeletekey; Check: WithAssociations
Root: HKCU; Subkey: "Software\CastleTelemetryStudio\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "{cm:FileTypes}"; Check: WithAssociations
Root: HKCU; Subkey: "Software\CastleTelemetryStudio\Capabilities"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: """{app}\{#Studio}"",0"; Check: WithAssociations

Root: HKCU; Subkey: "Software\CastleTelemetryStudio\Capabilities\FileAssociations"; ValueType: string; ValueName: ".cctlog"; ValueData: "CastleTelemetryStudio.Log"; Check: WithAssociations
Root: HKCU; Subkey: "Software\Classes\CastleTelemetryStudio.Log"; ValueType: string; ValueData: "{#Product} (.cctlog)"; Flags: uninsdeletekey; Check: WithAssociations
Root: HKCU; Subkey: "Software\Classes\CastleTelemetryStudio.Log\DefaultIcon"; ValueType: string; ValueData: """{app}\{#Studio}"",0"; Check: WithAssociations
Root: HKCU; Subkey: "Software\Classes\CastleTelemetryStudio.Log\shell\open\command"; ValueType: string; ValueData: """{app}\{#Studio}"" ""%1"""; Check: WithAssociations
Root: HKCU; Subkey: "Software\Classes\.cctlog\OpenWithProgids"; ValueType: string; ValueName: "CastleTelemetryStudio.Log"; ValueData: ""; Flags: uninsdeletevalue uninsdeletekeyifempty; Check: WithAssociations
Root: HKCU; Subkey: "Software\Classes\.cctlog"; ValueType: string; ValueData: "CastleTelemetryStudio.Log"; Check: UnclaimedType('.cctlog')

Root: HKCU; Subkey: "Software\CastleTelemetryStudio\Capabilities\FileAssociations"; ValueType: string; ValueName: ".cctdemo"; ValueData: "CastleTelemetryStudio.Demo"; Check: WithAssociations
Root: HKCU; Subkey: "Software\Classes\CastleTelemetryStudio.Demo"; ValueType: string; ValueData: "{#Product} (.cctdemo)"; Flags: uninsdeletekey; Check: WithAssociations
Root: HKCU; Subkey: "Software\Classes\CastleTelemetryStudio.Demo\DefaultIcon"; ValueType: string; ValueData: """{app}\{#Studio}"",0"; Check: WithAssociations
Root: HKCU; Subkey: "Software\Classes\CastleTelemetryStudio.Demo\shell\open\command"; ValueType: string; ValueData: """{app}\{#Studio}"" ""%1"""; Check: WithAssociations
Root: HKCU; Subkey: "Software\Classes\.cctdemo\OpenWithProgids"; ValueType: string; ValueName: "CastleTelemetryStudio.Demo"; ValueData: ""; Flags: uninsdeletevalue uninsdeletekeyifempty; Check: WithAssociations
Root: HKCU; Subkey: "Software\Classes\.cctdemo"; ValueType: string; ValueData: "CastleTelemetryStudio.Demo"; Check: UnclaimedType('.cctdemo')

Root: HKCU; Subkey: "Software\CastleTelemetryStudio\Capabilities\FileAssociations"; ValueType: string; ValueName: ".cctpart"; ValueData: "CastleTelemetryStudio.Part"; Check: WithAssociations
Root: HKCU; Subkey: "Software\Classes\CastleTelemetryStudio.Part"; ValueType: string; ValueData: "{#Product} (.cctpart)"; Flags: uninsdeletekey; Check: WithAssociations
Root: HKCU; Subkey: "Software\Classes\CastleTelemetryStudio.Part\DefaultIcon"; ValueType: string; ValueData: """{app}\{#Studio}"",0"; Check: WithAssociations
Root: HKCU; Subkey: "Software\Classes\CastleTelemetryStudio.Part\shell\open\command"; ValueType: string; ValueData: """{app}\{#Studio}"" ""%1"""; Check: WithAssociations
Root: HKCU; Subkey: "Software\Classes\.cctpart\OpenWithProgids"; ValueType: string; ValueName: "CastleTelemetryStudio.Part"; ValueData: ""; Flags: uninsdeletevalue uninsdeletekeyifempty; Check: WithAssociations
Root: HKCU; Subkey: "Software\Classes\.cctpart"; ValueType: string; ValueData: "CastleTelemetryStudio.Part"; Check: UnclaimedType('.cctpart')

[Icons]
Name: "{userdesktop}\{#Product}"; Filename: "{app}\{#Studio}"; WorkingDir: "{app}"; Check: WithDesktop

[Run]
Filename: "{app}\{#Studio}"; Description: "{cm:LaunchProgram,{#Product}}"; Flags: postinstall nowait skipifsilent

Filename: "{code:DefaultAppsPage}"; Description: "{cm:ChooseDefaults}"; Flags: shellexec postinstall skipifsilent unchecked nowait; Check: OfferDefaultApps

[Code]
var
  GamePage, DataPage: TInputDirWizardPage;
  Maintenance: TWizardPage;
  InstallPage, WindowsPage, StudioPage, RecorderPage, ModePage: TWizardPage;
  FullInstall, ViewerOnly, DemoChoice, ReducedDemoChoice: TNewRadioButton;
  StartLink, DesktopLink, Associations, CheckStudio, Reopen, CachedArt: TNewCheckBox;
  Loader, CheckGame, CacheExit, UpdatePlugins: TNewCheckBox;
  ChoicesLoaded: Boolean;
  AddRecorderChoice, RemoveChoice: TNewRadioButton;
  AddLoader, LaunchBox, DefaultsBox: TNewCheckBox;
  OldVersion, OldUninstaller, OldDir, PackDefault, LogDefault: String;
  Existing, Removing, Configured: Boolean;
  MigrateDefault, DefaultMoved: Boolean;
  OldRecorder, OldLoader, OldDesktop, OldAssociations: Boolean;
  StableStudio, StableRecorder: Boolean;
  StagedGame: String;
  NewApp, NewPacks, NewCache, NewPlugins, NewHelper, NewIni: Boolean;
  Retired, Originals, KnownComponents: TArrayOfString;

{ Keep command-line task names compatible with earlier unattended installs.
  Normal wizard choices are independent controls, with no mixed checkbox state. }
function Chosen(Box: TNewCheckBox; Task: String): Boolean;
begin
  if WizardSilent then Result := WizardIsTaskSelected(Task)
  else Result := Box.Checked;
end;

function AddingRecorder: Boolean;
begin
  Result := False;
  if AddRecorderChoice <> nil then Result := AddRecorderChoice.Checked;
end;

function HasRecorder: Boolean;
begin
  if Existing then Result := AddingRecorder or OldRecorder
  else if WizardSilent then Result := WizardIsTaskSelected('recorder')
  else Result := FullInstall.Checked;
end;

function WithRecorder: Boolean;
begin
  Result := HasRecorder and not (Existing and
    (ExpandConstant('{param:CTSkipPlugins|0}') = '1'));
end;

function ChoosingRecorder: Boolean;
begin
  Result := AddingRecorder or (not Existing and WithRecorder);
end;

function WithLoader: Boolean;
begin
  if AddingRecorder then Result := AddLoader.Checked
  else if Existing then Result := OldLoader
  else Result := Chosen(Loader, 'recorder\loader');
  Result := WithRecorder and Result;
end;

function WithDesktop: Boolean;
begin
  if Existing then Result := OldDesktop
  else Result := Chosen(DesktopLink, 'desktop');
end;

function WithAssociations: Boolean;
begin
  if Existing then Result := OldAssociations
  else Result := Chosen(Associations, 'associations');
end;

function UnclaimedType(Ext: String): Boolean;
var Current: String;
begin
  { Leave existing handlers and protected Windows default app choices alone. }
  Result := WithAssociations and
    (not RegQueryStringValue(HKCR, Ext, '', Current) or (Current = ''));
end;

function OfferDefaultApps: Boolean;
begin
  Result := not Existing and WithAssociations;
end;

function DefaultAppsPage(Param: String): String;
var Windows: TWindowsVersion;
begin
  Result := 'ms-settings:defaultapps';
  GetWindowsVersionEx(Windows);
  if Windows.Build >= 22000 then
    Result := Result + '?registeredAppUser=CastleTelemetryStudio';
end;

{ Uninstall removes only a fallback still targeting this copy of Studio.
  Leave other applications' choices and protected UserChoice keys alone. }

function Folder(Which: String): String;
begin
  if Which = 'game' then Result := GamePage.Values[0]
  else if Which = 'packs' then Result := DataPage.Values[0]
  else if Which = 'logs' then Result := DataPage.Values[1]
  else Result := DataPage.Values[2];
  Result := RemoveBackslashUnlessRoot(Trim(Result));
  if (Which = 'cache') and (CompareText(ExtractFileName(Result), 'artwork-cache') <> 0) then
    Result := AddBackslash(Result) + 'artwork-cache';
end;

#ifdef MoveOnly
function MovedDefaultPacks: Boolean;
begin
  Result := CompareText(Folder('packs'),ExpandConstant('{app}\resource_packs')) = 0;
end;
#endif

function ResetExistingIni: Boolean;
begin
  Result := ChoosingRecorder and not NewIni;
end;

function CreatedApp: Boolean;
begin
  Result := NewApp;
end;

function CreatedPacks: Boolean;
begin
  Result := NewPacks;
end;

function CreatedCache: Boolean;
begin
  Result := NewCache;
end;

function CreatedPlugins: Boolean;
begin
  Result := WithRecorder and NewPlugins;
end;

function CreatedHelper: Boolean;
begin
  Result := WithRecorder and NewHelper;
end;

{ The cc-plugins loader is shared with other mods. Older uninstallers
  decide whether to delete it by reading this value before calling Studio. }
function ForgetLoaderOwnership: Boolean;
begin
  Result := not RegValueExists(HKCU, '{#InstallKey}', 'OwnedLoader');
  if not Result then
    Result := RegDeleteValue(HKCU, '{#InstallKey}', 'OwnedLoader');
end;

function CreatedIni: Boolean;
begin
  Result := WithRecorder and NewIni;
end;

function LangCode: String;
begin
  Result := ActiveLanguage;
  if Result = 'enGB' then Result := 'en-GB';
  if Result = 'enUS' then Result := 'en-US';
  if Result = 'zhCN' then Result := 'zh-CN';
  if Result = 'zhTW' then Result := 'zh-TW';
  if Result = 'ptBR' then Result := 'pt-BR';
  if Result = 'es419' then Result := 'es-419';
end;

function Setting(Key, Def: String): String;
begin
  if Existing then Result := GetPreviousData(Key, Def)
  else Result := ExpandConstant('{param:CT' + Key + '|' + Def + '}');
end;

function GameDefault: String;
var Steam: String;
begin
  if not RegQueryStringValue(HKCU, 'Software\Valve\Steam', 'SteamPath', Steam) then
    Steam := ExpandConstant('{commonpf32}\Steam');
  StringChangeEx(Steam, '/', '\', True);
  Result := RemoveBackslashUnlessRoot(Steam) + '\steamapps\common\CastleCrashers';
end;

{ Use the wizard font and actual available width. Help wraps independently
  of the native checkbox/radio glyph, including at increased display scaling. }
procedure HintText(Page: TWizardPage; var Y: Integer; Offset: Integer; Key: String);
var Info: TNewStaticText;
begin
  Info := TNewStaticText.Create(Page);
  Info.Parent := Page.Surface;
  Info.AutoSize := False;
  Info.WordWrap := True;
  Info.ShowAccelChar := False;
  Info.Left := ScaleX(Offset);
  Info.Top := Y;
  Info.Width := Page.SurfaceWidth - Info.Left - ScaleX(6);
  Info.Caption := CustomMessage(Key);
  Info.AdjustHeight;
  Y := Info.Top + Info.Height + ScaleY(12);
end;

function OptionBox(Page: TWizardPage; var Y: Integer; Key, Help: String;
  Selected: Boolean): TNewCheckBox;
begin
  Result := TNewCheckBox.Create(Page);
  Result.Parent := Page.Surface;
  Result.SetBounds(ScaleX(5), Y, Page.SurfaceWidth - ScaleX(10), ScaleY(21));
  Result.Caption := CustomMessage(Key);
  Result.Font.Style := [fsBold];
  Result.Checked := Selected;
  Y := Result.Top + Result.Height;
  HintText(Page, Y, 24, Help);
end;

function OptionRadio(Page: TWizardPage; var Y: Integer; Key, Help: String;
  Selected: Boolean): TNewRadioButton;
begin
  Result := TNewRadioButton.Create(Page);
  Result.Parent := Page.Surface;
  Result.SetBounds(ScaleX(5), Y, Page.SurfaceWidth - ScaleX(10), ScaleY(21));
  Result.Caption := CustomMessage(Key);
  if Help <> '' then Result.Font.Style := [fsBold];
  Result.Checked := Selected;
  Y := Result.Top + Result.Height;
  if Help <> '' then HintText(Page, Y, 24, Help)
  else Y := Y + ScaleY(6);
end;

function IsLocal(Path: String; MaxLength: Integer): Boolean; forward;

procedure CreateMaintenancePage;
var Y: Integer; FirstAction, ProgramPath: String; CanAdd, SelectAdd: Boolean;
    Installed, Candidate: Int64;
begin
  { The list in CreateInputOptionPage clips the radio circles at some
    display scales. Use native sibling buttons like the recording mode page. }
  Maintenance := CreateCustomPage(wpWelcome, CustomMessage('Maintain'), CustomMessage('Existing'));
  Y := ScaleY(4);
  HintText(Maintenance, Y, 5, 'MaintainHelp');
  if OldVersion = '{#AppVersion}' then FirstAction := 'Repair'
  else FirstAction := 'Upgrade';
  { A Studio patch can be newer than Inno's last installation record. }
  ProgramPath := OldDir + '\{#Studio}';
  if StableStudio and IsLocal(ProgramPath, 255) and GetPackedVersion(ProgramPath, Installed)
    and StrToVersion('{#AppVersion}', Candidate) and (ComparePackedVersion(Installed, Candidate) = 0)
    then FirstAction := 'Repair';
  CanAdd := Existing and not OldRecorder and (ExpandConstant('{param:CTSkipPlugins|0}') <> '1');
  SelectAdd := CanAdd and (ExpandConstant('{param:CTAddRecorder|0}') = '1');
  OptionRadio(Maintenance, Y, FirstAction, '', not SelectAdd);
  if CanAdd then AddRecorderChoice := OptionRadio(Maintenance, Y, 'AddRecorder', '', SelectAdd);
  RemoveChoice := OptionRadio(Maintenance, Y, 'Remove', '', False);
end;

procedure CreateChoicePages;
var Y: Integer;
begin
  InstallPage := CreateCustomPage(wpSelectTasks, CustomMessage('InstallTitle'), CustomMessage('InstallIntro'));
  Y := ScaleY(4);
  FullInstall := OptionRadio(InstallPage, Y, 'Record', 'RecordHelp', True);
  ViewerOnly := OptionRadio(InstallPage, Y, 'Viewer', 'ViewerHelp', False);
  Y := Y + ScaleY(8);
  HintText(InstallPage, Y, 5, 'Fresh');

  WindowsPage := CreateCustomPage(InstallPage.ID, CustomMessage('WindowsTitle'), CustomMessage('WindowsIntro'));
  Y := ScaleY(4);
  StartLink := OptionBox(WindowsPage, Y, 'SearchLink', 'SearchHelp', True);
  DesktopLink := OptionBox(WindowsPage, Y, 'DesktopLink', 'DesktopHelp', False);
  Associations := OptionBox(WindowsPage, Y, 'AssociateFiles', 'AssociateHelp', True);

  StudioPage := CreateCustomPage(WindowsPage.ID, CustomMessage('StudioTitle'), CustomMessage('StudioIntro'));
  Y := ScaleY(4);
  CheckStudio := OptionBox(StudioPage, Y, 'CheckStudio', 'CheckStudioHelp', False);
  Reopen := OptionBox(StudioPage, Y, 'Reopen', 'ReopenHelp', True);
  CachedArt := OptionBox(StudioPage, Y, 'CachedArt', 'CachedHelp', True);

  RecorderPage := CreateCustomPage(StudioPage.ID, CustomMessage('RecorderTitle'), CustomMessage('RecorderIntro'));
  Y := ScaleY(4);
  Loader := OptionBox(RecorderPage, Y, 'Loader', 'LoaderHelp', True);
  CheckGame := OptionBox(RecorderPage, Y, 'CheckGame', 'CheckGameHelp', False);
  CacheExit := OptionBox(RecorderPage, Y, 'CacheExit', 'CacheExitHelp', False);
  UpdatePlugins := OptionBox(RecorderPage, Y, 'UpdatePlugins', 'UpdateHelp', True);
end;

{ Read optional /TASKS overrides only once, so Back never loses edits. }
procedure InitialiseChoices;
begin
  ChoicesLoaded := True;
  StartLink.Checked := WizardIsTaskSelected('startmenu');
  DesktopLink.Checked := WizardIsTaskSelected('desktop');
  Associations.Checked := WizardIsTaskSelected('associations');
  CheckStudio.Checked := WizardIsTaskSelected('checkstudio');
  Reopen.Checked := WizardIsTaskSelected('reopen');
  CachedArt.Checked := WizardIsTaskSelected('cachedart');
  FullInstall.Checked := WizardIsTaskSelected('recorder');
  ViewerOnly.Checked := not FullInstall.Checked;
  if FullInstall.Checked then begin
    Loader.Checked := WizardIsTaskSelected('recorder\loader');
    CheckGame.Checked := WizardIsTaskSelected('recorder\check');
    CacheExit.Checked := WizardIsTaskSelected('recorder\cache');
    UpdatePlugins.Checked := WizardIsTaskSelected('recorder\updates');
  end;
end;

function FileAttributes(Name: String): Integer;
 external 'GetFileAttributesW@kernel32.dll stdcall';

{ Temporary upgrade path for installations using the pre-1.0.3 default.
  Match the complete registered location. Never infer ownership from a name. }
function UnderOldDefault(Path: String): Boolean;
var Prefix: String;
begin
  Prefix := AddBackslash(OldDir);
  Result := (CompareText(Path, OldDir) = 0) or
    (CompareText(Copy(Path, 1, Length(Prefix)), Prefix) = 0);
end;

function EligibleDefault: Boolean;
var Registered, NewDir, Packs: String;
begin
  Result := False;
  NewDir := ExpandConstant('{#DefaultStudio}');
  if not StableStudio or (CompareText(OldDir, ExpandConstant('{#PreviousDefault}')) <> 0)
    or not RegQueryStringValue(HKCU, '{#InstallKey}', 'Studio', Registered)
    or (CompareText(Registered, OldDir) <> 0)
    or not IsLocal(OldDir,185) or (FileAttributes(NewDir) <> -1)
    or not FileExists(OldDir + '\{#Studio}') or not IsLocal(OldDir + '\{#Studio}',255)
    or not IsLocal(OldUninstaller,255) or not IsLocal(OldDir + '\unins000.dat',255)
    or not IsLocal(OldDir + '\cc-plugins',255) then Exit;
  { Custom data or game trees inside Studio would need their own migration. }
  Packs := Folder('packs');
  if UnderOldDefault(Packs) and (CompareText(Packs, OldDir + '\resource_packs') <> 0) then Exit;
  if UnderOldDefault(Folder('logs')) or UnderOldDefault(Folder('cache'))
    or (OldRecorder and UnderOldDefault(Folder('game'))) then Exit;
  Result := IsLocal(Packs,181);
end;

procedure InitializeWizard;
var Y: Integer; Mode: String;
begin
#if Copy(AppVersion, 1, 2) != "0."
  WizardForm.Caption := FmtMessage(SetupMessage(msgSetupWindowTitle), ['{#Product} v{#AppVersion}']);
#endif
  { Inno Setup recreates the uninstall key before RegisterPreviousData.
    Remember these choices while the previous registration is still intact. }
  OldRecorder := GetPreviousData('Game', '') <> '';
  OldLoader := GetPreviousData('Loader', '') = '1';
  OldDesktop := GetPreviousData('Desktop', '') = '1';
  OldAssociations := GetPreviousData('Associations', '1') = '1';
  OldDir := GetPreviousData('Studio', '');
  OldVersion := GetPreviousData('Version', '');
  OldUninstaller := OldDir + '\unins000.exe';
  Existing := (OldDir <> '') and FileExists(OldUninstaller);
  StableStudio := Existing and (GetPreviousData('StableStudio', '') = '1');
  StableRecorder := Existing and OldRecorder and (GetPreviousData('StableRecorder', '') = '1');
  if Existing then WizardForm.DirEdit.Text := OldDir;
  CreateMaintenancePage;
  CreateChoicePages;
  GamePage := CreateInputDirPage(RecorderPage.ID, CustomMessage('Game'),
    CustomMessage('GameWhere'), CustomMessage('GameInfo'), False, '');
  GamePage.Add(CustomMessage('GameFolder'));
  if AddRecorderChoice <> nil then begin
    { Viewer-only installations have no saved game folder or loader choice. }
    GamePage.Values[0] := ExpandConstant('{param:CTGame|' + GameDefault + '}');
    Y := GamePage.Edits[0].Top + GamePage.Edits[0].Height + ScaleY(12);
    AddLoader := OptionBox(GamePage, Y, 'Loader', 'LoaderHelp',
      ExpandConstant('{param:CTLoader|1}') <> '0');
  end else GamePage.Values[0] := Setting('Game', GameDefault);
  ModePage := CreateCustomPage(GamePage.ID, CustomMessage('RecordingMode'), CustomMessage('ModeIntro'));
  Y := ScaleY(4);
  Mode := Lowercase(Trim(ExpandConstant('{param:CTMode|log}')));
  if Mode = 'reduced' then Mode := 'reduced-demo';
  OptionRadio(ModePage, Y, 'GeneralLog', 'LogHelp', (Mode <> 'demo') and (Mode <> 'reduced-demo'));
  DemoChoice := OptionRadio(ModePage, Y, 'Demo', 'DemoHelp', Mode = 'demo');
  ReducedDemoChoice := OptionRadio(ModePage, Y, 'ReducedDemo', 'ReducedDemoHelp', Mode = 'reduced-demo');
  DataPage := CreateInputDirPage(ModePage.ID, CustomMessage('Data'),
    CustomMessage('DataWhere'), CustomMessage('DataInfo'), False, '');
  DataPage.Add(CustomMessage('Packs'));
  DataPage.Add(CustomMessage('Recordings'));
  DataPage.Add(CustomMessage('Cache'));
  PackDefault := AddBackslash(WizardDirValue) + 'resource_packs';
  LogDefault := ExpandConstant('{userdocs}\Castle Telemetry\telemetry-logs');
  DataPage.Values[0] := Setting('Packs', PackDefault);
  DataPage.Values[1] := Setting('Recordings', LogDefault);
  DataPage.Values[2] := Setting('Cache', ExpandConstant('{localappdata}\CastleTelemetryStudio\artwork-cache'));
  MigrateDefault := EligibleDefault;
#ifdef MoveOnly
  if not WizardSilent or not MigrateDefault or WithRecorder or AddingRecorder then Abort;
#endif
  if MigrateDefault then begin
    WizardForm.DirEdit.Text := ExpandConstant('{#DefaultStudio}');
    if CompareText(Folder('packs'), OldDir + '\resource_packs') = 0 then
      DataPage.Values[0] := WizardForm.DirEdit.Text + '\resource_packs';
  end;
end;

{ Preserve Inno's normal post-install actions. Let Windows paint the two
  controls individually instead of clipping the glyphs in the list. }
procedure FinishChoiceChanged(Sender: TObject);
begin
  if Sender = LaunchBox then WizardForm.RunList.Checked[0] := LaunchBox.Checked
  else if Sender = DefaultsBox then WizardForm.RunList.Checked[1] := DefaultsBox.Checked;
end;

procedure FinishOptions;
var Help: TNewStaticText; X, Y, W: Integer;
begin
  if (WizardForm.RunList.Items.Count = 0) or (LaunchBox <> nil) then Exit;
  X := WizardForm.RunList.Left + ScaleX(4);
  Y := WizardForm.RunList.Top;
  W := WizardForm.RunList.Width - ScaleX(8);
  WizardForm.RunList.Visible := False;
  LaunchBox := TNewCheckBox.Create(WizardForm);
  LaunchBox.Parent := WizardForm.RunList.Parent;
  LaunchBox.SetBounds(X, Y, W, ScaleY(22));
  LaunchBox.Caption := FmtMessage(CustomMessage('LaunchProgram'), ['{#Product}']);
  LaunchBox.Checked := WizardForm.RunList.Checked[0];
  LaunchBox.OnClick := @FinishChoiceChanged;
  if WizardForm.RunList.Items.Count < 2 then Exit;
  DefaultsBox := TNewCheckBox.Create(WizardForm);
  DefaultsBox.Parent := LaunchBox.Parent;
  DefaultsBox.SetBounds(X, Y + ScaleY(30), W, ScaleY(22));
  DefaultsBox.Caption := CustomMessage('ChooseDefaults');
  DefaultsBox.Checked := WizardForm.RunList.Checked[1];
  DefaultsBox.OnClick := @FinishChoiceChanged;
  Help := TNewStaticText.Create(WizardForm);
  Help.Parent := LaunchBox.Parent;
  Help.AutoSize := False;
  Help.WordWrap := True;
  Help.SetBounds(X + ScaleX(19), DefaultsBox.Top + DefaultsBox.Height, W - ScaleX(19), ScaleY(18));
  Help.Caption := CustomMessage('DefaultsHelp');
  Help.AdjustHeight;
end;

procedure CurPageChanged(CurPageID: Integer);
var Suggested: String;
begin
  if CurPageID = wpFinished then FinishOptions;
  if (CurPageID = InstallPage.ID) and not ChoicesLoaded then InitialiseChoices;
  if (CurPageID = DataPage.ID) and not Existing then begin
    if DataPage.Values[0] = PackDefault then begin
      PackDefault := AddBackslash(WizardDirValue) + 'resource_packs';
      DataPage.Values[0] := PackDefault;
    end;
    if DataPage.Values[1] = LogDefault then begin
      Suggested := ExpandConstant('{userdocs}\Castle Telemetry\telemetry-logs');
      if WithRecorder then Suggested := Folder('game') + '\telemetry-logs';
      DataPage.Values[1] := Suggested;
      LogDefault := Suggested;
    end;
  end;
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := (PageID = wpSelectTasks) or
    ((PageID = Maintenance.ID) and not Existing) or
    ((PageID = RecorderPage.ID) and (Existing or not WithRecorder)) or
    (((PageID = GamePage.ID) or (PageID = ModePage.ID)) and not ChoosingRecorder) or
    (Existing and ((PageID = wpSelectDir) or (PageID = InstallPage.ID) or
      (PageID = WindowsPage.ID) or (PageID = StudioPage.ID) or
      (PageID = DataPage.ID) or (PageID = wpLicense)));
end;

procedure RemoveInstalledStudio; forward;

{ 0.9.0 may already have been removed with its original uninstaller. Only
  reuse the empty default tree. Never clear a directory during navigation. }
function EmptyStudioFolder(Dir: String; AllowPacks: Boolean): Boolean;
var Entry: TFindRec;
begin
  Result := False;
  if not IsLocal(Dir, 210) or not FindFirst(Dir + '\*', Entry) then Exit;
  try
    repeat
      if (Entry.Name <> '.') and (Entry.Name <> '..') then begin
        if not AllowPacks or (CompareText(Entry.Name, 'resource_packs') <> 0) or
           ((Entry.Attributes and $410) <> $10) then Exit;
        if not EmptyStudioFolder(Dir + '\' + Entry.Name, False) then Exit;
      end;
    until not FindNext(Entry);
    Result := True;
  finally
    FindClose(Entry);
  end;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
var App: String;
begin
  Result := True;
  if (CurPageID = wpSelectDir) and not Existing and not WizardSilent then begin
    App := RemoveBackslashUnlessRoot(Trim(WizardForm.DirEdit.Text));
    if DirExists(App) and
       ((CompareText(App, ExpandConstant('{#DefaultStudio}')) <> 0)
        or not EmptyStudioFolder(App, True)) then
      Result := MsgBox(FmtMessage(SetupMessage(msgDirExists), [App]),
        mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES;
    Exit;
  end;
  if (CurPageID = GamePage.ID) and WithRecorder then begin
    { Only castle.exe has to exist. PrepareToInstall creates the subfolders. }
    Result := FileExists(Folder('game') + '\castle.exe');
    if not Result then
      SuppressibleMsgBox(CustomMessage('GameMissing'), mbError, MB_OK, IDOK);
    Exit;
  end;
  if (CurPageID = Maintenance.ID) and Existing and RemoveChoice.Checked then begin
    Result := False;
    RemoveInstalledStudio;
  end;
end;

procedure CancelButtonClick(CurPageID: Integer; var Cancel, Confirm: Boolean);
begin
  if Removing then Confirm := False;
end;

function UpdateReadyMemo(Space, NewLine, UserInfo, DirInfo, TypeInfo,
  ComponentsInfo, GroupInfo, TasksInfo: String): String;
begin
  if Existing then Result := CustomMessage('MaintainHelp')
  else begin
    Result := CustomMessage('Fresh') + NewLine + NewLine;
    if WithRecorder then Result := Result + CustomMessage('Record')
    else Result := Result + CustomMessage('Viewer');
    if Chosen(StartLink, 'startmenu') then Result := Result + NewLine + Space + CustomMessage('SearchLink');
    if WithDesktop then Result := Result + NewLine + Space + CustomMessage('DesktopLink');
    if WithAssociations then Result := Result + NewLine + Space + CustomMessage('AssociateFiles');
    if Chosen(CheckStudio, 'checkstudio') then Result := Result + NewLine + Space + CustomMessage('CheckStudio');
    if Chosen(Reopen, 'reopen') then Result := Result + NewLine + Space + CustomMessage('Reopen');
    if Chosen(CachedArt, 'cachedart') then Result := Result + NewLine + Space + CustomMessage('CachedArt');
    if WithRecorder then begin
      if WithLoader then Result := Result + NewLine + Space + CustomMessage('Loader');
      if Chosen(CheckGame, 'recorder\check') then Result := Result + NewLine + Space + CustomMessage('CheckGame');
      if Chosen(CacheExit, 'recorder\cache') then Result := Result + NewLine + Space + CustomMessage('CacheExit');
      if Chosen(UpdatePlugins, 'recorder\updates') then Result := Result + NewLine + Space + CustomMessage('UpdatePlugins');
    end;
  end;
  if AddingRecorder then begin
    Result := Result + NewLine + CustomMessage('AddRecorder');
    if WithLoader then Result := Result + NewLine + CustomMessage('Loader');
  end;
  Result := Result + NewLine + NewLine + DirInfo + NewLine;
  if WithRecorder then begin
    Result := Result + CustomMessage('GameFolder') + NewLine + Space + Folder('game') + NewLine;
    Result := Result + CustomMessage('RecorderRollback') + NewLine;
  end;
  if ChoosingRecorder then begin
    if ReducedDemoChoice.Checked then Result := Result + CustomMessage('ReducedDemo') + NewLine
    else if DemoChoice.Checked then Result := Result + CustomMessage('Demo') + NewLine
    else Result := Result + CustomMessage('GeneralLog') + NewLine;
  end;
  Result := Result + CustomMessage('Packs') + NewLine + Space + Folder('packs') + NewLine +
    CustomMessage('Recordings') + NewLine + Space + Folder('logs') + NewLine +
    CustomMessage('Cache') + NewLine + Space + Folder('cache');
end;

procedure RegisterPreviousData(PreviousDataKey: Integer);
begin
  SetPreviousData(PreviousDataKey, 'Studio', ExpandConstant('{app}'));
  SetPreviousData(PreviousDataKey, 'Version', '{#AppVersion}');
  SetPreviousData(PreviousDataKey, 'StableStudio', '1');
  if WithRecorder or StableRecorder then SetPreviousData(PreviousDataKey, 'StableRecorder', '1');
  SetPreviousData(PreviousDataKey, 'Packs', Folder('packs'));
  SetPreviousData(PreviousDataKey, 'Recordings', Folder('logs'));
  SetPreviousData(PreviousDataKey, 'Cache', Folder('cache'));
  if HasRecorder then SetPreviousData(PreviousDataKey, 'Game', Folder('game'))
  else SetPreviousData(PreviousDataKey, 'Game', '');
  if WithLoader or (Existing and OldLoader) then SetPreviousData(PreviousDataKey, 'Loader', '1');
  if WithAssociations then SetPreviousData(PreviousDataKey, 'Associations', '1')
  else SetPreviousData(PreviousDataKey, 'Associations', '0');
  if WithDesktop then SetPreviousData(PreviousDataKey, 'Desktop', '1');
end;

function IsLocal(Path: String; MaxLength: Integer): Boolean;
var P: String; Attr: Integer;
begin
  Result := False;
  if (Length(Path) < 4) or (Length(Path) > MaxLength) or
    (Copy(Path, 2, 2) <> ':\') or (Pos('"',Path) <> 0) or
    (Pos(':',Copy(Path,3,Length(Path))) <> 0) or
    (CompareText(ExpandFileName(Path), Path) <> 0) then Exit;
  P := Path;
  while Length(P) > 3 do begin
    if (Copy(P, Length(P), 1) = '.') or (Copy(P, Length(P), 1) = ' ') then Exit;
    Attr := FileAttributes(P);
    if (Attr <> -1) and ((Attr and $400) <> 0) then Exit;
    P := ExtractFileDir(P);
  end;
  Result := True;
end;

function CreateProbe(Dir, Prefix: String; Unique: Cardinal; FileName: String): Cardinal;
 external 'GetTempFileNameW@kernel32.dll stdcall';

function CanWrite(Path: String): Boolean;
var Temp: String;
begin
  Result := False;
  if not ForceDirectories(Path) then Exit;
  try
    SetLength(Temp, 261);
    if CreateProbe(Path, 'ctw', 0, Temp) = 0 then Exit;
    Result := DeleteFile(Copy(Temp, 1, Pos(#0, Temp) - 1));
  except
    Result := False;
  end;
end;

function AppsRunning: Boolean;
var Locator, Services, Processes: Variant;
begin
  Result := False;
  try
    Locator := CreateOleObject('WbemScripting.SWbemLocator');
    Services := Locator.ConnectServer('.', 'root\CIMV2');
    Processes := Services.ExecQuery('SELECT Name FROM Win32_Process WHERE ' +
      'Name LIKE ''castle-telemetry-studio-v%.exe'' OR Name LIKE ''castle-telemetry-art-v%.exe''' +
      ' OR Name = ''{#Studio}'' OR Name = ''{#Helper}''' +
      ' OR Name = ''castle.exe''');
    Result := Processes.Count > 0;
  except
    Log(GetExceptionMessage);
  end;
end;

function IsKnown(Path: String; var Releases: TArrayOfString): Boolean;
var I: Integer; Key: String;
begin
  Result := False;
  if not FileExists(Path) or not IsLocal(Path, 255) then Exit;
  Key := ExtractFileName(Path) + ' ';
  for I := 0 to GetArrayLength(Releases) - 1 do
    if CompareText(Copy(Releases[I],1,Length(Key)),Key) = 0 then begin
      { A tested preview and a later release can share the same filename. }
      if CompareText(Releases[I], Key + GetSHA256OfFile(Path)) = 0 then begin
        Result := True;
        Exit;
      end;
    end;
end;

procedure RestorePrevious;
var I: Integer;
begin
  for I := 0 to GetArrayLength(Originals)-1 do
    if not FileExists(Originals[I]) and FileExists(Retired[I]) then
      RenameFile(Retired[I], Originals[I]);
  SetArrayLength(Originals,0);
  SetArrayLength(Retired,0);
end;

function StageOldRecorder(Dir: String; var Releases: TArrayOfString): String;
var Item: TFindRec; Path, Staged: String; I: Integer;
begin
  Result := '';
  if FindFirst(Dir + '\castle-telemetry-v*.dll', Item) then begin
    try
      repeat
        if CompareText(Item.Name, '{#Plugin}') <> 0 then begin
          Path := Dir + '\' + Item.Name;
          Staged := Path + '.ct-setup-rollback';
          if not IsKnown(Path,Releases) or FileExists(Staged) or not RenameFile(Path,Staged) then begin
            Result := CustomMessage('Conflict') + #13#10 + Path;
            Exit;
          end;
          I := GetArrayLength(Originals);
          SetArrayLength(Originals,I+1);
          SetArrayLength(Retired,I+1);
          Originals[I] := Path;
          Retired[I] := Staged;
        end;
      until not FindNext(Item);
    finally
      FindClose(Item);
    end;
  end;
end;

{ An earlier Setup does not own any of the new paths. After in-app updates
  the file's version may be newer than Setup's saved installation version. }
function CheckBinary(Path: String; Owned: Boolean): String;
var Found, Candidate: Int64;
begin
  Result := '';
  if not IsLocal(Path, 255) or DirExists(Path) then
    Result := CustomMessage('BadFolder') + #13#10 + Path
  else if FileExists(Path) then begin
    if not Owned then
      Result := SetupMessage(msgFileExists2) + #13#10 + Path
    else if GetPackedVersion(Path, Found) and StrToVersion('{#AppVersion}', Candidate)
      and (ComparePackedVersion(Found, Candidate) > 0) then
      Result := SetupMessage(msgExistingFileNewer2) + #13#10 + Path;
  end;
end;

procedure UndoDefaultMove;
begin
  if DefaultMoved then begin
    if not RenameFile(ExpandConstant('{#DefaultStudio}'), OldDir) then
      RaiseException(CustomMessage('CleanupFailed'));
    DefaultMoved := False;
  end;
end;

#ifdef MoveOnly
function SamePatchVersion: Boolean;
var Installed, Candidate: Int64;
begin
  Result := GetPackedVersion(OldDir + '\{#Studio}', Installed) and
    StrToVersion('{#AppVersion}', Candidate) and (ComparePackedVersion(Installed, Candidate) = 0);
end;
#endif

function PrepareToInstall(var NeedsRestart: Boolean): String;
var App, Packs, Logs, Cache, Game: String;
begin
  StagedGame := '';
  UndoDefaultMove;
  RestorePrevious;
#ifdef MoveOnly
  { Allow the initiating Studio process to finish closing. No game files
    are changed. If still busy, the next ordinary exit can try again. }
  Sleep(1000);
  Result := CustomMessage('BadFolder');
  if not MigrateDefault or not SamePatchVersion then Exit;
#endif
  Result := CustomMessage('CloseApps');
  if AppsRunning then Exit;
  Result := CustomMessage('BadFolder');
  App := RemoveBackslashUnlessRoot(WizardDirValue);
  Packs := Folder('packs');
  Logs := Folder('logs');
  Cache := Folder('cache');
  Game := Folder('game');
  if MigrateDefault then begin
    if (CompareText(App, ExpandConstant('{#DefaultStudio}')) <> 0) or
      (FileAttributes(App) <> -1) or not IsLocal(OldDir,185) or
      UnderOldDefault(Game) then Exit;
    Result := CheckBinary(OldDir + '\{#Studio}', True);
    if Result <> '' then Exit;
    Result := CustomMessage('BadFolder');
  end else if Existing and (CompareText(OldDir,App) <> 0) then Exit;
  if not IsLocal(App,185) or not IsLocal(Packs,181) or not IsLocal(Logs,190) or not IsLocal(Cache,190) then Exit;
  if (CompareText(Packs,Logs)=0) or (CompareText(Packs,Cache)=0) or (CompareText(Logs,Cache)=0) or
     (CompareText(App,Logs)=0) or (CompareText(App,Cache)=0) or (CompareText(App,Packs)=0) then begin
    Result := CustomMessage('SameFolder');
    Exit;
  end;
  Result := CheckBinary(App + '\{#Studio}', StableStudio);
  if Result <> '' then Exit;
  Result := CustomMessage('BadFolder');
  NewApp := not DirExists(App) or
    (CompareText(App, ExpandConstant('{#DefaultStudio}')) = 0);
  NewPacks := not DirExists(Packs) or
    (CompareText(Packs, App + '\resource_packs') = 0);
  NewCache := not DirExists(Cache);
  if WithRecorder then begin
    if not IsLocal(Game,187) or not FileExists(Game + '\castle.exe') then begin
      Result := CustomMessage('GameMissing');
      Exit;
    end;
    Result := CheckBinary(Game + '\plugins\{#Plugin}', StableRecorder);
    if Result <> '' then Exit;
    Result := CheckBinary(Game + '\CastleTelemetry\{#Helper}', StableRecorder);
    if Result <> '' then Exit;
    Result := CustomMessage('BadFolder');
    NewPlugins := not DirExists(Game + '\plugins');
    NewHelper := not DirExists(Game + '\CastleTelemetry');
    NewIni := not FileExists(Game + '\plugins\castle-telemetry.ini');
    if not IsLocal(Game + '\plugins',205) or not IsLocal(Game + '\CastleTelemetry',212) or
       not IsLocal(Game + '\plugins\castle-telemetry.ini',240) or
       not CanWrite(Game + '\plugins') or not CanWrite(Game + '\CastleTelemetry') or
       (WithLoader and not FileExists(Game + '\dinput8.dll') and not CanWrite(Game)) then Exit;
  end;
  { Move only after the application lock and path checks. RenameFile does
    not replace an occupied directory. Keep the move reversible until commit. }
  if MigrateDefault then begin
    if not RenameFile(OldDir, App) then Exit;
    DefaultMoved := True;
    Log('Migrated the registered default Studio folder');
  end;
  if not CanWrite(App) or not CanWrite(Packs) or not CanWrite(Cache) or not CanWrite(Logs) then begin
    UndoDefaultMove;
    Exit;
  end;
  if not ForgetLoaderOwnership then begin
    UndoDefaultMove;
    Result := CustomMessage('CleanupFailed');
    Exit;
  end;
  if WithRecorder then begin
    ExtractTemporaryFile('legacy-plugins.txt');
    if not LoadStringsFromFile(ExpandConstant('{tmp}\legacy-plugins.txt'), KnownComponents) then begin
      UndoDefaultMove;
      Exit;
    end;
    Result := StageOldRecorder(Game + '\plugins', KnownComponents);
    if Result <> '' then begin
      RestorePrevious;
      UndoDefaultMove;
    end else StagedGame := Game;
  end else Result := '';
end;

procedure ApplyChoices;
var Args: String; Code: Integer;
begin
  Args := 'configure-install';
  if AddingRecorder then begin
    Args := Args + ' --add-recorder --plugins "' + Folder('game') + '\plugins" --recordings "' + Folder('logs') + '"';
  end else if Existing then Args := Args + ' --repair'
  else begin
    Args := Args + ' --language ' + LangCode + ' --packs "' + Folder('packs') +
      '" --recordings "' + Folder('logs') + '" --cache "' + Folder('cache') + '"';
    if Chosen(StartLink, 'startmenu') then Args := Args + ' --start-menu';
    if Chosen(CheckStudio, 'checkstudio') then Args := Args + ' --check-studio';
    if not Chosen(Reopen, 'reopen') then Args := Args + ' --no-reopen';
    if not Chosen(CachedArt, 'cachedart') then Args := Args + ' --no-cached-art';
    if WithRecorder then begin
      Args := Args + ' --plugins "' + Folder('game') + '\plugins"';
      if Chosen(CheckGame, 'recorder\check') then Args := Args + ' --check-game';
      if Chosen(CacheExit, 'recorder\cache') then Args := Args + ' --cache-on-exit';
      if not Chosen(UpdatePlugins, 'recorder\updates') then Args := Args + ' --no-plugin-updates';
    end;
  end;
  if ChoosingRecorder then begin
    if ReducedDemoChoice.Checked then Args := Args + ' --reduced-demo'
    else if DemoChoice.Checked then Args := Args + ' --demo';
  end;
  if DefaultMoved then Args := Args + ' --migrate-default';
  Log('Studio configure-install started');
  if not Exec(ExpandConstant('{app}\{#Studio}'), Args, ExpandConstant('{app}'),
        SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then begin
    Log('Studio configure-install failed with code ' + IntToStr(Code));
    RaiseException(CustomMessage('Failed') + ' (' + IntToStr(Code) + ')');
  end;
  Configured := True;
  Log('Studio configure-install complete');
end;

{ An AfterInstall exception can be handled by Setup. Never report success
  to the updater if Studio failed and rolled back the requested settings. }
function GetCustomSetupExitCode: Integer;
begin
  Result := 0;
  if not Configured and not Removing then Result := 10;
end;

procedure RetireHelpers(Dir: String; var Releases: TArrayOfString);
var Item: TFindRec; Path: String;
begin
  if FindFirst(Dir + '\castle-telemetry-art-v*.exe', Item) then begin
    try
      repeat
        Path := Dir + '\' + Item.Name;
        if (CompareText(Item.Name, '{#Helper}') <> 0) and IsKnown(Path,Releases) then
          DeleteFile(Path);
      until not FindNext(Item);
    finally
      FindClose(Item);
    end;
  end;
end;

procedure CurStepChanged(Step: TSetupStep);
var I: Integer;
begin
  { Only clean the validated folder for this successful recorder installation. }
  if (Step = ssPostInstall) and Configured and (StagedGame <> '') then begin
    Log('Finalizing staged recorder update');
    for I := 0 to GetArrayLength(Retired)-1 do DeleteFile(Retired[I]);
    RetireHelpers(StagedGame + '\plugins', KnownComponents);
    RetireHelpers(StagedGame + '\CastleTelemetry', KnownComponents);
    StagedGame := '';
  end;
end;

procedure DeinitializeSetup;
begin
  if not Configured then begin
    RestorePrevious;
    UndoDefaultMove;
  end;
end;

#include "uninstall.isi"
