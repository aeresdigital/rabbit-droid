<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/marca/rabbit-droid-horizontal-negativa.svg">
    <img src="assets/marca/rabbit-droid-horizontal-positiva.svg" alt="Rabbit Droid" width="440">
  </picture>
</p>

<p align="center">
  <b>Simulador Android leve para macOS, Linux e Windows, escrito em Rust.</b><br>
  Da ideia à próxima versão, sem esperar pelo emulador.
</p>

<p align="center">
  <code>macOS · Apple Silicon</code>&nbsp;
  <code>Ubuntu · Debian · x86_64</code>&nbsp;
  <code>Windows 10 e 11 · x64</code><br>
  <code>Rust 2024</code>&nbsp;
  <code>egui + wgpu</code>&nbsp;
  <code>Rabbit Squad</code>
</p>

---

O Rabbit Droid abre um dispositivo Android numa janela nativa leve. Ele liga em 2 a 3 segundos com quick boot e mostra a tela com poucos milissegundos de atraso. Traz no mesmo lugar as ferramentas do dia a dia: deep links, `adb reverse`, logcat, apps instalados, bateria, localização e SMS.

Ele não reimplementa a virtualização. A máquina virtual é o engine oficial do Android Emulator (QEMU com gfxstream), aberto em modo headless, sem a interface Qt. A aceleração vem de cada sistema: Hypervisor.framework no macOS, KVM no Linux e a Plataforma do Hipervisor do Windows. Todo o resto é Rust: a janela, o vídeo, a entrada, o cliente gRPC, o cliente ADB, o gerenciador de AVDs e a linha de comando. O mesmo código roda nos três sistemas; o que muda entre eles fica em `src/plataforma.rs`.

<table>
  <tr>
    <td align="center" valign="top" colspan="2"><img src="assets/telas/inicio.png" alt="Tela inicial do Rabbit Droid com três dispositivos, um deles rodando" width="480"><br><sub>Tela inicial: um dispositivo rodando, com memória e CPU ao vivo</sub></td>
  </tr>
  <tr>
    <td align="center" valign="top"><img src="assets/telas/dispositivo.png" alt="Rabbit Droid com um Pixel 9" width="270"><br><sub>Dispositivo e barra de botões</sub></td>
    <td align="center" valign="top"><img src="assets/telas/ferramentas.png" alt="Painel de ferramentas" width="468"><br><sub>Painel de ferramentas (⌘T)</sub></td>
  </tr>
</table>

## Em números

Medido num MacBook Pro M5 Pro com um AVD Pixel 9 (Android 16, API 36.1, 2 GB). No Linux e no Windows os tempos dependem do processador, da GPU e da aceleração disponível.

| Momento | Tempo |
| --- | --- |
| Quick boot, da janela aberta ao Android pronto | 1,8 a 3,0 s |
| Primeiro quadro na janela | junto com o Android pronto |
| Boot completo (primeira vez ou `--cold`) | cerca de 10 s |
| Quadro do Android até a janela (p50 / p95) | 1 a 6 ms / até 8,2 ms |
| Desligar salvando o snapshot | 1,6 a 2,4 s |

O vídeo chega por memória compartilhada e vai direto para uma textura da GPU, numa única cópia. A janela só redesenha quando a tela do Android muda.

<img src="assets/patch/boas-vindas.png" alt="Patch acenando" width="120" align="right">

## Primeiro acesso

Escolha o seu sistema. Os três seguem o mesmo roteiro: instalar o Rabbit Droid, ter o Android SDK com o **Android Emulator** e uma imagem de sistema, ligar a aceleração de hardware e conferir tudo com `rabbit-droid doctor`.

| | macOS | Linux | Windows |
| --- | --- | --- | --- |
| Computador | Apple Silicon (M1 em diante) | x86_64 com VT-x ou AMD-V | x64 com VT-x ou AMD-V, Windows 10 ou 11 |
| Imagem de sistema | `arm64-v8a` | `x86_64` | `x86_64` |
| Aceleração | Hypervisor.framework (já vem ligado) | KVM | Plataforma do Hipervisor do Windows |
| Pacote | `RabbitDroid-<versão>-macos-arm64.zip` | `.deb` ou `.tar.gz` | instalador `.exe` ou `.zip` |
| SDK procurado em | `~/Library/Android/sdk` | `~/Android/Sdk` | `%LOCALAPPDATA%\Android\Sdk` |

Em qualquer sistema, a variável `ANDROID_HOME` (ou `ANDROID_SDK_ROOT`) tem prioridade sobre os caminhos padrão. Os pacotes ficam na página **Releases** do repositório.

### macOS

1. Baixe `RabbitDroid-<versão>-macos-arm64.zip`, abra o zip e arraste o **Rabbit Droid** para Aplicativos.
2. O app não é notarizado pela Apple, então o macOS bloqueia a primeira abertura. Abra **Ajustes do Sistema › Privacidade e Segurança** e clique em **Abrir Mesmo Assim**. Pelo terminal, o mesmo efeito:

   ```bash
   xattr -dr com.apple.quarantine "/Applications/Rabbit Droid.app"
   ```

3. Instale o [Android Studio](https://developer.android.com/studio). No primeiro uso ele baixa o SDK em `~/Library/Android/sdk`. Em **More Actions › SDK Manager**, confira se **Android Emulator** está marcado na aba **SDK Tools** e baixe uma imagem `arm64-v8a` na aba **SDK Platforms** (marque **Show Package Details**).
4. Confira com `rabbit-droid doctor`. Para ter o comando no terminal, baixe também `rabbit-droid-<versão>-macos-arm64.tar.gz` e coloque o `rabbit-droid` numa pasta do PATH.

O Hypervisor.framework já vem ligado em todo Mac com Apple Silicon.

### Linux (Ubuntu, Debian e derivados)

O pacote roda no Ubuntu 22.04 ou mais novo, no Debian 12 ou mais novo e nas distribuições baseadas neles (Linux Mint, Pop!_OS, elementary OS, Zorin). A janela usa X11 ou Wayland, conforme a sessão.

**1. Instale o Rabbit Droid.** No Ubuntu e no Debian, use o `.deb`. O apt instala junto as bibliotecas da janela e da GPU:

```bash
sudo apt install ./rabbit-droid_<versão>_amd64.deb
```

Em outras distribuições, use o `.tar.gz`. O `instalar.sh` coloca o executável em `~/.local/bin`, o atalho no menu de aplicativos e os ícones, sem pedir senha:

```bash
tar xzf rabbit-droid-<versão>-linux-x86_64.tar.gz
```

```bash
./rabbit-droid-<versão>-linux-x86_64/instalar.sh
```

Para instalar para todos os usuários, em `/usr/local`, rode `sudo ./instalar.sh --sistema`.

**2. Libere o KVM para o seu usuário.** O Android só roda com velocidade usável com KVM. Confira se o processador oferece virtualização e se ela está ligada na BIOS:

```bash
ls -l /dev/kvm
```

Se o arquivo não existir, ative **Intel VT-x** ou **AMD-V (SVM)** na BIOS. Se existir, coloque seu usuário no grupo `kvm`, depois saia e entre de novo na sessão:

```bash
sudo usermod -aG kvm "$USER"
```

**3. Instale o Android SDK.** O caminho mais simples é o Android Studio, que coloca o SDK em `~/Android/Sdk`:

```bash
sudo snap install android-studio --classic
```

Abra o Android Studio uma vez, siga o assistente e, em **More Actions › SDK Manager**, baixe uma imagem `x86_64`. Sem o Android Studio, use as [command-line tools](https://developer.android.com/studio#command-line-tools-only) (precisam de Java: `sudo apt install openjdk-17-jre-headless`). Extraia o zip em `~/Android/Sdk/cmdline-tools/latest` e instale o necessário:

```bash
~/Android/Sdk/cmdline-tools/latest/bin/sdkmanager "emulator" "platform-tools" "system-images;android-36;google_apis;x86_64"
```

**4. Confira com `rabbit-droid doctor`.** A linha **Aceleração** mostra a resposta do próprio engine sobre o KVM.

Os logs do engine ficam em `~/.local/state/rabbit-droid/logs` e as capturas de tela vão para a sua pasta de Área de Trabalho (a configurada em `~/.config/user-dirs.dirs`).

Para desinstalar: `sudo apt remove rabbit-droid`, ou `./desinstalar.sh` na pasta do `.tar.gz`. Seus dispositivos em `~/.android/avd` continuam lá.

### Windows 10 e 11

**1. Instale o Rabbit Droid.** Baixe `RabbitDroid-<versão>-windows-x64-instalador.exe` e dê dois cliques. O instalador:

- instala só para o seu usuário, em `%LOCALAPPDATA%\Programs\Rabbit Droid`, sem pedir administrador;
- cria o atalho **Rabbit Droid** no menu Iniciar e, se você marcar, na área de trabalho;
- oferece colocar o `rabbit-droid` no PATH, para usar no PowerShell e no terminal;
- aparece em **Configurações › Aplicativos**, de onde dá para desinstalar.

O instalador ainda não tem assinatura digital. Se o SmartScreen mostrar **O Windows protegeu o computador**, clique em **Mais informações** e depois em **Executar assim mesmo**.

Para usar sem instalar, baixe `RabbitDroid-<versão>-windows-x64.zip`, extraia e abra `RabbitDroid.exe`. Os dois executáveis do pacote fazem papéis diferentes:

| Arquivo | Para quê |
| --- | --- |
| `RabbitDroid.exe` | A janela. É o que o atalho abre; não mostra console |
| `rabbit-droid.exe` | A linha de comando: `rabbit-droid help` no PowerShell |

**2. Ligue a aceleração.** Abra o PowerShell como administrador e ative a Plataforma do Hipervisor do Windows. Depois reinicie o computador:

```powershell
Enable-WindowsOptionalFeature -Online -FeatureName HypervisorPlatform
```

O mesmo recurso está em **Painel de Controle › Programas › Ativar ou desativar recursos do Windows › Plataforma do Hipervisor do Windows**. A virtualização também precisa estar ligada na BIOS (Intel VT-x ou AMD-V). O Gerenciador de Tarefas mostra **Virtualização: Habilitado** na aba **Desempenho › CPU** quando está tudo certo.

**3. Instale o Android SDK.** Instale o [Android Studio](https://developer.android.com/studio). Ele coloca o SDK em `%LOCALAPPDATA%\Android\Sdk`. Em **More Actions › SDK Manager**, confira se **Android Emulator** está marcado na aba **SDK Tools** e baixe uma imagem `x86_64` na aba **SDK Platforms**.

**4. Confira no PowerShell:**

```powershell
rabbit-droid doctor
```

Os logs do engine ficam em `%LOCALAPPDATA%\Rabbit Droid\Logs` e as capturas de tela vão para a Área de Trabalho (também a do OneDrive, quando ela está sincronizada).

### Ou compile a partir do código

Em qualquer sistema, instale o Rust 1.95 ou mais novo pelo [rustup](https://rustup.rs) e rode:

```bash
cargo install --path .
```

O comando instala `rabbit-droid` em `~/.cargo/bin`. Para só compilar, use `cargo build --release`. Os executáveis ficam em `target/release/`. O que cada sistema pede a mais:

| Sistema | Antes de compilar | Para gerar os pacotes de `dist/` |
| --- | --- | --- |
| macOS | Xcode Command Line Tools (`xcode-select --install`) | `./scripts/empacotar-macos.sh` |
| Ubuntu / Debian | `sudo apt install build-essential pkg-config` | `./scripts/empacotar-linux.sh` |
| Windows | Visual Studio Build Tools com **Desenvolvimento para desktop com C++** (traz o MSVC e o SDK do Windows) | `powershell -ExecutionPolicy Bypass -File scripts\empacotar-windows.ps1` |

O script do Windows usa o [Inno Setup 6](https://jrsoftware.org/isdl.php) para o instalador. Sem ele, rode com `-SemInstalador` para gerar só o `.zip`.

### Confira o ambiente

```bash
rabbit-droid doctor
```

O `doctor` mostra onde está o SDK, a versão e o binário do engine, se o adb está disponível, o resultado da verificação de aceleração e quantas imagens e dispositivos existem. As imagens que não rodam no seu computador (arm64 num PC, x86_64 num Mac) aparecem separadas.

### Crie e abra um dispositivo

Pela janela, clique em **+ Novo dispositivo**. Cada dispositivo vira um cartão na tela inicial:

- **Iniciar** liga o Android; **dois cliques** no cartão fazem o mesmo. O selo **Quick boot** indica que há um snapshot salvo e a abertura leva poucos segundos; **Boot completo**, que a próxima abertura liga o Android do zero.
- Com o dispositivo rodando, o cartão mostra a memória e a CPU do engine, atualizadas a cada segundo, e os botões **Abrir** e **Desligar**.
- O botão **•••** e o **clique com o botão direito** no cartão trazem boot a frio, nova janela, configurações, a pasta do dispositivo, apagar dados e excluir.
- Em janelas largas, os cartões se organizam em duas ou três colunas.

Pelo terminal:

```bash
rabbit-droid create Meu_Pixel --device pixel_9 --image android-36
```

```bash
rabbit-droid run Meu_Pixel
```

Perfis de `--device`: `pixel_9`, `pixel_9_pro_xl`, `pixel_8`, `pixel_7`, `pixel_6a`, `medium_phone`, `small_phone`, `pixel_fold`, `pixel_tablet` e `leve_720p`. O `--image` aceita qualquer trecho do caminho da imagem, como `android-37.0` ou `google_apis`. Sem `--image`, o Rabbit Droid usa a imagem mais nova que roda no seu computador. Os AVDs do Android Studio aparecem na lista sem nenhuma configuração.

<img src="assets/patch/em-execucao.png" alt="Patch com o tablet" width="120" align="right">

## No dia a dia

### Toque, gestos e teclado

- **Clique e arraste** com o mouse: é o seu dedo.
- **Rolagem do trackpad** vira um arrasto de dedo e funciona em qualquer app.
- **Pinça do trackpad** ou **⌥ + arrastar** (Alt + arrastar no Linux e no Windows) fazem o gesto de dois dedos.
- **Botão direito** volta, como um mouse ligado num Android.
- **Digite normalmente.** Acentos e emoji entram pela área de transferência.
- **Arraste um APK** para a janela para instalar. Outros arquivos vão para `Download` no dispositivo.

### Atalhos

No macOS os atalhos usam ⌘. No Linux e no Windows usam Ctrl, e as dicas dos botões já mostram a tecla certa para o seu sistema.

| Ação | macOS | Linux e Windows |
| --- | --- | --- |
| Voltar | ⌘⌫ ou ⌘B | Ctrl+Backspace ou Ctrl+B |
| Início | ⌘⇧H | Ctrl+Shift+H |
| Apps recentes | ⌘O | Ctrl+O |
| Liga/desliga | ⌘P | Ctrl+P |
| Volume | ⌘↑ / ⌘↓ | Ctrl+↑ / Ctrl+↓ |
| Girar | ⌘← / ⌘→ | Ctrl+← / Ctrl+→ |
| Captura de tela | ⌘S | Ctrl+S |
| Instalar APK | ⌘I | Ctrl+I |
| Menu de desenvolvedor (React Native) | ⌘M | Ctrl+M |
| Recarregar (React Native) | ⌘R | Ctrl+R |
| Copiar, recortar, colar | ⌘C / ⌘X / ⌘V | Ctrl+C / Ctrl+X / Ctrl+V |
| Selecionar tudo, desfazer | ⌘A / ⌘Z | Ctrl+A / Ctrl+Z |
| Painel de ferramentas | ⌘T | Ctrl+T |
| Logcat | ⌘L | Ctrl+L |
| Lista de dispositivos | ⌘D | Ctrl+D |

No Linux e no Windows, outras combinações com Ctrl e uma letra vão direto para o Android: Ctrl+F abre a busca de um app, por exemplo. No macOS, o Ctrl vai sempre para o Android.

As capturas vão para a Área de Trabalho e para a área de transferência. O texto copiado no Android chega à área de transferência do computador.

### Painel de ferramentas

| Seção | O que faz |
| --- | --- |
| Desenvolvimento | Abre URLs e deep links, configura `adb reverse` e aciona o menu dev e o recarregar do React Native |
| Aparência e sistema | Tema escuro, mostrar toques, limites de layout, não manter atividades, escala de animação e de fonte |
| Bateria | Nível e carregador |
| Localização | Latitude e longitude, com atalhos para São Paulo, Rio, Lisboa e Nova York |
| Telefone e SMS | Recebe ligações e SMS, como códigos de verificação |
| Biometria | Toca no sensor de digital |
| Apps instalados | Abrir, forçar parada, limpar dados e desinstalar |
| Desempenho | Quadros por segundo, memória e CPU do engine e do Rabbit Droid, tempo de abertura |

A 8081 do Metro já vem preenchida no painel. As portas que você salvar em **Configurações** do dispositivo são refeitas sozinhas a cada abertura.

### Logcat

O ⌘L (Ctrl+L no Linux e no Windows) abre o logcat embaixo da tela. Dá para filtrar por texto ou tag, por nível e por pacote. O filtro por pacote acompanha o app quando ele reinicia.

### Ao fechar a janela

O dispositivo desliga e salva o snapshot de quick boot. Se preferir deixá-lo rodando em segundo plano, ative **Manter rodando ao fechar a janela** no menu ••• da janela ou em **Configurações** do dispositivo. Ao abrir de novo, a janela reconecta na hora.

## Linha de comando

| Comando | O que faz |
| --- | --- |
| `rabbit-droid` | Abre a janela com a lista de dispositivos |
| `rabbit-droid run <avd> [opções]` | Abre ou reconecta um dispositivo numa janela |
| `rabbit-droid list` | Lista os dispositivos e o estado de cada um |
| `rabbit-droid start <avd> [opções]` | Inicia sem janela e espera o boot |
| `rabbit-droid stop <avd>` ou `--all` | Desliga salvando o snapshot |
| `rabbit-droid install <avd> <apk>` | Instala um APK |
| `rabbit-droid shot <avd> <saida.png>` | Captura a tela |
| `rabbit-droid open <avd> <url>` | Abre uma URL ou deep link |
| `rabbit-droid reverse <avd> <porta>` | `adb reverse tcp:<porta>` para Metro e APIs locais |
| `rabbit-droid shell <avd> <comando>` | Executa um comando no dispositivo |
| `rabbit-droid create <nome> [...]` | Cria um dispositivo |
| `rabbit-droid delete <avd> --yes` | Remove o dispositivo e os dados dele |
| `rabbit-droid images` | Lista as imagens de sistema instaladas |
| `rabbit-droid doctor` | Verifica SDK, engine e adb |

Opções de `run` e `start`:

| Opção | Efeito |
| --- | --- |
| `--cold` | Boot completo, ignorando o snapshot |
| `--wipe` | Apaga os dados do usuário antes de iniciar |
| `--audio` | Liga o áudio. Vem desligado para gastar menos CPU |
| `--camera` | Liga as câmeras emuladas |
| `--ram <MB>` e `--cores <N>` | Memória e núcleos do dispositivo |
| `--no-save` | Não salva o snapshot ao desligar |
| `--gpu <modo>` | GPU do engine. O padrão é `host` no macOS e `auto` no Linux e no Windows. Use `swiftshader_indirect` em máquinas sem GPU (máquinas virtuais, área de trabalho remota, servidores) |

O `start` espera o boot por até 5 minutos. Em máquinas lentas, aumente com `RDROID_BOOT_TIMEOUT=<segundos>`. Os comandos que usam o adb (`shell`, `open`, `install`, `reverse`) esperam o dispositivo aparecer online por até 30 segundos.

<img src="assets/patch/em-revisao.png" alt="Patch revisando um alerta" width="120" align="right">

## Quando algo não sai como esperado

**O boot levou 10 segundos em vez de 2.** O snapshot de quick boot não estava disponível. Isso acontece na primeira vez e depois de `--cold` ou `--wipe`. Também acontece quando um app que usa Vulkan, como o Chrome, ficou aberto: o engine apaga o snapshot ao desligar porque não consegue salvar esse estado. Feche esses apps antes de fechar a janela. O próximo desligamento salva um snapshot novo.

**"Aberto por outra ferramenta."** O dispositivo foi aberto pelo Android Studio, que protege o gRPC com JWT. Feche-o por lá e abra pelo Rabbit Droid.

**A memória do engine passa de 3 GB.** Quase tudo é a RAM do próprio Android. O engine sobe para 2,5 GB quando a imagem pede, mesmo com 2 GB configurados. Use `--ram` ou o perfil `leve_720p` para reduzir.

**O engine encerrou durante o boot.** A janela mostra as últimas linhas do log. O log completo fica em:

| Sistema | Log do engine |
| --- | --- |
| macOS | `~/Library/Logs/Rabbit Droid/<avd>.log` |
| Linux | `~/.local/state/rabbit-droid/logs/<avd>.log` |
| Windows | `%LOCALAPPDATA%\Rabbit Droid\Logs\<avd>.log` |

**Linux: "/dev/kvm is not found" ou "permission denied" no `doctor`.** Veja o passo 2 da instalação no Linux. Depois do `usermod`, é preciso sair e entrar de novo na sessão para o grupo `kvm` valer.

**Linux: a janela abre preta ou o app fecha ao abrir.** Falta driver de GPU. Instale `mesa-vulkan-drivers` e `libegl1`; o `.deb` já recomenda os dois. Em máquinas virtuais, forçar o OpenGL costuma resolver: `WGPU_BACKEND=gl rabbit-droid`.

**Linux ou Windows: o Android liga, mas a tela fica preta ou trava.** A GPU não é compatível com o modo escolhido pelo engine. Abra com `--gpu swiftshader_indirect` (renderização por software) ou salve a opção nas **Configurações** do dispositivo.

**Windows: o `doctor` diz que a aceleração está indisponível.** Ative a Plataforma do Hipervisor do Windows (passo 2 da instalação no Windows) e reinicie. Se outra ferramenta de virtualização estiver instalada (VirtualBox antigo, VMware antigo), atualize-a: as versões atuais convivem com o hipervisor do Windows.

**Windows: o SmartScreen bloqueia o instalador.** Clique em **Mais informações › Executar assim mesmo**. O aviso some quando o instalador passar a ser assinado.

### Limitações conhecidas

- Com a janela sem foco, o macOS às vezes atrasa os temporizadores do app. O Rabbit Droid pede ao sistema prioridade de latência enquanto há um dispositivo aberto, o que resolveu a maioria dos casos nos testes.
- O app do macOS tem assinatura ad-hoc, sem notarização da Apple, e o instalador do Windows não tem assinatura digital. Por isso os dois sistemas pedem confirmação na primeira abertura.
- No Windows, caracteres digitados com AltGr (como o `@` no teclado português de Portugal) não chegam ao Android pela janela. Cole o texto com Ctrl+V.
- Linux e Windows rodam só imagens x86_64. Imagens arm64 não rodam em PCs.
- Ainda não foram verificados na janela: digitação e colagem, rotação com ajuste da janela, gestos de trackpad, instalação arrastando um APK e as ações do painel de bateria, localização e telefone.

<img src="assets/patch/aprovado.png" alt="Patch com o selo de aprovado" width="120" align="right">

## Estado do projeto

**macOS**, verificado num Mac com Apple Silicon e um dispositivo real:

- Abertura com quick boot, boot completo e reconexão a um dispositivo já ligado
- Vídeo por memória compartilhada, com quadros já girados pelo engine
- Toque com coordenadas conferidas no `getevent` do Android, arrasto e a tecla Voltar
- Painel de ferramentas, desempenho e logcat
- Desligamento ao fechar a janela, salvando o snapshot
- Comandos `start`, `stop`, `install`, `shot`, `open`, `reverse`, `shell` e `list`

**Linux e Windows**, verificados a cada execução do CI com um Android 14 x86_64 de verdade, sem GPU:

| | Linux (KVM) | Windows (WHPX) |
| --- | --- | --- |
| Pacote | `.deb` instalado num Ubuntu 24.04 limpo | `.zip` extraído num Windows Server 2025 limpo; instalador testado à parte |
| Portas do engine publicadas | 0,6 a 0,8 s | 11 a 12 s |
| Boot completo, sem GPU | 33 a 39 s | 105 a 120 s |
| `shell`, `open` e `shot` | ok | ok |
| Janela com o vídeo do Android | ok (X11 por Xvfb) | ok |
| Desligar | 1,4 a 1,7 s | 1,6 s |

Os tempos de boot do CI usam renderização por software em máquinas de 2 a 4 núcleos; num computador com GPU e quick boot, o Android abre em poucos segundos. Ainda não foram verificados no Linux e no Windows: sessões Wayland, GPUs reais (`--gpu host`/`auto`), toque e teclado na janela, e o painel de ferramentas.

A cada push, o CI confere a formatação, o clippy sem avisos nos três sistemas, os testes unitários, os pacotes, a linha de comando e a abertura da janela. Nos jobs com Android, o passo `expect video` do autoteste reprova a execução se a janela não mostrar a tela do aparelho.

## Como funciona

```mermaid
flowchart LR
  UI["Janela Rabbit Droid<br/>egui + wgpu<br/>Metal · Vulkan · DirectX 12"] -- "gRPC: entrada, rotação, sensores" --> EMU["Engine headless<br/>QEMU + gfxstream<br/>HVF · KVM · WHPX"]
  EMU -- "quadros RGBA em memória compartilhada" --> UI
  UI -- "protocolo ADB: install, shell, logcat, reverse" --> ADB["adb server"]
  ADB --> EMU
```

| Arquivo | Papel |
| --- | --- |
| `src/plataforma.rs` | O que muda por sistema: pastas, processos, abrir arquivos, data local, fontes e verificação de aceleração |
| `src/engine.rs` | Inicia o engine headless, lê o arquivo de descoberta e encerra |
| `src/grpc/` | Cliente gRPC sobre HTTP/2 com mensagens prost escritas à mão |
| `src/shm.rs` | Memória compartilhada para os quadros de vídeo: POSIX no macOS e no Linux, mapeamento com nome no Windows |
| `src/procstat.rs` | Memória e CPU do engine, direto do sistema |
| `src/adb.rs` | Cliente nativo do protocolo ADB, com install e push em streaming |
| `src/avd.rs` | Lista, cria e apaga AVDs sem o `avdmanager` |
| `src/session.rs` | Tudo o que roda em segundo plano enquanto a janela mostra a tela |
| `src/ui/` | Janela, vídeo, entrada, ferramentas, logcat e marca |
| `src/cli.rs` | Linha de comando |
| `src/main.rs` e `src/bin/janela.rs` | Os executáveis `rabbit-droid` (terminal e janela) e `RabbitDroid` (só a janela, sem console no Windows) |
| `build.rs` | No Windows, embute o ícone e a versão nos executáveis |
| `scripts/empacotar-macos.sh` | Monta o `Rabbit Droid.app`, o zip e o executável avulso em `dist/` |
| `scripts/empacotar-linux.sh` | Gera o `.deb` e o `.tar.gz` em `dist/` |
| `scripts/empacotar-windows.ps1` | Gera o `.zip` e o instalador em `dist/` |
| `packaging/` | Atalho `.desktop`, metadados e instalador do `.tar.gz` (Linux); script do Inno Setup e LEIA-ME (Windows) |
| `.github/workflows/ci.yml` | Integração contínua e publicação de versões |

### Autoteste

Um roteiro injeta mouse e teclado pelo mesmo caminho dos eventos reais e salva capturas da janela. Serve para testar sem ninguém na frente do Mac e para medir tempos.

```bash
RDROID_SCRIPT="wait ready; tap 0.5 0.5; sleep 800; shot /tmp/tela.png; stats; quit" rabbit-droid run Meu_Pixel
```

Passos: `wait ready`, `wait frame`, `expect video` (falha se o último quadro estiver vazio; o app sai com erro), `sleep <ms>`, `size <largura> <altura>`, `hover <x> <y>`, `shot <png>`, `tap <x> <y>`, `swipe <x0> <y0> <x1> <y1> <ms>`, `click <x> <y>`, `key cmd+ArrowLeft`, `type <texto>`, `mark <rótulo>`, `stats`, `reset-stats`, `focus` e `quit`. As coordenadas de `tap` e `swipe` vão de 0 a 1 na tela do aparelho. Em `key`, `cmd` é a tecla dos atalhos do sistema: ⌘ no macOS, Ctrl no Linux e no Windows.

No Windows, defina a variável no PowerShell antes de abrir:

```powershell
$env:RDROID_SCRIPT = "wait frame; sleep 1000; shot $env:TEMP\tela.png; quit"; rabbit-droid run Meu_Pixel
```

### Integração contínua

O workflow `.github/workflows/ci.yml` roda a cada push na `main`, em pull requests e quando disparado à mão na aba **Actions**. Cada sistema tem o seu job de compilação; Linux e Windows têm ainda um job que liga um Android de verdade com o pacote recém-gerado. Nas tags, um último job publica a versão:

| Job | Executor | O que confere |
| --- | --- | --- |
| macOS (arm64) | `macos-15` | Formatação, clippy sem avisos, testes, empacotamento do app, linha de comando e abertura da janela com captura |
| Linux (x86_64) | contêiner Ubuntu 22.04 | Clippy, testes, `.deb` e `.tar.gz`, instalação do `.deb`, linha de comando e validação do atalho `.desktop` |
| Linux · Android de verdade | `ubuntu-24.04` com KVM | Instala o `.deb` num sistema limpo, baixa engine e imagem `android-34` x86_64, cria um dispositivo, liga o Android, roda `shell`, `open` e `shot` e abre a janela do Rabbit Droid num X virtual (Xvfb) com captura |
| Windows (x64) | `windows-latest` | Clippy, testes, `.zip` e instalador, versão embutida nos `.exe`, linha de comando, instalar e desinstalar pelo instalador (atalho, PATH e remoção) e abertura da janela com captura |
| Windows · Android de verdade | `windows-latest` com WHPX | Extrai o `.zip` num sistema limpo, baixa a imagem `android-34` x86_64, cria um dispositivo, liga o Android, roda `shell`, `open` e `shot` e abre a janela do Rabbit Droid com captura |

O Linux é compilado num contêiner Ubuntu 22.04 para o pacote rodar do 22.04 em diante. Os executores Linux e Windows do GitHub oferecem virtualização (KVM e WHPX) e rodam o Android com renderização por software (`--gpu swiftshader_indirect`), porque não têm GPU. O executor de macOS não oferece Hypervisor.framework; no Mac, os testes com dispositivo são feitos numa máquina real.

Os pacotes e as capturas ficam disponíveis para baixar na página da execução, em **Artifacts**: `rabbit-droid-<versão>-<sistema>` com os pacotes e `captura-<sistema>` com as imagens da janela e, nos jobs com Android, as capturas do aparelho e os logs do engine.

Para publicar uma versão:

1. Atualize `version` no `Cargo.toml` e faça o push.
2. Crie e envie a tag com a mesma versão:

   ```bash
   git tag v0.2.0 && git push origin v0.2.0
   ```

O CI confere se a tag bate com o `Cargo.toml`, roda os quatro jobs e só então cria a versão em **Releases**, com os pacotes dos três sistemas, um `SHA256SUMS.txt` único e as instruções de instalação de cada um. Tags com hífen, como `v0.2.0-beta.1`, saem como pré-lançamento (no `.deb`, a versão vira `0.2.0~beta.1`).

## Marca

<img src="assets/marca/rabbit-droid-vertical-positiva.svg" alt="Assinatura vertical do Rabbit Droid" width="110" align="right">

O Rabbit Droid faz parte da **Rabbit Squad**, a equipe de mascotes para produtos e documentação de software. Patch, o coelho de QA, acompanha os estados do produto neste README: boas-vindas, em execução, em revisão e aprovado.

As assinaturas em `assets/marca/` seguem o kit Rabbit Squad v2. O símbolo é o original, com as orelhas assimétricas e o nariz de Patch. O nome usa Avenir Next Heavy convertida em contornos, com o mesmo tracking da assinatura original.

| Arquivo | Uso |
| --- | --- |
| `rabbit-droid-horizontal-positiva.svg` | Fundos claros |
| `rabbit-droid-horizontal-negativa.svg` | Fundos escuros |
| `rabbit-droid-horizontal-monocromatica.svg` | Gravação e impressão em uma tinta |
| `rabbit-droid-vertical-positiva.svg` e `-negativa.svg` | Espaços quadrados |
| `simbolo-*.svg` | Espaços pequenos, a partir de 16 px |

O ícone do app é Patch na edição **Maré**, do kit (`variacoes/patch-mare.png`). Cada sistema tem a sua versão:

| Sistema | Arquivo | Formato |
| --- | --- | --- |
| macOS | `assets/app/icone-macos-1024.png` | Encaixado no grid de ícones do macOS, com sombra. O script de empacotamento gera o `.icns` a partir dele |
| Linux | `assets/linux/rabbit-droid-{48,128,256,512}.png` | Arte ocupando quase todo o quadrado, sem sombra, no tema de ícones `hicolor` |
| Windows | `assets/windows/rabbit-droid.ico` | Sete tamanhos, de 16 a 256 px, embutido nos dois `.exe` e no instalador |
| Tela inicial | `assets/app/patch-mare-144.png` e `assets/app/nome-negativo.png` | O Patch Maré recortado rente ao quadrado e o nome em Papel, embutidos no executável |

Reserve uma margem x em todos os lados da assinatura. x equivale a 1/6 da largura do símbolo. A assinatura horizontal tem largura mínima de 144 px.

<img src="assets/marca/paleta.svg" alt="Paleta: Floresta #142820, Papel #F5F1E7, Sálvia #A9CD9B, Creme #E9D7B4, Argila #CD8058" width="720">

A interface usa Floresta como fundo, Papel no texto e Sálvia no acento. Âmbar (`#F2BE72`, de Relay) sinaliza atenção. Rosa (`#EAA7AD`, de Query) sinaliza falha. Títulos usam Avenir Next Heavy, textos usam Avenir Next Medium e código usa Menlo. As cores e fontes estão em `assets/marca/tokens.json`.

<p align="center">
  <img src="assets/app/icone-dock-256.png" alt="Ícone do Rabbit Droid: Patch na edição Maré" width="72"><br>
  <sub>Rabbit Droid · Rabbit Squad</sub>
</p>
