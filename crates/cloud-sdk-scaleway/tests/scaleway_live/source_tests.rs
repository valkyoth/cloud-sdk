//! Synthetic input only. No test calls load(), consults HOME or opens an existing user file.

use super::*;
use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt, symlink};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

const SAMPLE: &str = "11111111-1111-4111-8111-111111111111";
const FIXTURE: &str = "could not stage or clean up private fixture";

fn access() -> String {
    format!("SCW{}", "A".repeat(17))
}

fn sample() -> String {
    format!("{}\n{SAMPLE}\n", access())
}

fn validate(bytes: &[u8], expected: usize) -> Check<XAuthToken> {
    let mut scratch = [0x55; BUFFER];
    let result = read_bounded(&mut &*bytes, expected, &mut scratch);
    assert!(scratch.iter().all(|v| *v == 0));
    result?.into_token()
}

#[test]
fn exact_two_lines_and_redacted_token() -> Check {
    for sep in ["\n", "\r\n"] {
        for end in ["", sep] {
            let text = format!("{}{sep}{SAMPLE}{end}", access());
            let token = validate(text.as_bytes(), text.len())?;
            let printed = format!("{token:?}");
            assert!(!printed.contains(SAMPLE));
            assert!(!printed.contains(&access()));
        }
    }
    Ok(())
}

#[test]
fn catalog_tokens_are_independently_protected() -> Check {
    let mut bytes = sample().into_bytes();
    let mut scratch = [0x55; BUFFER];
    let key = read_bounded(&mut bytes.as_slice(), bytes.len(), &mut scratch)?;
    bytes.fill(0);
    assert!(scratch.iter().all(|v| *v == 0));
    for token in [key.for_client()?, key.for_client()?, key.into_token()?] {
        assert_eq!(format!("{token:?}"), "XAuthToken([redacted])");
    }
    Ok(())
}

#[test]
fn malformed_input_is_cleared_even_on_failure() -> Check {
    let key = access();
    for invalid in [
        String::new(),
        key.clone(),
        format!("{SAMPLE}\n{key}"),
        format!("{}\n{SAMPLE}", key.to_lowercase()),
        format!("{}\n{SAMPLE}", key.replace("SCW", "KEY")),
        format!("{key} \n{SAMPLE}"),
        format!("{key}\n {SAMPLE}"),
        format!("{key}\n{SAMPLE} "),
        format!("\u{feff}{key}\n{SAMPLE}"),
        format!("{key}\r{SAMPLE}"),
        format!("{key}\n{SAMPLE}\r\n"),
        format!("{key}\r\n{SAMPLE}\n"),
        format!("{key}\n{SAMPLE}\n\n"),
        format!("{key}\n{SAMPLE}\nX"),
        format!("{key}\n{SAMPLE}\0"),
        format!("{key}\n00000000-0000-0000-0000-000000000000"),
        format!("{key}\nAAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAAA"),
        format!("{key}\n{}", "1".repeat(36)),
        format!("{key}\n{}", "1".repeat(35)),
        format!("{key}\n{SAMPLE}\n{}", "a".repeat(200)),
    ] {
        assert!(matches!(
            validate(invalid.as_bytes(), invalid.len()),
            Err(INVALID)
        ));
    }
    let mut invalid = sample().into_bytes();
    *invalid.get_mut(22).ok_or("short fixture")? = 0xff;
    assert!(matches!(validate(&invalid, invalid.len()), Err(INVALID)));
    assert!(matches!(validate(sample().as_bytes(), 59), Err(INVALID)));
    assert!(matches!(validate(sample().as_bytes(), 57), Err(INVALID)));
    Ok(())
}

struct Short<'a>(&'a [u8], bool);
impl Read for Short<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.1 && self.0.len() < 12 {
            return Err(io::Error::other("simulated failure"));
        }
        let first = buf
            .first_mut()
            .ok_or_else(|| io::Error::other("past cap"))?;
        self.0.read(std::slice::from_mut(first))
    }
}

#[test]
fn partial_reads_and_overflow_have_a_finite_budget() {
    let mut scratch = [0x55; BUFFER];
    let valid = sample();
    for fail in [true, false] {
        let mut reader = Short(valid.as_bytes(), fail);
        assert_eq!(
            read_bounded(&mut reader, valid.len(), &mut scratch).is_err(),
            fail
        );
        assert!(scratch.iter().all(|v| *v == 0));
    }
    let mut oversized = io::repeat(0x55).take(1000);
    assert!(matches!(
        read_bounded(&mut oversized, 60, &mut scratch),
        Err(INVALID)
    ));
    assert_eq!(oversized.limit(), 939);
    assert!(scratch.iter().all(|v| *v == 0));
}

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Check<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("scw-test-{}-{id}", std::process::id());
        let binary = std::env::current_exe().map_err(|_| FIXTURE)?;
        let path = binary.parent().ok_or(FIXTURE)?.join(name);
        mkdir(&path)?;
        let temp = Self(path);
        mkdir(&temp.home())?;
        Ok(temp)
    }

    fn home(&self) -> PathBuf {
        self.0.join("fake-home")
    }

    fn file(&self) -> PathBuf {
        self.home().join(NAME)
    }

    fn create(&self, bytes: &[u8]) -> Check {
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(self.file())
            .map_err(|_| FIXTURE)?;
        file.write_all(bytes).map_err(|_| FIXTURE)?;
        mode(&self.file(), 0o600)
    }

    fn directory(&self) -> Check<File> {
        let root = File::open(&self.0).map_err(|_| FIXTURE)?;
        descend(root, Path::new("fake-home"), geteuid().as_raw())
    }

    fn read(&self) -> Check<Key> {
        read_file(&self.directory()?, geteuid().as_raw())
    }

    fn cleanup(mut self) -> Check {
        fs::remove_dir_all(&self.0).map_err(|_| FIXTURE)?;
        self.0.clear();
        Ok(())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

fn mode(path: &Path, mode: u32) -> Check {
    fs::set_permissions(path, Permissions::from_mode(mode)).map_err(|_| FIXTURE)
}

fn mkdir(path: &Path) -> Check {
    DirBuilder::new()
        .mode(0o700)
        .create(path)
        .map_err(|_| FIXTURE)?;
    mode(path, 0o700)
}

#[test]
fn owner_modes_links_and_directory_policy() -> Check {
    assert_eq!(operator(0, 0, 0, 0), Err(INVALID));
    assert_eq!(operator(1000, 1001, 1000, 1000), Err(INVALID));
    assert_eq!(operator(1000, 1000, 1000, 1001), Err(INVALID));
    assert_eq!(operator(1000, 1000, 1000, 1000), Ok(1000));
    let temp = Fixture::new()?;
    assert!(temp.read().is_err());
    temp.create(sample().as_bytes())?;
    for allowed in [0o400, 0o600] {
        mode(&temp.file(), allowed)?;
        assert!(temp.read().is_ok());
    }
    for denied in [0o000, 0o200, 0o640, 0o644, 0o666, 0o700, 0o4600] {
        mode(&temp.file(), denied)?;
        assert!(temp.read().is_err());
    }
    mode(&temp.file(), 0o600)?;
    let dir = temp.directory()?;
    let other = geteuid().as_raw() ^ 1;
    assert!(private_home(&dir, other).is_err());
    assert!(at_name(&dir, other).is_err());
    mode(&temp.home(), 0o710)?;
    assert!(temp.read().is_ok());
    mode(&temp.file(), 0o640)?;
    assert!(temp.read().is_err());
    mode(&temp.file(), 0o600)?;
    for denied in [0o711, 0o701, 0o720, 0o730, 0o750, 0o770, 0o755, 0o1710] {
        mode(&temp.home(), denied)?;
        assert!(temp.read().is_err());
    }
    mode(&temp.home(), 0o700)?;
    mode(&temp.0, 0o720)?;
    assert!(temp.read().is_err());
    mode(&temp.0, 0o700)?;
    let alias = temp.0.join("alias");
    fs::hard_link(temp.file(), &alias).map_err(|_| FIXTURE)?;
    assert!(temp.read().is_err());
    fs::remove_file(&alias).map_err(|_| FIXTURE)?;
    let before = at_name(&dir, geteuid().as_raw())?;
    fs::rename(temp.file(), &alias).map_err(|_| FIXTURE)?;
    temp.create(sample().as_bytes())?;
    let after = at_name(&dir, geteuid().as_raw())?;
    assert!(same(&before, &after).is_err());
    temp.cleanup()
}

#[test]
fn symlink_special_and_bad_length_rejected_before_read() -> Check {
    let temp = Fixture::new()?;
    let name = temp.file();
    #[cfg(target_os = "linux")]
    {
        rustix::fs::mkfifoat(temp.directory()?, NAME, Mode::RUSR | Mode::WUSR)
            .map_err(|_| FIXTURE)?;
        assert!(temp.read().is_err());
        fs::remove_file(&name).map_err(|_| FIXTURE)?;
    }
    mkdir(&name)?;
    assert!(temp.read().is_err());
    fs::remove_dir(&name).map_err(|_| FIXTURE)?;
    for size in [0, 56, 61, 1024] {
        temp.create(&vec![0; size])?;
        assert!(temp.read().is_err());
        fs::remove_file(&name).map_err(|_| FIXTURE)?;
    }
    temp.create(sample().as_bytes())?;
    let alias = temp.0.join("elsewhere");
    fs::rename(&name, &alias).map_err(|_| FIXTURE)?;
    symlink(&alias, &name).map_err(|_| FIXTURE)?;
    assert!(temp.read().is_err());
    let nested = temp.0.join("actual-directory");
    fs::rename(temp.home(), &nested).map_err(|_| FIXTURE)?;
    symlink(&nested, temp.home()).map_err(|_| FIXTURE)?;
    assert!(temp.directory().is_err());
    temp.cleanup()
}
