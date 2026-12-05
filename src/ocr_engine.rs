use reader_core::Result;
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    pub executable: Option<PathBuf>,
    pub data: Option<PathBuf>,
}
pub struct Installed {
    pub path: PathBuf,
    pub english: bool,
    pub german: bool,
}
impl Installed {
    pub fn supports(&self, language: &str) -> bool {
        match language {
            "eng" => self.english,
            "deu" => self.german,
            "eng+deu" => self.english && self.german,
            _ => false,
        }
    }
}
impl Config {
    fn path(&self) -> Result<PathBuf> {
        if let Some(path) = &self.executable {
            return if path.is_absolute() && path.is_file() {
                Ok(path.clone())
            } else {
                Err(format!("Tesseract was not found at {}.", path.display()))
            };
        }
        let name = if cfg!(windows) {
            "tesseract.exe"
        } else {
            "tesseract"
        };
        let path = std::env::var_os("PATH").unwrap_or_default();
        let dirs = std::env::split_paths(&path).filter(|p| p.is_absolute());
        #[cfg(windows)]
        let defaults = std::env::var_os("ProgramFiles")
            .into_iter()
            .map(|p| PathBuf::from(p).join("Tesseract-OCR"));
        #[cfg(target_os = "macos")]
        let defaults = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from);
        #[cfg(not(any(windows, target_os = "macos")))]
        let defaults = ["/usr/bin", "/usr/local/bin"].map(PathBuf::from);
        dirs.chain(defaults)
            .map(|p| p.join(name))
            .find(|p| p.is_file())
            .ok_or_else(|| "Install Tesseract or choose its executable in OCR setup.".into())
    }

    fn command(path: &Path) -> Command {
        #[allow(unused_mut)]
        let mut cmd = Command::new(path);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        cmd
    }
    fn data_arg(&self, cmd: &mut Command) {
        if let Some(data) = &self.data {
            cmd.arg("--tessdata-dir").arg(data);
        }
    }
    pub fn recognize(&self, image: &Path) -> Result<Command> {
        let mut cmd = Self::command(&self.path()?);
        cmd.arg(image).arg("stdout");
        self.data_arg(&mut cmd);
        Ok(cmd)
    }
    pub fn inspect(&self) -> Result<Installed> {
        let path = self.path()?;
        let mut cmd = Self::command(&path);
        cmd.arg("--list-langs");
        self.data_arg(&mut cmd);
        let output = cmd
            .output()
            .map_err(|e| format!("Could not start {}: {e}", path.display()))?;
        if !output.status.success() {
            return Err(format!(
                "Could not list Tesseract languages at {}. {}",
                path.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        // Some Tesseract versions report installed languages on stderr.
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let has = |code: &str| {
            stdout
                .lines()
                .chain(stderr.lines())
                .any(|line| line.trim() == code)
        };
        Ok(Installed {
            english: has("eng"),
            german: has("deu"),
            path,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_selected_executable_reports_its_path() {
        let dir = tempfile::tempdir().unwrap();
        let config = Config {
            executable: Some(dir.path().join("offline OCR")),
            data: None,
        };
        assert!(config.path().unwrap_err().contains("offline OCR"));
    }
    #[test]
    #[ignore = "requires local Tesseract with English and German data"]
    fn detects_missing_language_before_running_ocr() {
        let detection = Config::default().inspect().unwrap();
        assert!(detection.supports("eng+deu"));
        let dir = tempfile::tempdir().unwrap();
        let config = Config {
            executable: Some(detection.path),
            data: Some(dir.path().into()),
        };
        let detected = config.inspect().unwrap();
        assert!(!detected.supports("eng") && !detected.supports("deu"));
    }
}
