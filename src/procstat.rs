//! Memória e CPU de um processo direto do sistema (sem abrir `ps` ou o Gerenciador de Tarefas).
//!
//! `footprint` segue a métrica que cada sistema mostra ao usuário: a coluna "Memória" do Monitor
//! de Atividade no macOS, a memória residente (RSS) no Linux e a memória privada no Windows.

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub footprint: u64,
    pub cpu_ns: u64,
}

#[cfg(target_os = "macos")]
pub fn sample(pid: i32) -> Option<Sample> {
    #[repr(C)]
    struct MachTimebaseInfo {
        numer: u32,
        denom: u32,
    }

    unsafe extern "C" {
        fn mach_timebase_info(info: *mut MachTimebaseInfo) -> libc::c_int;
    }

    unsafe {
        let mut info: libc::rusage_info_v2 = std::mem::zeroed();
        let r = libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, &mut info as *mut libc::rusage_info_v2 as *mut libc::rusage_info_t);
        if r != 0 {
            return None;
        }
        // Os tempos vêm em unidades de mach_absolute_time; converte para nanossegundos.
        let mut tb = MachTimebaseInfo { numer: 0, denom: 0 };
        mach_timebase_info(&mut tb);
        let ticks = info.ri_user_time as u128 + info.ri_system_time as u128;
        let cpu_ns = if tb.denom == 0 { ticks } else { ticks * tb.numer as u128 / tb.denom as u128 } as u64;
        Some(Sample { footprint: info.ri_phys_footprint, cpu_ns })
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn sample(pid: i32) -> Option<Sample> {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let ticks_per_sec = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as u64;
    let (rss_kb, ticks) = parse_proc(&status, &stat)?;
    Some(Sample { footprint: rss_kb * 1024, cpu_ns: ticks * 1_000_000_000 / ticks_per_sec })
}

/// De `/proc/<pid>/status` tira `VmRSS` (kB); de `/proc/<pid>/stat`, utime + stime (em ticks).
#[cfg(any(test, not(any(target_os = "macos", windows))))]
fn parse_proc(status: &str, stat: &str) -> Option<(u64, u64)> {
    let rss_kb = status.lines().find_map(|l| l.strip_prefix("VmRSS:"))?.split_whitespace().next()?.parse().ok()?;
    // O nome do processo (2º campo) vem entre parênteses e pode ter espaços: conta a partir do último ')'.
    let after = &stat[stat.rfind(')')? + 1..];
    let fields: Vec<&str> = after.split_whitespace().collect();
    // Depois do ')' vêm o estado (campo 3) ... utime é o campo 14 e stime o 15.
    let utime: u64 = fields.get(11)?.parse().ok()?;
    let stime: u64 = fields.get(12)?.parse().ok()?;
    Some((rss_kb, utime + stime))
}

#[cfg(windows)]
pub fn sample(pid: i32) -> Option<Sample> {
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
    use windows_sys::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid as u32);
        if h.is_null() {
            return None;
        }
        let mut mem: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        mem.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let mem_ok = K32GetProcessMemoryInfo(h, &mut mem as *mut PROCESS_MEMORY_COUNTERS_EX as *mut PROCESS_MEMORY_COUNTERS, mem.cb) != 0;
        let (mut c, mut e, mut k, mut u): (FILETIME, FILETIME, FILETIME, FILETIME) = std::mem::zeroed();
        let t_ok = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) != 0;
        CloseHandle(h);
        if !mem_ok || !t_ok {
            return None;
        }
        let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
        // FILETIME conta intervalos de 100 ns.
        Some(Sample { footprint: mem.PrivateUsage as u64, cpu_ns: (ft(k) + ft(u)) * 100 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_do_linux_com_espacos_no_nome() {
        let status = "Name:\tqemu-system-x86\nVmPeak:\t 9000 kB\nVmRSS:\t  2048000 kB\nThreads:\t40\n";
        let stat = "4242 (qemu system x86) S 1 4242 4242 0 -1 4194560 100 0 0 0 1500 250 0 0 20 0 40 0 100 9000000 512000";
        assert_eq!(parse_proc(status, stat), Some((2_048_000, 1750)));
        assert_eq!(parse_proc("Name:\tx\n", stat), None);
    }

    #[test]
    fn mede_o_proprio_processo() {
        let s = sample(std::process::id() as i32).expect("amostra do próprio processo");
        assert!(s.footprint > 0);
    }
}
