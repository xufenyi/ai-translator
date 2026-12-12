use std::io;

#[cfg(target_os = "windows")]
mod platform {
    use std::{io, os::windows::ffi::OsStrExt};

    use windows::{
        Win32::{
            Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR},
            System::Registry::{
                HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
                RegSetKeyValueW,
            },
        },
        core::{PCWSTR, w},
    };

    const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    const NAME: PCWSTR = w!("AITranslator");

    pub(super) fn enabled() -> io::Result<bool> {
        let mut length = 0;
        // Query only the metadata of this application's value under the current user.
        let code = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                RRF_RT_REG_SZ,
                None,
                None,
                Some(&mut length),
            )
        };
        match code {
            ERROR_FILE_NOT_FOUND => Ok(false),
            ERROR_SUCCESS => Ok(true),
            error => Err(as_io(error)),
        }
    }

    pub(super) fn set(active: bool) -> io::Result<()> {
        let code = if active {
            let executable = std::env::current_exe()?;
            let command: Vec<u16> = [b'"' as u16]
                .into_iter()
                .chain(executable.as_os_str().encode_wide())
                .chain([b'"' as u16, 0])
                .collect();
            // The NUL-terminated value remains alive for the duration of the call.
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    RUN,
                    NAME,
                    REG_SZ.0,
                    Some(command.as_ptr().cast()),
                    (command.len() * size_of::<u16>()) as u32,
                )
            }
        } else {
            // Delete only this application's startup value.
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) }
        };
        match code {
            ERROR_SUCCESS => Ok(()),
            ERROR_FILE_NOT_FOUND if !active => Ok(()),
            error => Err(as_io(error)),
        }
    }

    fn as_io(error: WIN32_ERROR) -> io::Error {
        io::Error::from_raw_os_error(error.0 as i32)
    }
}

#[cfg(unix)]
mod platform {
    use std::{
        env, fs, io,
        path::{Path, PathBuf},
    };

    use crate::storage;

    const APP_ID: &str = "io.aitranslator.desktop";

    pub(super) fn enabled() -> io::Result<bool> {
        path()?.try_exists()
    }

    pub(super) fn set(active: bool) -> io::Result<()> {
        let path = path()?;
        if active {
            let executable = env::current_exe()?;
            storage::write_atomic(&path, entry(&executable)?.as_bytes())
        } else {
            match fs::remove_file(path) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                result => result,
            }
        }
    }

    fn home() -> io::Result<PathBuf> {
        env::var_os("HOME")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "找不到用户主目录"))
    }

    #[cfg(target_os = "linux")]
    fn path() -> io::Result<PathBuf> {
        let config = match env::var_os("XDG_CONFIG_HOME").map(PathBuf::from) {
            Some(config) if config.is_absolute() => config,
            _ => home()?.join(".config"),
        };
        Ok(config.join("autostart").join(format!("{APP_ID}.desktop")))
    }

    #[cfg(target_os = "macos")]
    fn path() -> io::Result<PathBuf> {
        Ok(home()?
            .join("Library/LaunchAgents")
            .join(format!("{APP_ID}.plist")))
    }

    fn path_text(executable: &Path) -> io::Result<&str> {
        executable
            .to_str()
            .filter(|path| !path.chars().any(char::is_control))
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "程序路径包含无效字符"))
    }

    #[cfg(target_os = "linux")]
    fn entry(executable: &Path) -> io::Result<String> {
        let mut command = String::new();
        for character in path_text(executable)?.chars() {
            // Desktop Entry string escaping is applied before Exec quoting.
            match character {
                '\\' => command.push_str("\\\\\\\\"),
                '"' | '$' | '`' => {
                    command.push_str("\\\\");
                    command.push(character);
                }
                '%' => command.push_str("%%"),
                _ => command.push(character),
            }
        }
        Ok(format!(
            "[Desktop Entry]\nType=Application\nName=AI 翻译器\nExec=\"{command}\"\nTerminal=false\n"
        ))
    }

    #[cfg(target_os = "macos")]
    fn entry(executable: &Path) -> io::Result<String> {
        let command = path_text(executable)?
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        Ok(format!(
            concat!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
                "<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n",
                "<plist version=\"1.0\"><dict>\n",
                "<key>Label</key><string>{}</string>\n",
                "<key>ProgramArguments</key><array><string>{}</string></array>\n",
                "<key>RunAtLoad</key><true/>\n",
                "</dict></plist>\n"
            ),
            APP_ID, command
        ))
    }

    #[cfg(all(test, target_os = "linux"))]
    #[test]
    fn quotes_exec_path() {
        let path = Path::new("/path with spaces/100%/$translator");
        assert!(
            entry(path)
                .unwrap()
                .contains("Exec=\"/path with spaces/100%%/\\\\$translator\"")
        );
    }
}

pub fn enabled() -> io::Result<bool> {
    platform::enabled()
}

pub fn set(active: bool) -> io::Result<()> {
    platform::set(active)
}
