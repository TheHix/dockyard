use dockyard_core::{Cancel, Name, Outcome, Problem, State};
use dockyard_sftp::{Auth, Direction, Journal, PrivateFiles, Profile};
use std::{fs, io, path::Path};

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
    let key = (!matches!(auth.as_str(), "agent" | "password")).then(|| Path::new(auth));
    let private = PrivateFiles::new(Path::new(state), Path::new(profile), key)?;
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
        ("review-item", [id]) => {
            let id = id.parse::<u64>().map_err(|_| Problem::Profile)?;
            let item = studio
                .queue(&j)?
                .into_iter()
                .find(|i| i.id.0 == id)
                .ok_or(Problem::Conflict)?;
            studio.review_item(&j, &private, dir, &item)?;
            println!("The copy matches the expected content.");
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
            draft.open_in(Path::new(editor))?;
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
        ("queue", []) => {
            for item in studio.queue(&j)? {
                println!(
                    "{} {:?} {} {}",
                    item.id.0,
                    item.direction,
                    item.local_path().display(),
                    if item.needs_review {
                        "Review file"
                    } else {
                        "Queued"
                    }
                );
            }
            Ok(())
        }
        ("clear-queue", []) => studio.clear_queue(&j),
        ("upload" | "download" | "resume" | "queue-upload" | "queue-download", _) => {
            let stop = Cancel::default();
            let signal = stop.clone();
            ctrlc::set_handler(move || signal.request()).map_err(|_| Problem::Io)?;
            if action != "resume" {
                let paths = names
                    .iter()
                    .map(|n| Ok(dir.join(Name::parse(n)?.as_str())))
                    .collect::<Result<Vec<_>, Problem>>()?;
                let direction = if action.ends_with("upload") {
                    Direction::Upload
                } else {
                    Direction::Download
                };
                let skipped = studio.enqueue_progress(
                    &j,
                    &private,
                    direction,
                    dockyard_sftp::Selection {
                        paths: &paths,
                        expected_directory: None,
                    },
                    &stop,
                    |_| {},
                )?;
                if skipped > 0 {
                    println!("Skipped {skipped} excluded entries.");
                }
                if action.starts_with("queue-") {
                    return Ok(());
                }
            } else if !names.is_empty() {
                return Err(Problem::Profile);
            }
            let canonical = dir.canonicalize().map_err(|_| Problem::Io)?;
            if studio
                .queue(&j)?
                .iter()
                .any(|item| item.folder != canonical)
            {
                return Err(Problem::Conflict);
            }
            let mut result = Ok(());
            studio.resume(&j, &private, dir, &stop, |name, outcome| {
                println!("{}: {outcome:?}", name.as_str());
                result = match outcome {
                    State::Completed | State::Skipped => Ok(()),
                    State::Failed(e) => Err(e),
                    State::Unconfirmed => Err(Problem::RetryBlocked),
                    _ => Err(Problem::Io),
                };
            })?;
            result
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
        Problem::QueueOccupied => "E_QUEUE_ACTIVE: Inspect the queue, then resume or clear it.",
        Problem::Duplicate => "E_DUPLICATE: Choose distinct destination names.",
        Problem::Full => "E_QUEUE: Select up to 64 files.",
        Problem::Profile => "E_PROFILE: Check the arguments and connection profile.",
        _ => "E_IO: Dockyard stopped the transfer. Check the connection and permissions.",
    }
}
