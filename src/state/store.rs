//! Where Kanso's files live, and how they are read and written.

use std::fs::{self, File, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::{BrowserState, WorkspaceId};

#[derive(Clone, Debug)]
pub struct Paths {
    root: PathBuf,
}

impl Paths {
    /// The user's config folder, or `KANSO_HOME` for a portable setup.
    pub fn discover() -> io::Result<Self> {
        let root = match std::env::var_os("KANSO_HOME") {
            Some(home) => PathBuf::from(home),
            None => directories::ProjectDirs::from("", "", "Kanso")
                .ok_or_else(|| io::Error::other("no home folder found"))?
                .config_local_dir()
                .to_owned(),
        };
        Self::at(root)
    }

    pub fn at(root: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    fn state_file(&self) -> PathBuf {
        self.root.join("state.json")
    }

    /// Cookies, local storage and HSTS of one workspace. Servo gets this
    /// folder as its `config_dir`, so no other workspace can read it.
    pub fn profile(&self, id: WorkspaceId) -> PathBuf {
        self.root.join("profiles").join(id.to_string())
    }

    /// Filter lists, the same for every workspace.
    pub fn filters(&self) -> PathBuf {
        self.root.join("filters")
    }

    pub fn delete_profile(&self, id: WorkspaceId) -> io::Result<()> {
        match fs::remove_dir_all(self.profile(id)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}

/// Only one Kanso may use a config folder at a time. The lock ends with the
/// process, even after a crash.
pub struct ProfileLock {
    _file: File,
}

impl ProfileLock {
    /// Waits up to `patience`, which covers the switch between two workspaces.
    pub fn acquire(paths: &Paths, patience: Duration) -> io::Result<Option<Self>> {
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(paths.root.join("kanso.lock"))?;
        let deadline = Instant::now() + patience;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Some(Self { _file: file })),
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(15));
                }
                Err(TryLockError::WouldBlock) => return Ok(None),
                Err(TryLockError::Error(e)) => return Err(e),
            }
        }
    }
}

/// A file that cannot be understood is set aside, never overwritten.
pub fn load(paths: &Paths) -> io::Result<BrowserState> {
    let file = paths.state_file();
    let bytes = match fs::read(&file) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(BrowserState::default()),
        Err(e) => return Err(e),
    };
    match serde_json::from_slice::<BrowserState>(&bytes) {
        Ok(mut state) => {
            state.repair();
            Ok(state)
        }
        Err(e) => {
            let aside = free_name(&paths.root);
            log::error!(
                "{} is damaged ({e}), kept as {}",
                file.display(),
                aside.display()
            );
            fs::rename(&file, aside)?;
            Ok(BrowserState::default())
        }
    }
}

fn free_name(root: &Path) -> PathBuf {
    (1..)
        .map(|n| root.join(format!("state.damaged-{n}.json")))
        .find(|p| !p.exists())
        .expect("there is always a free number")
}

/// Writes next to the old file first, so a crash cannot leave half a file.
pub fn save(paths: &Paths, state: &BrowserState) -> io::Result<()> {
    let temporary = paths.root.join("state.json.new");
    let mut file = File::create(&temporary)?;
    file.write_all(&serde_json::to_vec_pretty(state)?)?;
    file.sync_all()?;
    drop(file);
    fs::rename(temporary, paths.state_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use url::Url;

    fn temp() -> (tempfile::TempDir, Paths) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().join("kanso")).unwrap();
        (dir, paths)
    }

    #[test]
    fn state_survives_a_round_trip() {
        let (_dir, paths) = temp();
        assert_eq!(load(&paths).unwrap(), BrowserState::default());

        let mut state = BrowserState::default();
        let a = state.open_tab(Url::parse("https://a.test/x?y=1").unwrap(), true);
        state.open_tab(Url::parse("https://b.test").unwrap(), true);
        state.active_mut().open_split(a);
        state.add_workspace("Research");
        state.prefs.compact = true;
        save(&paths, &state).unwrap();
        save(&paths, &state).unwrap();
        assert_eq!(load(&paths).unwrap(), state);
    }

    #[test]
    fn a_damaged_file_is_kept_aside() {
        let (_dir, paths) = temp();
        for n in 1..=2 {
            fs::write(paths.state_file(), format!("{{ broken {n}")).unwrap();
            assert_eq!(load(&paths).unwrap(), BrowserState::default());
            let kept = paths.root.join(format!("state.damaged-{n}.json"));
            assert_eq!(fs::read_to_string(kept).unwrap(), format!("{{ broken {n}"));
        }
    }

    #[test]
    fn older_files_without_newer_fields_load() {
        let (_dir, paths) = temp();
        let old =
            r#"{"next_id":2,"active":1,"workspaces":[{"id":1,"name":"Old","accent":"plum"}]}"#;
        fs::write(paths.state_file(), old).unwrap();
        let state = load(&paths).unwrap();
        assert_eq!(state.active().name, "Old");
        assert!(state.prefs.sidebar_open);
    }

    #[test]
    fn the_lock_is_exclusive_and_released() {
        let (_dir, paths) = temp();
        let held = ProfileLock::acquire(&paths, Duration::ZERO).unwrap();
        assert!(held.is_some());
        assert!(
            ProfileLock::acquire(&paths, Duration::ZERO)
                .unwrap()
                .is_none()
        );
        drop(held);
        assert!(
            ProfileLock::acquire(&paths, Duration::ZERO)
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn profiles_are_separate_folders() {
        let (_dir, paths) = temp();
        let (a, b) = (WorkspaceId(1), WorkspaceId(12));
        fs::create_dir_all(paths.profile(a)).unwrap();
        fs::create_dir_all(paths.profile(b)).unwrap();
        paths.delete_profile(a).unwrap();
        paths.delete_profile(a).unwrap();
        assert!(!paths.profile(a).exists());
        assert!(paths.profile(b).exists());
    }
}
