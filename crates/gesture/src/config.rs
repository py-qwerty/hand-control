//! Ajustes, que se guardan en un archivo TOML.

use std::io::ErrorKind;
use std::ops::RangeInclusive;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Separación de los dedos, en palmas, a la que cambia cada fase. Entre el
/// valor de entrada y el de salida no cambia nada, para que no parpadee.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Thresholds {
    /// Por debajo se hace clic.
    pub press: f32,
    /// Por encima se suelta el clic.
    pub release: f32,
    /// Por debajo se coge el cursor.
    pub grab: f32,
    /// Por encima se suelta el cursor.
    pub drop: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Cuánto hay que mover la mano para cruzar la pantalla, como parte del ancho
    /// de la imagen. Menos es más cómodo, pero menos preciso.
    pub reach: f32,
    /// Frecuencia de corte del filtro, en Hz: más baja, más suave.
    pub cutoff: f32,
    pub thresholds: Thresholds,
}

impl Default for Config {
    /// Valores orientativos, hasta que se calibra.
    fn default() -> Self {
        Self {
            reach: 0.22,
            cutoff: 1.0,
            thresholds: Thresholds {
                press: 0.22,
                release: 0.32,
                grab: 0.70,
                drop: 0.90,
            },
        }
    }
}

impl Config {
    pub const REACH: RangeInclusive<f32> = 0.08..=1.0;

    /// Lee el archivo. Si no existe, devuelve los valores por defecto.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        let config: Self = toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        config.validate()?;
        Ok(config)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        let text = toml::to_string(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
    }

    fn validate(&self) -> Result<(), String> {
        let t = &self.thresholds;
        let ordered = 0.0 < t.press
            && t.press < t.release
            && t.release < t.grab
            && t.grab < t.drop
            && t.drop.is_finite();
        if !ordered {
            return Err("los umbrales deben cumplir press < release < grab < drop".into());
        }
        if !Self::REACH.contains(&self.reach) {
            return Err(format!("reach debe estar en {:?}", Self::REACH));
        }
        if !(self.cutoff > 0.0 && self.cutoff.is_finite()) {
            return Err("cutoff debe ser mayor que cero".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_loads_the_same_values() {
        let path = std::env::temp_dir().join(format!("hand-gesture-{}.toml", std::process::id()));
        let config = Config {
            reach: 0.5,
            ..Config::default()
        };
        config.save(&path).unwrap();
        let loaded = Config::load(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(loaded, Ok(config));
    }

    #[test]
    fn rejects_thresholds_out_of_order() {
        let mut config = Config::default();
        config.thresholds.press = 0.8;
        assert!(config.validate().is_err());
    }
}
