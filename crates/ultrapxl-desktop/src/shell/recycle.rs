//! Fail closed if the shell changes from recycling to a permanent delete,
//! or the confirmed file changes before Windows starts the operation.
use crate::runtime::{Revision, local_revision};
use std::path::{Path, PathBuf};
use windows::{
    Win32::{
        Foundation::E_ABORT,
        UI::Shell::{
            IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem,
            TSF_DELETE_RECYCLE_IF_POSSIBLE,
        },
    },
    core::{HRESULT, PCWSTR, Ref, Result, implement},
};

pub(super) fn matches(path: &Path, expected: Revision) -> bool {
    expected.identifiable() && local_revision(path) == Some(expected)
}

pub(super) fn guard(path: &Path, expected: Revision) -> IFileOperationProgressSink {
    RecycleOnly {
        path: path.into(),
        expected,
    }
    .into()
}

#[implement(IFileOperationProgressSink)]
struct RecycleOnly {
    path: PathBuf,
    expected: Revision,
}

type Item<'a> = Ref<'a, IShellItem>;

// The sink is passed only to DeleteItem for this single shell item. Returning
// an error from PreDeleteItem cancels this and all subsequent operations.
impl IFileOperationProgressSink_Impl for RecycleOnly_Impl {
    fn PreDeleteItem(&self, flags: u32, _: Item<'_>) -> Result<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0
            || !matches(&self.path, self.expected)
        {
            return Err(E_ABORT.into());
        }
        Ok(())
    }
    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Item<'_>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _: u32,
        _: Item<'_>,
        _: &PCWSTR,
        _: HRESULT,
        _: Item<'_>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Item<'_>, _: Item<'_>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        _: Item<'_>,
        _: Item<'_>,
        _: &PCWSTR,
        _: HRESULT,
        _: Item<'_>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Item<'_>, _: Item<'_>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Item<'_>,
        _: Item<'_>,
        _: &PCWSTR,
        _: HRESULT,
        _: Item<'_>,
    ) -> Result<()> {
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, _: Item<'_>, _: HRESULT, _: Item<'_>) -> Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Item<'_>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Item<'_>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Item<'_>,
    ) -> Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}

#[test]
fn shell_guard_rejects_permanent_delete_and_replaced_paths() {
    use std::fs;
    let path = std::env::temp_dir().join(format!(
        "UltraPXL-guard-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::write(&path, b"first").unwrap();
    let revision = local_revision(&path).unwrap();
    let sink = guard(&path, revision);
    let recycle = TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32;
    // SAFETY: call only the guard itself. No shell delete operation is created.
    unsafe {
        assert!(sink.PreDeleteItem(0, None).is_err());
        assert!(sink.PreDeleteItem(recycle, None).is_ok());
        let second = path.with_extension("tmp");
        fs::write(&second, b"other").unwrap();
        fs::rename(&second, &path).unwrap();
        assert!(sink.PreDeleteItem(recycle, None).is_err());
    }
    assert_eq!(fs::read(&path).unwrap(), b"other");
    fs::remove_file(path).unwrap();
}
