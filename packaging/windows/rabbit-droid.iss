; Instalador do Rabbit Droid para Windows (Inno Setup 6).
; Gerado por scripts/empacotar-windows.ps1, que passa Versao, VersaoNum, Origem e Saida com /D.
; Instala só para o usuário atual (sem pedir administrador), com atalho no menu Iniciar,
; atalho opcional na área de trabalho e opção de colocar o rabbit-droid no PATH.

#ifndef Versao
  #define Versao "0.0.0"
#endif
#ifndef VersaoNum
  #define VersaoNum "0.0.0"
#endif
#ifndef Origem
  #error Informe a pasta com os executáveis: /DOrigem=...
#endif
#ifndef Saida
  #define Saida "..\..\dist"
#endif

[Setup]
AppId={{8A39264B-2E6F-4360-81F7-C92B9482CA9D}
AppName=Rabbit Droid
AppVersion={#Versao}
AppVerName=Rabbit Droid {#Versao}
AppPublisher=Rabbit Squad
AppPublisherURL=https://github.com/aeresdigital/rabbit-droid
AppSupportURL=https://github.com/aeresdigital/rabbit-droid/issues
VersionInfoVersion={#VersaoNum}
VersionInfoProductName=Rabbit Droid
VersionInfoCompany=Rabbit Squad
DefaultDirName={autopf}\Rabbit Droid
DefaultGroupName=Rabbit Droid
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir={#Saida}
OutputBaseFilename=RabbitDroid-{#Versao}-windows-x64-instalador
SetupIconFile=..\..\assets\windows\rabbit-droid.ico
UninstallDisplayIcon={app}\RabbitDroid.exe
UninstallDisplayName=Rabbit Droid
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ChangesEnvironment=yes
CloseApplications=yes

[Languages]
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
ptbr.TarefaPath=Adicionar o rabbit-droid ao PATH (para usar no terminal)
ptbr.GrupoTerminal=Linha de comando:
en.TarefaPath=Add rabbit-droid to PATH (for use in a terminal)
en.GrupoTerminal=Command line:

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "addtopath"; Description: "{cm:TarefaPath}"; GroupDescription: "{cm:GrupoTerminal}"

[Files]
Source: "{#Origem}\RabbitDroid.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Origem}\rabbit-droid.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Origem}\LEIA-ME.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Rabbit Droid"; Filename: "{app}\RabbitDroid.exe"; Comment: "Simulador Android leve"
Name: "{autodesktop}\Rabbit Droid"; Filename: "{app}\RabbitDroid.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{olddata};{app}";   Tasks: addtopath; Check: FaltaNoPathDoUsuario
Root: HKLM; Subkey: "SYSTEM\CurrentControlSet\Control\Session Manager\Environment"; ValueType: expandsz; ValueName: "Path";   ValueData: "{olddata};{app}"; Tasks: addtopath; Check: FaltaNoPathDoSistema

[Run]
Filename: "{app}\RabbitDroid.exe"; Description: "{cm:LaunchProgram,Rabbit Droid}"; Flags: nowait postinstall skipifsilent

[Code]
procedure ChaveDoPath(var Raiz: Integer; var Chave: string);
begin
  if IsAdminInstallMode then begin
    Raiz := HKEY_LOCAL_MACHINE;
    Chave := 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment';
  end else begin
    Raiz := HKEY_CURRENT_USER;
    Chave := 'Environment';
  end;
end;

function NeedsAddPath(Pasta: string): Boolean;
var
  Raiz: Integer;
  Chave, Atual: string;
begin
  ChaveDoPath(Raiz, Chave);
  if not RegQueryStringValue(Raiz, Chave, 'Path', Atual) then begin
    Result := True;
    exit;
  end;
  Result := Pos(';' + Uppercase(Pasta) + ';', ';' + Uppercase(Atual) + ';') = 0;
end;

function FaltaNoPathDoUsuario: Boolean;
begin
  Result := (not IsAdminInstallMode) and NeedsAddPath(ExpandConstant('{app}'));
end;

function FaltaNoPathDoSistema: Boolean;
begin
  Result := IsAdminInstallMode and NeedsAddPath(ExpandConstant('{app}'));
end;

procedure RemoverDoPath(Pasta: string);
var
  Raiz, I: Integer;
  Chave, Atual: string;
begin
  ChaveDoPath(Raiz, Chave);
  if not RegQueryStringValue(Raiz, Chave, 'Path', Atual) then
    exit;
  Atual := ';' + Atual + ';';
  I := Pos(';' + Uppercase(Pasta) + ';', Uppercase(Atual));
  if I = 0 then
    exit;
  Delete(Atual, I, Length(Pasta) + 1);
  Atual := Copy(Atual, 2, Length(Atual) - 2);
  RegWriteExpandStringValue(Raiz, Chave, 'Path', Atual);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RemoverDoPath(ExpandConstant('{app}'));
end;
