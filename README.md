<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/marca/rabbit-droid-horizontal-negativa.svg">
    <img src="assets/marca/rabbit-droid-horizontal-positiva.svg" alt="Rabbit Droid" width="440">
  </picture>
</p>

<p align="center">
  <b>Simulador Android leve para macOS, escrito em Rust.</b><br>
  Da ideia à próxima versão, sem esperar pelo emulador.
</p>

<p align="center">
  <code>macOS · Apple Silicon</code>&nbsp;
  <code>Rust 2024</code>&nbsp;
  <code>egui + wgpu/Metal</code>&nbsp;
  <code>Rabbit Squad</code>
</p>

---

O Rabbit Droid abre um dispositivo Android numa janela nativa leve. Ele liga em 2 a 3 segundos com quick boot e mostra a tela com poucos milissegundos de atraso. Traz no mesmo lugar as ferramentas do dia a dia: deep links, `adb reverse`, logcat, apps instalados, bateria, localização e SMS.

Ele não reimplementa a virtualização. A máquina virtual é o engine oficial do Android Emulator (QEMU com Hypervisor.framework e gfxstream), aberto em modo headless, sem a interface Qt. Todo o resto é Rust: a janela, o vídeo, a entrada, o cliente gRPC, o cliente ADB, o gerenciador de AVDs e a linha de comando.

<table>
  <tr>
    <td align="center" valign="top"><img src="assets/telas/dispositivo.png" alt="Rabbit Droid com um Pixel 9" width="270"><br><sub>Dispositivo e barra de botões</sub></td>
    <td align="center" valign="top"><img src="assets/telas/ferramentas.png" alt="Painel de ferramentas" width="468"><br><sub>Painel de ferramentas (⌘T)</sub></td>
  </tr>
</table>

## Em números

Medido num MacBook Pro M5 Pro com um AVD Pixel 9 (Android 16, API 36.1, 2 GB).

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

### Você vai precisar de

- Um Mac com Apple Silicon.
- O Android SDK com o pacote **Android Emulator** e uma imagem de sistema `arm64-v8a`. O Android Studio instala os dois em `~/Library/Android/sdk`. Se o SDK estiver em outro lugar, defina `ANDROID_HOME`.
- Rust 1.95 ou mais novo (exigência do egui 0.38).

### Instale o app pronto

Cada versão publicada traz dois arquivos na página **Releases** do repositório:

- `RabbitDroid-<versão>-macos-arm64.zip`: o app. Abra o zip e arraste o **Rabbit Droid** para Aplicativos.
- `rabbit-droid-<versão>-macos-arm64.tar.gz`: só o executável, para usar no terminal.

O app não é notarizado pela Apple, então o macOS bloqueia a primeira abertura. Abra **Ajustes do Sistema › Privacidade e Segurança** e clique em **Abrir Mesmo Assim**. Pelo terminal, o mesmo efeito:

```bash
xattr -dr com.apple.quarantine "/Applications/Rabbit Droid.app"
```

### Ou compile a partir do código

```bash
cargo install --path .
```

O comando instala `rabbit-droid` em `~/.cargo/bin`. Para só compilar, use `cargo build --release`. O executável fica em `target/release/rabbit-droid`. Para gerar o app com ícone, como no CI, rode `./scripts/empacotar-macos.sh`. O resultado fica em `dist/`.

### Confira o ambiente

```bash
rabbit-droid doctor
```

O `doctor` mostra onde está o SDK, a versão do engine, se o binário headless, o adb e o Hypervisor.framework estão disponíveis e quantas imagens e dispositivos existem.

### Crie e abra um dispositivo

Pela janela, clique em **+ Novo dispositivo**. Pelo terminal:

```bash
rabbit-droid create Meu_Pixel --device pixel_9 --image android-36.1
```

```bash
rabbit-droid run Meu_Pixel
```

Perfis de `--device`: `pixel_9`, `pixel_9_pro_xl`, `pixel_8`, `pixel_7`, `pixel_6a`, `medium_phone`, `small_phone`, `pixel_fold`, `pixel_tablet` e `leve_720p`. O `--image` aceita qualquer trecho do caminho da imagem, como `android-37.0` ou `ps16k`. Os AVDs do Android Studio aparecem na lista sem nenhuma configuração.

<img src="assets/patch/em-execucao.png" alt="Patch com o tablet" width="120" align="right">

## No dia a dia

### Toque, gestos e teclado

- **Clique e arraste** com o mouse: é o seu dedo.
- **Rolagem do trackpad** vira um arrasto de dedo e funciona em qualquer app.
- **Pinça do trackpad** ou **⌥ + arrastar** fazem o gesto de dois dedos.
- **Botão direito** volta, como um mouse ligado num Android.
- **Digite normalmente.** Acentos e emoji entram pela área de transferência.
- **Arraste um APK** para a janela para instalar. Outros arquivos vão para `Download` no dispositivo.

### Atalhos

| Atalho | Ação | Atalho | Ação |
| --- | --- | --- | --- |
| ⌘⌫ ou ⌘B | Voltar | ⌘⇧H | Início |
| ⌘O | Apps recentes | ⌘P | Liga/desliga |
| ⌘↑ / ⌘↓ | Volume | ⌘← / ⌘→ | Girar |
| ⌘S | Captura de tela | ⌘I | Instalar APK |
| ⌘M | Menu de desenvolvedor (React Native) | ⌘R | Recarregar (React Native) |
| ⌘C / ⌘X / ⌘V | Copiar, recortar, colar | ⌘A / ⌘Z | Selecionar tudo, desfazer |
| ⌘T | Painel de ferramentas | ⌘L | Logcat |
| ⌘D | Lista de dispositivos | | |

As capturas vão para a Mesa e para a área de transferência. O texto copiado no Android chega à área de transferência do Mac.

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

O ⌘L abre o logcat embaixo da tela. Dá para filtrar por texto ou tag, por nível e por pacote. O filtro por pacote acompanha o app quando ele reinicia.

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

<img src="assets/patch/em-revisao.png" alt="Patch revisando um alerta" width="120" align="right">

## Quando algo não sai como esperado

**O boot levou 10 segundos em vez de 2.** O snapshot de quick boot não estava disponível. Isso acontece na primeira vez e depois de `--cold` ou `--wipe`. Também acontece quando um app que usa Vulkan, como o Chrome, ficou aberto: o engine apaga o snapshot ao desligar porque não consegue salvar esse estado. Feche esses apps antes de fechar a janela. O próximo desligamento salva um snapshot novo.

**"Aberto por outra ferramenta."** O dispositivo foi aberto pelo Android Studio, que protege o gRPC com JWT. Feche-o por lá e abra pelo Rabbit Droid.

**A memória do engine passa de 3 GB.** Quase tudo é a RAM do próprio Android. O engine sobe para 2,5 GB quando a imagem pede, mesmo com 2 GB configurados. Use `--ram` ou o perfil `leve_720p` para reduzir.

**O engine encerrou durante o boot.** A janela mostra as últimas linhas do log. O log completo fica em `~/Library/Logs/Rabbit Droid/<avd>.log`.

### Limitações conhecidas

- Com a janela sem foco, o macOS às vezes atrasa os temporizadores do app. O Rabbit Droid pede ao sistema prioridade de latência enquanto há um dispositivo aberto, o que resolveu a maioria dos casos nos testes.
- O app publicado tem assinatura ad-hoc, sem notarização da Apple. Por isso o macOS pede confirmação na primeira abertura.
- Ainda não foram verificados na janela: digitação e colagem, rotação com ajuste da janela, gestos de trackpad, instalação arrastando um APK e as ações do painel de bateria, localização e telefone.

<img src="assets/patch/aprovado.png" alt="Patch com o selo de aprovado" width="120" align="right">

## Estado do projeto

Verificado com um dispositivo real:

- Abertura com quick boot, boot completo e reconexão a um dispositivo já ligado
- Vídeo por memória compartilhada, com quadros já girados pelo engine
- Toque com coordenadas conferidas no `getevent` do Android, arrasto e a tecla Voltar
- Painel de ferramentas, desempenho e logcat
- Desligamento ao fechar a janela, salvando o snapshot
- Comandos `start`, `stop`, `install`, `shot`, `open`, `reverse` e `list`

A cada push, o CI confere a formatação, o clippy sem avisos, os testes unitários, o empacotamento do app, a linha de comando e a abertura da janela.

## Como funciona

```mermaid
flowchart LR
  UI["Janela Rabbit Droid<br/>egui + wgpu/Metal"] -- "gRPC: entrada, rotação, sensores" --> EMU["Engine headless<br/>QEMU + HVF + gfxstream"]
  EMU -- "quadros RGBA em memória compartilhada" --> UI
  UI -- "protocolo ADB: install, shell, logcat, reverse" --> ADB["adb server"]
  ADB --> EMU
```

| Arquivo | Papel |
| --- | --- |
| `src/engine.rs` | Inicia o engine headless, lê o arquivo de descoberta e encerra |
| `src/grpc/` | Cliente gRPC sobre HTTP/2 com mensagens prost escritas à mão |
| `src/shm.rs` | Memória compartilhada POSIX para os quadros de vídeo |
| `src/adb.rs` | Cliente nativo do protocolo ADB, com install e push em streaming |
| `src/avd.rs` | Lista, cria e apaga AVDs sem o `avdmanager` |
| `src/session.rs` | Tudo o que roda em segundo plano enquanto a janela mostra a tela |
| `src/ui/` | Janela, vídeo, entrada, ferramentas, logcat e marca |
| `src/cli.rs` | Linha de comando |
| `scripts/empacotar-macos.sh` | Monta o `Rabbit Droid.app`, o zip e o executável avulso em `dist/` |
| `.github/workflows/ci.yml` | Integração contínua e publicação de versões |

### Autoteste

Um roteiro injeta mouse e teclado pelo mesmo caminho dos eventos reais e salva capturas da janela. Serve para testar sem ninguém na frente do Mac e para medir tempos.

```bash
RDROID_SCRIPT="wait ready; tap 0.5 0.5; sleep 800; shot /tmp/tela.png; stats; quit" rabbit-droid run Meu_Pixel
```

Passos: `wait ready`, `wait frame`, `sleep <ms>`, `shot <png>`, `tap <x> <y>`, `swipe <x0> <y0> <x1> <y1> <ms>`, `click <x> <y>`, `key cmd+ArrowLeft`, `type <texto>`, `mark <rótulo>`, `stats`, `reset-stats`, `focus` e `quit`. As coordenadas de `tap` e `swipe` vão de 0 a 1 na tela do aparelho.

### Integração contínua

O workflow `.github/workflows/ci.yml` roda num executor macOS com Apple Silicon a cada push na `main`, em pull requests e quando disparado à mão na aba **Actions**.

| Passo | O que confere |
| --- | --- |
| Formatação | `cargo fmt --check`, com as regras de `rustfmt.toml` |
| Clippy | `cargo clippy --all-targets -- -D warnings`: nenhum aviso passa |
| Testes | `cargo test`: parsing de `.ini`, logcat, opções de linha de comando, argumentos do engine, gRPC e autoteste |
| Empacotamento | `scripts/empacotar-macos.sh` gera o app, o zip, o executável avulso e as somas SHA-256 |
| Linha de comando | `--version`, `--help`, `list` e `doctor` no executável empacotado |
| Janela | Abre o app pelo autoteste e guarda a captura da tela. Se o executor não oferecer GPU, o passo falha sem derrubar o CI |

O pacote fica disponível para baixar na página da execução, em **Artifacts**. O executor do GitHub não tem Hypervisor.framework, então o Android não liga lá. Os testes com dispositivo continuam sendo feitos num Mac.

Para publicar uma versão:

1. Atualize `version` no `Cargo.toml` e faça o push.
2. Crie e envie a tag com a mesma versão:

   ```bash
   git tag v0.2.0 && git push origin v0.2.0
   ```

O CI confere se a tag bate com o `Cargo.toml`, empacota e cria a versão em **Releases** com o app, o executável, as somas e as instruções de instalação. Tags com hífen, como `v0.2.0-beta.1`, saem como pré-lançamento.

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

O ícone do app é Patch na edição **Maré**, do kit (`variacoes/patch-mare.png`), encaixado no grid de ícones do macOS. A arte em 1024 px fica em `assets/app/icone-macos-1024.png`. O script de empacotamento gera o `.icns` a partir dela.

Reserve uma margem x em todos os lados da assinatura. x equivale a 1/6 da largura do símbolo. A assinatura horizontal tem largura mínima de 144 px.

<img src="assets/marca/paleta.svg" alt="Paleta: Floresta #142820, Papel #F5F1E7, Sálvia #A9CD9B, Creme #E9D7B4, Argila #CD8058" width="720">

A interface usa Floresta como fundo, Papel no texto e Sálvia no acento. Âmbar (`#F2BE72`, de Relay) sinaliza atenção. Rosa (`#EAA7AD`, de Query) sinaliza falha. Títulos usam Avenir Next Heavy, textos usam Avenir Next Medium e código usa Menlo. As cores e fontes estão em `assets/marca/tokens.json`.

<p align="center">
  <img src="assets/app/icone-dock-256.png" alt="Ícone do Rabbit Droid: Patch na edição Maré" width="72"><br>
  <sub>Rabbit Droid · Rabbit Squad</sub>
</p>
