//! Finding another of our programs that is installed: Back to Resin runs `resin --remote`. On Linux that is `resin` on the path. On
//! Windows Resin's installer puts it in its own folder, not on the path, so it is looked for where it would be: beside qsketch.exe
//! (two zips unpacked together), in the folder its uninstall entry names (wherever it was installed), and in Program Files.

use std::ffi::OsString;

/// The program that is Resin: `$QSKETCH_RESIN`, else the installed `resin.exe` on Windows, else `resin` from the path.
pub fn resin() -> OsString {
    if let Some(p) = std::env::var_os("QSKETCH_RESIN").filter(|p| !p.is_empty()) {
        return p;
    }
    #[cfg(windows)]
    if let Some(found) = windows::find("Resin", "resin.exe") {
        return found.into_os_string();
    }
    "resin".into()
}

#[cfg(windows)]
mod windows {
    use std::path::PathBuf;
    use std::ptr::null_mut;

    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};

    /// The program `exe` of the app the installer named `app` (the key it wrote in Add/Remove Programs), if it is there.
    pub fn find(app: &str, exe: &str) -> Option<PathBuf> {
        let beside = std::env::current_exe().ok().and_then(|me| me.parent().map(|d| d.join(exe)));
        let registered = install_location(app).map(|d| d.join(exe));
        let env = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        let standard = ["ProgramFiles", "LOCALAPPDATA"]
            .iter()
            .filter_map(|v| env(v))
            .flat_map(|d| [d.join(app).join(exe), d.join("Programs").join(app).join(exe)]);
        beside.into_iter().chain(registered).chain(standard).find(|p| p.is_file())
    }

    /// The folder an NSIS installer recorded for `app`: `InstallLocation` of its uninstall entry.
    fn install_location(app: &str) -> Option<PathBuf> {
        let key = format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{app}");
        registry_string(&key, "InstallLocation").filter(|s| !s.is_empty()).map(PathBuf::from)
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    /// A text value of a key of HKEY_LOCAL_MACHINE.
    pub(super) fn registry_string(key: &str, value: &str) -> Option<String> {
        let (key, value) = (wide(key), wide(value));
        let mut bytes = 0u32;
        // SAFETY: both names end in a zero; the first call only asks how many bytes the text takes, the second is given a buffer of that size
        unsafe {
            let size = RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                null_mut(),
                &mut bytes,
            );
            if size != 0 || bytes < 2 {
                return None;
            }
            let mut text = vec![0u16; (bytes as usize).div_ceil(2)];
            bytes = (text.len() * 2) as u32;
            let read = RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                text.as_mut_ptr().cast(),
                &mut bytes,
            );
            if read != 0 {
                return None;
            }
            let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
            Some(String::from_utf16_lossy(&text[..end]))
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_value_that_is_not_there_is_none() {
            assert_eq!(registry_string(r"Software\qsketch-test-no-such-key", "InstallLocation"), None);
            assert_eq!(install_location("qsketch-test-no-such-app"), None);
        }

        /// Needs Resin installed by its installer (its uninstall entry): run by hand there, `cargo test installed -- --ignored`.
        #[test]
        #[ignore]
        fn finds_an_installed_resin() {
            let found = find("Resin", "resin.exe").expect("no resin.exe found");
            assert!(found.is_file(), "{}", found.display());
        }

        #[test]
        fn windows_own_text_value_reads() {
            // a key every Windows has (and Wine makes)
            let root =
                registry_string(r"Software\Microsoft\Windows NT\CurrentVersion", "SystemRoot").expect("SystemRoot");
            assert!(root.to_ascii_lowercase().ends_with("windows"), "{root}");
        }
    }
}
