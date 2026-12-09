//! Região de memória compartilhada onde o engine escreve os quadros da tela.
//!
//! Com isso os pixels nunca passam pelo socket: a mensagem gRPC de cada quadro leva só os
//! metadados e o Rabbit Droid envia os bytes direto desta região para a GPU.

use crate::bail;
use crate::error::Result;
use std::ffi::CString;
use std::sync::atomic::{AtomicU32, Ordering};

static COUNTER: AtomicU32 = AtomicU32::new(0);

pub struct Shm {
    ptr: *mut u8,
    len: usize,
    os_name: CString,
    /// Identificador a informar em `ImageTransport.handle`.
    pub handle: String,
}

// A região é só lida deste lado; o ponteiro vale enquanto `Shm` existir.
unsafe impl Send for Shm {}
unsafe impl Sync for Shm {}

impl Shm {
    pub fn create(len: usize) -> Result<Shm> {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        // No macOS o nome de um objeto POSIX shm tem no máximo 31 caracteres.
        let handle = format!("rd{:x}_{:x}", std::process::id(), n);
        // O engine abre a região usando o identificador como nome do objeto POSIX shm.
        let os_name = CString::new(handle.clone()).expect("nome sem NUL");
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
            Ok(Shm { ptr: ptr as *mut u8, len, os_name, handle })
        }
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
        unsafe {
            libc::munmap(self.ptr as *mut libc::c_void, self.len);
            libc::shm_unlink(self.os_name.as_ptr());
        }
    }
}
