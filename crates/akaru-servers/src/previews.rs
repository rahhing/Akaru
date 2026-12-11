use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TileSheets {
    pub interval: Duration,
    pub width: u32,
    pub height: u32,
    pub columns: u32,
    pub rows: u32,
    pub count: u32,
    pub sheets: Vec<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewIndex {
    Bif(Vec<u8>),
    Tiles(TileSheets),
}
