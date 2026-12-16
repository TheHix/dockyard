use dockyard_core::{Cancel, Id, Job, Name, Outcome, Problem, Queue, State};
use dockyard_sftp::{Auth, Journal, PrivateFiles, Profile};
use std::{fs, io, path::Path, process::Command};

fn display(s: &str) -> String {
    s.chars()
        .flat_map(|ch| {
            if ch.is_control() && ch != '\n' {
                ch.escape_default().to_string()
            } else {
                ch.to_string()
            }
            .chars()
            .collect::<Vec<_>>()
        })
        .collect()
}
pub fn run(args: &[String]) -> Result<(), Problem> {
    let [action, profile, auth, state, folder, names @ ..] = args else {
        return Err(Problem::Profile);
    };
    if action == "upload" {
        let key = (!matches!(auth.as_str(), "agent" | "password")).then(|| Path::new(auth));
        let private = PrivateFiles::new(Path::new(state), Path::new(profile), key)?;
        for n in names {
            private.check(&Path::new(folder).join(Name::parse(n)?.as_str()))?;
        }
    }
    let profile = Profile::parse(&fs::read_to_string(profile).map_err(|_| Problem::Profile)?)?;
    let state = Path::new(state);
    let dir = Path::new(folder);
    let j = Journal::open(state)?;
    let password;
    let method = match auth.as_str() {
        "agent" => Auth::Agent,
        "password" => {
            password =
                rpassword::prompt_password("Password: ").map_err(|_| Problem::Authentication)?;
            Auth::Password(&password)
        }
        key => Auth::Key(Path::new(key)),
    };
    let studio = profile.connect(method)?;
    match (action.as_str(), names) {
        ("list", []) => {
            for n in studio.list()? {
                println!("{}", n.as_str())
            }
            Ok(())
        }
        ("review-upload" | "review-download", [file]) => {
            studio.review(
                &j,
                &Name::parse(file)?,
                (action == "review-download").then_some(dir),
            )?;
            println!("The copy matches the expected content.");
            Ok(())
        }
        ("edit", [file, copy, editor]) => {
            let file = Name::parse(file)?;
            let copy = Name::parse(copy)?;
            let draft = studio.checkout(&file, dir)?;
            println!("Local copy: {}", draft.path().display());
            let status = Command::new(editor)
                .arg(draft.path().canonicalize().map_err(|_| Problem::Io)?)
                .status()
                .map_err(|_| Problem::Io)?;
            if !status.success() {
                return Err(Problem::Io);
            }
            let reviewed = draft.compare()?;
            let diff = reviewed.diff()?;
            if diff.is_empty() {
                println!("No changes.");
                return Ok(());
            }
            println!(
                "{}\nUpload as {}? Type yes to continue.",
                display(&diff),
                copy.as_str()
            );
            let mut answer = String::new();
            io::stdin()
                .read_line(&mut answer)
                .map_err(|_| Problem::Io)?;
            if answer.trim() != "yes" {
                return Ok(());
            }
            match reviewed.save_copy(&studio, &j, &copy, &Cancel::default()) {
                Outcome::Published => {
                    println!("Copy uploaded.");
                    Ok(())
                }
                Outcome::Exists => {
                    println!("File already exists. Skipped.");
                    Ok(())
                }
                Outcome::Failed(e) => Err(e),
                _ => Err(Problem::RetryBlocked),
            }
        }
        ("upload" | "download", [..]) if !names.is_empty() => {
            let stop = Cancel::default();
            let signal = stop.clone();
            ctrlc::set_handler(move || signal.request()).map_err(|_| Problem::Io)?;
            let mut queue = Queue::default();
            for (i, n) in names.iter().enumerate() {
                queue.push(Job::new(Id(i as u64), Name::parse(n)?))?
            }
            while let Some(mut job) = queue.pop() {
                let outcome = job.run(|name, _| {
                    if action == "upload" {
                        studio.upload(&j, dir, name, &stop)
                    } else {
                        studio.download(&j, dir, name, &stop)
                    }
                })?;
                println!("{}: {outcome:?}", job.name().as_str());
                match outcome {
                    State::Completed | State::Skipped => (),
                    State::Failed(e) => return Err(e),
                    State::Unconfirmed => return Err(Problem::RetryBlocked),
                    _ => return Err(Problem::Io),
                }
            }
            Ok(())
        }
        _ => Err(Problem::Profile),
    }
}
pub fn error(p: Problem) -> &'static str {
    match p {
        Problem::HostKey => {
            "E_HOST_KEY: The host key does not match. Dockyard stopped the connection."
        }
        Problem::Authentication => "E_AUTH: Sign-in failed.",
        Problem::Conflict => "E_CONFLICT: The file differs. Compare versions before continuing.",
        Problem::RetryBlocked => {
            "E_REVIEW: Dockyard could not confirm the transfer. Review the destination before trying again."
        }
        Problem::Unsupported => "E_UNSUPPORTED: Check profile directives and file limits.",
        Problem::Journal => {
            "E_JOURNAL: Check the state directory and close other Dockyard sessions."
        }
        Problem::Name => "E_NAME: Choose a regular file in this folder.",
        Problem::Full => "E_QUEUE: Select up to 64 files.",
        Problem::Profile => "E_PROFILE: Check the arguments and connection profile.",
        _ => "E_IO: Dockyard stopped the transfer. Check the connection and permissions.",
    }
}
