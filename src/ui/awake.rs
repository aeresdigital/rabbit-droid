//! Mantém o app fora do App Nap do macOS enquanto um dispositivo está aberto.
//!
//! Sem isso, com a janela sem foco (você digitando no editor), o macOS atrasa em segundos os
//! temporizadores do app: um gesto de rolagem podia deixar o "dedo" preso na tela, e o vídeo
//! ficava aos trancos. A atividade não impede o Mac de dormir. Linux e Windows não têm App Nap.

#[cfg(target_os = "macos")]
mod imp {
    use objc2::rc::Retained;
    use objc2::runtime::{NSObjectProtocol, ProtocolObject};
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};

    pub struct Awake(Retained<ProtocolObject<dyn NSObjectProtocol>>);

    impl Awake {
        pub fn begin(reason: &str) -> Awake {
            let options = NSActivityOptions::UserInitiatedAllowingIdleSystemSleep | NSActivityOptions::LatencyCritical;
            let token = NSProcessInfo::processInfo().beginActivityWithOptions_reason(options, &NSString::from_str(reason));
            Awake(token)
        }
    }

    impl Drop for Awake {
        fn drop(&mut self) {
            unsafe { NSProcessInfo::processInfo().endActivity(&self.0) };
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    pub struct Awake;

    impl Awake {
        pub fn begin(_reason: &str) -> Awake {
            Awake
        }
    }
}

pub use imp::Awake;
