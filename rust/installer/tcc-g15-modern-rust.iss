; TCC-G15 Modern Rust 安装脚本(Inno Setup 7,兼容 6.3+)
; 用法:先运行 rust\package.ps1(它会准备 dist\package 并调用 ISCC),或手工:
;   ISCC.exe /DMyAppVersion=3.1.0 tcc-g15-modern-rust.iss
;
; 关键约束:
;  - 全新 AppId,按用户安装到 %LOCALAPPDATA%\Programs,不写 Program Files,
;    不覆盖/升级/卸载 C# 主项目;
;  - 安装器不创建任何开机自启项、不写 Run 注册表、不放启动文件夹;
;  - Rust 版自己的任务名是 TCC-G15-Modern-Rust;主项目(C#)的是 TCC-G15-Modern;
;    卸载器只删除 Rust 自己的任务,绝不触碰主项目任务;
;  - 图标使用主项目的 app.ico(SetupIconFile + 快捷方式 + exe 资源)。
;
#define MyAppName "TCC-G15 Modern Rust"
#ifndef MyAppVersion
  #define MyAppVersion "3.1.0"
#endif
#define MyAppPublisher "TCC-G15 Modern"
#define MyAppURL "https://github.com/taike-ark/tcc-g15-modern"
#define MyAppExeName "tccg15.exe"
#define PackageDir "..\dist\package"

[Setup]
; 主项目的图标
SetupIconFile=..\crates\tccg15-host\assets\app.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
; 独立 AppId:与 C# 版互不识别、互不卸载
AppId={{D2B1C4E7-9A3F-4E6B-B1C2-7F8E9D0A3B5C}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}
AppComments=TCC-G15 Modern 的 Rust 并行版(与 C# 主项目并存)
; 按用户安装,不需要管理员;不会碰 Program Files 里的 C# 版
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\TCC-G15 Modern Rust
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
DisableDirPage=no
MinVersion=10.0.17763
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile={#PackageDir}\LICENSE
OutputDir=..\dist
OutputBaseFilename=TCC-G15-Modern-Rust-Setup-{#MyAppVersion}
Compression=lzma2
SolidCompression=yes
SetupLogging=yes
WizardStyle=modern
; 只等待 Rust 版退出;不要碰 C# 版的互斥体
AppMutex=Local\TccG15Modern.Rust.Instance
CloseApplications=yes
UninstallDisplayName={#MyAppName}

[Languages]
Name: "chinesesimplified"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
; 只有可选桌面图标;没有开机自启选项
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#PackageDir}\tccg15.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PackageDir}\QUICKSTART.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PackageDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PackageDir}\NOTICE.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PackageDir}\app.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\app.ico"
Name: "{group}\卸载 {#MyAppName}"; Filename: "{uninstallexe}"; IconFilename: "{app}\app.ico"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\app.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; 只删除 Rust 版自己的自启任务;TCC-G15-Modern 是 C# 主项目的,绝不动它。
Filename: "{sys}\schtasks.exe"; Parameters: "/delete /tn ""TCC-G15-Modern-Rust"" /f"; Flags: runhidden; RunOnceId: "RemoveRustAutostart"

[Code]
// 卸载时只询问是否保留 Rust 数据目录,不触碰 C# 的 TccG15Modern。
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataDir: String;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    DataDir := ExpandConstant('{userappdata}\TccG15Rust');
    if DirExists(DataDir) then
    begin
      if MsgBox('是否保留 Rust 版的配置与日志?' + #13#10 + DataDir, mbConfirmation, MB_YESNO) = IDNO then
        DelTree(DataDir, True, True, True);
    end;
  end;
end;
