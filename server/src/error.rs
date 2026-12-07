//! MPD tarzı hata yanıtları: `ACK [kod@sıra] {komut} mesaj`

#[derive(Debug, Clone)]
pub struct Ack {
    pub code: u32,
    pub message: String,
}

#[allow(dead_code)]
impl Ack {
    pub const NOT_LIST: u32 = 1;
    pub const ARG: u32 = 2;
    pub const PASSWORD: u32 = 3;
    pub const PERMISSION: u32 = 4;
    pub const UNKNOWN: u32 = 5;
    pub const NO_EXIST: u32 = 50;
    pub const PLAYLIST_MAX: u32 = 51;
    pub const SYSTEM: u32 = 52;
    pub const PLAYLIST_LOAD: u32 = 53;
    pub const UPDATE_ALREADY: u32 = 54;
    pub const PLAYER_SYNC: u32 = 55;
    pub const EXIST: u32 = 56;

    pub fn new(code: u32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
    pub fn arg(m: impl Into<String>) -> Self {
        Self::new(Self::ARG, m)
    }
    pub fn no_exist(m: impl Into<String>) -> Self {
        Self::new(Self::NO_EXIST, m)
    }
    pub fn system(m: impl Into<String>) -> Self {
        Self::new(Self::SYSTEM, m)
    }
    pub fn exist(m: impl Into<String>) -> Self {
        Self::new(Self::EXIST, m)
    }
    pub fn permission(m: impl Into<String>) -> Self {
        Self::new(Self::PERMISSION, m)
    }

    pub fn format(&self, index: usize, command: &str) -> String {
        let msg = self.message.replace(['\n', '\r'], " ");
        format!("ACK [{}@{}] {{{}}} {}\n", self.code, index, command, msg)
    }
}

impl From<std::io::Error> for Ack {
    fn from(e: std::io::Error) -> Self {
        Ack::system(e.to_string())
    }
}
