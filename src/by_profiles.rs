use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::device::ByLightingProfile;

#[derive(Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub lighting: ByLightingProfile,
}

fn path() -> Result<PathBuf> {
    let root = env::var_os("XDG_CONFIG_HOME")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|dir| PathBuf::from(dir).join(".config")))
        .context("не удалось найти каталог настроек")?;
    Ok(root.join("mchose-hub/g75-pro-lighting-profiles.json"))
}

fn read(path: &Path) -> Result<Vec<Profile>> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).context("не удалось прочитать профили BY"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

pub fn load() -> Result<Vec<Profile>> {
    read(&path()?)
}

fn update(edit: impl FnOnce(&mut Vec<Profile>) -> Result<()>) -> Result<()> {
    let path = path()?;
    fs::create_dir_all(path.parent().context("нет каталога для профилей BY")?)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path.with_extension("lock"))?;
    lock.lock()?;
    let mut profiles = read(&path)?;
    edit(&mut profiles)?;
    let temp = path.with_extension("tmp");
    {
        let mut file = File::create(&temp)?;
        serde_json::to_writer(&mut file, &profiles)?;
        file.flush()?;
        file.sync_all()?;
    }
    fs::rename(temp, path)?;
    Ok(())
}

fn check_name(profiles: &[Profile], name: &str, current: Option<usize>) -> Result<()> {
    anyhow::ensure!(
        !name.is_empty() && name.chars().count() <= 48,
        "введите имя до 48 символов"
    );
    anyhow::ensure!(
        !profiles
            .iter()
            .enumerate()
            .any(|(index, profile)| Some(index) != current && profile.name == name),
        "профиль с таким именем уже существует"
    );
    Ok(())
}

pub fn save(name: String, lighting: ByLightingProfile) -> Result<()> {
    update(|profiles| {
        anyhow::ensure!(profiles.len() < 16, "доступно до 16 профилей подсветки");
        check_name(profiles, &name, None)?;
        profiles.push(Profile { name, lighting });
        Ok(())
    })
}

pub fn rename(index: usize, name: String) -> Result<()> {
    update(|profiles| {
        check_name(profiles, &name, Some(index))?;
        profiles.get_mut(index).context("профиль не найден")?.name = name;
        Ok(())
    })
}
