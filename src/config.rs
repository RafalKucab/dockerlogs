use anyhow::Result;

#[derive(Debug, Clone)]
pub struct Config {
    pub log_batch_size: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self { log_batch_size: 5 }
    }
}

pub fn load() -> Result<Config> {
    Ok(Config::default())
}
