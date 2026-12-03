//! A `.kabe` package: the files of one wallpaper folder in one file. It is a zip file with
//! stored entries, so each zip program opens it, and kabe needs no code that compresses.

use std::path::{Path, PathBuf};

use kabe::manifest;
use kabe::settings::Values;
use kabe::wallpaper::Wallpaper;

/// The ending of the name of a package.
pub const ENDING: &str = "kabe";

/// The largest package that kabe reads, in bytes.
const LIMIT: u64 = 256 * 1024 * 1024;

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;

/// The zip version that an entry needs: 2.0, as for each plain file.
const VERSION: u16 = 20;

/// The names are UTF-8.
const FLAGS: u16 = 0x0800;

/// The date of each entry: 1 January 1980, so the same files give the same package.
const DATE: u16 = 0x0021;

/// The check sum of zip files: CRC-32 with the polynomial 0xEDB88320.
fn crc(bytes: &[u8]) -> u32 {
    let mut sum = !0u32;
    for byte in bytes {
        sum ^= u32::from(*byte);
        for _ in 0..8 {
            let low = sum & 1;
            sum = (sum >> 1) ^ (0xEDB8_8320 & low.wrapping_neg());
        }
    }
    !sum
}

/// Says if `name` is the name of a file in a wallpaper folder: one name, with no folder.
fn plain(name: &str) -> bool {
    let odd = |letter: char| matches!(letter, '/' | '\\' | ':') || letter.is_control();
    !name.is_empty() && name != "." && name != ".." && !name.contains(odd)
}

/// Packs files into the bytes of a zip file. Each file has its name and its bytes.
pub fn pack(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let small = |size: usize| u32::try_from(size).map_err(|_| "the package is too large");
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, bytes) in files {
        if !plain(name) {
            return Err(format!("`{name}` is no name for a file of a wallpaper"));
        }
        let (offset, size, sum) = (small(out.len())?, small(bytes.len())?, crc(bytes));
        let length = u16::try_from(name.len()).map_err(|_| "a file name is too long")?;
        // What the entry of the file and its line in the list of the package share.
        let mut shared = Vec::new();
        for field in [VERSION, FLAGS, 0, 0, DATE] {
            shared.extend(field.to_le_bytes());
        }
        for field in [sum, size, size] {
            shared.extend(field.to_le_bytes());
        }
        shared.extend(length.to_le_bytes());
        // No extra field.
        shared.extend(0u16.to_le_bytes());

        out.extend(LOCAL.to_le_bytes());
        out.extend(&shared);
        out.extend(name.as_bytes());
        out.extend(bytes);

        central.extend(CENTRAL.to_le_bytes());
        central.extend(VERSION.to_le_bytes());
        central.extend(&shared);
        // No comment, the first disk, no attributes.
        central.extend([0u8; 10]);
        central.extend(offset.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let count = u16::try_from(files.len()).map_err(|_| "the package has too many files")?;
    let (start, size) = (small(out.len())?, small(central.len())?);
    out.extend(central);
    out.extend(END.to_le_bytes());
    out.extend([0u8; 4]);
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend(size.to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    Ok(out)
}

/// A number of 16 or 32 bits at `at` of `bytes`, as a zip file has it.
fn number(bytes: &[u8], at: usize, width: usize) -> Result<usize, String> {
    let part = bytes
        .get(at..at + width)
        .ok_or("the package ends too early")?;
    Ok(part
        .iter()
        .rev()
        .fold(0, |sum, byte| (sum << 8) | usize::from(*byte)))
}

/// The files of a package: the name and the bytes of each one.
pub fn unpack(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let no_zip = "this file is no package of kabe";
    // The end record is the last thing of the file, before a comment at most.
    let tail = bytes.len().saturating_sub(22 + usize::from(u16::MAX));
    let end = (tail..=bytes.len().saturating_sub(22))
        .rev()
        .find(|at| number(bytes, *at, 4) == Ok(END as usize))
        .ok_or(no_zip)?;
    let count = number(bytes, end + 10, 2)?;
    let mut at = number(bytes, end + 16, 4)?;
    let mut files = Vec::new();
    for _ in 0..count {
        if number(bytes, at, 4)? != CENTRAL as usize {
            return Err(no_zip.to_string());
        }
        let (flags, method) = (number(bytes, at + 8, 2)?, number(bytes, at + 10, 2)?);
        let sum = number(bytes, at + 16, 4)?;
        let (packed, size) = (number(bytes, at + 20, 4)?, number(bytes, at + 24, 4)?);
        let lengths = [28, 30, 32].map(|field| number(bytes, at + field, 2));
        let [name_length, extra, comment] = lengths;
        let (name_length, local) = (name_length?, number(bytes, at + 42, 4)?);
        let name = bytes.get(at + 46..at + 46 + name_length);
        let name = name.and_then(|name| std::str::from_utf8(name).ok());
        let name = name.ok_or(no_zip)?;
        at += 46 + name_length + extra? + comment?;
        // A folder of another zip program is no file.
        if name.ends_with('/') && size == 0 {
            continue;
        }
        if !plain(name) {
            return Err(format!(
                "the package has a file `{name}`, and a wallpaper has no folders"
            ));
        }
        if method != 0 || packed != size || flags & 1 != 0 {
            return Err(format!(
                "`{name}` in the package is compressed. kabe reads a package that it wrote, or \
                 a zip file with stored entries"
            ));
        }
        if number(bytes, local, 4)? != LOCAL as usize {
            return Err(no_zip.to_string());
        }
        let start = local + 30 + number(bytes, local + 26, 2)? + number(bytes, local + 28, 2)?;
        let data = bytes.get(start..start + size).ok_or(no_zip)?;
        if crc(data) as usize != sum {
            return Err(format!("`{name}` in the package is damaged"));
        }
        files.push((name.to_string(), data.to_vec()));
    }
    Ok(files)
}

fn cannot(what: &str, path: &Path, error: &std::io::Error) -> String {
    format!("cannot {what} {}: {error}", path.display())
}

/// Writes the files of the wallpaper folder `folder` as the package `target`.
pub fn export(folder: &Path, target: &Path) -> Result<(), String> {
    let mut files = Vec::new();
    let listed = std::fs::read_dir(folder).map_err(|e| cannot("read", folder, &e))?;
    for file in listed {
        let file = file.map_err(|e| cannot("read", folder, &e))?.path();
        let name = file.file_name().and_then(|name| name.to_str());
        if let Some(name) = name.filter(|_| file.is_file()) {
            let bytes = std::fs::read(&file).map_err(|e| cannot("read", &file, &e))?;
            files.push((name.to_string(), bytes));
        }
    }
    // The same folder gives the same package on each system.
    files.sort();
    let bytes = pack(&files)?;
    std::fs::write(target, bytes).map_err(|e| cannot("write", target, &e))
}

/// Unpacks the package `package` as a new wallpaper of `user`, the wallpaper folder of the
/// user. The result is the folder of the wallpaper.
pub fn import(package: &Path, user: &Path) -> Result<PathBuf, String> {
    let size = package
        .metadata()
        .map_err(|e| cannot("read", package, &e))?;
    if size.len() > LIMIT {
        return Err(format!(
            "{} is too large for a wallpaper",
            package.display()
        ));
    }
    let bytes = std::fs::read(package).map_err(|e| cannot("read", package, &e))?;
    let files = unpack(&bytes)?;
    if !files.iter().any(|(name, _)| name == manifest::FILE) {
        return Err(format!(
            "{} has no {}, so it is no wallpaper",
            package.display(),
            manifest::FILE
        ));
    }
    let name = package.file_stem().and_then(|name| name.to_str());
    let name = name.filter(|name| plain(name)).unwrap_or("wallpaper");
    let mut target = user.join(name);
    let mut count = 1;
    while target.exists() {
        count += 1;
        target = user.join(format!("{name}-{count}"));
    }
    let written = || -> Result<(), String> {
        std::fs::create_dir_all(&target).map_err(|e| cannot("write", &target, &e))?;
        for (name, bytes) in &files {
            let file = target.join(name);
            std::fs::write(&file, bytes).map_err(|e| cannot("write", &file, &e))?;
        }
        // A package whose wallpaper kabe cannot draw does not stay in the library.
        Wallpaper::load(target.clone(), &Values::default()).map(drop)
    };
    if let Err(error) = written() {
        let _ = std::fs::remove_dir_all(&target);
        return Err(error);
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> Vec<(String, Vec<u8>)> {
        let shader = "fn main_image(p: vec2<f32>) -> vec4<f32> {\n    return vec4<f32>(0.0);\n}\n";
        vec![
            ("a.wgsl".to_string(), shader.as_bytes().to_vec()),
            ("empty.txt".to_string(), Vec::new()),
            (
                manifest::FILE.to_string(),
                b"name = \"Packed\"\nshader = \"a.wgsl\"\n".to_vec(),
            ),
        ]
    }

    #[test]
    fn the_check_sum_is_the_one_of_zip_files() {
        assert_eq!(crc(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc(b""), 0);
    }

    #[test]
    fn a_package_gives_back_its_files() {
        let packed = pack(&files()).unwrap();
        assert_eq!(packed[..4], [b'P', b'K', 3, 4]);
        assert_eq!(unpack(&packed), Ok(files()));
        // The same files give the same bytes.
        assert_eq!(pack(&files()).unwrap(), packed);
        assert_eq!(unpack(&pack(&[]).unwrap()), Ok(Vec::new()));
    }

    #[test]
    fn a_file_that_is_no_package_is_refused() {
        let packed = pack(&files()).unwrap();
        assert!(unpack(b"name = \"x\"").is_err());
        assert!(unpack(&packed[..packed.len() - 30]).is_err());
        // One changed byte of a file.
        let mut damaged = packed.clone();
        damaged[40] ^= 1;
        assert!(unpack(&damaged).unwrap_err().contains("damaged"));
        // The method of the first entry in the list says "deflate".
        let list = packed.len() - 22 - (46 * 3 + 6 + 9 + manifest::FILE.len());
        let mut compressed = packed.clone();
        compressed[list + 10] = 8;
        assert!(unpack(&compressed).unwrap_err().contains("compressed"));
        for name in ["../a.wgsl", "deep/a.wgsl", "C:a", "", ".."] {
            assert!(pack(&[(name.to_string(), Vec::new())]).is_err(), "{name}");
        }
    }

    #[test]
    fn a_wallpaper_folder_goes_through_a_package_into_the_library() {
        let root = std::env::temp_dir().join(format!("kabe-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (from, user) = (root.join("from"), root.join("user"));
        std::fs::create_dir_all(from.join("deep")).unwrap();
        for (name, bytes) in files() {
            std::fs::write(from.join(name), bytes).unwrap();
        }
        let package = root.join("Packed one.kabe");
        export(&from, &package).unwrap();
        let first = import(&package, &user);
        let second = import(&package, &user);
        let read = |folder: &Path| std::fs::read(folder.join("a.wgsl")).unwrap();
        let same = first.as_deref().map(read) == Ok(files()[0].1.clone());

        // A package with no manifest, and one whose shader kabe cannot read.
        let bare = root.join("bare.kabe");
        std::fs::write(&bare, pack(&files()[..2]).unwrap()).unwrap();
        let broken = root.join("broken.kabe");
        let mut wrong = files();
        wrong[0].1 = b"fn nope() {}".to_vec();
        std::fs::write(&broken, pack(&wrong).unwrap()).unwrap();
        let (bare, broken) = (import(&bare, &user), import(&broken, &user));
        let left = user.join("broken").exists();
        let _ = std::fs::remove_dir_all(&root);

        assert_eq!(first, Ok(user.join("Packed one")));
        assert_eq!(second, Ok(user.join("Packed one-2")));
        assert!(same);
        assert!(bare.unwrap_err().contains("no wallpaper"));
        assert!(broken.is_err() && !left);
    }
}
