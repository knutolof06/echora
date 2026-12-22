//! Arka planla konuşan iş parçacığı: canlı durumu yoklar ve istekleri iletir. `SendMessageTimeout`
//! bekleyebildiği için arayüz iş parçacığından yapılmaz.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use sistem::ipc::{self, CanliDurum, IpcHatasi};

#[derive(Debug, Clone, Copy)]
pub enum Istek {
    YenidenYukle,
    Onizle,
    SimdiKarart,
    UyanikKal(u32),
    GuncellemeDenetle,
    GuncellemeKur,
}

#[derive(Default)]
struct Kutu {
    /// `None`: Echora çalışmıyor ya da yanıtsız.
    durum: Option<CanliDurum>,
    hata: Option<String>,
}

pub struct Baglanti {
    tx: Sender<Istek>,
    kutu: Arc<Mutex<Kutu>>,
    gizli: Arc<AtomicBool>,
}

fn ilet(i: Istek) -> Result<(), IpcHatasi> {
    match i {
        Istek::YenidenYukle => ipc::yeniden_yukle(),
        Istek::Onizle => ipc::gonder(ipc::ONIZLE, &[]),
        Istek::SimdiKarart => ipc::gonder(ipc::SIMDI_KARART, &[]),
        Istek::UyanikKal(dk) => ipc::uyanik_kal(dk),
        Istek::GuncellemeDenetle => ipc::guncelleme_denetle(),
        Istek::GuncellemeKur => ipc::guncellemeyi_kur(),
    }
}

impl Baglanti {
    pub fn kur(ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::channel::<Istek>();
        let kutu = Arc::new(Mutex::new(Kutu::default()));
        let gizli = Arc::new(AtomicBool::new(false));
        let (k, g) = (Arc::clone(&kutu), Arc::clone(&gizli));
        // Panel kapanınca kanal kopar ve iş parçacığı biter.
        let _ = std::thread::Builder::new().name("panel-baglanti".into()).spawn(move || loop {
            let durum = ipc::canli_durum().ok();
            {
                let mut k = k.lock().unwrap_or_else(|e| e.into_inner());
                if k.durum != durum {
                    k.durum = durum;
                    ctx.request_repaint();
                }
            }
            let ara = if g.load(Ordering::Relaxed) { 2000 } else { 200 };
            match rx.recv_timeout(Duration::from_millis(ara)) {
                Ok(i) => {
                    // Çalışmayan Echora ayarı zaten açılışta okur.
                    let hata = match ilet(i) {
                        Ok(()) => None,
                        Err(IpcHatasi::Calismiyor) if matches!(i, Istek::YenidenYukle) => None,
                        Err(h) => Some(h.to_string()),
                    };
                    if hata.is_some() {
                        k.lock().unwrap_or_else(|e| e.into_inner()).hata = hata;
                        ctx.request_repaint();
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        });
        Baglanti { tx, kutu, gizli }
    }

    pub fn iste(&self, i: Istek) {
        let _ = self.tx.send(i);
    }

    pub fn durum(&self) -> Option<CanliDurum> {
        self.kutu.lock().unwrap_or_else(|e| e.into_inner()).durum
    }

    pub fn hata_al(&self) -> Option<String> {
        self.kutu.lock().unwrap_or_else(|e| e.into_inner()).hata.take()
    }

    /// Pencere simge durumundayken seyrek yoklanır.
    pub fn gizli(&self, g: bool) {
        self.gizli.store(g, Ordering::Relaxed);
    }
}
