use crate::search::{Action, Item};
use std::os::windows::process::CommandExt;
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

#[derive(Clone, Copy)]
pub enum Operation {
    SignOut,
    Restart,
    PowerOff,
}

impl Operation {
    pub fn title(self) -> &'static str {
        match self {
            Self::SignOut => "Выйти из учётной записи",
            Self::Restart => "Перезагрузить компьютер",
            Self::PowerOff => "Выключить компьютер",
        }
    }

    fn args(self) -> &'static [&'static str] {
        match self {
            Self::SignOut => &["/l"],
            Self::Restart => &["/r", "/t", "0"],
            Self::PowerOff => &["/s", "/t", "0"],
        }
    }

    pub fn confirmed(
        self,
        confirm: impl FnOnce() -> bool,
        run: impl FnOnce(&[&str]) -> bool,
    ) -> Option<bool> {
        confirm().then(|| run(self.args()))
    }
}

pub fn items(filter: &str) -> Vec<Item> {
    let filter = filter.to_lowercase();
    [Operation::SignOut, Operation::Restart, Operation::PowerOff]
        .into_iter()
        .filter(|op| op.title().to_lowercase().contains(&filter))
        .map(|op| {
            Item::new(
                op.title(),
                "Enter — запросить подтверждение",
                None,
                0,
                Action::System(op),
            )
        })
        .collect()
}

pub fn execute(args: &[&str]) -> bool {
    let mut buf = [0u16; 260];
    let len = unsafe { GetSystemDirectoryW(Some(&mut buf)) } as usize;
    if len == 0 || len >= buf.len() {
        return false;
    }
    let dir = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len]));
    std::process::Command::new(dir.join("shutdown.exe"))
        .args(args)
        .creation_flags(crate::util::CREATE_NO_WINDOW)
        .status()
        .is_ok_and(|s| s.success())
}

#[test]
fn cancel_never_executes() {
    for op in [Operation::SignOut, Operation::Restart, Operation::PowerOff] {
        assert_eq!(
            op.confirmed(|| false, |_| panic!("unexpected execution")),
            None
        );
        assert_eq!(
            op.confirmed(|| true, |args| !args.contains(&"/f")),
            Some(true)
        );
    }
}
