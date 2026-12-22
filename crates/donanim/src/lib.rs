//! Windows ve monitör donanımıyla konuşan katman: DDC/CI güç kipi (`ekran`, `xg27`), medya oturumları
//! (`medya`) ve "kullanıcı başında mı" okuyucuları (`varlik`).

mod ekran;
pub mod medya;
pub mod varlik;
pub mod xg27;

pub use ekran::EkranBilgisi;
