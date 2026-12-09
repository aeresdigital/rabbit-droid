//! Comandos de terminal (`rabbit-droid list`, `rabbit-droid start`, `rabbit-droid install`...).

use crate::adb::{self, Adb};
use crate::avd::{self, Avd};
use crate::bail;
use crate::engine::{self, LaunchOptions, Running};
use crate::error::{Ctx, Result};
use crate::grpc::{Channel, proto};
use crate::plataforma;
use crate::sdk::Sdk;
use crate::shm::Shm;
use std::path::Path;
use std::time::{Duration, Instant};

pub const HELP: &str = "\
Rabbit Droid — simulador Android leve para macOS, Linux e Windows · Rabbit Squad

USO
  rabbit-droid                         abre a janela com a lista de dispositivos
  rabbit-droid run <avd> [opções]      abre (ou reconecta a) um dispositivo numa janela
  rabbit-droid list                    lista dispositivos e o estado de cada um
  rabbit-droid start <avd> [opções]    inicia sem janela e espera o boot
  rabbit-droid stop <avd>|--all        desliga salvando o snapshot de quick boot
  rabbit-droid install <avd> <apk>     instala um APK
  rabbit-droid shot <avd> <saida.png>  captura a tela
  rabbit-droid open <avd> <url>        abre uma URL/deep link no dispositivo
  rabbit-droid reverse <avd> <porta>   adb reverse tcp:<porta> (Metro, APIs locais)
  rabbit-droid shell <avd> <comando>   executa um comando de shell no dispositivo
  rabbit-droid create <nome> [--image <trecho>] [--device <id>] [--ram MB] [--cores N]
  rabbit-droid delete <avd>            remove o dispositivo e os dados dele
  rabbit-droid images                  imagens de sistema instaladas
  rabbit-droid doctor                  verifica SDK, engine e adb

OPÇÕES DE run/start
  --cold        boot completo, ignorando o snapshot
  --wipe        apaga os dados do usuário antes de iniciar
  --audio       liga o áudio do dispositivo (desligado por padrão: menos CPU)
  --camera      liga as câmeras emuladas
  --ram <MB>    memória do dispositivo        --cores <N>   núcleos de CPU
  --no-save     não salva snapshot ao desligar
  --gpu <modo>  GPU do engine: host, auto, swiftshader_indirect (sem GPU) ou angle_indirect
";

pub fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("rdroid-io").enable_all().build().expect("runtime tokio")
}

pub fn need_avd(name: Option<&String>) -> Result<Avd> {
    let Some(name) = name else { bail!("informe o nome do dispositivo (veja `rabbit-droid list`)") };
    match avd::find(name) {
        Some(a) => Ok(a),
        None => bail!("dispositivo \"{name}\" não encontrado (veja `rabbit-droid list`)"),
    }
}

/// Aplica as opções de linha de comando sobre as preferências salvas do AVD.
pub fn parse_launch_opts(avd: &Avd, args: &[String]) -> Result<LaunchOptions> {
    let mut o = LaunchOptions::load(avd);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--cold" => o.cold_boot = true,
            "--wipe" => o.wipe_data = true,
            "--audio" => o.audio = true,
            "--no-audio" => o.audio = false,
            "--camera" => o.camera = true,
            "--no-save" => o.save_snapshot = false,
            "--ram" => {
                i += 1;
                o.memory_mb = Some(args.get(i).ok_or("--ram precisa de um valor")?.parse()?);
            }
            "--cores" => {
                i += 1;
                o.cores = Some(args.get(i).ok_or("--cores precisa de um valor")?.parse()?);
            }
            "--gpu" => {
                i += 1;
                let modo = args.get(i).ok_or("--gpu precisa de um valor")?;
                if modo.is_empty() || modo.contains(char::is_whitespace) {
                    bail!("modo de GPU inválido: \"{modo}\"");
                }
                o.gpu = Some(modo.clone());
            }
            other => bail!("opção desconhecida: {other}"),
        }
        i += 1;
    }
    Ok(o)
}

pub async fn connect(r: &Running) -> Result<Channel> {
    if !r.controllable() {
        bail!("\"{}\" foi aberto por outra ferramenta com autenticação JWT; feche-o e abra pelo Rabbit Droid", r.avd_name);
    }
    Channel::connect(r.grpc_port, r.grpc_token.as_deref()).await
}

/// Conecta tentando de novo enquanto o engine ainda está subindo o serviço gRPC.
pub async fn connect_retry(r: &Running, timeout: Duration) -> Result<Channel> {
    let start = Instant::now();
    loop {
        let err = match connect(r).await {
            Ok(ch) => match ch.status().await {
                Ok(_) => return Ok(ch),
                Err(e) => e,
            },
            Err(e) => e,
        };
        if !engine::pid_alive(r.pid) {
            bail!("o engine encerrou durante a inicialização");
        }
        if start.elapsed() > timeout {
            return Err(err);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn need_running(avd: &Avd) -> Result<Running> {
    match engine::find_running(avd) {
        Some(r) => Ok(r),
        None => bail!("\"{}\" não está em execução (use `rabbit-droid start {}`)", avd.display_name(), avd.name),
    }
}

pub fn save_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Result<()> {
    let file = std::fs::File::create(path).ctx("ao criar PNG")?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut wr = enc.write_header()?;
    wr.write_image_data(&rgba[..(w * h * 4) as usize])?;
    Ok(())
}

fn human_bytes(b: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{b} B") } else { format!("{v:.1} {}", U[i]) }
}

/// Memória residente (RSS) de um processo, em bytes.
pub fn rss_bytes(pid: i32) -> Option<u64> {
    crate::procstat::sample(pid).map(|s| s.footprint)
}

/// `rabbit-droid run [<avd>] [opções]`: abre a janela, direto no dispositivo quando um nome é dado.
pub fn run_window(args: &[String]) -> Result<()> {
    match args.first() {
        Some(name) => {
            let avd = need_avd(Some(name))?;
            let opts = parse_launch_opts(&avd, &args[1..])?;
            crate::ui::run(Some((avd, opts)))
        }
        None => crate::ui::run(None),
    }
}

pub fn run(cmd: &str, args: &[String]) -> Result<()> {
    match cmd {
        "list" | "ls" => list(),
        "images" => images(),
        "doctor" => doctor(),
        "start" => start(args),
        "stop" => stop(args),
        "install" => install(args),
        "shot" => shot(args),
        "open" => open_url(args),
        "reverse" => reverse(args),
        "shell" => shell(args),
        "create" => create(args),
        "delete" => delete(args),
        "probe" => probe(args),
        "input" => input(args),
        other => bail!("comando desconhecido: {other}\n\n{HELP}"),
    }
}

fn list() -> Result<()> {
    let avds = avd::list();
    if avds.is_empty() {
        println!("Nenhum dispositivo. Crie um com `rabbit-droid create <nome>`.");
        return Ok(());
    }
    let running = engine::running_instances();
    println!("{:<28} {:<26} {:>11} {:>7} {:>6}  ESTADO", "NOME", "SISTEMA", "TELA", "RAM", "CPUS");
    for a in &avds {
        let st = match running.iter().find(|r| r.is(a)) {
            Some(r) => format!("rodando ({}, pid {})", r.serial(), r.pid),
            None if a.has_quickboot() => "parado · quick boot pronto".to_string(),
            None => "parado".to_string(),
        };
        println!(
            "{:<28} {:<26} {:>11} {:>7} {:>6}  {}",
            a.name,
            a.api_label(),
            format!("{}x{}", a.width(), a.height()),
            format!("{}M", a.ram_mb()),
            a.cores(),
            st
        );
    }
    Ok(())
}

fn images() -> Result<()> {
    let sdk = Sdk::locate()?;
    for i in sdk.system_images() {
        let aviso = if i.compatible() { "" } else { "  (não roda neste computador)" };
        println!("{:<70} {}{aviso}", i.rel_path, i.label());
    }
    Ok(())
}

fn doctor() -> Result<()> {
    let sdk = Sdk::locate()?;
    println!("SDK            {}", sdk.root.display());
    println!("Engine         {}", sdk.engine_version().unwrap_or_else(|| "?".into()));
    println!("Sistema        {} · {}", plataforma::SISTEMA, std::env::consts::ARCH);
    match sdk.headless_engine() {
        Some(p) => println!("Engine (bin)   {}", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
        None => println!("Engine (bin)   não encontrado em emulator/qemu/{}", plataforma::qemu_dir()),
    }
    println!("adb            {}", if sdk.adb_bin().is_file() { "ok" } else { "não encontrado (instale platform-tools)" });
    let imagens = sdk.system_images();
    let compat = imagens.iter().filter(|i| i.compatible()).count();
    println!("Imagens        {} ({} compatíveis com {})", imagens.len(), compat, plataforma::host_abis().join("/"));
    println!("Dispositivos   {}", avd::list().len());
    let (hv_ok, hv) = plataforma::accel_check(&sdk.emulator_bin());
    println!("Aceleração     {}{}", if hv_ok { "" } else { "INDISPONÍVEL: " }, hv);
    let server = rt().block_on(async { adb::host_query("host:version").await });
    println!("Servidor adb   {}", if server.is_ok() { "rodando" } else { "parado (será iniciado quando preciso)" });
    Ok(())
}

fn start(args: &[String]) -> Result<()> {
    let sdk = Sdk::locate()?;
    let avd = need_avd(args.first())?;
    let opts = parse_launch_opts(&avd, &args[1..])?;
    let t0 = Instant::now();
    let pid = engine::launch(&sdk, &avd, &opts)?;
    // Máquinas sem GPU (CI, servidores) podem levar mais que 5 minutos no primeiro boot.
    let limite_boot = Duration::from_secs(std::env::var("RDROID_BOOT_TIMEOUT").ok().and_then(|v| v.parse().ok()).unwrap_or(300));
    let r = engine::wait_discovery(pid, &avd, engine::DISCOVERY_TIMEOUT)
        .map_err(|e| crate::error::Error(format!("{e}\n--- log do engine ---\n{}", engine::log_tail(&avd, 15))))?;
    let t_disc = t0.elapsed();
    let res: Result<()> = rt().block_on(async {
        let ch = connect_retry(&r, Duration::from_secs(60)).await?;
        let t_grpc = t0.elapsed();
        // Primeiro quadro da tela.
        let fmt = proto::ImageFormat { format: proto::img::RGBA8888, width: 270, height: 600, ..Default::default() };
        let mut frames = ch.stream_screenshot(&fmt).await?;
        let first = tokio::time::timeout(Duration::from_secs(60), frames.next()).await;
        let t_frame = t0.elapsed();
        drop(frames);
        let _ = first;
        // Boot concluído.
        loop {
            let st = ch.status().await?;
            if st.booted {
                break;
            }
            if t0.elapsed() > limite_boot {
                bail!("o boot não terminou em {} s (aumente com RDROID_BOOT_TIMEOUT=<segundos>)", limite_boot.as_secs());
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let t_boot = t0.elapsed();
        println!("{} iniciado ({}, pid {})", avd.display_name(), r.serial(), r.pid);
        println!("  portas publicadas   {:>7.0} ms", t_disc.as_secs_f64() * 1e3);
        println!("  gRPC respondendo    {:>7.0} ms", t_grpc.as_secs_f64() * 1e3);
        println!("  primeiro quadro     {:>7.0} ms", t_frame.as_secs_f64() * 1e3);
        println!("  boot concluído      {:>7.0} ms", t_boot.as_secs_f64() * 1e3);
        if let Some(rss) = rss_bytes(r.pid) {
            println!("  memória do engine   {}", human_bytes(rss));
        }
        Ok(())
    });
    res
}

async fn shutdown(r: &Running) -> Result<()> {
    match connect(r).await {
        Ok(ch) => {
            // O engine salva o snapshot e sai; a conexão cai no meio, o que é esperado.
            let _ = ch.set_vm_state(proto::run_state::SHUTDOWN).await;
        }
        Err(_) => engine::terminate(r.pid),
    }
    let start = Instant::now();
    while engine::pid_alive(r.pid) {
        if start.elapsed() > Duration::from_secs(40) {
            engine::force_kill(r.pid);
            bail!("{} não desligou a tempo e foi encerrado à força", r.avd_name);
        }
        if start.elapsed() > Duration::from_secs(20) {
            engine::terminate(r.pid);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Ok(())
}

fn stop(args: &[String]) -> Result<()> {
    let targets: Vec<Running> = if args.first().map(String::as_str) == Some("--all") {
        engine::running_instances()
    } else {
        vec![need_running(&need_avd(args.first())?)?]
    };
    if targets.is_empty() {
        println!("Nenhum dispositivo em execução.");
        return Ok(());
    }
    rt().block_on(async {
        for r in &targets {
            let t = Instant::now();
            shutdown(r).await?;
            println!("{} desligado em {:.1} s", r.avd_name, t.elapsed().as_secs_f64());
        }
        Ok(())
    })
}

fn install(args: &[String]) -> Result<()> {
    let sdk = Sdk::locate()?;
    let avd = need_avd(args.first())?;
    let Some(apk) = args.get(1) else { bail!("informe o caminho do APK") };
    let r = need_running(&avd)?;
    rt().block_on(async {
        let adb = adb_pronto(&sdk, &r).await?;
        adb.wait_online(Duration::from_secs(30)).await?;
        let t = Instant::now();
        adb.install(Path::new(apk), |_, _| {}).await?;
        println!("Instalado em {:.1} s", t.elapsed().as_secs_f64());
        Ok(())
    })
}

fn shot(args: &[String]) -> Result<()> {
    let avd = need_avd(args.first())?;
    let Some(out) = args.get(1) else { bail!("informe o arquivo de saída (.png)") };
    let r = need_running(&avd)?;
    rt().block_on(async {
        let ch = connect(&r).await?;
        let img = ch.screenshot(&proto::ImageFormat { format: proto::img::PNG, ..Default::default() }).await?;
        std::fs::write(out, &img.image).ctx("ao gravar a captura")?;
        let f = img.format.unwrap_or_default();
        println!("Captura salva em {out} ({}x{})", f.width, f.height);
        Ok(())
    })
}

fn open_url(args: &[String]) -> Result<()> {
    let sdk = Sdk::locate()?;
    let avd = need_avd(args.first())?;
    let Some(url) = args.get(1) else { bail!("informe a URL") };
    let r = need_running(&avd)?;
    rt().block_on(async {
        let out = adb_pronto(&sdk, &r).await?.shell(&format!("am start -a android.intent.action.VIEW -d {}", adb::sh_quote(url))).await?;
        print!("{out}");
        Ok(())
    })
}

fn reverse(args: &[String]) -> Result<()> {
    let sdk = Sdk::locate()?;
    let avd = need_avd(args.first())?;
    let port: u16 = args.get(1).ok_or("informe a porta")?.parse()?;
    let r = need_running(&avd)?;
    rt().block_on(async {
        adb_pronto(&sdk, &r).await?.reverse(port, port).await?;
        println!("localhost:{port} do dispositivo → localhost:{port} do Mac");
        Ok(())
    })
}

/// Conexão adb com o dispositivo, esperando ele ficar online: logo depois do quick boot o adb
/// ainda mostra o aparelho como "offline" por alguns segundos.
async fn adb_pronto(sdk: &Sdk, r: &Running) -> Result<Adb> {
    adb::ensure_server(sdk).await?;
    let adb = Adb::new(r.serial());
    adb.wait_online(Duration::from_secs(30)).await?;
    Ok(adb)
}

fn shell(args: &[String]) -> Result<()> {
    let sdk = Sdk::locate()?;
    let avd = need_avd(args.first())?;
    let r = need_running(&avd)?;
    let cmd = args[1..].join(" ");
    rt().block_on(async {
        print!("{}", adb_pronto(&sdk, &r).await?.shell(&cmd).await?);
        Ok(())
    })
}

fn create(args: &[String]) -> Result<()> {
    let sdk = Sdk::locate()?;
    let Some(name) = args.first() else { bail!("informe o nome do novo dispositivo") };
    let images = sdk.system_images();
    if images.is_empty() {
        bail!("nenhuma imagem de sistema instalada (use o SDK Manager do Android Studio)");
    }
    let Some(first) = images.iter().find(|i| i.compatible()) else {
        bail!("nenhuma imagem de sistema para {} instalada (use o SDK Manager do Android Studio)", plataforma::host_abis().join(" ou "))
    };
    let mut image = first.clone();
    let mut profile = avd::PROFILES[0];
    let mut ram = 2048;
    let mut cores = 4;
    let mut i = 1;
    while i < args.len() {
        let val = args.get(i + 1).ok_or_else(|| format!("{} precisa de um valor", args[i]))?;
        match args[i].as_str() {
            "--image" => match images.iter().find(|im| im.rel_path.contains(val.as_str())) {
                Some(im) if !im.compatible() => {
                    bail!("a imagem {} é {}; este computador roda {}", im.rel_path, im.abi, plataforma::host_abis().join(" ou "))
                }
                Some(im) => image = im.clone(),
                None => bail!("imagem \"{val}\" não encontrada (veja `rabbit-droid images`)"),
            },
            "--device" => match avd::PROFILES.iter().find(|p| p.id == val) {
                Some(p) => profile = *p,
                None => {
                    let ids: Vec<&str> = avd::PROFILES.iter().map(|p| p.id).collect();
                    bail!("perfil \"{val}\" desconhecido. Disponíveis: {}", ids.join(", "));
                }
            },
            "--ram" => ram = val.parse()?,
            "--cores" => cores = val.parse()?,
            other => bail!("opção desconhecida: {other}"),
        }
        i += 2;
    }
    let spec = avd::NewAvd { name: name.clone(), image, profile, ram_mb: ram, cores, data_gb: 8 };
    let a = avd::create(&sdk, &spec)?;
    println!("Criado \"{}\" ({} · {}x{})", a.name, a.api_label(), a.width(), a.height());
    Ok(())
}

fn delete(args: &[String]) -> Result<()> {
    let avd = need_avd(args.first())?;
    if engine::find_running(&avd).is_some() {
        bail!("\"{}\" está em execução; desligue antes de remover", avd.display_name());
    }
    if args.get(1).map(String::as_str) != Some("--yes") {
        bail!(
            "isso apaga \"{}\" e todos os dados dele em {}.\nConfirme com: rabbit-droid delete {} --yes",
            avd.display_name(),
            avd.dir.display(),
            avd.name
        );
    }
    avd::delete(&avd)?;
    println!("Removido.");
    Ok(())
}

/// Diagnóstico do caminho de vídeo: mede quadros por segundo com memória compartilhada.
fn probe(args: &[String]) -> Result<()> {
    let avd = need_avd(args.first())?;
    let r = need_running(&avd)?;
    let secs: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(3);
    let inline = args.iter().any(|a| a == "--inline");
    rt().block_on(async {
        let ch = connect(&r).await?;
        let st = ch.status().await?;
        println!("engine {} · booted={} · uptime {} ms", st.version, st.booted, st.uptime);
        if let Some(vm) = &st.vm_config {
            println!(
                "vm: {} cpus · {} RAM · hipervisor {}",
                vm.number_of_cpu_cores,
                human_bytes(vm.ram_size_bytes as u64),
                vm.hypervisor_type
            );
        }
        println!("rotação: {:?}", ch.rotation().await);
        if let Ok(d) = ch.display_configurations().await {
            println!("telas: {:?}", d.displays.iter().map(|d| (d.display, d.width, d.height, d.dpi)).collect::<Vec<_>>());
        }
        let (mut w, mut h) = (avd.width(), avd.height());
        if let Some(sz) = args.iter().find_map(|a| a.strip_prefix("--size="))
            && let Some((sw, sh)) = sz.split_once('x')
        {
            w = sw.parse()?;
            h = sh.parse()?;
        }
        let shm = if inline { None } else { Some(Shm::create((w * h * 4) as usize)?) };
        let fmt = proto::ImageFormat {
            format: proto::img::RGBA8888,
            width: w,
            height: h,
            transport: shm.as_ref().map(|s| proto::ImageTransport { channel: proto::img::TRANSPORT_MMAP, handle: s.handle.clone() }),
            ..Default::default()
        };
        let mut frames = ch.stream_screenshot(&fmt).await?;
        let t0 = Instant::now();
        let mut n = 0u32;
        let mut last: Option<proto::Image> = None;
        while t0.elapsed() < Duration::from_secs(secs) {
            match tokio::time::timeout(Duration::from_millis(500), frames.next()).await {
                Ok(Ok(Some(img))) => {
                    if n == 0 {
                        let f = img.format.clone().unwrap_or_default();
                        println!(
                            "1º quadro em {:.0} ms: {}x{} fmt={} rot={:?} transporte={:?} bytes_na_msg={}",
                            t0.elapsed().as_secs_f64() * 1e3,
                            f.width,
                            f.height,
                            f.format,
                            f.rotation.map(|r| r.rotation),
                            f.transport.map(|t| (t.channel, t.handle)),
                            img.image.len()
                        );
                    }
                    n += 1;
                    last = Some(img);
                }
                Ok(Ok(None)) => break,
                Ok(Err(e)) => return Err(e),
                Err(_) => {}
            }
        }
        println!("{n} quadros em {:.1} s ({:.1} fps)", t0.elapsed().as_secs_f64(), n as f64 / t0.elapsed().as_secs_f64());
        if let (Some(img), Some(out)) = (last, args.iter().find(|a| a.ends_with(".png"))) {
            let f = img.format.unwrap_or_default();
            let data: &[u8] = match &shm {
                Some(s) => s.bytes(),
                None => &img.image,
            };
            let nonzero = data.iter().take((f.width * f.height * 4) as usize).filter(|b| **b != 0).count();
            println!("bytes não nulos no quadro: {nonzero}");
            save_png(Path::new(out), f.width, f.height, data)?;
            println!("quadro salvo em {out}");
        }
        Ok(())
    })
}

/// Diagnóstico de entrada: `rabbit-droid input <avd> tap X Y | key NOME | text TEXTO | rotate GRAUS`.
fn input(args: &[String]) -> Result<()> {
    let avd = need_avd(args.first())?;
    let r = need_running(&avd)?;
    let what = args.get(1).map(String::as_str).unwrap_or("");
    rt().block_on(async {
        let ch = connect(&r).await?;
        match what {
            "tap" => {
                let x: i32 = args.get(2).ok_or("x")?.parse()?;
                let y: i32 = args.get(3).ok_or("y")?.parse()?;
                let t = |pressure| proto::TouchEvent {
                    touches: vec![proto::Touch { x, y, identifier: 0, pressure, expiration: 1, ..Default::default() }],
                    display: 0,
                };
                ch.send_touch(&t(1024)).await?;
                tokio::time::sleep(Duration::from_millis(60)).await;
                ch.send_touch(&t(0)).await?;
            }
            "key" => {
                let key = args.get(2).ok_or("nome da tecla")?.clone();
                ch.send_key(&proto::KeyboardEvent { event_type: proto::key::PRESS, key, ..Default::default() }).await?;
            }
            "text" => {
                let text = args[2..].join(" ");
                ch.send_key(&proto::KeyboardEvent { event_type: proto::key::PRESS, text, ..Default::default() }).await?;
            }
            "rotate" => {
                let deg: f32 = args.get(2).ok_or("graus")?.parse().map_err(|_| "graus inválidos")?;
                ch.set_rotation(deg).await?;
            }
            _ => bail!("use: tap X Y | key NOME | text TEXTO | rotate GRAUS"),
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ini::Ini;
    use std::path::PathBuf;

    fn avd_sem_preferencias() -> Avd {
        let dir = std::env::temp_dir().join("rabbit-droid-teste-sem-avd/Nenhum.avd");
        Avd { name: "Nenhum".into(), ini_path: PathBuf::new(), dir, config: Ini::default() }
    }

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn opcoes_de_inicio_sao_aplicadas() {
        let o = parse_launch_opts(
            &avd_sem_preferencias(),
            &args(&["--cold", "--audio", "--ram", "3072", "--cores", "4", "--no-save", "--gpu", "swiftshader_indirect"]),
        )
        .unwrap();
        assert_eq!(o.gpu.as_deref(), Some("swiftshader_indirect"));
        assert!(o.cold_boot);
        assert!(o.audio);
        assert!(!o.save_snapshot);
        assert_eq!(o.memory_mb, Some(3072));
        assert_eq!(o.cores, Some(4));
        assert!(!o.wipe_data);
    }

    #[test]
    fn sem_opcoes_vale_o_padrao() {
        let o = parse_launch_opts(&avd_sem_preferencias(), &[]).unwrap();
        assert_eq!(o, engine::LaunchOptions::default());
    }

    #[test]
    fn opcoes_invalidas_explicam_o_erro() {
        let a = avd_sem_preferencias();
        assert_eq!(parse_launch_opts(&a, &args(&["--turbo"])).unwrap_err().to_string(), "opção desconhecida: --turbo");
        assert_eq!(parse_launch_opts(&a, &args(&["--ram"])).unwrap_err().to_string(), "--ram precisa de um valor");
        assert!(parse_launch_opts(&a, &args(&["--cores", "muitos"])).is_err());
    }
}
