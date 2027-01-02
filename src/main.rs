use std::path::{Path, PathBuf};
use std::process::ExitCode;

use project_hub::{AppState, api, backup};

/// The Docker image is built on musl, whose own allocator slows down badly when many people work at once.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

const HELP: &str = "\
Project Hub

Usage:
  project-hub serve [options]     Run the server
  project-hub backup <file>       Save all data to one file
  project-hub restore <file>      Load a backup into an empty data folder
  project-hub two-step-off <email>
                                  Let in someone who has lost their phone and recovery codes

Options:
  --data <folder>      Where data is kept (default: data)
  --backups <folder>   Where backups are kept (default: backups, in the data folder)
  --listen <address>   Address to serve on (default: 127.0.0.1:8080)
  --secure-cookies     Use when people reach the server over HTTPS
";

struct Options {
    words: Vec<String>,
    data: PathBuf,
    backups: Option<PathBuf>,
    listen: String,
    secure_cookies: bool,
}

impl Options {
    fn backups(&self) -> PathBuf {
        self.backups.clone().unwrap_or_else(|| self.data.join(backup::KEPT_BACKUPS))
    }
}

fn read_options() -> Result<Options, String> {
    let mut options = Options {
        words: Vec::new(),
        data: "data".into(),
        backups: None,
        listen: "127.0.0.1:8080".into(),
        secure_cookies: false,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--data" => options.data = value()?.into(),
            "--backups" => options.backups = Some(value()?.into()),
            "--listen" => options.listen = value()?,
            "--secure-cookies" => options.secure_cookies = true,
            "--help" | "-h" => options.words = vec!["help".into()],
            other if other.starts_with('-') => return Err(format!("unknown option {other}")),
            _ => options.words.push(arg),
        }
    }
    Ok(options)
}

async fn run() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let options = read_options()?;
    let words: Vec<&str> = options.words.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["serve"] => serve(options).await,
        ["backup", file] => {
            let db = project_hub::db::open(&options.data, &options.backups())?;
            backup::write(&db, &options.data, std::fs::File::create_new(file)?)?;
            println!("Backup saved to {file}");
            Ok(())
        }
        ["restore", file] => {
            backup::restore(Path::new(file), &options.data)?;
            println!("Restored {file} into {}", options.data.display());
            Ok(())
        }
        ["two-step-off", email] => {
            let db = project_hub::db::open(&options.data, &options.backups())?;
            let id: i64 = project_hub::db::value(&db, "SELECT id FROM users WHERE email = ?", [email])?
                .ok_or(format!("nobody has the email address {email}"))?;
            project_hub::two_step::turn_off(&db, id).map_err(|_| "the data couldn't be changed")?;
            println!("{email} can now sign in with just their password");
            Ok(())
        }
        _ => {
            print!("{HELP}");
            Ok(())
        }
    }
}

async fn serve(options: Options) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let app = AppState::new(options.data.clone(), options.backups(), options.secure_cookies)?;
    let listener = tokio::net::TcpListener::bind(&options.listen).await?;
    println!("Project Hub is running at http://{}", listener.local_addr()?);
    tokio::spawn(project_hub::git::keep_checking(app.clone()));
    tokio::spawn(project_hub::notifications::keep_watching_dates(app.clone()));
    tokio::spawn(project_hub::nightly::keep_backing_up(app.clone()));
    tokio::spawn(api::bin::keep_emptying(app.clone()));
    tokio::spawn(project_hub::directory::keep_checking(app.clone()));
    tokio::spawn(project_hub::mail::keep_sending(app.clone()));
    tokio::spawn(api::repeats::keep_creating(app.clone()));
    tokio::spawn(api::sprint_routines::keep_running(app.clone()));
    axum::serve(listener, api::router(app)).with_graceful_shutdown(stop_signal()).await?;
    Ok(())
}

async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = terminate.recv() => return,
                _ = tokio::signal::ctrl_c() => return,
            }
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("project-hub: {problem}");
            ExitCode::FAILURE
        }
    }
}
