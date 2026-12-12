; TCC-G15 Modern 安装脚本(Inno Setup 6+)
; 用法:先运行 build\publish.ps1,再用 Inno Setup 编译本文件(build\setup.ps1 可自动调用)。
;
; 与旧版安装包的差异(docs/07 §4):
;  - AppId 全新,允许新旧版并存(迁移期不能把用户的旧安装搞坏);
;  - 不再改写安装目录里的任务计划 XML(旧版这个做法换路径后自启会静默失效);
;  - 卸载时清理自启任务,并询问是否保留 %APPDATA%\TccG15Modern 配置。

#define MyAppName "TCC-G15 Modern"
#ifndef MyAppVersion
#define MyAppVersion "3.3.1"
#endif
#define MyAppPublisher "TCC-G15 Modern"
#define MyAppURL "https://github.com/taike-ark/tcc-g15-modern"
#define MyAppExeName "TccG15.exe"
#define AppSourceDir "..\dist\app"
; 默认要求管理员(写 Program Files);ISCC /DMyPrivileges=lowest 可编译出仅用于自动化安装测试的低权限版本。
#ifndef MyPrivileges
  #define MyPrivileges "admin"
#endif

[Setup]
SetupIconFile=..\src\TccG15.AppHost\Assets\app.ico
UninstallDisplayIcon={app}\TccG15.exe
AppId={{6C1F1C0B-8E3A-4B7E-9D1A-2C0F7A5B9E31}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}
DefaultDirName={autopf}\TCC-G15 Modern
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
LicenseFile={#AppSourceDir}\LICENSE
OutputDir=..\dist
OutputBaseFilename=tcc-g15-modern-setup-{#MyAppVersion}
Compression=lzma2
; 每次安装都在 %TEMP%\Setup Log *.txt 留日志,用户报错时可直接取回(无需 /LOG)。
SetupLogging=yes
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; 程序是 asInvoker(非管理员也能看温度),安装本身需要管理员写 Program Files。
PrivilegesRequired={#MyPrivileges}
; 单实例互斥体:安装/卸载前先关掉正在运行的实例。
AppMutex=Local\TccG15Modern.Instance
CloseApplications=yes
UninstallDisplayName={#MyAppName}

[Languages]
Name: "chinesesimplified"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "autostart"; Description: "开机自动启动(任务计划 TCC-G15-Modern,最高权限)"; GroupDescription: "启动选项:"; Flags: unchecked

[Files]
Source: "{#AppSourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{group}\卸载 {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
; 安装完直接启动一次(静默安装不启动),让用户立刻看到托盘图标与「以管理员身份重启」入口。
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; 先删自启任务,再删文件(任务指向 exe,顺序反了会留下无效任务)。
Filename: "{sys}\schtasks.exe"; Parameters: "/delete /tn ""TCC-G15-Modern"" /f"; Flags: runhidden; RunOnceId: "RemoveModernAutostart"

[Code]
// 安装时可选创建自启任务:用当前登录用户 + HighestAvailable,与程序内「设置 → 开机自启」一致。
procedure CurStepChanged(CurStep: TSetupStep);
var
  ResultCode: Integer;
  TaskArgs: String;
begin
  if CurStep = ssPostInstall then
  begin
    if WizardIsTaskSelected('autostart') then
    begin
      TaskArgs := '/create /tn "TCC-G15-Modern" /tr "' + ExpandConstant('{app}\{#MyAppExeName}') + ' --autostart --minimized" ' +
                  '/sc onlogon /rl highest /f';
      if Exec(ExpandConstant('{sys}\schtasks.exe'), TaskArgs, '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then
        Log('自启任务创建完成,退出码 ' + IntToStr(ResultCode))
      else
        MsgBox('自启任务创建失败(可稍后在程序「设置」里重试)。', mbInformation, MB_OK);
    end;
  end;
end;

// 卸载时询问是否保留配置,避免误删用户设置与历史。
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataDir: String;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    DataDir := ExpandConstant('{userappdata}\TccG15Modern');
    if DirExists(DataDir) then
    begin
      if MsgBox('是否保留配置与日志?' + #13#10 + DataDir, mbConfirmation, MB_YESNO) = IDNO then
        DelTree(DataDir, True, True, True);
    end;
  end;
end;
