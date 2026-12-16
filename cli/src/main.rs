mod connected;
use dockyard_core::{Id, Job, Name, Outcome, Problem, Queue, State};
use std::{
    fs,
    io::{self, Write},
    path::Path,
    process::ExitCode,
};
fn copy(source: &Path, target: &Path) -> io::Result<Outcome> {
    let mut stage = tempfile::Builder::new()
        .prefix(".dockyard-")
        .tempfile_in(target.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    io::copy(&mut fs::File::open(source)?, &mut stage)?;
    stage.flush()?;
    stage.as_file().sync_all()?;
    match stage.persist_noclobber(target) {
        Ok(_) => Ok(Outcome::Published),
        Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => Ok(Outcome::Exists),
        Err(e) => Err(e.error),
    }
}
fn demo() -> io::Result<(usize, usize)> {
    let root = tempfile::tempdir()?;
    let local = root.path().join("local");
    let remote = root.path().join("Studio");
    fs::create_dir(&local)?;
    fs::create_dir(&remote)?;
    let mut queue = Queue::default();
    let mut expected = Vec::new();
    for i in 1..=24 {
        let file = format!("photo-{i:02}.ppm");
        let data = format!("P3\n1 1\n255\n{i} 80 255\n");
        fs::write(local.join(&file), &data)?;
        let dest = if i <= 2 {
            let old = format!("existing {i}");
            fs::write(remote.join(&file), &old)?;
            old
        } else {
            data.clone()
        };
        let name = Name::parse(&file).map_err(|_| io::Error::other("Invalid name"))?;
        queue
            .push(Job::new(Id(i), name))
            .map_err(|_| io::Error::other("Queue full"))?;
        expected.push((file, data, dest));
    }
    let mut counts = (0, 0);
    while let Some(mut job) = queue.pop() {
        match job.run(|name, _| {
            copy(&local.join(name.as_str()), &remote.join(name.as_str()))
                .unwrap_or(Outcome::Failed(Problem::Io))
        }) {
            Ok(State::Completed) => counts.0 += 1,
            Ok(State::Skipped) => counts.1 += 1,
            _ => return Err(io::Error::other("Transfer failed")),
        }
    }
    for (name, data, dest) in expected {
        if fs::read(local.join(&name))? != data.as_bytes()
            || fs::read(remote.join(name))? != dest.as_bytes()
        {
            return Err(io::Error::other("Content mismatch"));
        }
    }
    if counts != (22, 2) || fs::read_dir(remote)?.count() != 24 {
        return Err(io::Error::other("Unexpected batch result"));
    }
    Ok(counts)
}
fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("Usage: dockyard demo | ACTION PROFILE AUTH STATE_DIR LOCAL_DIR [FILES...]");
        return ExitCode::from(2);
    }
    if args[0] != "demo" {
        return match connected::run(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(p) => {
                eprintln!("{}", connected::error(p));
                ExitCode::FAILURE
            }
        };
    }
    match demo() {
        Ok((done, skipped)) => {
            println!("{done} photos uploaded. {skipped} skipped.");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("E_DEMO: {e}");
            ExitCode::FAILURE
        }
    }
}
#[test]
fn verify_batch() {
    let expected = (22, 2);

    let result = demo();

    assert_eq!(result.unwrap(), expected)
}
