//! Memória e CPU de um processo direto do kernel (sem abrir `ps`).

/// `footprint` é a mesma métrica da coluna "Memória" do Monitor de Atividade.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub footprint: u64,
    pub cpu_ns: u64,
}

#[repr(C)]
struct MachTimebaseInfo {
    numer: u32,
    denom: u32,
}

unsafe extern "C" {
    fn mach_timebase_info(info: *mut MachTimebaseInfo) -> libc::c_int;
}

pub fn sample(pid: i32) -> Option<Sample> {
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
