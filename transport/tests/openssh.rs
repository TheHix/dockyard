#![cfg(target_os = "linux")]
use dockyard_core::{Cancel, Name, Outcome, Problem};
use dockyard_sftp::{Auth, Journal, Profile};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
};
#[test]
#[ignore = "Run scripts/openssh.sh with ephemeral keys"]
fn contract() {
    let root = PathBuf::from(std::env::var_os("DOCKYARD_FIXTURE").unwrap());
    let remote = root.join("remote");
    let key = root.join("client");
    let text = fs::read_to_string(root.join("profile")).unwrap();
    let bad = Profile::parse(&text.replace("SHA256:", "SHA256:x")).unwrap();

    let denied = bad.connect(Auth::Key(&root.join("missing")));

    assert!(matches!(denied, Err(Problem::HostKey)));
    let profile = Profile::parse(&text).unwrap();
    let s = profile.connect(Auth::Key(&key)).unwrap();
    let j = Journal::open(&root).unwrap();
    let local = root.join("local");
    let downloads = root.join("downloads");
    fs::create_dir(&local).unwrap();
    fs::create_dir(&downloads).unwrap();
    let c = Cancel::default();
    for i in 0..24 {
        let file = format!("test {i}");
        let name = Name::parse(&file).unwrap();
        let data = vec![i; 65537];
        fs::write(local.join(&file), &data).unwrap();
        if i < 2 {
            fs::write(remote.join(&file), "existing").unwrap()
        }

        let upload = s.upload(&j, &local, &name, &c);
        let download = s.download(&j, &downloads, &name, &c);

        assert!(matches!(download, Outcome::Published));
        let expected = if i < 2 {
            assert!(matches!(upload, Outcome::Exists));
            b"existing".to_vec()
        } else {
            assert!(matches!(upload, Outcome::Published));
            data.clone()
        };
        assert_eq!(fs::read(local.join(&file)).unwrap(), data);
        assert_eq!(fs::read(remote.join(&file)).unwrap(), expected);
        assert_eq!(fs::read(downloads.join(&file)).unwrap(), expected);
    }
    assert_eq!(
        s.list()
            .unwrap()
            .iter()
            .filter(|n| n.as_str().starts_with("test "))
            .count(),
        24
    );
    let name = Name::parse("extra").unwrap();
    fs::write(local.join("extra"), "test").unwrap();
    fs::set_permissions(&remote, fs::Permissions::from_mode(0o500)).unwrap();

    let refused = s.upload(&j, &local, &name, &c);

    fs::set_permissions(&remote, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(matches!(refused, Outcome::Failed(_)));
    assert!(matches!(
        s.upload(&j, &local, &name, &c),
        Outcome::Published
    ));
    symlink(root.join("profile"), remote.join("link")).unwrap();
    let link = Name::parse("link").unwrap();

    let result = s.download(&j, &downloads, &link, &c);

    assert!(matches!(result, Outcome::Failed(Problem::Name)));
    assert!(!downloads.join("link").exists());
}

#[test]
#[ignore = "Run scripts/openssh.sh"]
fn cancel_and_edit() {
    let root = PathBuf::from(std::env::var_os("DOCKYARD_FIXTURE").unwrap());
    let text = fs::read_to_string(root.join("profile")).unwrap();
    let s = Profile::parse(&text)
        .unwrap()
        .connect(Auth::Key(&root.join("client")))
        .unwrap();
    let dir = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()
        .unwrap();
    let j = Journal::open(dir.path()).unwrap();
    let name = Name::parse("notes").unwrap();
    let copy = Name::parse("reviewed").unwrap();
    let c = Cancel::default();
    fs::write(dir.path().join("notes"), vec![1; 90000]).unwrap();

    let outcome = s.upload_with_progress(&j, dir.path(), &name, &c, |_| c.request());

    assert!(matches!(outcome, Outcome::Cancelled));
    let remote = root.join("remote");
    assert!(!remote.join("notes").exists());
    assert!(!fs::read_dir(&remote).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".dockyard-")
    }));
    fs::write(remote.join("notes"), "before\n").unwrap();
    let draft = s.checkout(&name, dir.path()).unwrap();
    for path in [draft.path().as_path(), draft.path().parent().unwrap()] {
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o077, 0);
    }
    fs::write(draft.path(), "after\n").unwrap();
    let reviewed = draft.compare().unwrap();
    assert!(reviewed.diff().unwrap().contains("+after"));
    fs::write(remote.join("notes"), "another writer\n").unwrap();

    let conflict = reviewed.save_copy(&s, &j, &copy, &Cancel::default());

    assert!(matches!(conflict, Outcome::Failed(Problem::Conflict)));
    assert_eq!(fs::read(draft.path()).unwrap(), b"after\n");
    assert!(!remote.join("reviewed").exists());
    let fresh = s.checkout(&name, dir.path()).unwrap();
    fs::write(fresh.path(), "new\n").unwrap();

    let saved = fresh
        .compare()
        .unwrap()
        .save_copy(&s, &j, &copy, &Cancel::default());

    assert!(matches!(saved, Outcome::Published));
    assert_eq!(fs::read(remote.join("reviewed")).unwrap(), b"new\n");
    assert_eq!(fs::read(remote.join("notes")).unwrap(), b"another writer\n");

    let race = Name::parse("race").unwrap();
    fs::write(dir.path().join("race"), "upload").unwrap();

    let outcome = s.upload_with_progress(&j, dir.path(), &race, &Cancel::default(), |_| {
        fs::write(remote.join("race"), "other").unwrap()
    });

    assert!(!matches!(outcome, Outcome::Published));
    assert_eq!(fs::read(remote.join("race")).unwrap(), b"other");
}

#[test]
#[ignore = "Run scripts/openssh.sh"]
fn network_break_before_and_after_publication() {
    use std::{
        io::{Read, Write},
        net::{Shutdown, TcpListener, TcpStream},
        thread,
    };
    let root = PathBuf::from(std::env::var_os("DOCKYARD_FIXTURE").unwrap());
    let text = fs::read_to_string(root.join("profile")).unwrap();
    let port: u16 = text
        .lines()
        .find_map(|s| s.strip_prefix("Port "))
        .unwrap()
        .parse()
        .unwrap();
    let key = root.join("client");
    let remote = root.join("remote");
    let dir = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()
        .unwrap();
    let j = Journal::open(dir.path()).unwrap();
    let c = Cancel::default();
    for (file, after) in [("interrupted", false), ("unconfirmed", true)] {
        let name = Name::parse(file).unwrap();
        let bytes = vec![42; 131072];
        fs::write(dir.path().join(file), &bytes).unwrap();
        let relay = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let proxied = text.replace(
            &format!("Port {port}"),
            &format!("Port {}", relay.local_addr().unwrap().port()),
        );
        let dest = remote.join(file);
        // The relay discards only the response after the chosen filesystem event.
        let worker = thread::spawn(move || {
            let (mut client, _) = relay.accept().unwrap();
            let mut server = TcpStream::connect(("127.0.0.1", port)).unwrap();
            let mut input = client.try_clone().unwrap();
            let mut output = server.try_clone().unwrap();
            let forward = thread::spawn(move || {
                let _ = std::io::copy(&mut input, &mut output);
                let _ = output.shutdown(Shutdown::Write);
            });
            let mut buffer = [0; 8192];
            let mut cut = false;
            while let Ok(n) = server.read(&mut buffer) {
                if n == 0 {
                    break;
                }
                let staged = || {
                    fs::read_dir(dest.parent().unwrap())
                        .unwrap()
                        .flatten()
                        .any(|e| {
                            e.file_name().to_string_lossy().starts_with(".dockyard-")
                                && e.metadata().is_ok_and(|m| m.len() > 0)
                        })
                };
                if (after && dest.exists()) || (!after && staged()) {
                    cut = true;
                    break;
                }
                if client.write_all(&buffer[..n]).is_err() {
                    break;
                }
            }
            let _ = client.shutdown(Shutdown::Both);
            let _ = server.shutdown(Shutdown::Both);
            forward.join().unwrap();
            cut
        });
        let s = Profile::parse(&proxied)
            .unwrap()
            .connect(Auth::Key(&key))
            .unwrap();

        let outcome = s.upload(&j, dir.path(), &name, &c);
        drop(s);

        assert!(worker.join().unwrap());
        let fresh = Profile::parse(&text)
            .unwrap()
            .connect(Auth::Key(&key))
            .unwrap();
        if after {
            assert!(matches!(outcome, Outcome::LostReply));
            assert!(matches!(
                fresh.upload(&j, dir.path(), &name, &c),
                Outcome::Failed(Problem::RetryBlocked)
            ));
            fresh.review(&j, &name, None).unwrap();
        } else {
            assert!(matches!(outcome, Outcome::Failed(Problem::Io)));
            assert!(!remote.join(file).exists());
            assert!(matches!(
                fresh.upload(&j, dir.path(), &name, &c),
                Outcome::Published
            ));
        }
        assert_eq!(fs::read(remote.join(file)).unwrap(), bytes);
    }
}
