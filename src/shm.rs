//! Região de memória compartilhada onde o engine escreve os quadros da tela.
//!
//! Com isso os pixels nunca passam pelo socket: a mensagem gRPC de cada quadro leva só os
//! metadados e o Rabbit Droid envia os bytes direto desta região para a GPU.
//!
//! macOS e Linux usam um objeto POSIX shm; o Windows usa um mapeamento de arquivo com nome.
//! Nos dois casos o engine abre a região pelo nome informado em `ImageTransport.handle`; no
//! Windows ele acrescenta `SHM_` ao nome (`SharedMemory_win32.cpp` do AEMU).
//! Se o engine recusar a região, `session` passa a receber os pixels dentro da mensagem.

use crate::bail;
use crate::error::Result;
use std::sync::atomic::{AtomicU32, Ordering};

static COUNTER: AtomicU32 = AtomicU32::new(0);

pub struct Shm {
    ptr: *mut u8,
    len: usize,
    os: imp::Handle,
    /// Identificador a informar em `ImageTransport.handle`.
    pub handle: String,
}

// A região é só lida deste lado; o ponteiro vale enquanto `Shm` existir.
unsafe impl Send for Shm {}
unsafe impl Sync for Shm {}

impl Shm {
    pub fn create(len: usize) -> Result<Shm> {
        if std::env::var_os("RDROID_SEM_SHM").is_some() {
            bail!("memória compartilhada desligada por RDROID_SEM_SHM");
        }
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        // No macOS o nome de um objeto POSIX shm tem no máximo 31 caracteres.
        let handle = format!("rd{:x}_{:x}", std::process::id(), n);
        let (ptr, os) = imp::create(&handle, len)?;
        Ok(Shm { ptr, len, os, handle })
    }

    pub fn len(&self) -> usize {
        self.len
    }

    /// Pixels atuais. O engine pode estar escrevendo o próximo quadro ao mesmo tempo; no pior
    /// caso uma faixa do quadro sai misturada por 1 frame, nunca memória inválida.
    pub fn bytes(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl Drop for Shm {
    fn drop(&mut self) {
        imp::destroy(self.ptr, self.len, &self.os);
    }
}

#[cfg(unix)]
mod imp {
    use crate::bail;
    use crate::error::Result;
    use std::ffi::CString;

    pub type Handle = CString;

    pub fn create(name: &str, len: usize) -> Result<(*mut u8, Handle)> {
        let os_name = CString::new(name).expect("nome sem NUL");
        unsafe {
            libc::shm_unlink(os_name.as_ptr());
            let fd = libc::shm_open(os_name.as_ptr(), libc::O_CREAT | libc::O_EXCL | libc::O_RDWR, 0o600 as libc::c_uint);
            if fd < 0 {
                bail!("shm_open falhou: {}", std::io::Error::last_os_error());
            }
            if libc::ftruncate(fd, len as libc::off_t) != 0 {
                let e = std::io::Error::last_os_error();
                libc::close(fd);
                libc::shm_unlink(os_name.as_ptr());
                bail!("ftruncate falhou: {e}");
            }
            let ptr = libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_SHARED, fd, 0);
            libc::close(fd);
            if ptr == libc::MAP_FAILED {
                let e = std::io::Error::last_os_error();
                libc::shm_unlink(os_name.as_ptr());
                bail!("mmap falhou: {e}");
            }
            Ok((ptr as *mut u8, os_name))
        }
    }

    pub fn destroy(ptr: *mut u8, len: usize, os_name: &Handle) {
        unsafe {
            libc::munmap(ptr as *mut libc::c_void, len);
            libc::shm_unlink(os_name.as_ptr());
        }
    }
}

#[cfg(windows)]
mod imp {
    use crate::bail;
    use crate::error::Result;
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Memory::{
        CreateFileMappingW, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, PAGE_READWRITE, UnmapViewOfFile,
    };

    /// O mapeamento precisa ficar aberto enquanto o engine usa a região.
    pub struct Handle(HANDLE);

    pub fn create(name: &str, len: usize) -> Result<(*mut u8, Handle)> {
        // O engine abre `SHM_<handle>` com CreateFileMappingW, que cria a região se ela não
        // existir: com outro nome, ele escreveria numa região só dele e a tela ficaria vazia.
        let os_name = format!("SHM_{name}");
        let wide: Vec<u16> = os_name.encode_utf16().chain(std::iter::once(0)).collect();
        let size = len as u64;
        unsafe {
            let h =
                CreateFileMappingW(INVALID_HANDLE_VALUE, std::ptr::null(), PAGE_READWRITE, (size >> 32) as u32, size as u32, wide.as_ptr());
            if h.is_null() {
                bail!("CreateFileMapping falhou: {}", std::io::Error::last_os_error());
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(h);
                bail!("já existe uma região chamada {os_name}");
            }
            let view = MapViewOfFile(h, FILE_MAP_READ, 0, 0, len);
            if view.Value.is_null() {
                let e = std::io::Error::last_os_error();
                CloseHandle(h);
                bail!("MapViewOfFile falhou: {e}");
            }
            Ok((view.Value as *mut u8, Handle(h)))
        }
    }

    pub fn destroy(ptr: *mut u8, _len: usize, h: &Handle) {
        unsafe {
            UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: ptr as *mut core::ffi::c_void });
            CloseHandle(h.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regiao_criada_tem_o_tamanho_pedido_e_comeca_zerada() {
        let s = Shm::create(64 * 64 * 4).expect("memória compartilhada");
        assert_eq!(s.len(), 64 * 64 * 4);
        assert_eq!(s.bytes().len(), s.len());
        assert!(s.bytes().iter().all(|&b| b == 0));
        assert!(s.handle.len() <= 31);
        let outra = Shm::create(16).expect("segunda região");
        assert_ne!(s.handle, outra.handle);
    }
}
