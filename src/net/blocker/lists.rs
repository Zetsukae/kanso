//! Which filter lists Kanso uses, how it gets them, and where they are kept.
//!
//! They are downloaded only when the user asks. Each list is kept as it came;
//! next to them, the prepared form that makes the next start fast.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use adblock::Engine;
use ureq::tls::{RootCerts, TlsConfig};

use super::{Blocker, prepare::prepare};

struct Source {
    name: &'static str,
    file: &'static str,
    url: &'static str,
}

const SOURCES: [Source; 7] = [
    Source {
        name: "EasyList",
        file: "easylist.txt",
        url: "https://easylist.to/easylist/easylist.txt",
    },
    Source {
        name: "EasyPrivacy",
        file: "easyprivacy.txt",
        url: "https://easylist.to/easylist/easyprivacy.txt",
    },
    Source {
        name: "uBlock filters",
        file: "ublock-filters.txt",
        url: "https://ublockorigin.github.io/uAssets/filters/filters.min.txt",
    },
    Source {
        name: "uBlock privacy",
        file: "ublock-privacy.txt",
        url: "https://ublockorigin.github.io/uAssets/filters/privacy.min.txt",
    },
    Source {
        name: "uBlock badware",
        file: "ublock-badware.txt",
        url: "https://ublockorigin.github.io/uAssets/filters/badware.min.txt",
    },
    Source {
        name: "uBlock quick fixes",
        file: "ublock-quick-fixes.txt",
        url: "https://ublockorigin.github.io/uAssets/filters/quick-fixes.min.txt",
    },
    Source {
        name: "uBlock unbreak",
        file: "ublock-unbreak.txt",
        url: "https://ublockorigin.github.io/uAssets/filters/unbreak.min.txt",
    },
];

/// The largest list is under 3 MB.
const MAX_SIZE: u64 = 20 * 1024 * 1024;
const PATIENCE: Duration = Duration::from_secs(60);

const PREPARED: &str = "prepared.bin";
/// Change the number whenever `prepare` does something else with the lists.
const MAGIC: &[u8; 16] = b"kanso-filters-1\n";

/// The folder with the lists.
#[derive(Clone, Debug)]
pub struct Lists {
    folder: PathBuf,
}

/// What came of an update.
#[derive(Debug)]
pub struct Update {
    /// `None` if there is still not a single list.
    pub blocker: Option<Blocker>,
    /// These kept their older copy, if there was one.
    pub failed: Vec<&'static str>,
}

impl Lists {
    pub fn at(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// The lists as they were last time, without any connection.
    pub fn load(&self) -> Option<Blocker> {
        match fs::read(self.folder.join(PREPARED)) {
            Ok(bytes) => match unpack(&bytes) {
                Some(blocker) => return Some(blocker),
                None => log::warn!("the prepared filter lists are unusable, making them again"),
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => log::warn!("the prepared filter lists cannot be read: {e}"),
        }
        self.prepare_again()
    }

    /// When the list that was not updated for longest came in.
    pub fn updated(&self) -> Option<SystemTime> {
        SOURCES
            .iter()
            .filter_map(|s| fs::metadata(self.folder.join(s.file)).ok()?.modified().ok())
            .min()
    }

    /// Downloads every list, and waits for it: call it on a thread.
    pub fn update(&self) -> Update {
        let agent = agent();
        let results = std::thread::scope(|scope| {
            let downloads = SOURCES.each_ref().map(|source| {
                let agent = &agent;
                scope.spawn(move || {
                    let text = download(agent, source.url)?;
                    write(&self.folder, source.file, text.as_bytes())?;
                    Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
                })
            });
            downloads.map(|thread| {
                thread
                    .join()
                    .unwrap_or_else(|_| Err("the download crashed".into()))
            })
        });
        let mut failed = Vec::new();
        for (source, result) in SOURCES.iter().zip(results) {
            if let Err(e) = result {
                log::warn!("{} was not updated: {e}", source.name);
                failed.push(source.name);
            }
        }
        let blocker = if failed.len() == SOURCES.len() {
            self.load()
        } else {
            self.prepare_again()
        };
        Update { blocker, failed }
    }

    fn prepare_again(&self) -> Option<Blocker> {
        let texts: Vec<String> = SOURCES
            .iter()
            .filter_map(|s| fs::read_to_string(self.folder.join(s.file)).ok())
            .collect();
        if texts.is_empty() {
            return None;
        }
        let blocker = prepare(texts);
        if let Err(e) = write(&self.folder, PREPARED, &pack(&blocker)) {
            log::warn!("the prepared filter lists could not be saved: {e}");
        }
        Some(blocker)
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(PATIENCE))
        .user_agent("Kanso")
        // Trust what the system trusts, as pages do.
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
}

fn download(
    agent: &ureq::Agent,
    url: &str,
) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    let mut answer = agent.get(url).call()?;
    let text = answer
        .body_mut()
        .with_config()
        .limit(MAX_SIZE)
        .read_to_string()?;
    if is_filter_list(&text) {
        Ok(text)
    } else {
        Err("the answer is not a filter list".into())
    }
}

/// A sign-in page of a public network must not replace a list.
fn is_filter_list(text: &str) -> bool {
    let start = text.trim_start_matches('\u{feff}').trim_start();
    (start.starts_with('!') || start.starts_with("[Adblock")) && text.lines().count() > 20
}

/// Writes next to the old file first, so a crash cannot leave half a file.
fn write(folder: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let temporary = folder.join(format!("{name}.new"));
    fs::write(&temporary, bytes)?;
    fs::rename(temporary, folder.join(name))
}

/// Magic, length of the generic selectors, the selectors, the engine.
fn pack(blocker: &Blocker) -> Vec<u8> {
    let length = (blocker.generic.len() as u64).to_le_bytes();
    [
        MAGIC,
        &length[..],
        blocker.generic.as_bytes(),
        &blocker.engine.serialize(),
    ]
    .concat()
}

fn unpack(bytes: &[u8]) -> Option<Blocker> {
    let rest = bytes.strip_prefix(MAGIC)?;
    let (length, rest) = rest.split_first_chunk::<8>()?;
    let length = usize::try_from(u64::from_le_bytes(*length)).ok()?;
    let (generic, engine) = rest.split_at_checked(length)?;
    let generic = std::str::from_utf8(generic).ok()?.to_owned();
    let mut blocker = Blocker {
        engine: Engine::default(),
        generic,
    };
    // It has a checksum, and refuses the files of other versions.
    blocker.engine.deserialize(engine).ok()?;
    Some(blocker)
}

#[cfg(test)]
mod tests {
    use super::*;
    use url::Url;

    fn works(blocker: &Blocker) -> bool {
        let page = Url::parse("https://news.test").unwrap();
        let ad = Url::parse("https://ads.test/a.js").unwrap();
        blocker.blocks(&ad, &page, "script", "GET")
            && blocker.generic_sheet() == ".ad{display:none!important}\n"
    }

    #[test]
    fn nothing_there_means_no_blocker() {
        let dir = tempfile::tempdir().unwrap();
        let lists = Lists::at(dir.path().join("filters"));
        assert!(lists.load().is_none());
        assert_eq!(lists.updated(), None);
        assert!(!dir.path().join("filters").exists());
    }

    #[test]
    fn lists_are_prepared_once_and_again_when_that_file_is_damaged() {
        let dir = tempfile::tempdir().unwrap();
        let lists = Lists::at(dir.path().to_owned());
        fs::write(dir.path().join("easylist.txt"), "||ads.test^\n##.ad\n").unwrap();
        assert!(works(&lists.load().unwrap()));
        assert!(lists.updated().is_some());

        // Without the text, only the prepared file can answer.
        let prepared = dir.path().join(PREPARED);
        let text = fs::read(dir.path().join("easylist.txt")).unwrap();
        fs::remove_file(dir.path().join("easylist.txt")).unwrap();
        assert!(works(&lists.load().unwrap()));

        fs::write(dir.path().join("easylist.txt"), text).unwrap();
        let good = fs::read(&prepared).unwrap();
        for damaged in [
            &b""[..],
            b"kanso-filters-0\n",
            &good[..20],
            &good[..good.len() - 9],
        ] {
            fs::write(&prepared, damaged).unwrap();
            assert!(works(&lists.load().unwrap()));
            assert_eq!(fs::read(&prepared).unwrap().len(), good.len());
        }
    }

    #[test]
    fn only_filter_lists_are_accepted() {
        let rules = "||ads.test^\n".repeat(30);
        assert!(is_filter_list(&format!("[Adblock Plus 2.0]\n{rules}")));
        assert!(is_filter_list(&format!("\u{feff}! Title: x\n{rules}")));
        assert!(!is_filter_list(&format!("<!doctype html>\n{rules}")));
        assert!(!is_filter_list("! Title: cut off"));
        assert!(!is_filter_list(""));
    }
}
