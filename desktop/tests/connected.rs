#![cfg(target_os = "linux")]
use dockyard_core::{Cancel, Name, Problem, State};
use dockyard_desktop::model::{Request, Site};
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};

#[test]
#[ignore = "Run scripts/openssh.sh"]
fn desktop_round_trip_and_edit() {
    let root = PathBuf::from(std::env::var_os("DOCKYARD_FIXTURE").unwrap());
    let remote = root.join("remote");
    let shared = [
        root.join("profile"),
        root.join("client"),
        root.join("state"),
        root.join("out"),
    ];
    let resumed = Site::connected(&shared).unwrap();
    let pending = resumed.run(Request::Refresh, Cancel::default()).unwrap();

    let result = resumed
        .run(Request::Resume(pending.queued[0].id), Cancel::default())
        .unwrap();

    assert_eq!(pending.queued.len(), 1);
    assert_eq!(result.completed, 1);
    assert_eq!(fs::read(remote.join("handoff.txt")).unwrap(), b"from CLI");
    let local = root.join("desktop");
    let state = root.join("desktop-state");
    fs::create_dir(&local).unwrap();
    fs::create_dir(&state).unwrap();
    fs::set_permissions(&state, fs::Permissions::from_mode(0o700)).unwrap();
    let config = [
        root.join("profile"),
        root.join("client"),
        state,
        local.clone(),
    ];
    let reserved = local.join("other.profile");
    fs::copy(&config[0], &reserved).unwrap();
    let mut both = config.to_vec();
    both.extend([
        reserved.clone(),
        root.join("client"),
        root.join("state"),
        root.join("out"),
    ]);
    let site = Site::profiles(&both).unwrap().remove(0);
    fs::rename(&reserved, root.join("moved.profile")).unwrap();
    fs::write(remote.join("other.profile"), "unexpected").unwrap();

    let attempt = site.run(
        Request::Batch {
            upload: false,
            paths: vec![reserved.clone()],
        },
        Cancel::default(),
    );

    assert!(matches!(attempt, Err(Problem::Name)));
    assert!(!reserved.exists());
    let run = |request| site.run(request, Cancel::default()).unwrap();
    let mut paths = Vec::new();
    for i in 0..24 {
        let name = format!("photo-{i}.txt");
        let path = local.join(&name);
        fs::write(&path, format!("source {i}")).unwrap();
        if i < 2 {
            fs::write(remote.join(&name), format!("existing {i}")).unwrap()
        }
        paths.push(path);
    }

    let batch = run(Request::Batch {
        upload: true,
        paths: paths.clone(),
    });

    assert_eq!((batch.completed, batch.skipped), (22, 2));
    assert!(batch.queued.is_empty());
    for (i, p) in paths.iter().enumerate() {
        assert_eq!(fs::read_to_string(p).unwrap(), format!("source {i}"));
        let expected = if i < 2 {
            format!("existing {i}")
        } else {
            format!("source {i}")
        };
        assert_eq!(
            fs::read_to_string(remote.join(p.file_name().unwrap())).unwrap(),
            expected
        );
    }
    let file = Name::parse("story.txt").unwrap();
    let original = remote.join(file.as_str());
    fs::write(&original, "draft\n").unwrap();
    let editor = root.join("editor");
    fs::write(&editor, "#!/bin/sh\nprintf 'approved\\n' > \"$1\"\n").unwrap();
    fs::set_permissions(&editor, fs::Permissions::from_mode(0o700)).unwrap();

    let edit = run(Request::Edit(file.clone(), editor.clone()))
        .edit
        .unwrap();
    assert!(edit.diff.contains("+approved"));
    fs::write(&original, "another writer\n").unwrap();
    let conflict = run(Request::Publish(edit.clone()));

    assert_eq!(conflict.stopped, Some(State::Failed(Problem::Conflict)));
    assert_eq!(fs::read(&edit.path).unwrap(), b"approved\n");
    assert!(!remote.join(edit.copy.as_str()).exists());
    let next = run(Request::Edit(file, editor)).edit.unwrap();
    fs::write(&next.path, "not reviewed").unwrap();

    let saved = run(Request::Publish(next.clone()));
    let download = run(Request::Batch {
        upload: false,
        paths: vec![local.join(next.copy.as_str())],
    });

    assert_eq!((saved.completed, download.completed), (1, 1));
    assert_eq!(
        fs::read(local.join(next.copy.as_str())).unwrap(),
        b"approved\n"
    );
    assert_eq!(fs::read(&original).unwrap(), b"another writer\n");
}
