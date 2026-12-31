use super::*;
use std::fs::OpenOptions;
use std::process::{Child, Stdio};

struct Holder(Option<Child>);

impl Holder {
    fn release(&mut self) {
        if let Some(mut child) = self.0.take() {
            drop(child.kill());
            child.wait().expect("reap holder");
        }
    }
}

impl Drop for Holder {
    fn drop(&mut self) {
        self.release();
    }
}

fn hold_writer(path: &Path) -> Holder {
    let writer = OpenOptions::new()
        .write(true)
        .open(path)
        .expect("open writer");
    #[cfg(not(target_os = "macos"))]
    let metadata = writer.metadata().expect("writer identity");
    // Darwin has no procfs. The child inherits the lock through its stdin
    // descriptor, and a separate open can observe when the writer goes away.
    #[cfg(target_os = "macos")]
    writer.try_lock().expect("lock writer before transfer");
    let child = Command::new("/bin/sleep")
        .arg("30")
        .stdin(Stdio::from(writer))
        .spawn()
        .expect("start holder");
    let holder = Holder(Some(child));
    #[cfg(not(target_os = "macos"))]
    {
        let pid = holder.0.as_ref().expect("holder").id();
        let inherited = fs::metadata(format!("/proc/{pid}/fd/0")).expect("held descriptor");
        assert_eq!(identity(&metadata), identity(&inherited));
    }
    #[cfg(target_os = "macos")]
    assert!(matches!(
        File::open(path).expect("probe inherited writer").try_lock(),
        Err(std::fs::TryLockError::WouldBlock)
    ));
    holder
}

/// ´test:unit:staged-writer-does-not-block-published-executable´
#[test]
fn staged_writer_does_not_block_published_executable() {
    let directory = tempfile::tempdir().expect("fixture directory");
    let published = directory.path().join("published");
    let mut holder = None;
    publish(&published, b"#!/bin/sh\nexit 0\n", 0o700, None, |stage| {
        holder = Some(hold_writer(stage));
        Ok(())
    })
    .expect("publish while staging writer is held");
    #[cfg(target_os = "macos")]
    File::open(&published)
        .expect("published fixture")
        .try_lock()
        .expect("published inode is independent of the locked staging inode");
    assert!(
        Command::new(&published)
            .status()
            .expect("start published fixture")
            .success()
    );
    holder.as_mut().expect("stage holder").release();

    // This control intentionally holds a published inode open for writing.
    let control = directory.path().join("writable-control");
    publish_new(&control, b"#!/bin/sh\nexit 0\n", 0o700).expect("control fixture");
    let mut control_holder = hold_writer(&control);
    // Darwin can execute the script while its writer is still open. The
    // inherited lock above supplies the independent check of that writer.
    let execution = Command::new(&control).status();
    #[cfg(not(target_os = "macos"))]
    assert_eq!(
        execution
            .expect_err("writable image must refuse execution")
            .raw_os_error(),
        Some(26)
    );
    #[cfg(target_os = "macos")]
    assert!(execution.expect("run writable control script").success());
    control_holder.release();
    #[cfg(target_os = "macos")]
    File::open(&control)
        .expect("control fixture")
        .try_lock()
        .expect("control inode unlocked after reaping its writer");
    assert!(
        Command::new(&control)
            .status()
            .expect("start released control")
            .success()
    );
}

/// ´test:unit:publication-checks-bytes-mode-and-rewrite-identity´
#[test]
fn publication_checks_bytes_mode_and_rewrite_identity() {
    let directory = tempfile::tempdir().expect("fixture directory");
    let destination = directory.path().join("fixture = target");
    publish_new(&destination, b"first", 0o700).expect("fresh publication");
    assert_eq!(fs::read(&destination).expect("fresh bytes"), b"first");
    assert_eq!(
        regular_metadata(&destination)
            .expect("fresh metadata")
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    assert_eq!(
        publish_new(&destination, b"second", 0o700)
            .expect_err("existing fixture")
            .kind(),
        io::ErrorKind::AlreadyExists
    );

    let held = File::open(&destination).expect("hold existing inode");
    let before = identity(&held.metadata().expect("original identity"));
    modify_existing(&destination, b"different bytes", 0o500).expect("in-place modification");
    assert_eq!(identity(&held.metadata().expect("held identity")), before);
    assert_eq!(
        identity(&regular_metadata(&destination).expect("new metadata")),
        before
    );
    assert_eq!(
        fs::read(&destination).expect("new bytes"),
        b"different bytes"
    );
    assert_eq!(
        regular_metadata(&destination)
            .expect("new mode")
            .permissions()
            .mode()
            & 0o777,
        0o500
    );

    // A shorter rewrite must truncate the previous contents, even after
    // the previous publication removed the owner's write permission.
    modify_existing(&destination, b"\0\xff", 0o500).expect("truncate in place");
    assert_eq!(fs::read(&destination).expect("short bytes"), b"\0\xff");
    assert_eq!(
        identity(&regular_metadata(&destination).expect("shorter fixture")),
        before
    );

    let invalid = directory.path().join("invalid");
    fs::create_dir(&invalid).expect("directory fixture");
    assert!(modify_existing(&invalid, b"bad", 0o700).is_err());
    let linked = directory.path().join("linked");
    std::os::unix::fs::symlink(&destination, &linked).expect("symlink fixture");
    assert!(modify_existing(&linked, b"bad", 0o700).is_err());
    assert!(modify_existing(&directory.path().join("absent"), b"bad", 0o700).is_err());

    let failed = directory.path().join("copy-failure");
    let error = publish(&failed, b"bytes", 0o700, None, |stage| {
        fs::remove_file(stage)
    })
    .expect_err("missing staging source must fail");
    assert!(error.to_string().contains("fixture copy failed"));
    assert!(!failed.exists());
}
